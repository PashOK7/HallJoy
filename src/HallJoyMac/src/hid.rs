//! IOKit transport. Enumeration is passive. Only a selected, revalidated
//! interface is opened. Do not seize the user's ordinary keyboard input.
#[path = "digital.rs"]
mod digital;
#[path = "queue.rs"]
mod queue;
#[path = "registry.rs"]
mod registry;

use super::hidraw::Feature;
use crate::rongyuan::Report;
use core_foundation::{
    base::{CFRelease, TCFType},
    number::CFNumber,
    runloop::{CFRunLoop, CFRunLoopRunResult, kCFRunLoopDefaultMode},
};
pub(super) use digital::{DigitalDevice, DigitalScans, digital_keyboards, digital_keyboards_on};
pub(super) use registry::{Candidate, UsbInterface, attachment, attribute, hex, inventory, xinput};
use std::{
    ffi::c_void,
    fs,
    io::{self, Read, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    ptr::{self, NonNull},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

type Hid = *mut c_void;
type Removal = unsafe extern "C" fn(*mut c_void, i32, Hid);
type Input = unsafe extern "C" fn(*mut c_void, i32, Hid, u32, u32, *mut u8, isize);

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDDeviceCreate(allocator: *const c_void, service: u32) -> Hid;
    fn IOHIDDeviceOpen(device: Hid, options: u32) -> i32;
    fn IOHIDDeviceClose(device: Hid, options: u32) -> i32;
    fn IOHIDDeviceRegisterRemovalCallback(device: Hid, cb: Option<Removal>, ctx: *mut c_void);
    fn IOHIDDeviceRegisterInputReportCallback(
        device: Hid,
        buffer: *mut u8,
        max: isize,
        cb: Option<Input>,
        ctx: *mut c_void,
    );
    fn IOHIDDeviceScheduleWithRunLoop(device: Hid, loop_ref: *const c_void, mode: *const c_void);
    fn IOHIDDeviceUnscheduleFromRunLoop(device: Hid, loop_ref: *const c_void, mode: *const c_void);
    fn IOHIDDeviceSetReport(
        device: Hid,
        kind: u32,
        id: isize,
        bytes: *const u8,
        size: isize,
    ) -> i32;
    fn IOHIDDeviceGetReport(
        device: Hid,
        kind: u32,
        id: isize,
        bytes: *mut u8,
        size: *mut isize,
    ) -> i32;
}

fn status(result: i32) -> io::Result<()> {
    use io::ErrorKind::*;
    let kind = match result as u32 {
        0 => return Ok(()),
        0xe00002c0 | 0xe00002cd | 0xe00002d7 | 0xe00002d9 => NotConnected,
        0xe00002c1 | 0xe00002c5 | 0xe00002e2 => PermissionDenied,
        0xe00002c2 => InvalidInput,
        0xe00002c7 => Unsupported,
        0xe00002d5 | 0xe00002d8 => WouldBlock,
        0xe00002d6 => TimedOut,
        _ => Other,
    };
    Err(io::Error::new(
        kind,
        format!("IOKit HID error {result:#010x}"),
    ))
}

struct Callback {
    data: queue::Input,
    max: usize,
    disconnected: AtomicBool,
    stop: AtomicBool,
    keys: Option<digital::Keys>,
}

impl Callback {
    fn disconnect(&self) {
        self.disconnected.store(true, Ordering::Release);
        self.data.close();
    }
}

unsafe extern "C" fn removed(ctx: *mut c_void, _: i32, _: Hid) {
    // SAFETY: the run-loop thread retains this context until unscheduled.
    if let Some(state) = unsafe { ctx.cast::<Callback>().as_ref() } {
        state.disconnect();
    }
}

unsafe extern "C" fn input(
    ctx: *mut c_void,
    result: i32,
    _: Hid,
    kind: u32,
    id: u32,
    bytes: *mut u8,
    len: isize,
) {
    // SAFETY: IOKit delivers on the owning thread during run_in_mode.
    let Some(state) = (unsafe { ctx.cast::<Callback>().as_ref() }) else {
        return;
    };
    if result != 0 || bytes.is_null() || len <= 0 || (len as usize) > state.max {
        state.disconnect();
        return;
    }
    if kind == 0 {
        // SAFETY: the registration buffer outlives the callback. Copy now.
        state.data.push(id, unsafe {
            std::slice::from_raw_parts(bytes, len as usize)
        });
    }
}

struct OpenDevice(NonNull<c_void>, u32);
// SAFETY: IOKit retains a single live IOHIDDevice. Registration and dispatch
// are confined to its loop. Only serialized synchronous I/O can run outside
// that thread. The final owner releases the device after dispatch stops.
unsafe impl Send for OpenDevice {}
unsafe impl Sync for OpenDevice {}
impl OpenDevice {
    fn open(entry:&registry::Entry,options:u32)->io::Result<Self>{
        // SAFETY: validate retains the registry service for this complete call.
        let raw = NonNull::new(unsafe { IOHIDDeviceCreate(ptr::null(), entry.0) })
            .ok_or(io::ErrorKind::NotConnected)?;
        // SAFETY: options describe only this owned service and are retained for close.
        if let Err(e) = status(unsafe { IOHIDDeviceOpen(raw.as_ptr(), options) }) {
            unsafe { CFRelease(raw.as_ptr().cast_const()) };
            return Err(e);
        }
        Ok(Self(raw,options))
    }
    fn raw(&self) -> Hid {
        self.0.as_ptr()
    }
}
impl Drop for OpenDevice {
    fn drop(&mut self) {
        // SAFETY: matched with IOHIDDeviceCreate and a successful open.
        unsafe {
            IOHIDDeviceClose(self.raw(), self.1);
            CFRelease(self.raw().cast_const());
        }
    }
}

struct Session {
    device: Arc<OpenDevice>,
    state: Arc<Callback>,
    writes: Mutex<()>,
    lease: Option<fs::File>,
    run_loop: CFRunLoop,
    worker: Option<thread::JoinHandle<()>>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.state.stop.store(true, Ordering::Release);
        self.run_loop.stop();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub(super) struct File(Arc<Session>);

// Use a per-interface lease for HallJoy writers. Keep the inode stable across
// closes so competing openers cannot accidentally obtain two different locks.
fn lease_path(service:u64)->std::path::PathBuf{
    std::env::temp_dir().join(format!("halljoy-hid-{service:016x}.lock"))
}

fn writer_lease(service: u64) -> io::Result<fs::File> {
    let path = lease_path(service);
    let file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    // SAFETY: geteuid has no arguments or preconditions.
    if !meta.is_file() || meta.uid() != unsafe { libc::geteuid() } || meta.nlink() != 1 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // SAFETY: file owns the live descriptor and retains this advisory lock.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(file)
}

impl Candidate {
    pub(super) fn open(
        &self,
        id: (u16, u16),
        writable: bool,
        accepts_descriptor: impl Fn(&[u8]) -> bool,
    ) -> io::Result<File> {
        self.connect(id, writable, false, false, accepts_descriptor)
    }

    pub(super) fn open_control(&self,id:(u16,u16),accepts_descriptor:impl Fn(&[u8])->bool)->io::Result<File>{
        self.connect(id,true,false,true,accepts_descriptor)
    }

    fn connect(
        &self,
        id: (u16, u16),
        writable: bool,
        keys: bool,
        exclusive:bool,
        accepts_descriptor: impl Fn(&[u8]) -> bool,
    ) -> io::Result<File> {
        let entry = self.validate(id)?;
        if !accepts_descriptor(&self.descriptor) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "HID descriptor mismatch",
            ));
        }
        // kIOHIDOptionsTypeSeizeDevice applies only to the verified dedicated
        // service. Keyboard, pointer and composite services cannot enter here.
        if exclusive && (keys || !writable || !crate::descriptor::reports(&self.descriptor)
            .is_some_and(|r|r.dedicated_mhub_pair())) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let options=u32::from(exclusive);
        let max = entry
            .property("MaxInputReportSize")
            .and_then(|v| v.downcast_into::<CFNumber>())
            .and_then(|n| n.to_i64())
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n > 0)
            .unwrap_or(1024)
            .saturating_add(1)
            .clamp(65, 16_384);
        let lease = writable.then(|| writer_lease(self.service)).transpose()?;
        let device = Arc::new(OpenDevice::open(&entry,options)?);
        // A service might have left the registry during the OS permission check.
        self.validate(id)?;
        let state = Arc::new(Callback {
            data: queue::Input::new(if keys { 1 } else { max }),
            max,
            disconnected: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            keys: keys.then(digital::Keys::default),
        });
        let (tx, rx) = mpsc::sync_channel(1);
        let worker = {
            let device = device.clone();
            let state = state.clone();
            thread::Builder::new()
                .name("HallJoy IOKit".into())
                .spawn(move || listen(device, state, tx))?
        };
        let run_loop = match rx.recv() {
            Ok(Ok(run_loop)) => run_loop,
            failure => {
                let _ = worker.join();
                return Err(failure
                    .ok()
                    .and_then(Result::err)
                    .unwrap_or_else(|| io::Error::other("HID callback worker failed to start")));
            }
        };
        #[cfg(feature = "desktop")]
        if !keys {
            super::diagnostics::verified_open(&self.diagnostic_node(), &self.descriptor);
        }
        Ok(File(Arc::new(Session {
            device,
            state,
            writes: Mutex::new(()),
            lease,
            run_loop,
            worker: Some(worker),
        })))
    }
}

fn listen(
    device: Arc<OpenDevice>,
    state: Arc<Callback>,
    startup: mpsc::SyncSender<io::Result<CFRunLoop>>,
) {
    let run_loop = CFRunLoop::get_current();
    let raw = device.raw();
    let ctx = Arc::as_ptr(&state).cast_mut().cast::<c_void>();
    let mut buffer = vec![0u8; if state.keys.is_some() { 0 } else { state.max }];
    let loop_ref = run_loop.as_concrete_TypeRef().cast::<c_void>();
    // SAFETY: keep all of device, state, loop and the fixed buffer alive until
    // callbacks are unscheduled and unregistered on their own dispatch thread.
    unsafe {
        let mode = kCFRunLoopDefaultMode;
        if let Some(keys) = state.keys.as_ref() {
            if let Err(e) = digital::install(raw, ctx, keys) {
                let _ = startup.send(Err(e));
                return;
            }
        } else {
            IOHIDDeviceRegisterInputReportCallback(
                raw,
                buffer.as_mut_ptr(),
                state.max as isize,
                Some(input),
                ctx,
            );
        }
        IOHIDDeviceRegisterRemovalCallback(raw, Some(removed), ctx);
        IOHIDDeviceScheduleWithRunLoop(raw, loop_ref, mode.cast());
        if startup.send(Ok(run_loop.clone())).is_ok() {
            // stop() wakes the loop on close. A finite timeout also covers a
            // stop arriving immediately before run_in_mode on a just-opened fd.
            while !state.stop.load(Ordering::Acquire) && !state.disconnected.load(Ordering::Acquire)
            {
                if CFRunLoop::run_in_mode(mode, Duration::from_millis(100), true)
                    == CFRunLoopRunResult::Finished
                {
                    break;
                }
            }
        }
        IOHIDDeviceUnscheduleFromRunLoop(raw, loop_ref, mode.cast());
        IOHIDDeviceRegisterRemovalCallback(raw, None, ctx);
        if state.keys.is_some() {
            digital::uninstall(raw, ctx);
        } else {
            IOHIDDeviceRegisterInputReportCallback(
                raw,
                buffer.as_mut_ptr(),
                state.max as isize,
                None,
                ctx,
            );
        }
    }
    state.disconnect();
}

impl File {
    pub(super) fn try_clone(&self) -> io::Result<Self> {
        self.live()?;
        Ok(Self(self.0.clone()))
    }
    fn live(&self) -> io::Result<()> {
        if self.0.state.disconnected.load(Ordering::Acquire) {
            Err(io::ErrorKind::NotConnected.into())
        } else {
            Ok(())
        }
    }

    fn set(&self, kind: u32, report: &[u8]) -> io::Result<usize> {
        let (id, offset) = queue::payload(report)?;
        let _guard = self.0.writes.lock().unwrap_or_else(|e| e.into_inner());
        lock(self)?;
        let bytes = &report[offset..];
        // SAFETY: IOHIDDeviceSetReport is synchronous. The slice and live
        // device are retained until it returns, including across detach.
        status(unsafe {
            IOHIDDeviceSetReport(
                self.0.device.raw(),
                kind,
                id,
                bytes.as_ptr(),
                bytes.len() as isize,
            )
        })?;
        Ok(report.len())
    }
}
impl Read for File {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        if to.is_empty() {
            return Ok(0);
        }
        self.0.state.data.pop(to)
    }
}
impl Write for File {
    fn write(&mut self, report: &[u8]) -> io::Result<usize> {
        self.set(1, report)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.live()
    }
}

pub(super) fn lock(file: &File) -> io::Result<()> {
    file.live()?;
    if file.0.lease.is_some() {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}
pub(super) fn ready(file: &File, timeout: i32) -> io::Result<bool> {
    file.0.state.data.wait(timeout)
}

pub(super) fn control_output(file: &File, report: &mut [u8]) -> io::Result<usize> {
    file.set(1, report)
}
pub(super) fn feature(file: &File, op: Feature, report: &mut Report) -> io::Result<()> {
    if matches!(op, Feature::Set) {
        return file.set(2, report).map(|_| ());
    }
    let (id, offset) = queue::payload(report)?;
    let _guard = file.0.writes.lock().unwrap_or_else(|e| e.into_inner());
    lock(file)?;
    let bytes = &mut report[offset..];
    let mut len = bytes.len() as isize;
    // SAFETY: len is the exact capacity and is checked again before use.
    status(unsafe {
        IOHIDDeviceGetReport(file.0.device.raw(), 2, id, bytes.as_mut_ptr(), &mut len)
    })?;
    if len != bytes.len() as isize || (id != 0 && bytes[0] != id as u8) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid HID feature response",
        ));
    }
    Ok(())
}


pub(super) struct RestoreTarget {
    lease:fs::File,
    service:u64,
    device:Option<OpenDevice>,
}

impl RestoreTarget {
    pub(super) fn new(file:&File,node:&Candidate)->io::Result<Self>{
        Ok(Self{lease:file.0.lease.as_ref().ok_or(io::ErrorKind::PermissionDenied)?.try_clone()?,
            service:node.service,device:None})
    }
    pub(super) fn configure(&self,cmd:&mut std::process::Command)->io::Result<()>{
        super::typing::unix::configure(cmd,&self.lease)
    }
    pub(super) fn share(&self,_child:&std::process::Child)->io::Result<[u64;2]>{
        Ok([self.lease.as_raw_fd() as u64,self.service])
    }
    pub(super) fn receive(mode:super::typing::Mode,[raw,service]:[u64;2])->io::Result<Self>{
        // IOHIDDeviceRef cannot cross processes. Pin the same registry service,
        // recheck its parent and retain the original per-service writer lease.
        let lease=super::typing::unix::receive(raw)?;
        let owned=lease.metadata()?;
        let expected=fs::symlink_metadata(lease_path(service))?;
        if !owned.is_file() || owned.nlink()!=1 || owned.uid()!=unsafe{libc::geteuid()}
            || (owned.dev(),owned.ino())!=(expected.dev(),expected.ino())
            || unsafe{libc::flock(lease.as_raw_fd(),libc::LOCK_EX|libc::LOCK_NB)}!=0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let entry=registry::Entry::by_id(service).ok_or(io::ErrorKind::NotConnected)?;
        let info=entry.metadata().ok_or(io::ErrorKind::NotConnected)?;
        if info.id!=mode.id() || info.node.service!=service
            || !mode.reviewed(hex(&info.usb.join("bcdDevice")).unwrap_or(0),info.number(),&info.node.descriptor) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let device=Some(OpenDevice::open(&entry,0)?);
        Ok(Self{lease,service,device})
    }
    pub(super) fn send(&mut self,report:&[u8])->io::Result<usize>{
        let (id,offset)=queue::payload(report)?;
        let bytes=&report[offset..];
        let device=self.device.as_ref().ok_or(io::ErrorKind::NotConnected)?;
        // SAFETY: fixed wire packet and service stay alive through this call.
        status(unsafe{IOHIDDeviceSetReport(device.raw(),1,id,bytes.as_ptr(),bytes.len() as isize)})?;
        Ok(report.len())
    }
}
