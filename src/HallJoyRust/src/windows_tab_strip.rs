use crate::ui_scene::Rect;
use crate::windows_ui_surface::SelectObject;
use std::ffi::c_void;
use std::ptr::null_mut;

type Handle = *mut c_void;
const TEXT_FORMAT: u32 = 0x0001 | 0x0004 | 0x0020 | 0x0800 | 0x8000;

#[repr(C)]
pub struct Item {
    bounds: Rect,
    title: [u16; 128],
}

#[repr(C)]
pub struct Frame {
    client: Rect,
    page: Rect,
    background: Handle,
    highlight: Handle,
    border: Handle,
    accent: Handle,
    font: Handle,
    text: u32,
    muted: u32,
    camera: f32,
    selected: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn FillRect(dc: Handle, rect: *const Rect, brush: Handle) -> i32;
    fn DrawTextW(dc: Handle, text: *const u16, count: i32, rect: *mut Rect, format: u32) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn Rectangle(dc: Handle, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn SetTextColor(dc: Handle, color: u32) -> u32;
    fn SetBkMode(dc: Handle, mode: i32) -> i32;
    fn GetStockObject(index: i32) -> Handle;
    fn MoveToEx(dc: Handle, x: i32, y: i32, old: Handle) -> i32;
    fn LineTo(dc: Handle, x: i32, y: i32) -> i32;
}

fn blend(from: u32, to: u32, amount: f32) -> u32 {
    let amount = amount.clamp(0.0, 1.0);
    let channel = |shift: u32| {
        let start = ((from >> shift) & 255) as i32;
        let end = ((to >> shift) & 255) as i32;
        ((start as f32 + (end - start) as f32 * amount + 0.5) as u32) << shift
    };
    channel(0) | channel(8) | channel(16)
}

fn pill(tabs: &[Item], position: f32) -> Option<Rect> {
    let index = position as usize;
    let a = tabs.get(index)?.bounds;
    let b = tabs.get(index + 1).unwrap_or(&tabs[index]).bounds;
    if a.width() == 0 || b.width() == 0 {
        return None;
    }
    let fraction = position - index as f32;
    if a.top != b.top {
        return Some(if fraction < 0.5 { a } else { b });
    }
    let lerp = |from: i32, to: i32| {
        let round = if from <= to { 0.5 } else { -0.5 };
        (from as f32 + (to - from) as f32 * fraction + round) as i32
    };
    Some(Rect::new(
        lerp(a.left, b.left),
        lerp(a.top, b.top),
        lerp(a.right, b.right),
        lerp(a.bottom, b.bottom),
    ))
}

fn fill(dc: Handle, rect: Rect, brush: Handle) {
    if rect.width() > 0 && rect.height() > 0 {
        unsafe { FillRect(dc, &rect, brush) };
    }
}

fn border(dc: Handle, rect: Rect) {
    unsafe { Rectangle(dc, rect.left, rect.top, rect.right, rect.bottom) };
}

// The host supplies tab bounds, localized labels and the original
// palette. The memory DC is clipped to the dirty region and restored by the compositor.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_tab_strip_draw_v1(
    dc: Handle,
    frame: &Frame,
    items: *const Item,
    count: u32,
) {
    let tabs = unsafe { std::slice::from_raw_parts(items, count as usize) };
    let client = frame.client;
    let page = frame.page;
    for rect in [
        Rect::new(client.left, client.top, client.right, page.top),
        Rect::new(client.left, page.top, page.left, page.bottom),
        Rect::new(page.right, page.top, client.right, page.bottom),
        Rect::new(client.left, page.bottom, client.right, client.bottom),
    ] {
        fill(dc, rect, frame.background);
    }

    let position = if frame.camera >= 0.0 {
        frame.camera
    } else {
        frame.selected.max(0) as f32
    }
    .min(tabs.len().saturating_sub(1) as f32);
    let highlight = (frame.selected >= 0)
        .then(|| pill(tabs, position))
        .flatten();

    for tab in tabs {
        fill(dc, tab.bounds, frame.background);
    }
    if let Some(rect) = highlight {
        fill(dc, rect, frame.highlight);
    }
    unsafe {
        SelectObject(dc, frame.font);
        SelectObject(dc, frame.border);
        SelectObject(dc, GetStockObject(5)); // HOLLOW_BRUSH
        SetBkMode(dc, 1); // TRANSPARENT
    }

    for (index, tab) in tabs.iter().enumerate() {
        let mut rect = tab.bounds;
        if rect.width() == 0 || rect.height() == 0 {
            continue;
        }
        border(dc, rect);
        let distance = (index as f32 - position).abs();
        unsafe {
            SetTextColor(dc, blend(frame.muted, frame.text, 1.0 - distance));
            DrawTextW(dc, tab.title.as_ptr(), -1, &mut rect, TEXT_FORMAT);
        }
    }

    if let Some(rect) = highlight {
        unsafe {
            SelectObject(dc, frame.accent);
            MoveToEx(dc, rect.left + 2, rect.bottom - 2, null_mut());
            LineTo(dc, rect.right - 2, rect.bottom - 2);
            SelectObject(dc, frame.border);
        }
    }
    border(dc, page);
}
