//! NSStatusItem and its action target live on the AppKit thread. Menu
//! callbacks enqueue the same events as the Linux tray implementation.
use super::{Dispatch, Event};
use objc2::{AnyThread, DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained, sel};
use objc2_app_kit::{NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem};
use objc2_foundation::{MainThreadMarker, NSData, NSObject, NSObjectProtocol, NSSize, NSString};

define_class!(
    // SAFETY: NSObject has no extra subclassing constraints. AppKit only
    // calls this target on the main thread. The item retains no Rust pointer.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "HallJoyStatusMenuTarget"]
    #[ivars = Dispatch]
    struct Target;
    unsafe impl NSObjectProtocol for Target {}
    impl Target {
        #[unsafe(method(hallJoySelect:))]
        fn select(&self, item: &NSMenuItem) {
            let event = match item.tag() {
                1 => Event::Open,
                2 => Event::Pause,
                3 => Event::Overlay,
                4 => Event::Exit,
                _ => return,
            };
            self.ivars().send(event);
        }
    }
);
pub(super) struct Tray {
    bar: Retained<NSStatusBar>,
    item: Retained<NSStatusItem>,
    items: Vec<Retained<NSMenuItem>>,
    _target: Retained<Target>,
}
impl Tray {
    pub(super) fn new(dispatch: Dispatch, labels: [String; 4]) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let target = Target::alloc(mtm).set_ivars(dispatch);
        let target: Retained<Target> = unsafe { msg_send![super(target), init] };
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        let mut items = Vec::with_capacity(labels.len());
        for (i, label) in labels.iter().enumerate() {
            // SAFETY: each item sends the selector declared above. The
            // receiver outlives the menu and is detached before destruction.
            let entry = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &NSString::from_str(label),
                    Some(sel!(hallJoySelect:)),
                    &NSString::from_str(""),
                )
            };
            entry.setTag((i + 1) as isize);
            unsafe { entry.setTarget(Some(&target)) };
            menu.addItem(&entry);
            items.push(entry);
        }
        let bar = NSStatusBar::systemStatusBar();
        let item = bar.statusItemWithLength(-1.0);
        let tray = Self {
            bar,
            item,
            items,
            _target: target,
        };
        let button = tray.item.button(mtm)?;
        let png = NSData::with_bytes(crate::desktop::DESKTOP_ICON);
        if let Some(image) = NSImage::initWithData(NSImage::alloc(), &png) {
            image.setSize(NSSize::new(18., 18.));
            button.setImage(Some(&image));
        } else {
            button.setTitle(&NSString::from_str("HallJoy"));
        }
        tray.item.setMenu(Some(&menu));
        tray.item.setVisible(true);
        tray.item.isVisible().then_some(tray)
    }
    pub(super) fn update(&self, labels: [String; 4]) {
        for (entry, label) in self.items.iter().zip(labels) {
            entry.setTitle(&NSString::from_str(&label));
        }
    }
    pub(super) fn visible(&self) -> bool {
        self.item.isVisible()
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        for item in &self.items {
            unsafe {
                item.setTarget(None);
            }
        }
        self.item.setMenu(None);
        self.bar.removeStatusItem(&self.item);
    }
}
