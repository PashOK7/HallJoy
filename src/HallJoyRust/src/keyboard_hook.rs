use crate::windows_messages::{DispatchMessageW, Message, PeekMessageW, TranslateMessage};
use std::{
    ffi::c_void,
    mem::MaybeUninit,
    ptr,
    sync::atomic::{AtomicU32, Ordering},
};

type Handle = *mut c_void;
type Hook = unsafe extern "system" fn(i32, usize, isize) -> isize;
type Initialize = extern "C" fn();

const WM_QUIT: u32 = 0x0012;
const WM_USER: u32 = 0x0400;
const PM_NOREMOVE: u32 = 0;
const INFINITE: u32 = u32::MAX;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateEventW(
        attributes: *const c_void,
        manual_reset: i32,
        initial_state: i32,
        name: *const u16,
    ) -> Handle;
    fn CreateThread(
        attributes: *const c_void,
        stack_size: usize,
        start: unsafe extern "system" fn(*mut c_void) -> u32,
        context: *mut c_void,
        flags: u32,
        id: *mut u32,
    ) -> Handle;
    fn CloseHandle(handle: Handle) -> i32;
    fn SetEvent(event: Handle) -> i32;
    fn WaitForSingleObject(handle: Handle, timeout: u32) -> u32;
    fn GetLastError() -> u32;
    fn GetModuleHandleW(name: *const u16) -> Handle;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetMessageW(message: *mut Message, window: Handle, min: u32, max: u32) -> i32;
    fn SetWindowsHookExW(
        kind: i32,
        callback: Option<Hook>,
        instance: Handle,
        thread: u32,
    ) -> Handle;
    fn UnhookWindowsHookEx(hook: Handle) -> i32;
    fn PostThreadMessageW(thread: u32, message: u32, wparam: usize, lparam: isize) -> i32;
}

struct OwnedHandle(Handle);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

struct Startup {
    kind: i32,
    ready: Handle,
    callback: Option<Hook>,
    initialize: Option<Initialize>,
    error: AtomicU32,
}

struct Owner {
    thread: OwnedHandle,
    id: u32,
    error: u32,
}

unsafe extern "system" fn run(context: *mut c_void) -> u32 {
    let mut message = MaybeUninit::<Message>::zeroed();
    let next_message = message.as_mut_ptr();
    unsafe {
        // Create the thread's queue before reporting readiness, so that Stop
        // can always post its quit message once Start returns.
        PeekMessageW(next_message, ptr::null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
        let (ready, hook) = {
            let startup = &*context.cast::<Startup>();
            let hook = SetWindowsHookExW(
                startup.kind,
                startup.callback,
                GetModuleHandleW(ptr::null()),
                0,
            );
            let error = if hook.is_null() { GetLastError() } else { 0 };
            startup.error.store(error, Ordering::Release);
            if !hook.is_null() {
                if let Some(initialize) = startup.initialize {
                    initialize();
                }
            }
            (startup.ready, hook)
        };
        // The parent owns the startup context until this signal, and the worker
        // uses only its local Win32 handles after it.
        SetEvent(ready);
        if !hook.is_null() {
            while GetMessageW(next_message, ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(next_message);
                DispatchMessageW(next_message);
            }
            UnhookWindowsHookEx(hook);
        }
    }
    0
}

/// The app's UI thread owns Start and Stop. A worker only borrows the startup
/// context up to the readiness signal and owns the hook until it exits.
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_low_level_hook_start_v1(
    owner: &mut *mut Owner,
    kind: i32,
    callback: Option<Hook>,
    initialize: Option<Initialize>,
) -> u32 {
    if !owner.is_null() {
        return unsafe { (**owner).error };
    }
    let ready = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
    if ready.is_null() {
        return unsafe { GetLastError() };
    }
    let _ready = OwnedHandle(ready);
    let mut startup = Startup {
        kind,
        ready,
        callback,
        initialize,
        error: AtomicU32::new(0),
    };
    let mut id = 0;
    let thread = unsafe {
        CreateThread(
            ptr::null(),
            0,
            run,
            ptr::from_mut(&mut startup).cast(),
            0,
            &mut id,
        )
    };
    if thread.is_null() {
        return unsafe { GetLastError() };
    }
    let thread = OwnedHandle(thread);
    unsafe { WaitForSingleObject(ready, INFINITE) };
    let error = startup.error.load(Ordering::Acquire);
    *owner = Box::into_raw(Box::new(Owner { thread, id, error }));
    error
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_low_level_hook_stop_v1(owner: *mut Owner) {
    if !owner.is_null() {
        let owner = unsafe { Box::from_raw(owner) };
        unsafe {
            PostThreadMessageW(owner.id, WM_QUIT, 0, 0);
            WaitForSingleObject(owner.thread.0, INFINITE);
        }
    }
}
