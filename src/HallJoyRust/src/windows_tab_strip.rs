use crate::windows_ui_surface::{SelectObject, halljoy_ui_caption_draw_v1};
use crate::{profile_strip::TabChrome, ui_scene::Rect, windows_ui_compositor::with_surface};
use std::ffi::c_void;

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
    font: Handle,
    caption_em: i32,
    caption_weight: i32,
    background: u32,
    highlight: u32,
    border: u32,
    accent: u32,
    text: u32,
    muted: u32,
    camera: f32,
    selected: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn DrawTextW(dc: Handle, text: *const u16, count: i32, rect: *mut Rect, format: u32) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn SetTextColor(dc: Handle, color: u32) -> u32;
    fn SetBkMode(dc: Handle, mode: i32) -> i32;
}

fn brush(pixels: &mut [u32], stride: usize, damage: Rect) -> impl FnMut(Rect, u32) + '_ {
    move |rect, color| {
        let rect = damage.intersect(rect);
        if rect.width() == 0 || rect.height() == 0 {
            return;
        }
        let [red, green, blue, _] = color.to_le_bytes();
        let bgra = u32::from_ne_bytes([blue, green, red, 0]);
        for y in rect.top as usize..rect.bottom as usize {
            let row = y * stride;
            pixels[row + rect.left as usize..row + rect.right as usize].fill(bgra);
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_tab_strip_draw_v2(
    token: u32,
    damage: &Rect,
    frame: &Frame,
    items: *const Item,
    count: u32,
) -> bool {
    let mut bounds = [Rect::default(); 16];
    let Some(bounds) = bounds.get_mut(..count as usize) else {
        return false;
    };
    if items.is_null() {
        return false;
    }
    let tabs = unsafe { std::slice::from_raw_parts(items, bounds.len()) };
    for (rect, tab) in bounds.iter_mut().zip(tabs) {
        *rect = tab.bounds;
    }
    let chrome = TabChrome::new(bounds, frame.selected, frame.camera);
    with_surface(token, |surface| {
        let [width, height] = surface.capacity;
        let damage = Rect::new(0, 0, width, height)
            .intersect(frame.client)
            .intersect(*damage);
        let stride = width as usize;
        chrome.paint_background(
            frame.client,
            Some(frame.page),
            frame.background,
            frame.highlight,
            frame.border,
            brush(surface.pixels_for_paint(), stride, damage),
        );
        let dc = surface.dc;
        unsafe {
            SelectObject(dc, frame.font);
            SetBkMode(dc, 1); // TRANSPARENT
        }
        for (index, tab) in tabs.iter().enumerate() {
            let mut rect = tab.bounds;
            let visible = rect.intersect(damage);
            if visible.width() == 0 || visible.height() == 0 {
                continue;
            }
            let color = chrome.text_color(index, frame.muted, frame.text);
            if frame.caption_em > 0 {
                let len = tab
                    .title
                    .iter()
                    .position(|&unit| unit == 0)
                    .unwrap_or(tab.title.len());
                if unsafe {
                    halljoy_ui_caption_draw_v1(
                        dc,
                        &rect,
                        tab.title.as_ptr(),
                        len,
                        frame.caption_em,
                        frame.caption_weight,
                        color,
                        3,
                    )
                } {
                    continue;
                }
            }
            unsafe {
                SetTextColor(dc, color);
                DrawTextW(dc, tab.title.as_ptr(), -1, &mut rect, TEXT_FORMAT);
            }
        }
        chrome.paint_foreground(
            Some(frame.page),
            frame.accent,
            frame.border,
            brush(surface.pixels_for_paint(), stride, damage),
        );
    })
}
