//! IOKit delivers relative counts before macOS pointer acceleration.
//! Only the mouse collection is matched. No access to keyboard usages.
use core_foundation::{
    base::{CFRelease, TCFType},
    dictionary::CFDictionary,
    number::CFNumber,
    runloop::{CFRunLoop, kCFRunLoopDefaultMode},
    string::CFString,
};
use std::{cell::RefCell, ffi::c_void, io, ptr};
type Ref = *const c_void;
type Ctx = *mut c_void;
type ValueCB = unsafe extern "C" fn(Ctx, i32, Ref, Ref);
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDManagerCreate(allocator: Ref, options: u32) -> Ref;
    fn IOHIDManagerSetDeviceMatching(manager: Ref, matching: Ref);
    fn IOHIDManagerRegisterInputValueCallback(manager: Ref, cb: Option<ValueCB>, ctx: Ctx);
    fn IOHIDManagerRegisterDeviceRemovalCallback(manager: Ref, cb: Option<ValueCB>, ctx: Ctx);
    fn IOHIDManagerScheduleWithRunLoop(manager: Ref, run_loop: Ref, mode: Ref);
    fn IOHIDManagerUnscheduleFromRunLoop(manager: Ref, run_loop: Ref, mode: Ref);
    fn IOHIDManagerOpen(manager: Ref, options: u32) -> i32;
    fn IOHIDManagerClose(manager: Ref, options: u32) -> i32;
    fn IOHIDValueGetElement(value: Ref) -> Ref;
    fn IOHIDValueGetIntegerValue(value: Ref) -> isize;
    fn IOHIDElementGetDevice(element: Ref) -> Ref;
    fn IOHIDElementGetUsagePage(element: Ref) -> u32;
    fn IOHIDElementGetUsage(element: Ref) -> u32;
    fn IOHIDElementIsRelative(element: Ref) -> u8;
}

include!("pointer_state.rs");
unsafe extern "C" fn removed(ctx: Ctx, _: i32, _: Ref, device: Ref) {
    // SAFETY: the manager and context are scheduled on this thread alone.
    if let Some(state) = unsafe { ctx.cast::<RefCell<State>>().as_ref() }
        && let Ok(mut state) = state.try_borrow_mut()
    {
        state.detach(device as usize);
    }
}

unsafe extern "C" fn input(ctx: Ctx, result: i32, _: Ref, value: Ref) {
    // SAFETY: all borrowed IOKit values are used during the callback only.
    let Some(state) = (unsafe { ctx.cast::<RefCell<State>>().as_ref() }) else {
        return;
    };
    let Ok(mut state) = state.try_borrow_mut() else {
        return;
    };
    if result != 0 || value.is_null() {
        state.failed = true;
        return;
    }
    unsafe {
        let element = IOHIDValueGetElement(value);
        if element.is_null() {
            return;
        }
        let page = IOHIDElementGetUsagePage(element);
        let usage = IOHIDElementGetUsage(element);
        if !matches!((page, usage), (1, 0x30 | 0x31 | 0x38) | (9, 1..=5)) {
            return;
        }
        let device = IOHIDElementGetDevice(element);
        if device.is_null() {
            return;
        }
        if let Ok(delta) = i32::try_from(IOHIDValueGetIntegerValue(value)) {
            state.value(
                device as usize,
                page,
                usage,
                IOHIDElementIsRelative(element) != 0,
                delta,
            );
        }
    }
}
pub(super) struct Pointer {
    raw: Ref,
    owner: CFRunLoop,
    state: Box<RefCell<State>>,
}
impl Pointer {
    pub(super) fn open() -> io::Result<Self> {
        let mouse = CFDictionary::from_CFType_pairs(&[
            (CFString::new("DeviceUsagePage"), CFNumber::from(1)),
            (CFString::new("DeviceUsage"), CFNumber::from(2)),
        ]);
        let owner = CFRunLoop::get_current();
        let state = Box::new(RefCell::new(State {
            reports: Vec::with_capacity(LIMIT),
            ..State::default()
        }));
        let ctx = ptr::from_ref(&*state).cast_mut().cast();
        // SAFETY: install callbacks on this thread with a stable context.
        // Opens non-exclusively and releases on every failure.
        unsafe {
            let raw = IOHIDManagerCreate(ptr::null(), 0);
            if raw.is_null() {
                return Err(io::Error::other("Cannot create mouse manager"));
            }
            IOHIDManagerSetDeviceMatching(raw, mouse.as_CFTypeRef());
            IOHIDManagerRegisterInputValueCallback(raw, Some(input), ctx);
            IOHIDManagerRegisterDeviceRemovalCallback(raw, Some(removed), ctx);
            IOHIDManagerScheduleWithRunLoop(
                raw,
                owner.as_concrete_TypeRef().cast(),
                kCFRunLoopDefaultMode.cast(),
            );
            let this = Self { raw, owner, state };
            if IOHIDManagerOpen(raw, 0) != 0 {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(this)
        }
    }
    pub(super) fn receiving(&mut self) -> bool {
        !self.state.get_mut().devices.is_empty()
    }
    pub(super) fn drain(&mut self, reports: &mut Vec<(u8, i32)>) -> io::Result<([i32; 2], bool)> {
        let state = self.state.get_mut();
        if state.failed {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        reports.clear();
        std::mem::swap(&mut state.reports, reports);
        Ok((
            std::mem::take(&mut state.counts),
            std::mem::take(&mut state.removed),
        ))
    }
}
impl Drop for Pointer {
    fn drop(&mut self) {
        unsafe {
            IOHIDManagerUnscheduleFromRunLoop(
                self.raw,
                self.owner.as_concrete_TypeRef().cast(),
                kCFRunLoopDefaultMode.cast(),
            );
            IOHIDManagerClose(self.raw, 0);
            CFRelease(self.raw);
        }
    }
}
