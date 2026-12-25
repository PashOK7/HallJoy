//! One signallable run-loop source per input worker. A settings change
//! wakes a sleeping loop even with no mouse, no tap or no HID traffic.
use core_foundation::{
    base::TCFType,
    runloop::{
        CFRunLoop, CFRunLoopSource, CFRunLoopSourceContext, CFRunLoopSourceCreate,
        CFRunLoopSourceSignal, CFRunLoopWakeUp, kCFRunLoopDefaultMode,
    },
};
use std::{
    ffi::c_void,
    io, ptr,
    sync::{Arc, Mutex},
    time::Duration,
};

struct Signal {
    source: CFRunLoopSource,
    owner: Mutex<Option<CFRunLoop>>,
}
// SAFETY: only the owner thread attaches and detaches the source. Signalling
// a run loop from another thread is supported by Core Foundation. No user
// context crosses threads, and Arc holds both objects until after removal.
unsafe impl Send for Signal {}
unsafe impl Sync for Signal {}

#[derive(Clone)]
pub(super) struct Wake(Arc<Signal>);
pub(super) struct Installed<'a>(&'a Wake, CFRunLoop, std::marker::PhantomData<*mut ()>);
extern "C" fn wake(_: *const c_void) {}

impl Wake {
    pub(super) fn new() -> io::Result<Self> {
        let mut ctx = CFRunLoopSourceContext {
            version: 0,
            info: ptr::null_mut(),
            retain: None,
            release: None,
            copyDescription: None,
            equal: None,
            hash: None,
            schedule: None,
            cancel: None,
            perform: wake,
        };
        // SAFETY: Create copies the version-zero context and returns +1.
        let raw = unsafe { CFRunLoopSourceCreate(ptr::null(), -1, &mut ctx) };
        if raw.is_null() {
            return Err(io::Error::other("Cannot create input wake source"));
        }
        let source = unsafe { CFRunLoopSource::wrap_under_create_rule(raw) };
        Ok(Self(Arc::new(Signal {
            source,
            owner: Mutex::new(None),
        })))
    }
    pub(super) fn install(&self) -> Installed<'_> {
        let owner = CFRunLoop::get_current();
        owner.add_source(&self.0.source, unsafe { kCFRunLoopDefaultMode });
        *self.0.owner.lock().unwrap_or_else(|e| e.into_inner()) = Some(owner.clone());
        Installed(self, owner, std::marker::PhantomData)
    }
    pub(super) fn notify(&self) {
        let owner = self.0.owner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(owner) = owner.as_ref() {
            unsafe {
                CFRunLoopSourceSignal(self.0.source.as_concrete_TypeRef());
                CFRunLoopWakeUp(owner.as_concrete_TypeRef());
            }
        }
    }
}
impl Installed<'_> {
    pub(super) fn wait(&self, duration: Duration) {
        CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, duration, true);
    }
}
impl Drop for Installed<'_> {
    fn drop(&mut self) {
        let signal = &self.0.0;
        signal
            .owner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        self.1
            .remove_source(&signal.source, unsafe { kCFRunLoopDefaultMode });
    }
}
#[derive(Clone)]
pub(super) struct Workers {
    pub(super) mouse: Wake,
    pub(super) keyboard: Wake,
}
impl Workers {
    pub(super) fn new() -> io::Result<Self> {
        Ok(Self {
            mouse: Wake::new()?,
            keyboard: Wake::new()?,
        })
    }
    pub(super) fn notify(&self) {
        self.mouse.notify();
        self.keyboard.notify();
    }
}
