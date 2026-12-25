//! Only explicitly configured global chords. Carbon delivers a hotkey ID
//! on the application's main loop, never a stream of unrelated key events.
use super::{Bindings, egui, settings};
use std::ffi::c_void;
use std::ptr::{self, null_mut};
use std::sync::mpsc::{self, Receiver, SyncSender};

type Handle = *mut c_void;
const OWNER: u32 = u32::from_be_bytes(*b"HJoy");
const UNHANDLED: i32 = -9874;
#[repr(C, packed(2))]
struct EventType {
    class: u32,
    kind: u32,
}
#[repr(C, packed(2))]
struct HotKey {
    signature: u32,
    id: u32,
}
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> Handle;
    fn InstallEventHandler(
        target: Handle,
        handler: unsafe extern "C" fn(Handle, Handle, Handle) -> i32,
        count: usize,
        types: *const EventType,
        data: Handle,
        out: *mut Handle,
    ) -> i32;
    fn RemoveEventHandler(handler: Handle) -> i32;
    fn GetEventParameter(
        event: Handle,
        name: u32,
        kind: u32,
        actual: *mut u32,
        length: usize,
        read: *mut usize,
        out: Handle,
    ) -> i32;
    fn RegisterEventHotKey(
        key: u32,
        modifiers: u32,
        id: HotKey,
        target: Handle,
        options: u32,
        out: *mut Handle,
    ) -> i32;
    fn UnregisterEventHotKey(key: Handle) -> i32;
}
struct Sink {
    ctx: egui::Context,
    send: SyncSender<u32>,
}

unsafe extern "C" fn on_press(_: Handle, event: Handle, user: Handle) -> i32 {
    std::panic::catch_unwind(|| {
        let mut key = HotKey {
            signature: 0,
            id: 0,
        };
        let result = unsafe {
            GetEventParameter(
                event,
                u32::from_be_bytes(*b"----"),
                u32::from_be_bytes(*b"hkid"),
                null_mut(),
                size_of::<HotKey>(),
                null_mut(),
                ptr::from_mut(&mut key).cast(),
            )
        };
        if result != 0 || key.signature != OWNER {
            return UNHANDLED;
        }
        // The handler and its allocation are installed and removed on the main thread.
        let sink = unsafe { &*user.cast::<Sink>() };
        if sink.send.try_send(key.id).is_ok() {
            sink.ctx.request_repaint();
        }
        0
    })
    .unwrap_or(UNHANDLED)
}

pub(super) struct Registered {
    target: Handle,
    handler: Handle,
    sink: *mut Sink,
    events: Receiver<u32>,
    next_id: u32,
    keys: Vec<(u32, String, Handle)>,
}
impl Registered {
    pub(super) fn new(ctx: &egui::Context) -> Option<Self> {
        let _mtm = objc2::MainThreadMarker::new()?;
        let target = unsafe { GetApplicationEventTarget() };
        if target.is_null() {
            return None;
        }
        let (send, events) = mpsc::sync_channel(32);
        let mut data = Box::new(Sink {
            ctx: ctx.clone(),
            send,
        });
        let mut handler = null_mut();
        let kind = EventType {
            class: u32::from_be_bytes(*b"keyb"),
            kind: 5,
        };
        if unsafe {
            InstallEventHandler(
                target,
                on_press,
                1,
                &kind,
                ptr::from_mut(&mut *data).cast(),
                &mut handler,
            )
        } != 0
        {
            return None;
        }
        Some(Self {
            target,
            handler,
            sink: Box::into_raw(data),
            events,
            next_id: 0,
            keys: vec![],
        })
    }
    fn clear(&mut self) {
        for (_, _, key) in self.keys.drain(..) {
            unsafe {
                UnregisterEventHotKey(key);
            }
        }
        while self.events.try_recv().is_ok() {}
    }
    pub(super) fn apply(&mut self, bindings: &Bindings) {
        self.clear();
        for (action, shortcut) in &bindings.keys {
            if !bindings.active(action) {
                continue;
            }
            let Some((code, mods)) =
                settings::shortcut_code(shortcut).and_then(crate::key_codes::carbon)
            else {
                continue;
            };
            self.next_id = self.next_id.wrapping_add(1);
            let id = HotKey {
                signature: OWNER,
                id: self.next_id,
            };
            let mut reference = null_mut();
            if unsafe { RegisterEventHotKey(code, mods, id, self.target, 0, &mut reference) } == 0 {
                self.keys.push((self.next_id, action.clone(), reference));
            }
        }
    }
    pub(super) fn active(&self, action: &str) -> bool {
        self.keys.iter().any(|(_, a, _)| a == action)
    }
    pub(super) fn poll(&self) -> Option<String> {
        while let Ok(id) = self.events.try_recv() {
            if let Some((_, action, _)) = self.keys.iter().find(|(k, _, _)| *k == id) {
                // Schedule a second frame in case several presses coalesced.
                unsafe {
                    (*self.sink).ctx.request_repaint();
                }
                return Some(action.clone());
            }
        }
        None
    }
}
impl Drop for Registered {
    fn drop(&mut self) {
        self.clear();
        // Keep the callback context valid even if Carbon rejects removal.
        if unsafe { RemoveEventHandler(self.handler) } == 0 {
            unsafe {
                drop(Box::from_raw(self.sink));
            }
        }
    }
}
