//! Windows delivers end-session messages directly to the top-level HWND.
//! A winit CloseRequested event may never arrive, especially in the tray.
use super::{App, Context, Rc, RefCell, io};
use std::{cell::Cell, panic::{AssertUnwindSafe, catch_unwind}, rc::Weak};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{PostMessageW, WM_ENDSESSION, WM_NCDESTROY, WM_NULL, WM_QUERYENDSESSION},
    },
};

// One main viewport per UI thread. Never pass a borrowed Rust pointer through
// HWND data. A nested window dispatch can only upgrade a live registration.
thread_local! {
    static ROOT: RefCell<Weak<Registration>> = const { RefCell::new(Weak::new()) };
}

pub(super) struct Registration {
    hwnd: Cell<HWND>,
    app: Weak<RefCell<App>>,
    context: Context,
    ended: Cell<bool>,
}

impl Registration {
    pub(super) fn attach(hwnd: HWND, app: &Rc<RefCell<App>>, context: &Context) -> io::Result<Rc<Self>> {
        if hwnd.is_null() || ROOT.with(|slot| slot.borrow().strong_count() != 0) {
            return Err(io::Error::other("Invalid HallJoy session window."));
        }
        if unsafe { SetWindowSubclass(hwnd, Some(subclass), 1, 0) } == 0 {
            return Err(io::Error::other("Could not register the HallJoy session window."));
        }
        let owner = Rc::new(Self {
            hwnd: Cell::new(hwnd),
            app: Rc::downgrade(app),
            context: context.clone(),
            ended: Cell::new(false),
        });
        ROOT.with(|slot| slot.replace(Rc::downgrade(&owner)));
        Ok(owner)
    }

    pub(super) fn ended(&self) -> bool {
        self.ended.get()
    }

    fn save(&self) -> bool {
        let Some(app) = self.app.upgrade() else { return true };
        // Do not reenter a half-applied profile transaction from a sent message.
        let Ok(mut app) = app.try_borrow_mut() else { return false };
        if let Err(error) = app.prepare_logoff(&self.context) {
            app.result(Err(error));
            self.context.request_repaint();
            return false;
        }
        true
    }

    fn detach(&self) {
        let hwnd = self.hwnd.replace(std::ptr::null_mut());
        if !hwnd.is_null() {
            unsafe { RemoveWindowSubclass(hwnd, Some(subclass), 1); }
        }
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.detach();
    }
}

unsafe extern "system" fn subclass(hwnd: HWND, msg: u32, wp: usize, lp: isize,
    _id: usize, _data: usize) -> isize {
    if matches!(msg, WM_QUERYENDSESSION | WM_ENDSESSION | WM_NCDESTROY) {
        let binding = ROOT.try_with(|slot| slot.try_borrow().ok()?.upgrade()).ok().flatten();
        if let Some(owner) = binding.filter(|r| r.hwnd.get() == hwnd) {
            match msg {
                WM_QUERYENDSESSION => {
                    let saved = catch_unwind(AssertUnwindSafe(|| owner.save())).unwrap_or(false);
                    return isize::from(saved);
                }
                WM_ENDSESSION => {
                    if wp != 0 && !owner.ended.replace(true) {
                        // This may be the last dispatch. Do not rely on a queued
                        // close or let the user's CloseToTray policy hide the app.
                        let _ = catch_unwind(AssertUnwindSafe(|| owner.save()));
                        unsafe { PostMessageW(hwnd, WM_NULL, 0, 0); }
                    }
                    return 0;
                }
                WM_NCDESTROY => owner.detach(),
                _ => {}
            }
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;
    use windows_sys::{core::w, Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_MESSAGE, SendMessageW,
    }};

    // This HWND is message-only. Address it directly without broadcasting an
    // OS query, creating a visible window, running the engine or exiting winit.
    struct PrivateWindow(HWND);
    impl Drop for PrivateWindow {
        fn drop(&mut self) { unsafe { DestroyWindow(self.0); } }
    }

    #[test]
    fn only_a_confirmed_logoff_ends_the_host_even_with_close_to_tray() {
        let temp = crate::desktop::isolated::Directory::new().unwrap();
        let app = Rc::new(RefCell::new(temp.window().unwrap()));
        app.borrow_mut().shell.close = true;
        let window = PrivateWindow(unsafe { CreateWindowExW(
            0, w!("STATIC"), w!(""), 0, 0, 0, 0, 0, HWND_MESSAGE,
            null_mut(), null_mut(), null_mut(),
        ) });
        assert!(!window.0.is_null());
        let registration = Registration::attach(window.0, &app, &Context::default()).unwrap();
        let send = |msg, wp| unsafe { SendMessageW(window.0, msg, wp, 0) };
        let guard = app.borrow_mut();
        assert_eq!(send(WM_QUERYENDSESSION, 0), 0);
        drop(guard);
        assert_eq!(send(WM_QUERYENDSESSION, 0), 1);
        assert!(!registration.ended());
        assert_eq!(send(WM_ENDSESSION, 0), 0);
        assert!(!registration.ended());
        assert!(app.borrow().shell.close);
        assert_eq!(send(WM_QUERYENDSESSION, 0), 1);
        assert_eq!(send(WM_ENDSESSION, 1), 0);
        assert!(registration.ended());
        drop(window);
        assert!(registration.hwnd.get().is_null());
    }
}
