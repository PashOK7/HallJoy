//! Exclusive ownership for vendor interfaces whose firmware writers require it.

use std::{
    ffi::c_void,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::Path,
    thread,
    time::{Duration, Instant},
};

use halljoy_mapping::vendor_hid::{Output, Transport};

use super::hidraw::hex;

const U: u32 = b'U' as u32;

#[repr(C)]
struct Transfer {
    endpoint: u32,
    size: u32,
    timeout_ms: u32,
    data: *mut c_void,
}

#[repr(C)]
struct Claim {
    interface: u32,
    flags: u32,
    driver: [u8; 256],
}

#[repr(C)]
struct DriverIoctl {
    interface: i32,
    command: i32,
    data: *mut c_void,
}

pub struct Keyboard<C> {
    file: File,
    interface: u32,
    input: u32,
    output: u32,
    started: Instant,
    cancelled: C,
    release_pending: bool,
}

pub(super) fn endpoints(interface: &Path) -> Option<(u32, u32)> {
    if hex(&interface.join("bAlternateSetting"))? != 0
        || hex(&interface.join("bInterfaceClass"))? != 3
        || hex(&interface.join("bInterfaceSubClass"))? != 0
        || hex(&interface.join("bInterfaceProtocol"))? != 0
    {
        return None;
    }
    let mut input = None;
    let mut output = None;
    for entry in fs::read_dir(interface).ok()?.filter_map(Result::ok) {
        let path = entry.path();
        if !entry.file_name().to_string_lossy().starts_with("ep_") {
            continue;
        }
        let address = hex(&path.join("bEndpointAddress"))?;
        if hex(&path.join("bmAttributes"))? != 3
            || hex(&path.join("wMaxPacketSize"))? != 64
            || address & !0x8f != 0
            || address & 0x0f == 0
        {
            return None;
        }
        let slot = if address & 0x80 == 0 {
            &mut output
        } else {
            &mut input
        };
        if slot.replace(u32::from(address)).is_some() {
            return None;
        }
    }
    Some((input?, output?))
}

fn ioctl<T>(file: &File, command: libc::Ioctl, argument: &mut T) -> io::Result<usize> {
    // SAFETY: the ioctl encodes the ABI of the mutable argument. Any nested
    // pointer refers to a live local transfer buffer for the synchronous call.
    let result = unsafe { libc::ioctl(file.as_raw_fd(), command, argument as *mut T) };
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result as usize)
    }
}

impl<C: Fn() -> bool> Keyboard<C> {
    pub fn claim(usb: &Path, interface: &Path, id: (u16, u16), cancelled: C) -> io::Result<Self> {
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let (input, output) = endpoints(interface).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                "USB vendor interface requires a proven 64-byte interrupt pair",
            )
        })?;
        let identity = || {
            let read = |field: &str| {
                fs::read_to_string(usb.join(field))
                    .ok()?
                    .trim()
                    .parse::<u16>()
                    .ok()
            };
            Some((
                read("busnum")?,
                read("devnum")?,
                hex(&interface.join("bInterfaceNumber"))?,
            ))
        };
        let Some((bus, device, number)) = identity() else {
            return Err(io::ErrorKind::NotConnected.into());
        };
        let node = format!("/dev/bus/usb/{bus:03}/{device:03}");
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(node)?;
        let mut header = [0; 18];
        file.read_exact(&mut header)?;
        if header[..2] != [18, 1]
            || id.0 != u16::from_le_bytes([header[8], header[9]])
            || id.1 != u16::from_le_bytes([header[10], header[11]])
            || identity() != Some((bus, device, number))
            || endpoints(interface) != Some((input, output))
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let mut claim = Claim {
            interface: u32::from(number),
            flags: 1,
            driver: [0; 256],
        };
        claim.driver[..6].copy_from_slice(b"usbhid");
        ioctl(&file, libc::_IOR::<Claim>(U, 27), &mut claim).map_err(|error| {
            match error.raw_os_error() {
                Some(libc::EBUSY) => io::Error::new(io::ErrorKind::WouldBlock, error),
                Some(libc::ENODATA | libc::ENOTTY | libc::EOPNOTSUPP) => {
                    io::Error::new(io::ErrorKind::Unsupported, error)
                }
                _ => error,
            }
        })?;
        Ok(Self {
            file,
            interface: u32::from(number),
            input,
            output,
            started: Instant::now(),
            cancelled,
            release_pending: true,
        })
    }

    fn transfer(&self, endpoint: u32, data: &mut [u8], timeout_ms: u32) -> io::Result<usize> {
        let mut transfer = Transfer {
            endpoint,
            size: data.len() as u32,
            timeout_ms,
            data: data.as_mut_ptr().cast(),
        };
        ioctl(&self.file, libc::_IOWR::<Transfer>(U, 2), &mut transfer)
    }

    fn receive(
        &self,
        buffer: &mut [u8],
        deadline: Duration,
        cleanup: bool,
    ) -> io::Result<Option<usize>> {
        while cleanup || !(self.cancelled)() {
            let Some(left) = deadline.checked_sub(self.started.elapsed()) else {
                break;
            };
            let millis = left.as_nanos().div_ceil(1_000_000).clamp(1, 25) as u32;
            match self.transfer(self.input, buffer, millis) {
                Ok(size) => {
                    if size > 0 {
                        use halljoy_mapping::report_rates::{Kind, received};
                        received(Kind::HidInput);
                    }
                    return Ok(Some(size));
                }
                Err(failure)
                    if matches!(
                        failure.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::TimedOut
                    ) =>
                {
                    ()
                }
                Err(failure) => return Err(failure),
            }
        }
        Ok(None)
    }
}

impl<C> Keyboard<C> {
    pub fn release(&mut self) -> io::Result<()> {
        if !self.release_pending {
            return Ok(());
        }
        let mut number = self.interface;
        let release = ioctl(&self.file, libc::_IOR::<u32>(U, 16), &mut number);
        let mut attach = DriverIoctl {
            interface: self.interface as i32,
            command: libc::_IO(U, 23) as i32,
            data: std::ptr::null_mut(),
        };
        let restore = ioctl(&self.file, libc::_IOWR::<DriverIoctl>(U, 18), &mut attach);
        if matches!(
            restore.as_ref().err().and_then(io::Error::raw_os_error),
            None | Some(libc::ENODEV | libc::EBUSY)
        ) {
            self.release_pending = false;
        }
        release.and(restore).map(|_| ()).or_else(|error| {
            if error.raw_os_error() == Some(libc::ENODEV) {
                Ok(())
            } else {
                Err(error)
            }
        })
    }
}

impl<C> Drop for Keyboard<C> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

impl<C: Fn() -> bool> Transport for Keyboard<C> {
    fn now(&self) -> Duration {
        self.started.elapsed()
    }
    fn cancelled(&self) -> bool {
        (self.cancelled)()
    }

    fn write(&mut self, payload: &[u8], output: Output) -> io::Result<()> {
        if output != Output::Interrupt || payload.len() != 64 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut copy = [0; 64];
        copy.copy_from_slice(payload);
        if self.transfer(self.output, &mut copy, 250)? != copy.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        Ok(())
    }

    fn read(&mut self, buffer: &mut [u8], deadline: Duration) -> io::Result<Option<usize>> {
        self.receive(buffer, deadline, false)
    }

    fn read_cleanup(&mut self, buffer: &mut [u8], deadline: Duration) -> io::Result<Option<usize>> {
        self.receive(buffer, deadline, true)
    }

    fn wait(&self, duration: Duration) {
        thread::sleep(duration);
    }

    fn require_idle(&mut self) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn discard_pending(&mut self) -> io::Result<()> {
        self.require_idle()
    }
}
