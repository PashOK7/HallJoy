//! System registration only. Windows receives already-filtered commands
//! through the input hook. Passive grabs and portal grants live here.
use super::{Bindings, egui};
#[cfg(target_os = "linux")]
use super::parse;
#[cfg(target_os = "macos")]
use super::settings;
#[cfg(target_os = "linux")]
#[path = "../../HallJoyLinux/src/desktop_portal.rs"]
mod portal;
#[cfg_attr(target_os = "linux", path = "../../HallJoyLinux/src/desktop_x11_shortcuts.rs")]
#[cfg_attr(target_os = "macos", path = "../../HallJoyMac/src/shortcuts.rs")]
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod native;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use native::Registered;

#[derive(Default)]
pub(super) struct Registration {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    registered: Option<Registered>,
    #[cfg(target_os = "linux")]
    portal: Option<portal::Portal>,
}

impl Registration {
    pub(super) fn confirmed(&self, action: &str) -> Option<String> {
        #[cfg(target_os = "linux")]
        if let Some(portal) = &self.portal {
            return portal.label(action);
        }
        let _ = action;
        None
    }

    pub(super) fn via_portal(&self) -> bool {
        #[cfg(target_os = "linux")]
        if self.portal.is_some() {
            return true;
        }
        false
    }

    pub(super) fn poll(&self) -> Option<String> {
        #[cfg(target_os = "linux")]
        if let Some(portal) = &self.portal {
            return portal.poll();
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        { self.registered.as_ref().and_then(Registered::poll) }
        #[cfg(any(windows, target_os = "android"))]
        { None }
    }

    pub(super) fn active(&self, action: &str) -> bool {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if self.registered.as_ref().is_some_and(|r| r.active(action)) { return true; }
        self.confirmed(action).is_some()
    }

    pub(super) fn apply(&mut self, _bindings: &Bindings, _ctx: &egui::Context) {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        let (bindings, ctx) = (_bindings, _ctx);
        #[cfg(target_os = "linux")]
        if crate::native_wayland() {
            self.registered = None;
            self.portal = (!bindings.keys.is_empty())
                .then(|| portal::Portal::open(bindings, ctx)).flatten();
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if !crate::native_wayland() {
            #[cfg(target_os = "linux")]
            { self.portal = None; }
            if self.registered.is_none() && !bindings.keys.is_empty() {
                self.registered = Registered::new(ctx);
            }
            if let Some(keys) = &mut self.registered { keys.apply(bindings); }
        }
    }
}
