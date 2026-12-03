use crate::ui_scene::{Layout, Motion, OPTIONS, Rect, scale};
use crate::windows_messages::{DispatchMessageW, Message, PeekMessageW, TranslateMessage};
use crate::windows_ui_surface::{
    BitBlt, DeleteObject, GdiFlush, GetPixel, IntersectClipRect, RestoreDC, SaveDC, SelectObject,
    SetPixelV, Surface,
};
use std::ffi::c_void;
use std::io::{self, Write};
use std::mem;
use std::ptr::{null, null_mut};
use std::time::Instant;

type Handle = *mut c_void;
const WINDOW_STYLE: u32 = 0x00cf0000;
const USER_DATA: i32 = -21;
const WM_SIZE: u32 = 0x0005;
const WM_PAINT: u32 = 0x000f;
const WM_QUIT: u32 = 0x0012;
const WM_NCCREATE: u32 = 0x0081;
const WM_DESTROY: u32 = 0x0002;
const WM_DPICHANGED: u32 = 0x02e0;
const WM_GETMINMAXINFO: u32 = 0x0024;
const WM_MOUSEWHEEL: u32 = 0x020a;
const WM_KEYDOWN: u32 = 0x0100;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_CAPTURECHANGED: u32 = 0x0215;
const WM_CANCELMODE: u32 = 0x001f;

#[repr(C)]
struct WindowClass {
    style: u32,
    proc: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: *const u16,
    name: *const u16,
}

#[derive(Default)]
#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct MinMaxInfo {
    reserved: Point,
    max_size: Point,
    max_pos: Point,
    min_track: Point,
    max_track: Point,
}

#[repr(C)]
struct Paint {
    dc: Handle,
    erase: i32,
    area: Rect,
    restore: i32,
    update: i32,
    reserved: [u8; 32],
}

#[repr(C)]
#[derive(Default)]
struct FileTime {
    low: u32,
    high: u32,
}

impl FileTime {
    fn ticks(&self) -> u64 {
        u64::from(self.low) | (u64::from(self.high) << 32)
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn GetProcAddress(module: Handle, name: *const u8) -> *mut c_void;
    fn CreateWaitableTimerExW(
        attributes: Handle,
        name: *const u16,
        flags: u32,
        access: u32,
    ) -> Handle;
    fn SetWaitableTimer(
        timer: Handle,
        due: *const i64,
        period: i32,
        completion: Handle,
        argument: Handle,
        resume: i32,
    ) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
    fn GetCurrentProcess() -> Handle;
    fn GetProcessTimes(
        process: Handle,
        create: *mut FileTime,
        exit: *mut FileTime,
        kernel: *mut FileTime,
        user: *mut FileTime,
    ) -> i32;
    fn GetSystemTimePreciseAsFileTime(time: *mut FileTime);
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn LoadCursorW(instance: Handle, name: *const u16) -> Handle;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        params: *mut c_void,
    ) -> Handle;
    fn DestroyWindow(window: Handle) -> i32;
    fn ShowWindow(window: Handle, how: i32) -> i32;
    fn DefWindowProcW(window: Handle, msg: u32, w: usize, l: isize) -> isize;
    fn PostQuitMessage(code: i32);
    fn MsgWaitForMultipleObjectsEx(
        count: u32,
        handles: *const Handle,
        timeout: u32,
        mask: u32,
        flags: u32,
    ) -> u32;
    fn GetWindowLongPtrW(window: Handle, index: i32) -> isize;
    fn SetWindowLongPtrW(window: Handle, index: i32, value: isize) -> isize;
    fn GetDpiForWindow(window: Handle) -> u32;
    fn GetKeyState(key: i32) -> i16;
    fn GetClientRect(window: Handle, rect: *mut Rect) -> i32;
    fn SetWindowPos(
        window: Handle,
        after: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
    fn SetCapture(window: Handle) -> Handle;
    fn ReleaseCapture() -> i32;
    fn InvalidateRect(window: Handle, area: *const Rect, erase: i32) -> i32;
    fn BeginPaint(window: Handle, paint: *mut Paint) -> Handle;
    fn EndPaint(window: Handle, paint: *const Paint) -> i32;
    fn GetDC(window: Handle) -> Handle;
    fn ReleaseDC(window: Handle, dc: Handle) -> i32;
    fn FillRect(dc: Handle, rect: *const Rect, brush: Handle) -> i32;
    fn DrawTextW(dc: Handle, text: *const u16, count: i32, rect: *mut Rect, format: u32) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateSolidBrush(color: u32) -> Handle;
    fn SetBkMode(dc: Handle, mode: i32) -> i32;
    fn SetTextColor(dc: Handle, color: u32) -> u32;
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        output: u32,
        clip: u32,
        quality: u32,
        pitch: u32,
        face: *const u16,
    ) -> Handle;
    fn GetDeviceCaps(dc: Handle, index: i32) -> i32;
}

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | g << 8 | b << 16
}
const BG: u32 = rgb(24, 25, 28);
const PANEL: u32 = rgb(34, 36, 41);
const KEY: u32 = rgb(43, 46, 52);
const ALT_ROW: u32 = rgb(38, 40, 45);
const EDGE: u32 = rgb(54, 59, 67);
const ACCENT: u32 = rgb(91, 166, 255);
const TEXT: u32 = rgb(228, 230, 235);
const MUTED: u32 = rgb(164, 170, 182);
const COLORS: [u32; 6] = [BG, PANEL, KEY, ALT_ROW, EDGE, ACCENT];

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

struct Palette([Handle; COLORS.len()]);
impl Palette {
    fn create() -> Self {
        Self(COLORS.map(|color| unsafe { CreateSolidBrush(color) }))
    }
    fn fill(&self, dc: Handle, rect: Rect, index: usize) {
        if rect.width() != 0 && rect.height() != 0 {
            unsafe {
                FillRect(dc, &rect, self.0[index]);
            }
        }
    }
}
impl Drop for Palette {
    fn drop(&mut self) {
        for brush in self.0 {
            if !brush.is_null() {
                unsafe {
                    DeleteObject(brush);
                }
            }
        }
    }
}

const SETTINGS: [&str; OPTIONS] = [
    "Block bound keys",
    "Allow Alt+Tab",
    "Snappy joystick",
    "Last key priority",
    "Invert left stick X",
    "Invert left stick Y",
    "Invert right stick X",
    "Invert right stick Y",
    "Swap triggers",
    "Automatic keyboard layout",
    "Automatic profiles",
    "Show raw travel",
    "Show keyboard labels",
    "Show binding badges",
    "Use key overrides",
    "Mirror curve",
    "Enable logging",
    "Minimize to tray",
    "Start with Windows",
    "Enable Input Overlay",
    "Start overlay with HallJoy",
    "Overlay raw depth",
    "Overlay smoothing",
    "Overlay glass",
    "Overlay bloom",
    "Overlay edge sweep",
    "Overlay micro-scale",
    "Overlay label contrast",
];

const KEY_ROWS: [&[&str]; 5] = [
    &[
        "Esc", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "+", "Back",
    ],
    &[
        "Tab", "Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P", "[", "]",
    ],
    &[
        "Caps", "A", "S", "D", "F", "G", "H", "J", "K", "L", ";", "'", "Enter",
    ],
    &[
        "Shift", "Z", "X", "C", "V", "B", "N", "M", ",", ".", "/", "Shift",
    ],
    &["Ctrl", "Win", "Alt", "Space", "Alt", "Fn", "Ctrl"],
];

struct View {
    letters: [Vec<Vec<u16>>; KEY_ROWS.len()],
    labels: [Vec<u16>; OPTIONS],
    heading: Vec<u16>,
    section: Vec<u16>,
    palette: Palette,
    font: Handle,
    title_font: Handle,
    dpi: u32,
    size: [i32; 2],
    surface: Option<Surface>,
    motion: Motion,
    options: u32,
    selected: Option<usize>,
    thumb_grab: Option<i32>,
    clock: Instant,
    next_frame: u64,
    period_ms: u64,
}

impl View {
    fn new() -> Self {
        Self {
            letters: KEY_ROWS.map(|row| row.iter().map(|text| wide(text)).collect()),
            labels: SETTINGS.map(wide),
            heading: wide("Configuration"),
            section: wide("Input and display"),
            palette: Palette::create(),
            font: null_mut(),
            title_font: null_mut(),
            dpi: 96,
            size: [0; 2],
            surface: None,
            motion: Motion::default(),
            options: 1 << 9,
            selected: None,
            thumb_grab: None,
            clock: Instant::now(),
            next_frame: 0,
            period_ms: 8,
        }
    }

    fn now(&self) -> u64 {
        self.clock.elapsed().as_millis() as u64
    }

    fn layout(&self) -> Layout {
        Layout::new(self.size[0], self.size[1], self.dpi)
    }

    fn init_fonts(&mut self, dpi: u32) {
        let face = wide("Segoe UI");
        let make = |height, weight| unsafe {
            CreateFontW(
                -scale(dpi, height),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                face.as_ptr(),
            )
        };
        let regular = make(14, 400);
        let title = make(20, 600);
        if regular.is_null() || title.is_null() {
            for font in [regular, title] {
                if !font.is_null() {
                    unsafe {
                        DeleteObject(font);
                    }
                }
            }
            return;
        }
        self.free_fonts();
        self.font = regular;
        self.title_font = title;
        self.dpi = dpi;
        self.motion.clamp(self.layout().max_scroll());
    }

    fn free_fonts(&self) {
        for font in [self.font, self.title_font] {
            if !font.is_null() {
                unsafe {
                    DeleteObject(font);
                }
            }
        }
    }

    fn size_changed(&mut self, width: i32, height: i32) {
        self.size = [width, height];
        self.motion.clamp(self.layout().max_scroll());
    }

    fn dirty_scroll(&self, window: Handle) {
        let plan = self.layout();
        let region = Rect::new(
            plan.viewport.left,
            plan.viewport.top,
            plan.track.right,
            plan.viewport.bottom,
        );
        if region.height() != 0 {
            unsafe {
                InvalidateRect(window, &region, 0);
            }
        }
    }

    fn text(&self, dc: Handle, label: &[u16], mut rect: Rect, color: u32, center: bool) {
        if rect.width() == 0 || rect.height() == 0 {
            return;
        }
        const SINGLE_LINE: u32 = 0x20 | 0x04 | 0x0800 | 0x8000;
        unsafe {
            SetTextColor(dc, color);
            DrawTextW(
                dc,
                label.as_ptr(),
                label.len().saturating_sub(1) as i32,
                &mut rect,
                SINGLE_LINE | u32::from(center),
            );
        }
    }

    fn draw_scene(&self, dc: Handle, damage: Rect, layout: &Layout) {
        let off = self.motion.offset();
        let dpi = |px| scale(self.dpi, px);
        self.palette.fill(dc, damage, 0);
        unsafe {
            SetBkMode(dc, 1);
            if !self.title_font.is_null() {
                SelectObject(dc, self.title_font);
            }
        }
        if damage.top < layout.keyboard.top {
            self.text(
                dc,
                &self.heading,
                Rect::new(
                    layout.keyboard.left,
                    0,
                    layout.keyboard.right,
                    layout.keyboard.top,
                ),
                TEXT,
                false,
            );
        }
        if !self.font.is_null() {
            unsafe {
                SelectObject(dc, self.font);
            }
        }

        if layout.keyboard.intersect(damage).height() > 0 {
            self.palette.fill(dc, layout.keyboard, 1);
            let area = layout.keyboard;
            let gap = dpi(4);
            for (row_index, row) in self.letters.iter().enumerate() {
                let top = area.top + area.height() * row_index as i32 / 5;
                let bottom = area.top + area.height() * (row_index + 1) as i32 / 5;
                let weight = |index: usize| if row_index == 4 && index == 3 { 5 } else { 1 };
                let units: i32 = (0..row.len()).map(weight).sum();
                let mut pos = 0;
                for (col, label) in row.iter().enumerate() {
                    let left = area.left + area.width() * pos / units;
                    pos += weight(col);
                    let right = area.left + area.width() * pos / units;
                    let button = Rect::new(left + gap, top + gap, right - gap, bottom - gap);
                    self.palette.fill(dc, button, 2);
                    self.text(dc, label, button, TEXT, true);
                }
            }
        }

        let section = Rect::new(
            layout.viewport.left,
            layout.keyboard.bottom,
            layout.viewport.right,
            layout.viewport.top,
        );
        if section.intersect(damage).height() > 0 {
            self.text(dc, &self.section, section, MUTED, false);
        }

        let visible = layout.viewport.intersect(damage);
        if visible.width() > 0 && visible.height() > 0 {
            let saved = unsafe { SaveDC(dc) };
            if saved != 0 {
                unsafe {
                    IntersectClipRect(dc, visible.left, visible.top, visible.right, visible.bottom);
                }
                for index in layout.visible_rows(off) {
                    let rect = layout.row_rect(index, off);
                    if rect.intersect(visible).height() == 0 {
                        continue;
                    }
                    self.palette
                        .fill(dc, rect, if index % 2 == 0 { 1 } else { 3 });
                    self.palette.fill(
                        dc,
                        Rect::new(rect.left, rect.bottom - 1, rect.right, rect.bottom),
                        4,
                    );
                    if self.selected == Some(index) {
                        self.palette.fill(
                            dc,
                            Rect::new(rect.left, rect.top, rect.left + dpi(2), rect.bottom),
                            5,
                        );
                    }
                    let right = rect.right - dpi(14);
                    let center = rect.top + layout.row / 2;
                    let on = self.options & (1 << index) != 0;
                    self.palette.fill(
                        dc,
                        Rect::new(right - dpi(28), center - dpi(7), right, center + dpi(7)),
                        if on { 5 } else { 4 },
                    );
                    let knob = if on { right - dpi(12) } else { right - dpi(26) };
                    self.palette.fill(
                        dc,
                        Rect::new(knob, center - dpi(5), knob + dpi(10), center + dpi(5)),
                        if on { 1 } else { 3 },
                    );
                    self.text(
                        dc,
                        &self.labels[index],
                        Rect::new(rect.left + dpi(14), rect.top, right - dpi(38), rect.bottom),
                        TEXT,
                        false,
                    );
                }
                unsafe {
                    RestoreDC(dc, saved);
                }
            }
        }
        if layout.max_scroll() > 0 {
            self.palette.fill(dc, layout.track, 1);
            self.palette.fill(dc, layout.thumb(off), 4);
        }
    }

    fn frame(&mut self, reference: Handle, target: Handle, area: Rect) -> bool {
        let layout = self.layout();
        let damage = area.intersect(layout.client);
        if damage.width() == 0 || damage.height() == 0 {
            return true;
        }
        let surface = self
            .surface
            .get_or_insert_with(|| Surface::create(reference));
        if !surface.ensure(self.size) {
            return false;
        }
        let dc = surface.dc;
        let saved = unsafe { SaveDC(dc) };
        if saved == 0 {
            return false;
        }
        unsafe {
            IntersectClipRect(dc, damage.left, damage.top, damage.right, damage.bottom);
        }
        self.draw_scene(dc, damage, &layout);
        unsafe {
            RestoreDC(dc, saved);
        }
        target.is_null()
            || unsafe {
                BitBlt(
                    target,
                    damage.left,
                    damage.top,
                    damage.width(),
                    damage.height(),
                    dc,
                    damage.left,
                    damage.top,
                    0x00cc0020,
                ) != 0
            }
    }

    fn pointer(&mut self, x: i32, y: i32) -> bool {
        let layout = self.layout();
        if layout.track.contains(x, y) && layout.max_scroll() > 0 {
            let thumb = layout.thumb(self.motion.offset());
            self.thumb_grab = Some(if thumb.contains(x, y) {
                y - thumb.top
            } else {
                thumb.height() / 2
            });
            self.drag(y);
            return true;
        }
        if layout.viewport.contains(x, y) {
            let index = ((y - layout.viewport.top + self.motion.offset()) / layout.row) as usize;
            if index < OPTIONS {
                self.selected = Some(index);
                self.options ^= 1 << index;
            }
        }
        false
    }

    fn drag(&mut self, y: i32) {
        let Some(grab) = self.thumb_grab else {
            return;
        };
        let layout = self.layout();
        let span = layout.track.height() - layout.thumb(self.motion.offset()).height();
        if span > 0 {
            let position = (y - layout.track.top - grab).clamp(0, span);
            self.motion.jump(
                (i64::from(position) * i64::from(layout.max_scroll()) / i64::from(span)) as i32,
                layout.max_scroll(),
            );
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.free_fonts();
    }
}

fn xy(param: isize) -> (i32, i32) {
    (param as i16 as i32, (param >> 16) as i16 as i32)
}

unsafe extern "system" fn window_proc(window: Handle, message: u32, w: usize, l: isize) -> isize {
    unsafe {
        if message == WM_NCCREATE {
            // CREATESTRUCTW begins with lpCreateParams.
            SetWindowLongPtrW(window, USER_DATA, *(l as *const isize));
            return DefWindowProcW(window, message, w, l);
        }
        if message == 0x0014 {
            return 1;
        } // The compositor covers every dirty pixel.
        let state = GetWindowLongPtrW(window, USER_DATA) as *mut View;
        if state.is_null() {
            return DefWindowProcW(window, message, w, l);
        }
        match message {
            WM_DESTROY => {
                PostQuitMessage(0);
            }
            WM_DPICHANGED => {
                (*state).init_fonts(w as u16 as u32);
                let r = *(l as *const Rect);
                SetWindowPos(
                    window,
                    null_mut(),
                    r.left,
                    r.top,
                    r.width(),
                    r.height(),
                    0x14,
                );
                InvalidateRect(window, null(), 0);
            }
            WM_GETMINMAXINFO => {
                let info = &mut *(l as *mut MinMaxInfo);
                info.min_track = Point {
                    x: scale((*state).dpi, 450),
                    y: scale((*state).dpi, 372),
                };
            }
            WM_SIZE => {
                let mut rect = Rect::default();
                if w != 1 && GetClientRect(window, &mut rect) != 0 {
                    (*state).size_changed(rect.width(), rect.height());
                    InvalidateRect(window, null(), 0);
                }
            }
            WM_PAINT => {
                let mut paint: Paint = mem::zeroed();
                let target = BeginPaint(window, &mut paint);
                if !target.is_null() && !(*state).frame(target, target, paint.area) {
                    // Low-memory fallback still covers damage and preserves controls.
                    let saved = SaveDC(target);
                    if saved != 0 {
                        let layout = (*state).layout();
                        (*state).draw_scene(target, paint.area.intersect(layout.client), &layout);
                        RestoreDC(target, saved);
                    }
                }
                EndPaint(window, &paint);
            }
            WM_MOUSEWHEEL | WM_KEYDOWN => {
                let view = &mut *state;
                let layout = view.layout();
                let max = layout.max_scroll();
                let now = view.now();
                if message == WM_MOUSEWHEEL {
                    view.motion
                        .wheel((w >> 16) as i16 as i32, layout.row, max, now);
                } else if w == 0x09 {
                    let backwards = GetKeyState(0x10) < 0;
                    let previous = view
                        .selected
                        .unwrap_or(if backwards { 0 } else { OPTIONS - 1 });
                    let step = if backwards { OPTIONS - 1 } else { 1 };
                    let selected = (previous + step) % OPTIONS;
                    view.selected = Some(selected);
                    let top = selected as i32 * layout.row;
                    let relative = top - view.motion.offset();
                    if relative < 0 {
                        view.motion.move_by(relative, max, now);
                    } else if relative + layout.row > layout.viewport.height() {
                        view.motion.move_by(
                            relative + layout.row - layout.viewport.height(),
                            max,
                            now,
                        );
                    }
                    view.dirty_scroll(window);
                } else if w == 0x20 {
                    if let Some(selected) = view.selected {
                        view.options ^= 1 << selected;
                        view.dirty_scroll(window);
                    }
                } else {
                    let delta = match w {
                        0x26 => -layout.row,
                        0x28 => layout.row,
                        0x21 => -layout.viewport.height(),
                        0x22 => layout.viewport.height(),
                        0x24 => -max,
                        0x23 => max,
                        _ => return DefWindowProcW(window, message, w, l),
                    };
                    view.motion.move_by(delta, max, now);
                }
                view.next_frame = now;
            }
            WM_LBUTTONDOWN => {
                let (x, y) = xy(l);
                if (*state).pointer(x, y) {
                    SetCapture(window);
                }
                (*state).dirty_scroll(window);
            }
            WM_MOUSEMOVE => {
                if (*state).thumb_grab.is_some() {
                    (*state).drag(xy(l).1);
                    (*state).dirty_scroll(window);
                }
            }
            WM_LBUTTONUP => {
                if (*state).thumb_grab.take().is_some() {
                    ReleaseCapture();
                }
            }
            WM_CANCELMODE => {
                if (*state).thumb_grab.take().is_some() {
                    ReleaseCapture();
                }
            }
            WM_CAPTURECHANGED => {
                (*state).thumb_grab = None;
            }
            _ => return DefWindowProcW(window, message, w, l),
        }
        0
    }
}

fn process_elapsed_us() -> Option<u64> {
    let (mut created, mut exit, mut kernel, mut user, mut now) = (
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
    );
    unsafe {
        if GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exit,
            &mut kernel,
            &mut user,
        ) == 0
        {
            return None;
        }
        GetSystemTimePreciseAsFileTime(&mut now);
    }
    Some(now.ticks().saturating_sub(created.ticks()) / 10)
}

fn stdout(message: &str) {
    let _ = io::stdout().write_all(message.as_bytes());
}

fn p95(samples: &mut [u128]) -> u128 {
    samples.sort_unstable();
    samples[(samples.len() * 95).div_ceil(100) - 1]
}

fn verify(view: &mut View, window: Handle) -> bool {
    let dc = unsafe { GetDC(window) };
    if dc.is_null() {
        return false;
    }
    let passed = verify_render(view, dc);
    unsafe {
        ReleaseDC(window, dc);
    }
    passed
}

fn verify_render(view: &mut View, reference: Handle) -> bool {
    let entered = view.clock;
    view.size_changed(820, 620);
    let initial = view.layout().client;
    if !view.frame(reference, null_mut(), initial) || unsafe { GdiFlush() } == 0 {
        return false;
    }
    let first = entered.elapsed().as_micros();
    let process_first = process_elapsed_us().unwrap_or_default();
    let layout = view.layout();
    let source = view
        .surface
        .as_ref()
        .map(|surface| surface.dc)
        .unwrap_or_default();
    // Sentinel outside the dirty viewport must survive a scroll paint. The
    // newly exposed viewport strip must be repainted, including the last row.
    let bg = unsafe { GetPixel(source, 1, 1) };
    let sentinel = rgb(22, 111, 77);
    let scroll = Rect::new(
        layout.viewport.left,
        layout.viewport.top,
        layout.track.right,
        layout.viewport.bottom,
    );
    let px = layout.viewport.left + 5;
    let py = layout.viewport.bottom - 2;
    unsafe {
        SetPixelV(source, 1, 1, sentinel);
        SetPixelV(source, px, py, sentinel);
    }
    let max = layout.max_scroll();
    view.motion.jump(max, max);
    if !view.frame(reference, null_mut(), scroll) || unsafe { GdiFlush() } == 0 {
        return false;
    }
    if bg != BG
        || unsafe { GetPixel(source, 1, 1) } != sentinel
        || unsafe { GetPixel(source, px, py) } == sentinel
    {
        return false;
    }

    let mut target = Surface::create(reference);
    if !target.ensure([980, 645]) {
        return false;
    }
    let previous_allocations = view.surface.as_ref().unwrap().allocations;
    let mut scrolling_us = [0; 120];
    for (index, sample) in scrolling_us.iter_mut().enumerate() {
        view.motion.jump(index as i32 * max / 119, max);
        let begin = Instant::now();
        if !view.frame(reference, target.dc, scroll) || unsafe { GdiFlush() } == 0 {
            return false;
        }
        *sample = begin.elapsed().as_micros();
    }
    if view.surface.as_ref().unwrap().allocations != previous_allocations {
        return false;
    }
    let mut resizing_us = [0; 120];
    for (index, sample) in resizing_us.iter_mut().enumerate() {
        let begin = Instant::now();
        view.size_changed(820 + index as i32, 620 + (index as i32 % 24));
        if !view.frame(reference, target.dc, view.layout().client) || unsafe { GdiFlush() } == 0 {
            return false;
        }
        *sample = begin.elapsed().as_micros();
    }
    // A one-pixel resize sequence ordinarily crosses one boundary per
    // dimension. Capacity must not churn as the window shrinks again.
    let new_allocations = view.surface.as_ref().unwrap().allocations - previous_allocations;
    if new_allocations > 3 || unsafe { GetPixel(target.dc, 938, 620) } != BG {
        return false;
    }
    stdout(&format!(
        "RUST_UI=PASS first_offscreen_us={first} process_to_offscreen_us={process_first} scroll_p95_us={} resize_p95_us={} resize_allocations={new_allocations} frames=240\n",
        p95(&mut scrolling_us),
        p95(&mut resizing_us),
    ));
    true
}

struct FrameTimer(Handle);

impl FrameTimer {
    fn new() -> Self {
        const HIGH_RESOLUTION: u32 = 2;
        const SYNCHRONIZE_AND_MODIFY: u32 = 0x0010_0002;
        Self(unsafe {
            CreateWaitableTimerExW(null_mut(), null(), HIGH_RESOLUTION, SYNCHRONIZE_AND_MODIFY)
        })
    }

    fn wait(&self, ms: u32) -> bool {
        const QS_ALLINPUT: u32 = 0x04ff;
        const MWMO_INPUTAVAILABLE: u32 = 4;
        let due = -i64::from(ms) * 10_000;
        let use_timer = ms != 0
            && ms != u32::MAX
            && !self.0.is_null()
            && unsafe { SetWaitableTimer(self.0, &due, 0, null_mut(), null_mut(), 0) != 0 };
        let (count, handles, timeout) = if use_timer {
            (1, &raw const self.0, u32::MAX)
        } else {
            (0, null(), ms)
        };
        unsafe {
            MsgWaitForMultipleObjectsEx(count, handles, timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
                != u32::MAX
        }
    }
}

impl Drop for FrameTimer {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

fn enable_dpi_awareness() {
    type SetContext = unsafe extern "system" fn(Handle) -> i32;
    unsafe {
        let user32 = GetModuleHandleW(wide("user32.dll").as_ptr());
        let addr = GetProcAddress(user32, c"SetProcessDpiAwarenessContext".as_ptr().cast());
        if !addr.is_null() {
            let set_context = mem::transmute::<*mut c_void, SetContext>(addr);
            set_context(-4isize as Handle); // Per-monitor v2, if supported.
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_rust_ui_run_v1(verify_only: u32) -> i32 {
    enable_dpi_awareness();
    let mut view = View::new();
    let class_name = wide("HallJoyRustPreview");
    let title = wide("HallJoy — Rust preview");
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = WindowClass {
            style: 0,
            proc: window_proc,
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: null_mut(),
            cursor: LoadCursorW(null_mut(), 32512 as *const u16),
            background: null_mut(),
            menu: null(),
            name: class_name.as_ptr(),
        };
        if RegisterClassW(&class) == 0 {
            return 61;
        }
        let window = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WINDOW_STYLE,
            i32::MIN,
            i32::MIN,
            854,
            665,
            null_mut(),
            null_mut(),
            instance,
            (&raw mut view).cast(),
        );
        if window.is_null() {
            return 62;
        }
        let dpi = GetDpiForWindow(window).max(96);
        view.init_fonts(dpi);
        if verify_only != 0 {
            let pass = verify(&mut view, window);
            DestroyWindow(window);
            return if pass { 0 } else { 63 };
        }

        let dc = GetDC(window);
        if !dc.is_null() {
            let hz = GetDeviceCaps(dc, 116);
            if (30..=360).contains(&hz) {
                view.period_ms = 1000 / hz as u64;
            }
            ReleaseDC(window, dc);
        }
        let mut client = Rect::default();
        if GetClientRect(window, &mut client) != 0 {
            view.size_changed(client.width(), client.height());
        }
        let timer = FrameTimer::new();
        ShowWindow(window, 1);
        let mut message: Message = mem::zeroed();
        loop {
            let now = view.now();
            if view.motion.animating() && now >= view.next_frame {
                if view.motion.advance(now) {
                    view.dirty_scroll(window);
                }
                view.next_frame = now + view.period_ms;
            }
            for _ in 0..64 {
                if PeekMessageW(&mut message, null_mut(), 0, 0, 1) == 0 {
                    break;
                }
                if message.message == WM_QUIT {
                    return message.wparam as i32;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            let wait = if view.motion.animating() {
                view.next_frame.saturating_sub(view.now()) as u32
            } else {
                u32::MAX
            };
            if !timer.wait(wait) {
                DestroyWindow(window);
                return 64;
            }
        }
    }
}
