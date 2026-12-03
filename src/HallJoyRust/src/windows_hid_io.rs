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
