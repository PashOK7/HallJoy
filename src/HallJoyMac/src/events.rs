//! A session event tap. The callback runs on this worker's run loop only.
//! On failure always pass through the original system event.
use core_foundation::{
    base::TCFType,
    mach_port::{CFMachPort, CFMachPortInvalidate, CFMachPortRef},
    runloop::{CFRunLoop, CFRunLoopSource, kCFRunLoopDefaultMode},
};
use std::{cell::RefCell, ffi::c_void, io, ptr};

pub(super) trait Handler {
    const MASK: u64;
    fn suppress(&mut self, event: Event<'_>) -> bool;
}

pub(super) struct Event<'a> {
    pub(super) kind: u32,
    raw: *mut c_void,
    _borrow: std::marker::PhantomData<&'a ()>,
}
impl Event<'_> {
    pub(super) fn field(&self, field: u32) -> i64 {
        unsafe { CGEventGetIntegerValueField(self.raw, field) }
    }
    pub(super) fn timestamp(&self) -> u64 {
        unsafe { CGEventGetTimestamp(self.raw) }
    }
}

type Callback = unsafe extern "C" fn(*mut c_void, u32, *mut c_void, *mut c_void) -> *mut c_void;
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventTapCreate(
        location: u32,
        place: u32,
        options: u32,
        mask: u64,
        callback: Callback,
        ctx: *mut c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(port: CFMachPortRef, enabled: bool);
    fn CGEventTapIsEnabled(port: CFMachPortRef) -> bool;
    fn CGEventGetIntegerValueField(event: *mut c_void, field: u32) -> i64;
    fn CGEventGetTimestamp(event: *mut c_void) -> u64;
}

unsafe extern "C" fn tapped<T: Handler>(
    _: *mut c_void,
    kind: u32,
    raw: *mut c_void,
    ctx: *mut c_void,
) -> *mut c_void {
    if kind >= 64 || raw.is_null() || ctx.is_null() {
        return raw;
    }
    // SAFETY: the installed run loop is the only dispatcher. The box is
    // dropped after invalidating the port and removing its source.
    let cell = unsafe { &*ctx.cast::<RefCell<T>>() };
    let Ok(mut handler) = cell.try_borrow_mut() else {
        return raw;
    };
    let event = Event {
        kind,
        raw,
        _borrow: std::marker::PhantomData,
    };
    if handler.suppress(event) {
        ptr::null_mut()
    } else {
        raw
    }
}

pub(super) struct Tap<T> {
    owner: CFRunLoop,
    source: CFRunLoopSource,
    port: CFMachPort,
    state: Box<RefCell<T>>,
}
impl<T: Handler> Tap<T> {
    pub(super) fn install(state: T) -> io::Result<Self> {
        let state = Box::new(RefCell::new(state));
        let ctx = ptr::from_ref(&*state).cast_mut().cast();
        // kCGSessionEventTap, head insert, normal filter. Requires user
        // approval. Never request an event tap outside this login session.
        let raw = unsafe { CGEventTapCreate(1, 0, 0, T::MASK, tapped::<T>, ctx) };
        if raw.is_null() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let port = unsafe { CFMachPort::wrap_under_create_rule(raw) };
        let source = port
            .create_runloop_source(0)
            .map_err(|_| io::Error::other("Cannot schedule the event tap"))?;
        let owner = CFRunLoop::get_current();
        owner.add_source(&source, unsafe { kCFRunLoopDefaultMode });
        unsafe {
            CGEventTapEnable(raw, true);
        }
        Ok(Self {
            owner,
            source,
            port,
            state,
        })
    }
    pub(super) fn state(&self) -> std::cell::RefMut<'_, T> {
        self.state.borrow_mut()
    }
    pub(super) fn enabled(&self) -> bool {
        unsafe { CGEventTapIsEnabled(self.port.as_concrete_TypeRef()) }
    }
}
impl<T> Drop for Tap<T> {
    fn drop(&mut self) {
        unsafe {
            let raw = self.port.as_concrete_TypeRef();
            CGEventTapEnable(raw, false);
            self.owner
                .remove_source(&self.source, kCFRunLoopDefaultMode);
            CFMachPortInvalidate(raw);
        }
    }
}
