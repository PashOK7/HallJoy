//! USBFS on an already authorized file descriptor. This module never opens
//! a path in /dev/bus/usb and never changes the active configuration.
//! It can also run against a dummy UDC in an isolated Linux test guest.
use crate::usb::{self, Device, Interface};
use std::{
    cell::UnsafeCell, ffi::c_void, fs::File, io, os::fd::AsRawFd, ptr, sync::Mutex, time::Instant,
};
const U: u32 = b'U' as u32;
#[repr(C)]
struct Control {
    kind: u8,
    request: u8,
    value: u16,
    index: u16,
    len: u16,
    timeout_ms: u32,
    data: *mut c_void,
}
#[repr(C)]
struct Transfer {
    endpoint: u32,
    size: u32,
    timeout_ms: u32,
    data: *mut c_void,
}
#[repr(C)]
struct Disconnect {
    number: u32,
    flags: u32,
    driver: [u8; 256],
}
#[repr(C)]
struct DriverIoctl {
    number: i32,
    command: i32,
    data: *mut c_void,
}
#[repr(C)]
struct Urb {
    kind: u8,
    endpoint: u8,
    status: i32,
    flags: u32,
    buffer: *mut c_void,
    size: i32,
    actual: i32,
    frame: i32,
    packets: i32,
    errors: i32,
    signal: u32,
    context: *mut c_void,
}
const _: () = assert!(std::mem::size_of::<Urb>() == 56 && std::mem::size_of::<Control>() == 24);

fn call<T>(file: &File, op: libc::Ioctl, argument: &mut T) -> io::Result<usize> {
    // SAFETY: private callers pair each opcode with its ABI struct.
    let result = unsafe { libc::ioctl(file.as_raw_fd(), op, argument as *mut T) };
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result as usize)
    }
}

fn control(
    file: &File,
    kind: u8,
    request: u8,
    value: u16,
    index: u16,
    data: &mut [u8],
) -> io::Result<usize> {
    let mut setup = Control {
        kind,
        request,
        value,
        index,
        len: u16::try_from(data.len()).map_err(|_| io::ErrorKind::InvalidInput)?,
        timeout_ms: 120,
        data: data.as_mut_ptr().cast(),
    };
    call(file, libc::_IOWR::<Control>(U, 0), &mut setup)
}

pub(crate) fn configuration(file: &File) -> io::Result<u8> {
    let mut cfg = [0u8];
    match control(file, 0x80, 8, 0, 0, &mut cfg)? {
        1 if cfg[0] != 0 => Ok(cfg[0]),
        _ => Err(io::ErrorKind::NotConnected.into()),
    }
}

struct Lease {
    file: File,
    number: u8,
    restore: bool,
}
impl Lease {
    fn new(file: File, interface: &Interface) -> io::Result<Self> {
        let mut number = u32::from(interface.number);
        let restore = match call(&file, libc::_IOR::<u32>(U, 15), &mut number) {
            Ok(_) => false,
            Err(error) if error.raw_os_error() == Some(libc::EBUSY) => {
                // Atomic claim. A competing app or a vendor kernel driver
                // is never detached. Only the standard USB HID driver qualifies.
                let mut claim = Disconnect {
                    number,
                    flags: 1,
                    driver: [0; 256],
                };
                claim.driver[..6].copy_from_slice(b"usbhid");
                call(&file, libc::_IOR::<Disconnect>(U, 27), &mut claim)?;
                true
            }
            Err(error) => return Err(error),
        };
        Ok(Self {
            file,
            number: interface.number,
            restore,
        })
    }
    fn descriptor(&self, len: usize) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; len];
        let got = control(
            &self.file,
            0x81,
            6,
            0x2200,
            u16::from(self.number),
            &mut bytes,
        )?;
        if got == 0 || got > bytes.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid HID descriptor length",
            ));
        }
        bytes.truncate(got);
        Ok(bytes)
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        let mut n = u32::from(self.number);
        let _ = call(&self.file, libc::_IOR::<u32>(U, 16), &mut n);
        if self.restore {
            let mut attach = DriverIoctl {
                number: self.number as i32,
                command: libc::_IO(U, 23) as i32,
                data: ptr::null_mut(),
            };
            let _ = call(&self.file, libc::_IOWR::<DriverIoctl>(U, 18), &mut attach);
        }
    }
}

/// Keep multiple interrupt requests pending during decoding. USBFS copies
/// the data into the caller's buffer on REAP, including any completion that
/// arrived between a nonblocking check and entry to poll.
struct Slot {
    urb: Box<UnsafeCell<Urb>>,
    bytes: Box<[UnsafeCell<u8>]>,
}
struct Input {
    slots: Vec<Slot>,
    ready: Option<(usize, usize)>,
}
// SAFETY: access is serialized by the session mutex. Each allocation and
// its pointer remain stable until reaped or the unique file is closed.
unsafe impl Send for Input {}
impl Input {
    fn new() -> Self {
        Self {
            slots: vec![],
            ready: None,
        }
    }
    fn start(&mut self, file: &File, ep: u8, size: usize) -> io::Result<()> {
        for _ in 0..4 {
            let bytes: Box<[UnsafeCell<u8>]> = (0..size).map(|_| UnsafeCell::new(0)).collect();
            let urb = Box::new(UnsafeCell::new(Urb {
                kind: 1,
                endpoint: ep,
                status: 0,
                flags: 0,
                buffer: bytes.as_ptr().cast_mut().cast(),
                size: size as i32,
                actual: 0,
                frame: 0,
                packets: 0,
                errors: 0,
                signal: 0,
                context: ptr::null_mut(),
            }));
            self.slots.push(Slot { urb, bytes });
            self.submit(file, self.slots.len() - 1)?;
        }
        Ok(())
    }
    fn submit(&mut self, file: &File, index: usize) -> io::Result<()> {
        // SAFETY: the slot is either new or has just been reaped. The kernel
        // is the only external user until the next successful reap.
        let urb = self.slots[index].urb.get();
        // Keep the address of the allocation, not a short-lived &mut
        // reborrow, for the later kernel completion.
        let result = unsafe {
            ptr::addr_of_mut!((*urb).actual).write_volatile(-1);
            ptr::addr_of_mut!((*urb).status).write_volatile(-libc::EINPROGRESS);
            libc::ioctl(file.as_raw_fd(), libc::_IOR::<Urb>(U, 10), urb)
        };
        if result < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
    fn reap(&mut self, file: &File) -> io::Result<bool> {
        if self.ready.is_some() {
            return Ok(true);
        }
        let mut ptr: *mut Urb = ptr::null_mut();
        match call(file, libc::_IOW::<*mut Urb>(U, 13), &mut ptr) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(false),
            Err(e) => return Err(e),
            Ok(_) => {}
        }
        let index = self
            .slots
            .iter()
            .position(|slot| slot.urb.get() == ptr)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Unknown USB completion"))?;
        // SAFETY: reaping transferred ownership back. Access the known slot
        // rather than dereferencing a pointer returned by the driver.
        let slot = &self.slots[index];
        let (status, size) = unsafe {
            let urb = slot.urb.get();
            (
                ptr::addr_of!((*urb).status).read_volatile(),
                ptr::addr_of!((*urb).actual).read_volatile() as usize,
            )
        };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status.saturating_neg()));
        }
        if size == 0 {
            // A successful zero-length interrupt transfer contains no HID
            // report. Re-arm it without publishing a release or stale bytes.
            self.submit(file, index)?;
            return Ok(false);
        }
        if size > slot.bytes.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "Invalid USB input length {size} for {} bytes",
                    slot.bytes.len()
                ),
            ));
        }
        self.ready = Some((index, size));
        Ok(true)
    }
    fn ready(&mut self, file: &File, timeout: i32) -> io::Result<bool> {
        if self.slots.is_empty() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let start = Instant::now();
        loop {
            if self.reap(file)? {
                return Ok(true);
            }
            let left = i64::from(timeout) - start.elapsed().as_millis() as i64;
            if left <= 0 {
                return Ok(false);
            }
            let mut fd = libc::pollfd {
                fd: file.as_raw_fd(),
                events: libc::POLLOUT,
                revents: 0,
            };
            // SAFETY: single borrowed descriptor, valid until the method returns.
            let r = unsafe { libc::poll(&mut fd, 1, left as i32) };
            if r == 0 {
                return Ok(false);
            }
            if r < 0 {
                return Err(io::Error::last_os_error());
            }
            if fd.revents & (libc::POLLNVAL | libc::POLLERR | libc::POLLHUP) != 0 {
                return Err(io::ErrorKind::NotConnected.into());
            }
        }
    }
    fn read(&mut self, file: &File, to: &mut [u8]) -> io::Result<usize> {
        if !self.reap(file)? {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let (index, len) = self.ready.take().ok_or(io::ErrorKind::WouldBlock)?;
        if len > to.len() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // SAFETY: the reaped buffer is initialized for len bytes. No other
        // reader can submit it until this copy has completed.
        let from = unsafe {
            std::slice::from_raw_parts(self.slots[index].bytes.as_ptr().cast::<u8>(), len)
        };
        to[..len].copy_from_slice(from);
        self.submit(file, index)?;
        Ok(len)
    }
}

pub(crate) struct Pipe {
    // Drop order matters. Release all URBs and close before freeing storage.
    lease: Lease,
    input: Mutex<Input>,
    writer: Mutex<()>,
    output: Option<(u8, usize)>,
    writable: bool,
}
impl Pipe {
    pub fn probe(file: File, layout: &Device, number: u8) -> io::Result<Vec<u8>> {
        let iface = layout
            .interfaces
            .iter()
            .find(|i| i.number == number)
            .ok_or(io::ErrorKind::InvalidInput)?;
        Lease::new(file, iface)?.descriptor(iface.report_len)
    }
    pub fn open(
        file: File,
        layout: &Device,
        number: u8,
        expected: &[u8],
        writable: bool,
        max_input: usize,
    ) -> io::Result<Self> {
        let iface = layout
            .interfaces
            .iter()
            .find(|i| i.number == number)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let lease = Lease::new(file, iface)?;
        if lease.descriptor(iface.report_len)? != expected {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let mut pipe = Self {
            lease,
            input: Mutex::new(Input::new()),
            writer: Mutex::new(()),
            output: iface.output,
            writable,
        };
        if let Some((ep, packet)) = iface.input {
            let size = packet.max(max_input);
            if size > 16384 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            pipe.input
                .get_mut()
                .unwrap()
                .start(&pipe.lease.file, ep, size)?;
        }
        Ok(pipe)
    }
    pub fn ready(&self, timeout: i32) -> io::Result<bool> {
        self.input
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .ready(&self.lease.file, timeout)
    }
    pub fn read(&self, to: &mut [u8]) -> io::Result<usize> {
        self.input
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .read(&self.lease.file, to)
    }
    pub fn lock(&self) -> io::Result<()> {
        if self.writable {
            Ok(())
        } else {
            Err(io::ErrorKind::PermissionDenied.into())
        }
    }
    pub fn write(&self, data: &[u8]) -> io::Result<usize> {
        let Some((ep, _)) = self.output else {
            return self.set(2, data);
        };
        self.lock()?;
        let _guard = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let (_, skip) = usb::wire(data).ok_or(io::ErrorKind::InvalidInput)?;
        let value = &data[skip..];
        let mut tx = Transfer {
            endpoint: u32::from(ep),
            size: value.len() as u32,
            timeout_ms: 120,
            data: value.as_ptr().cast_mut().cast(),
        };
        let size = call(&self.lease.file, libc::_IOWR::<Transfer>(U, 2), &mut tx)?;
        if size != value.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        Ok(data.len())
    }
    pub fn set(&self, kind: u8, data: &[u8]) -> io::Result<usize> {
        self.lock()?;
        if !matches!(kind, 2 | 3) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let _guard = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let (id, skip) = usb::wire(data).ok_or(io::ErrorKind::InvalidInput)?;
        let len = data.len() - skip;
        let mut setup = Control {
            kind: 0x21,
            request: 9,
            value: u16::from_be_bytes([kind, id]),
            index: u16::from(self.lease.number),
            len: len as u16,
            timeout_ms: 120,
            data: data[skip..].as_ptr().cast_mut().cast(),
        };
        let size = call(&self.lease.file, libc::_IOWR::<Control>(U, 0), &mut setup)?;
        if size != len {
            return Err(io::ErrorKind::WriteZero.into());
        }
        Ok(data.len())
    }
    pub fn get_feature(&self, data: &mut [u8]) -> io::Result<()> {
        self.lock()?;
        let _guard = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let (id, skip) = usb::wire(data).ok_or(io::ErrorKind::InvalidInput)?;
        let dest = &mut data[skip..];
        let len = control(
            &self.lease.file,
            0xa1,
            1,
            0x0300 | u16::from(id),
            u16::from(self.lease.number),
            dest,
        )?;
        if len != dest.len() || (id != 0 && dest[0] != id) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }
}
