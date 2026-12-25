//! Follow application activation without querying the keyboard. Looking
//! up an AX window title is opt-in through an actual title-based rule.
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    sel,
};
use objc2_app_kit::{
    NSApplicationActivationPolicy, NSRunningApplication, NSWorkspace,
    NSWorkspaceDidActivateApplicationNotification, NSWorkspaceDidTerminateApplicationNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol};
use std::{io, sync::mpsc, time::Duration};

use super::focus_events;
pub(super) use super::focus_events::Window;
define_class!(
    // SAFETY: NSObject has no subclassing constraints. Notifications
    // only signal a bounded worker queue with no application information.
    #[unsafe(super = NSObject)]
    #[name = "HallJoyAppActivationObserver"]
    #[ivars = mpsc::SyncSender<()>]
    struct Observer;
    unsafe impl NSObjectProtocol for Observer {}
    impl Observer {
        #[unsafe(method(hallJoyAppChanged:))]
        fn changed(&self,_note:&NSNotification) { let _=self.ivars().try_send(()); }
    }
);

pub(super) struct Watch {
    pub events: focus_events::Events,
    center: Retained<NSNotificationCenter>,
    observer: Retained<Observer>,
}
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            self.center.removeObserver(&self.observer);
        }
        // The channel disconnects after the last in-flight notification.
    }
}
impl Watch {
    pub fn start(ctx: eframe::egui::Context, titles: bool) -> io::Result<Self> {
        let (sender, events) = focus_events::channel(ctx);
        let (trigger, rx) = mpsc::sync_channel(1);
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let allocated = Observer::alloc().set_ivars(trigger);
        let observer: Retained<Observer> = unsafe { msg_send![super(allocated), init] };
        let watch = Self {
            events,
            observer,
            center,
        };
        unsafe {
            for name in [
                NSWorkspaceDidActivateApplicationNotification,
                NSWorkspaceDidTerminateApplicationNotification,
            ] {
                watch.center.addObserver_selector_name_object(
                    &watch.observer,
                    sel!(hallJoyAppChanged:),
                    Some(name),
                    None,
                );
            }
        }
        std::thread::Builder::new()
            .name("halljoy-focus".into())
            .spawn(move || {
                let mut sender = sender;
                loop {
                    let current = autoreleasepool(|_| active(titles));
                    if sender.observe(&current).is_err() {
                        break;
                    }
                    if titles {
                        if matches!(
                            rx.recv_timeout(Duration::from_millis(300)),
                            Err(mpsc::RecvTimeoutError::Disconnected)
                        ) {
                            break;
                        }
                    } else if rx.recv().is_err() {
                        break;
                    }
                }
            })?;
        Ok(watch)
    }
}
fn path(app: &NSRunningApplication) -> Option<String> {
    app.executableURL()?
        .path()
        .map(|s| s.to_string())
        .filter(|p| p.starts_with('/'))
}
fn active(titles: bool) -> Window {
    let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication() else {
        return Window::default();
    };
    let pid = app.processIdentifier();
    if pid <= 0 {
        return Window::default();
    }
    let title = if titles && pid as u32 != std::process::id() {
        window_title(pid).unwrap_or_default()
    } else {
        String::new()
    };
    Window {
        pid: pid as u32,
        path: path(&app).unwrap_or_default(),
        title,
    }
}
pub(super) fn running(ctx: eframe::egui::Context) -> mpsc::Receiver<Vec<Window>> {
    let (sender, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut items = autoreleasepool(|_| {
            NSWorkspace::sharedWorkspace()
                .runningApplications()
                .iter()
                .filter(|a| {
                    a.activationPolicy() == NSApplicationActivationPolicy::Regular
                        && a.processIdentifier() as u32 != std::process::id()
                        && !a.isTerminated()
                })
                .filter_map(|a| path(&a))
                .collect::<Vec<_>>()
        });
        items.sort();
        items.dedup();
        let _ = sender.send(items.into_iter()
            .map(|path| Window { path, ..Default::default() }).collect());
        ctx.request_repaint();
    });
    rx
}

fn window_title(pid: i32) -> Option<String> {
    use core_foundation::{
        base::{CFType, CFTypeRef, TCFType},
        string::CFString,
    };
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> bool;
        fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
        fn AXUIElementSetMessagingTimeout(element: CFTypeRef, seconds: f32) -> i32;
        fn AXUIElementCopyAttributeValue(
            element: CFTypeRef,
            attr: CFTypeRef,
            value: *mut CFTypeRef,
        ) -> i32;
    }
    fn attribute(el: &CFType, name: &str) -> Option<CFType> {
        let name = CFString::new(name);
        let mut ptr = std::ptr::null();
        // SAFETY: Copy returns a retained object on success only.
        unsafe {
            if AXUIElementSetMessagingTimeout(el.as_CFTypeRef(), 0.05) != 0
                || AXUIElementCopyAttributeValue(el.as_CFTypeRef(), name.as_CFTypeRef(), &mut ptr)
                    != 0
                || ptr.is_null()
            {
                return None;
            }
            Some(CFType::wrap_under_create_rule(ptr))
        }
    }
    // SAFETY: Create returns an owned application reference. Do not prompt or
    // ask for any accessibility attribute outside the focused window title.
    let app = unsafe {
        if !AXIsProcessTrusted() {
            return None;
        }
        let raw = AXUIElementCreateApplication(pid);
        if raw.is_null() {
            return None;
        }
        CFType::wrap_under_create_rule(raw)
    };
    let window = attribute(&app, "AXFocusedWindow")?;
    let title = attribute(&window, "AXTitle")?.downcast_into::<CFString>()?;
    Some(title.to_string())
}
