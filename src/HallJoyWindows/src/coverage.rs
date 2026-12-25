//! Windows may keep delivering paint requests behind a full-screen window.
//! Only omit a complete root scene when an opaque foreign client covers the
//! entire monitor and the whole HallJoy client. Never throttle the input engine.
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::{
        Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
        Gdi::{ClientToScreen, GetMonitorInfoW, GetWindowRgnBox, MonitorFromWindow,
            MONITORINFO, MONITOR_DEFAULTTONULL},
    },
    UI::WindowsAndMessaging::*,
};

#[derive(Default)]
pub(super) struct Coverage {
    checked: Option<Instant>,
    covered: bool,
}

impl Coverage {
    pub(super) fn invalidate(&mut self) { self.checked = None; }

    pub(super) fn sample(&mut self, root: HWND, eligible: bool) -> bool {
        self.sample_with(Instant::now(), eligible, || obscured(root))
    }

    fn sample_with(&mut self, now: Instant, eligible: bool, check: impl FnOnce() -> bool) -> bool {
        if !eligible {
            *self = Self::default();
        } else if self.checked.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(100)) {
            self.covered = check();
            self.checked = Some(now);
        }
        self.covered
    }
}

fn contains(outer: RECT, inner: RECT) -> bool {
    inner.left < inner.right && inner.top < inner.bottom
        && outer.left <= inner.left && outer.top <= inner.top
        && outer.right >= inner.right && outer.bottom >= inner.bottom
}

fn eligible_style(style: u32) -> bool {
    style & (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW) == 0
}

fn bounds(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    let mut p = POINT::default();
    // Both calls use the UI thread's per-monitor pixel coordinates.
    if unsafe { GetClientRect(hwnd, &mut r) } == 0
        || unsafe { ClientToScreen(hwnd, &mut p) } == 0
    { return None; }
    Some(RECT { left: p.x, top: p.y, right: p.x.checked_add(r.right)?, bottom: p.y.checked_add(r.bottom)? })
}

fn obscured(root: HWND) -> bool {
    if root.is_null() { return false; }
    // SAFETY: HWNDs are borrowed for non-mutating queries only. Never send
    // synchronous window messages into a game. Uncertain geometry draws.
    unsafe {
        let front = GetForegroundWindow();
        let mut pid = 0;
        if front.is_null() || front == root || GetWindowThreadProcessId(front, &mut pid) == 0
            || pid == 0 || pid == std::process::id() || IsWindowVisible(front) == 0 || IsIconic(front) != 0
            || !eligible_style(GetWindowLongPtrW(front, GWL_EXSTYLE) as u32)
            || GetWindowLongPtrW(root, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
        { return false; }
        let Some(client) = bounds(root) else { return false };
        let Some(outer) = bounds(front) else { return false };
        if !contains(outer, client) { return false; }
        let monitor = MonitorFromWindow(front, MONITOR_DEFAULTTONULL);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0
            || !contains(outer, info.rcMonitor) || !contains(info.rcMonitor, client)
        { return false; }
        let mut region = RECT::default();
        let mut cloaked = 0u32;
        if GetWindowRgnBox(front, &mut region) != 0
            || DwmGetWindowAttribute(front, DWMWA_CLOAKED as u32,
                (&raw mut cloaked).cast(), size_of::<u32>() as u32) < 0 || cloaked != 0
        { return false; }
        // The shell desktop can be foreground while it is actually below
        // our window. Bound the walk if windows change order mid-query.
        let mut cursor = root;
        for _ in 0..96 {
            cursor = GetWindow(cursor, GW_HWNDPREV);
            if cursor.is_null() { break; }
            if cursor == front { return GetForegroundWindow() == front; }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_screen_requires_the_entire_client_and_an_opaque_cover() {
        let screen = RECT { left: 0, top: 0, right: 2560, bottom: 1080 };
        let client = RECT { left: 534, top: 77, right: 1614, bottom: 1020 };
        assert!(contains(screen, client) && contains(screen, screen));
        assert!(!contains(screen, RECT { left: -1, ..client }));
        assert!(!contains(screen, RECT { bottom: 1081, ..client }));
        assert!(!contains(RECT { bottom: 1040, ..screen }, screen));
        assert!(!contains(screen, RECT::default()));
        assert!(contains(RECT { left: -1920, right: 0, ..screen },
            RECT { left: -1919, right: -1, ..client }));
        assert!(eligible_style(WS_EX_APPWINDOW));
        for style in [WS_EX_LAYERED, WS_EX_TRANSPARENT, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW] {
            assert!(!eligible_style(style | WS_EX_APPWINDOW));
        }
    }

    #[test]
    fn a_focus_or_geometry_change_never_waits_for_the_slow_probe() {
        let mut cover = Coverage::default();
        let now = Instant::now();
        assert!(cover.sample_with(now, true, || true));
        assert!(cover.sample_with(now + Duration::from_millis(1), true, || panic!()));
        cover.invalidate();
        assert!(!cover.sample_with(now + Duration::from_millis(2), true, || false));
        assert!(cover.sample_with(now + Duration::from_millis(120), true, || true));
        assert!(!cover.sample_with(now + Duration::from_millis(121), false, || panic!()));
        assert!(!cover.sample_with(now + Duration::from_millis(122), true, || false));
    }
}
