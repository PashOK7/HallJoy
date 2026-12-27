//! OS-owned confirmations run off the render thread, just like file dialogs.
//! Never map a missing window, Cancel, a disconnected worker or an unknown
//! button to the installer or to a destructive operation.
use super::{dialogs::Apartment, wide};
use std::{io, ptr, sync::mpsc};
use windows_sys::Win32::{
    Foundation::{FreeLibrary, HWND},
    System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
    UI::{Controls::*, WindowsAndMessaging::*},
};

// Mouse-only scopes in the old window: a racing game's held Enter,
// arrows or shortcut letter may never confirm reset or select Exit.
// WH_MSGFILTER is specific to this UI thread and this modal loop. Never
// install a process-wide or desktop-wide keyboard hook for a menu.
pub(crate) struct MouseOnly(HHOOK);
fn keyboard_message(code: i32, message: u32) -> bool {
    code >= 0 && (WM_KEYFIRST..=WM_KEYLAST).contains(&message)
}
unsafe extern "system" fn modal_filter(code: i32, w: usize, l: isize) -> isize {
    // Negative hook codes must be passed on without dereferencing lParam.
    if code >= 0 && l != 0 && keyboard_message(code, unsafe { (*(l as *const MSG)).message }) {
        return 1;
    }
    unsafe { CallNextHookEx(ptr::null_mut(), code, w, l) }
}
impl MouseOnly {
    pub(crate) fn enter() -> io::Result<Self> {
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        let hook = unsafe { SetWindowsHookExW(WH_MSGFILTER, Some(modal_filter), ptr::null_mut(), GetCurrentThreadId()) };
        if hook.is_null() { return Err(io::Error::last_os_error()); }
        Ok(Self(hook))
    }
}
impl Drop for MouseOnly {
    fn drop(&mut self) {
        unsafe { UnhookWindowsHookEx(self.0); }
    }
}

#[test]
fn menu_guard_is_limited_to_keyboard_messages_of_the_modal_loop() {
    for msg in [WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_CHAR] {
        assert!(keyboard_message(0, msg));
        assert!(!keyboard_message(-1, msg));
    }
    for msg in [WM_COMMAND, WM_LBUTTONUP, WM_NCHITTEST, WM_PAINT, WM_CLOSE] {
        assert!(!keyboard_message(0, msg));
    }
}

use crate::desktop::prompts::LayoutAnswer;
pub(crate) use crate::desktop::prompts::Prompt;
impl<T: Send + 'static> Prompt<T> {
    fn start(ctx: &egui::Context, owner: isize,
        show: impl FnOnce(HWND) -> io::Result<T> + Send + 'static) -> io::Result<Self>
    {
        let (send, receive) = mpsc::channel();
        let wake = ctx.clone();
        std::thread::Builder::new().name("halljoy-prompt".into()).spawn(move || {
            let display = || {
                let _apartment = Apartment::new()?;
                let hwnd = owner as HWND;
                let mut pid = 0;
                if hwnd.is_null() || unsafe { GetWindowThreadProcessId(hwnd, &mut pid) } == 0
                    || pid != std::process::id()
                { return Err(io::ErrorKind::NotConnected.into()); }
                show(hwnd)
            };
            let _ = send.send(display());
            wake.request_repaint();
        })?;
        Ok(Self(receive))
    }
}

pub(crate) fn confirm_reset(ctx: &egui::Context, owner: isize, title: &str, body: &str) -> io::Result<Prompt<bool>> {
    let (title, body) = (wide(title)?, wide(body)?);
    Prompt::start(ctx, owner, move |hwnd| {
        let _guard = MouseOnly::enter()?;
        let response = unsafe {
            MessageBoxW(hwnd, body.as_ptr(), title.as_ptr(),
                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND)
        };
        if response == 0 { return Err(io::Error::last_os_error()); }
        Ok(response == IDYES)
    })
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum Driver { Install, Website, Skip }

fn selected(id: i32, fallback: bool) -> Driver {
    match (fallback, id) {
        (false, 1001) | (true, IDYES) => Driver::Install,
        (false, 1002) | (true, IDNO) => Driver::Website,
        _ => Driver::Skip,
    }
}

// A build without the v6 common-controls activation context (e.g. a
// separate harness) must still start. Resolve the optional entry at use.
fn task_dialog(config: &TASKDIALOGCONFIG) -> Option<i32> {
    type Show = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut i32) -> i32;
    let mut button = IDCANCEL;
    unsafe {
        let library = LoadLibraryExW(windows_sys::w!("comctl32.dll"), ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32);
        if library.is_null() { return None; }
        let call = GetProcAddress(library, windows_sys::s!("TaskDialogIndirect"));
        let shown = call.is_some_and(|proc| {
            let show: Show = std::mem::transmute(proc);
            show(config, &mut button, ptr::null_mut(), ptr::null_mut()) >= 0
        });
        FreeLibrary(library);
        shown.then_some(button)
    }
}

fn layout_choice(id: i32, replace: bool) -> LayoutAnswer {
    match id {
        1001 => LayoutAnswer::Save,
        1002 if !replace => LayoutAnswer::Discard,
        _ => LayoutAnswer::Cancel,
    }
}

#[test]
fn layout_requires_explicit_choice_and_overwrite_never_discards() {
    for id in [0, -1, IDCANCEL, IDOK, 1003] {
        assert_eq!(layout_choice(id, false), LayoutAnswer::Cancel);
    }
    assert_eq!(layout_choice(1002, true), LayoutAnswer::Cancel);
    assert_eq!(layout_choice(1002, false), LayoutAnswer::Discard);
    assert_eq!(layout_choice(1001, true), LayoutAnswer::Save);
}

pub(crate) fn layout(ctx: &egui::Context, owner: isize, replace: bool,
    labels: [&str; 6]) -> io::Result<Prompt<LayoutAnswer>>
{
    let text: Vec<_> = labels.into_iter().map(wide).collect::<io::Result<_>>()?;
    Prompt::start(ctx, owner, move |hwnd| {
        let buttons = [
            TASKDIALOG_BUTTON { nButtonID: 1001, pszButtonText: text[3].as_ptr() },
            TASKDIALOG_BUTTON { nButtonID: 1002, pszButtonText: text[4].as_ptr() },
            TASKDIALOG_BUTTON { nButtonID: IDCANCEL, pszButtonText: text[5].as_ptr() },
        ];
        let visible = if replace { vec![buttons[0], buttons[2]] } else { buttons.to_vec() };
        let config = TASKDIALOGCONFIG {
            cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
            hwndParent: hwnd,
            dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW,
            pszWindowTitle: text[0].as_ptr(),
            pszMainInstruction: text[1].as_ptr(),
            pszContent: text[2].as_ptr(),
            cButtons: visible.len() as u32,
            pButtons: visible.as_ptr(),
            nDefaultButton: IDCANCEL,
            ..Default::default()
        };
        task_dialog(&config).map(|id| layout_choice(id, replace))
            .ok_or_else(|| io::ErrorKind::Unsupported.into())
    })
}

pub(crate) fn driver(ctx: &egui::Context, owner: isize, text: [&str; 8]) -> io::Result<Prompt<Driver>> {
    let wide: Vec<_> = text.into_iter().map(wide).collect::<io::Result<_>>()?;
    Prompt::start(ctx, owner, move |hwnd| {
        let buttons: [TASKDIALOG_BUTTON; 3] = std::array::from_fn(|i| TASKDIALOG_BUTTON {
            nButtonID: 1001 + i as i32,
            pszButtonText: wide[3 + i].as_ptr(),
        });
        let config = TASKDIALOGCONFIG {
            cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
            hwndParent: hwnd,
            dwFlags: TDF_USE_COMMAND_LINKS | TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW,
            dwCommonButtons: TDCBF_CANCEL_BUTTON,
            pszWindowTitle: wide[0].as_ptr(),
            Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: TD_SHIELD_ICON },
            pszMainInstruction: wide[1].as_ptr(),
            pszContent: wide[2].as_ptr(),
            cButtons: buttons.len() as u32,
            pButtons: buttons.as_ptr(),
            nDefaultButton: 1001,
            pszFooter: wide[6].as_ptr(),
            ..Default::default()
        };
        if let Some(button) = task_dialog(&config) { return Ok(selected(button, false)); }
        let answer = unsafe {
            MessageBoxW(hwnd, wide[7].as_ptr(), wide[0].as_ptr(), MB_YESNOCANCEL | MB_ICONINFORMATION | MB_DEFBUTTON3)
        };
        if answer == 0 { return Err(io::Error::last_os_error()); }
        Ok(selected(answer, true))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_driver_buttons_may_launch_anything() {
        for id in [0, -1, 1003, IDCANCEL, 37] {
            assert_eq!(selected(id, false), Driver::Skip);
            assert_eq!(selected(id, true), Driver::Skip);
        }
        assert_eq!(selected(1001, false), Driver::Install);
        assert_eq!(selected(1002, false), Driver::Website);
        assert_eq!(selected(IDYES, true), Driver::Install);
        assert_eq!(selected(IDNO, true), Driver::Website);
        assert_eq!(selected(IDYES, false), Driver::Skip);
        assert_eq!(selected(1001, true), Driver::Skip);
    }
}
