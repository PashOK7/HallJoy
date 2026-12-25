//! Non-activating profile notice. Created and destroyed by the tray thread.
use halljoy_mapping::ui_palette::{self as palette, colorref};
use std::ptr;
use windows_sys::{core::w, Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
}};

pub(super) struct Popup(HWND);
thread_local! {
    static TEXT: std::cell::RefCell<Vec<u16>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn scale(n: i32, dpi: u32) -> i32 { (n * dpi as i32 + 48) / 96 }

fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let mut r = RECT::default();
    unsafe {
        let dc = BeginPaint(hwnd, &mut ps);
        if !dc.is_null() && GetClientRect(hwnd, &mut r) != 0 {
            let dpi = GetDpiForWindow(hwnd).max(96);
            let brush = GetStockObject(DC_BRUSH);
            SetDCBrushColor(dc, colorref(palette::ACCENT));
            FillRect(dc, &r, brush);
            InflateRect(&mut r, -1, -1);
            SetDCBrushColor(dc, colorref(palette::PANEL));
            FillRect(dc, &r, brush);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, colorref(palette::TEXT));
            let font = CreateFontW(-scale(14, dpi), 0, 0, 0, FW_NORMAL as i32, 0, 0, 0,
                DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, w!("Segoe UI"));
            let old = if font.is_null() { ptr::null_mut() } else { SelectObject(dc, font) };
            InflateRect(&mut r, -scale(14, dpi), 0);
            TEXT.with_borrow(|value| {
                DrawTextW(dc, value.as_ptr(), value.len() as i32, &mut r,
                    DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS | DT_NOPREFIX);
            });
            if !old.is_null() { SelectObject(dc, old); }
            if !font.is_null() { DeleteObject(font); }
        }
        EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn window(hwnd: HWND, message: u32, wp: usize, lp: isize) -> isize {
    match message {
        WM_PAINT => { paint(hwnd); 0 }
        WM_NCHITTEST => HTTRANSPARENT as isize,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_TIMER if wp == 1 => {
            unsafe { KillTimer(hwnd, 1); ShowWindow(hwnd, SW_HIDE); }
            TEXT.with_borrow_mut(Vec::clear);
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wp, lp) },
    }
}

impl Popup {
    pub(super) fn new() -> Self { Self(ptr::null_mut()) }

    pub(super) fn show(&mut self, message: &str) {
        unsafe {
            if self.0.is_null() {
                let class = w!("HallJoy.Rust.ProfileNotice");
                let instance = GetModuleHandleW(ptr::null());
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(window), hInstance: instance, lpszClassName: class,
                    ..Default::default()
                };
                RegisterClassW(&wc);
                self.0 = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                    class, w!(""), WS_POPUP, 0, 0, 0, 0, ptr::null_mut(), ptr::null_mut(), instance, ptr::null());
                if self.0.is_null() { return; }
            }
            let target = GetForegroundWindow();
            let monitor = MonitorFromWindow(target, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(monitor, &mut mi) == 0 { return; }
            let dpi = GetDpiForWindow(target).max(96);
            let [w, h, m] = [280, 40, 16].map(|n| scale(n, dpi));
            TEXT.with_borrow_mut(|text| {
                text.clear();
                text.extend(message.encode_utf16());
            });
            if SetTimer(self.0, 1, 1800, None) == 0 { return; }
            SetWindowPos(self.0, HWND_TOPMOST, mi.rcWork.right - w - m, mi.rcWork.bottom - h - m, w, h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW);
            InvalidateRect(self.0, ptr::null(), 0);
        }
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        if !self.0.is_null() { unsafe { DestroyWindow(self.0); } }
    }
}
