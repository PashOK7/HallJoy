use std::{ffi::c_void, ptr};

type Handle = *mut c_void;
const INVALID_HANDLE: Handle = usize::MAX as Handle;
const INVALID_FUNCTION: u32 = 1;
const INVALID_PARAMETER: u32 = 87;
const OPERATION_ABORTED: u32 = 995;
const IO_INCOMPLETE: u32 = 996;
const IO_PENDING: u32 = 997;
const WAIT_FAILED: u32 = u32::MAX;

#[repr(C)]
struct Overlapped {
    internal: usize,
    internal_high: usize,
    offset: [u32; 2],
    event: Handle,
}

#[repr(C)]
pub struct Operation {
    overlapped: Overlapped,
    device: Handle,
    owns_event: u32,
    active: u32,
}

#[repr(C)]
pub struct Completion {
    transferred: u32,
    error: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileW(
        path: *const u16,
        access: u32,
        share: u32,
        security: *const c_void,
        disposition: u32,
        flags: u32,
        template: Handle,
    ) -> Handle;
    fn CreateEventW(security: *const c_void, manual: i32, initial: i32, name: *const u16)
    -> Handle;
    fn CloseHandle(handle: Handle) -> i32;
    fn ResetEvent(handle: Handle) -> i32;
    fn WaitForMultipleObjects(count: u32, handles: *const Handle, all: i32, timeout: u32) -> u32;
    fn ReadFile(
        device: Handle,
        buffer: *mut c_void,
        size: u32,
        bytes: *mut u32,
        ov: *mut Overlapped,
    ) -> i32;
    fn WriteFile(
        device: Handle,
        buffer: *const c_void,
        size: u32,
        bytes: *mut u32,
        ov: *mut Overlapped,
    ) -> i32;
    fn DeviceIoControl(
        device: Handle,
        code: u32,
        input: *mut c_void,
        input_len: u32,
        output: *mut c_void,
        output_len: u32,
        bytes: *mut u32,
        ov: *mut Overlapped,
    ) -> i32;
    fn CancelIoEx(device: Handle, ov: *mut Overlapped) -> i32;
    fn GetOverlappedResult(device: Handle, ov: *mut Overlapped, bytes: *mut u32, wait: i32) -> i32;
    fn GetLastError() -> u32;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_win_hid_open_v1(
    path: *const u16,
    access: u32,
    share: u32,
    flags: u32,
) -> Handle {
    const OPEN_EXISTING: u32 = 3;
    // Keep the native last error available to the route immediately after return.
    unsafe {
        CreateFileW(
            path,
            access,
            share,
            ptr::null(),
            OPEN_EXISTING,
            flags,
            ptr::null_mut(),
        )
    }
}

// The C++ wrapper pins storage and lends its buffers and device handle through
// completion. Never borrow the whole Operation while Windows owns OVERLAPPED.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_win_hid_init_v1(
    op: *mut Operation,
    device: Handle,
    reusable: Handle,
) {
    unsafe {
        let event = if reusable.is_null() {
            CreateEventW(ptr::null(), 1, 0, ptr::null())
        } else {
            reusable
        };
        op.write(Operation {
            overlapped: Overlapped {
                internal: 0,
                internal_high: 0,
                offset: [0; 2],
                event,
            },
            device,
            owns_event: u32::from(reusable.is_null()),
            active: 0,
        });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_win_hid_start_v1(
    op: *mut Operation,
    mode: u32,
    input: *mut c_void,
    input_len: u32,
    code: u32,
    output: *mut c_void,
    output_len: u32,
    error: &mut u32,
) -> u32 {
    const COMPLETED: u32 = 0;
    const PENDING: u32 = 1;
    const FAILED: u32 = 2;

    unsafe {
        let device = (*op).device;
        if (*op).active != 0 || device.is_null() || device == INVALID_HANDLE {
            *error = INVALID_PARAMETER;
            return FAILED;
        }
        let event = (*op).overlapped.event;
        let control = mode == 2;
        if event.is_null() || (!control && (input.is_null() || input_len == 0)) {
            *error = INVALID_PARAMETER;
            return FAILED;
        }
        if ResetEvent(event) == 0 {
            *error = if control {
                INVALID_PARAMETER
            } else {
                GetLastError()
            };
            return FAILED;
        }

        let ov = &raw mut (*op).overlapped;
        ov.write(Overlapped {
            internal: 0,
            internal_high: 0,
            offset: [0; 2],
            event,
        });
        let ok = match mode {
            0 => ReadFile(device, input, input_len, ptr::null_mut(), ov),
            1 => WriteFile(device, input, input_len, ptr::null_mut(), ov),
            2 => DeviceIoControl(
                device,
                code,
                input,
                input_len,
                output,
                output_len,
                ptr::null_mut(),
                ov,
            ),
            _ => {
                *error = INVALID_PARAMETER;
                return FAILED;
            }
        };
        *error = 0;
        if ok != 0 {
            (*op).active = 1;
            return COMPLETED;
        }
        let native_error = GetLastError();
        if native_error == IO_PENDING {
            (*op).active = 1;
            PENDING
        } else {
            *error = native_error;
            FAILED
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_win_hid_wait_v1(
    op: *const Operation,
    cancellation: Handle,
    timeout: u32,
) -> u32 {
    unsafe {
        if (*op).active == 0 {
            return WAIT_FAILED;
        }
        let events = [(*op).overlapped.event, cancellation];
        let count = if cancellation.is_null() { 1 } else { 2 };
        WaitForMultipleObjects(count, events.as_ptr(), 0, timeout)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_win_hid_finish_v1(
    op: *mut Operation,
    wait: u32,
    cancel: u32,
    result: &mut Completion,
) -> u32 {
    result.transferred = 0;
    result.error = 0;
    unsafe {
        let cancel = cancel != 0;
        if (*op).active == 0 {
            if !cancel {
                result.error = INVALID_FUNCTION;
            }
            return u32::from(cancel);
        }
        let device = (*op).device;
        let ov = &raw mut (*op).overlapped;
        if cancel {
            // Cancellation can race with completion. Reap the request in both cases.
            CancelIoEx(device, ov);
        }
        let mut transferred = 0;
        let ok =
            GetOverlappedResult(device, ov, &mut transferred, i32::from(wait != 0 || cancel)) != 0;
        let error = if ok { 0 } else { GetLastError() };
        result.error = error;
        if error != IO_INCOMPLETE {
            (*op).active = 0;
            result.transferred = transferred;
        }
        u32::from(ok || (cancel && error == OPERATION_ABORTED))
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_win_hid_destroy_v1(op: *mut Operation) {
    unsafe {
        let mut completion = Completion {
            transferred: 0,
            error: 0,
        };
        halljoy_win_hid_finish_v1(op, 1, 1, &mut completion);
        if (*op).owns_event != 0 && !(*op).overlapped.event.is_null() {
            CloseHandle((*op).overlapped.event);
        }
    }
}

/// Owned counterpart of the old borrowed host operation. Drivers can keep
/// pointers only into two fixed allocations. Shutdown cancels and reaps the
/// request before either allocation or the last device reference is released.
pub struct Request {
    operation: Box<std::cell::UnsafeCell<Operation>>,
    _file: std::sync::Arc<std::fs::File>,
    buffer: Box<[std::cell::UnsafeCell<u8>]>,
    reading: bool,
    ready: Option<usize>,
}

// SAFETY: the kernel sees only stable allocations. All transitions require
// exclusive access, and this type is deliberately not Sync.
unsafe impl Send for Request {}

impl Request {
    #[cfg(feature="portable-hid-catalog")]
    pub fn file(&self) -> &std::sync::Arc<std::fs::File> {
        &self._file
    }

    pub fn new(file: std::sync::Arc<std::fs::File>, capacity: usize) -> std::io::Result<Self> {
        use std::os::windows::io::AsRawHandle;
        if capacity == 0 || capacity > 65536 { return Err(std::io::ErrorKind::InvalidInput.into()); }
        let mut op = std::mem::MaybeUninit::uninit();
        // SAFETY: exactly one initialized Operation is written by init.
        let op = unsafe {
            halljoy_win_hid_init_v1(op.as_mut_ptr(),file.as_raw_handle(),ptr::null_mut());
            op.assume_init()
        };
        if op.overlapped.event.is_null() { return Err(std::io::Error::last_os_error()); }
        Ok(Self { operation: Box::new(std::cell::UnsafeCell::new(op)), _file:file,
            buffer:(0..capacity).map(|_| std::cell::UnsafeCell::new(0)).collect(),
            reading:false, ready:None })
    }

    fn finish(&mut self, cancel: bool) -> std::io::Result<usize> {
        let mut result = Completion { transferred: 0, error:0 };
        // SAFETY: active requests are reaped before consulting their buffers.
        let ok = unsafe { halljoy_win_hid_finish_v1(self.operation.get(),1,cancel.into(),&mut result) };
        self.reading = false;
        if ok == 0 { return Err(std::io::Error::from_raw_os_error(result.error as i32)); }
        Ok(result.transferred as usize)
    }

    fn wait(&self, millis: u32) -> std::io::Result<bool> {
        // SAFETY: the event is live and immutable until Drop.
        match unsafe { halljoy_win_hid_wait_v1(self.operation.get(),ptr::null_mut(),millis) } {
            0=>Ok(true),
            258=>Ok(false),
            _=>Err(std::io::Error::last_os_error())
        }
    }

    fn buffer_ptr(&self) -> *mut c_void {
        self.buffer.as_ptr().cast_mut().cast()
    }

    pub fn ready(&mut self, millis:u32) -> std::io::Result<bool> {
        if self.ready.is_some(){return Ok(true);}
        if !self.reading {
            let mut error=0;
            // SAFETY: the internal buffer is pinned and exclusively reserved until finish.
            match unsafe { halljoy_win_hid_start_v1(self.operation.get(),0,self.buffer_ptr(),
                    self.buffer.len() as u32,0,ptr::null_mut(),0,&mut error) } {
                0=>{},
                1=>self.reading=true,
                _=>return Err(std::io::Error::from_raw_os_error(error as i32))
            }
        }
        if self.reading && !self.wait(millis)? {return Ok(false);}
        let n=self.finish(false)?;
        if n>self.buffer.len(){return Err(std::io::ErrorKind::InvalidData.into());}
        self.ready=Some(n);
        Ok(true)
    }

    pub fn take(&mut self) -> std::io::Result<&[u8]> {
        let n=self.ready.take().ok_or(std::io::ErrorKind::WouldBlock)?;
        // SAFETY: completion was reaped, n was checked and &mut prevents
        // the next request until the caller releases this slice.
        Ok(unsafe {std::slice::from_raw_parts(self.buffer_ptr().cast(),n)})
    }

    /// Send a write or an ordinary HID/ViGEm control. The driver gets
    /// storage owned by this request, including on late cancellation.
    pub fn transfer(&mut self, code: Option<u32>, data:&[u8], output:bool, millis:u32)
        -> std::io::Result<usize> {
        if self.reading || self.ready.is_some() || data.is_empty() || data.len()>self.buffer.len() ||
            (output && code.is_none()) {return Err(std::io::ErrorKind::InvalidInput.into());}
        let p=self.buffer_ptr();
        let len=data.len() as u32;
        let mut error=0;
        // SAFETY: data and our private storage cannot alias. The control
        // uses a shared in/out buffer only for documented in-place requests.
        let state=unsafe {
            ptr::copy_nonoverlapping(data.as_ptr(),p.cast(),data.len());
            halljoy_win_hid_start_v1(self.operation.get(),if code.is_some(){2}else{1},p,len,
                code.unwrap_or_default(),if output{p}else{ptr::null_mut()},
                if output{len}else{0},&mut error)
        };
        match state {
            0=>{},
            1=>match self.wait(millis) {
                Ok(true)=>{},
                result=> {
                    self.finish(true)?;
                    result?;
                    return Err(std::io::ErrorKind::TimedOut.into());
                }
            },
            _=>return Err(std::io::Error::from_raw_os_error(error as i32))
        }
        let n=self.finish(false)?;
        if output {
            if n>data.len(){return Err(std::io::ErrorKind::InvalidData.into());}
            // Some Windows HID miniports count only the payload and
            // omit the report ID from BytesReturned for in-place controls.
            // The full initialized in/out buffer is safe to inspect.
            self.ready=Some(data.len());
        }
        Ok(n)
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        // SAFETY: the request still owns both allocations and the file.
        unsafe { halljoy_win_hid_destroy_v1(self.operation.get()); }
    }
}
