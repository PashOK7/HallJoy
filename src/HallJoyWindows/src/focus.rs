//! Foreground/title events and one-shot running application enumeration.
//! Titles stay in memory and never enter a profile or diagnostics implicitly.
use crate::os::{Handle, raw};
use super::focus_events;
pub(super) use super::focus_events::Window;
use std::{collections::BTreeSet, io, ptr, sync::{Arc, mpsc, atomic::{AtomicBool, Ordering}}, thread};
use windows_sys::Win32::{
    Foundation::{HWND, WAIT_OBJECT_0, ERROR_INVALID_PARAMETER},
    System::Threading::*,
    UI::{Accessibility::*, WindowsAndMessaging::*},
};

fn image(pid: u32) -> Option<String> {
    let proc = unsafe { Handle::take(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)) }.ok()?;
    let mut text = vec![0u16; 32768];
    let mut length = text.len() as u32;
    if unsafe { QueryFullProcessImageNameW(proc.get(), 0, text.as_mut_ptr(), &mut length) } == 0 { return None; }
    String::from_utf16(text.get(..length as usize)?).ok()
}

fn process(hwnd: HWND) -> (u32, u32) {
    if hwnd.is_null() { return (0, 0); }
    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    (pid, thread)
}

fn title(hwnd: HWND) -> String {
    let mut text = [0u16; 2048];
    let n = unsafe { GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32) };
    String::from_utf16_lossy(&text[..n.max(0) as usize])
}

pub(super) struct Watch {
    pub events: focus_events::Events,
    stop: Arc<AtomicBool>,
    wake: raw::Wake,
    thread: Option<thread::JoinHandle<()>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.wake.notify();
        if let Some(t) = self.thread.take() { let _ = t.join(); }
    }
}

// The event wakes MsgWaitForMultipleObjectsEx. Drain first, then resolve the
// current window outside the callback. Never query titles on the UI thread.
unsafe extern "system" fn changed(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {}

struct Hook(HWINEVENTHOOK);
impl Hook {
    fn new(event: u32, pid: u32, thread: u32) -> Option<Self> {
        let handle = unsafe {
            SetWinEventHook(event, event, ptr::null_mut(), Some(changed), pid, thread, WINEVENT_OUTOFCONTEXT)
        };
        (!handle.is_null()).then_some(Self(handle))
    }
}
impl Drop for Hook {
    fn drop(&mut self) {
        if !self.0.is_null() { unsafe { UnhookWinEvent(self.0); } }
    }
}

impl Watch {
    pub fn start(ctx: egui::Context, titles: bool) -> io::Result<Self> {
        let (mut tx, events) = focus_events::channel(ctx);
        let stop = Arc::new(AtomicBool::new(false));
        let wake = raw::Wake::new()?;
        let (done, signal) = (stop.clone(), wake.clone());
        let worker = thread::Builder::new().name("window activation".into()).spawn(move || {
            let foreground = Hook::new(EVENT_SYSTEM_FOREGROUND, 0, 0);
            let mut names = None;
            let mut view = Window::default();
            let mut last = ptr::null_mut();
            while !done.load(Ordering::Acquire) {
                raw::drain(|_| {});
                let hwnd = unsafe { GetForegroundWindow() };
                let (pid, thread) = process(hwnd);
                let track = titles && pid != 0 && pid != std::process::id();
                if view.pid != pid || last != hwnd {
                    names = None;
                    view.pid = pid;
                    view.path = if pid == 0 { String::new() } else { image(pid).unwrap_or_default() };
                    view.title.clear();
                    last = hwnd;
                }
                if track {
                    if names.is_none() && thread != 0 {
                        names = Hook::new(EVENT_OBJECT_NAMECHANGE, pid, thread);
                    }
                    view.title = title(hwnd);
                }
                if tx.observe(&view).is_err() { break; }
                signal.wait(if foreground.is_none() || (track && names.is_none()) { 300 } else { 5000 });
            }
        })?;
        Ok(Self { events, stop, wake, thread: Some(worker) })
    }

    pub fn gone(&self, pid: u32) -> bool {
        let handle = unsafe { Handle::take(OpenProcess(PROCESS_SYNCHRONIZE, 0, pid)) };
        match handle {
            Ok(handle) => unsafe { WaitForSingleObject(handle.get(), 0) == WAIT_OBJECT_0 },
            Err(e) => e.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32),
        }
    }
}

#[derive(Default)]
struct List {
    seen: BTreeSet<String>,
    items: Vec<Window>,
}
impl List {
    fn add(&mut self, pid: u32, title: String, path: String) {
        if !title.trim().is_empty() && !path.is_empty() && self.seen.insert(path.to_lowercase()) {
            self.items.push(Window { pid, path, title });
        }
    }
    fn finish(mut self) -> Vec<Window> {
        self.items.sort_by_cached_key(|w| w.title.to_lowercase());
        self.items
    }
}

pub(super) fn running(ctx: egui::Context) -> mpsc::Receiver<Vec<Window>> {
    unsafe extern "system" fn add(hwnd: HWND, data: isize) -> i32 {
        if unsafe { IsWindowVisible(hwnd) } == 0 || !unsafe { GetWindow(hwnd, GW_OWNER) }.is_null() {
            return 1;
        }
        let (pid, _) = process(hwnd);
        if pid != 0 && pid != std::process::id() {
            let label = title(hwnd);
            if !label.is_empty() && let Some(path) = image(pid) {
                // EnumWindows calls synchronously, with exclusive access to list.
                let list = unsafe { &mut *(data as *mut List) };
                list.add(pid, label, path);
                return i32::from(list.items.len() < 60);
            }
        }
        1
    }
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut list = List::default();
        unsafe { EnumWindows(Some(add), std::ptr::from_mut(&mut list) as isize); }
        let _ = tx.send(list.finish());
        ctx.request_repaint();
    });
    rx
}

#[cfg(test)]
#[test]
fn application_menu_is_title_sorted_and_deduplicates_visible_paths() {
    let mut list = List::default();
    for (title, path) in [("", "Hidden.exe"), ("Zombie", "Игра.exe"), ("Other", "игра.EXE"), ("alpha", "A.exe")] {
        list.add(1, title.into(), path.into());
    }
    let names: Vec<_> = list.finish().into_iter().map(|w| w.title).collect();
    assert_eq!(names, ["alpha", "Zombie"]);
}
