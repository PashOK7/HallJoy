use crate::ui_scene::buffer_capacity;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null_mut;

type Handle = *mut c_void;
#[repr(C)]
struct BitmapHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bits: u16,
    compression: u32,
    size_image: u32,
    xppm: i32,
    yppm: i32,
    used: u32,
    important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapHeader,
    colors: [u32; 1],
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(reference: Handle) -> Handle;
    fn DeleteDC(dc: Handle) -> i32;
    fn CreateDIBSection(
        dc: Handle,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: Handle,
        offset: u32,
    ) -> Handle;
    pub(super) fn SelectObject(dc: Handle, object: Handle) -> Handle;
    pub(super) fn DeleteObject(object: Handle) -> i32;
    pub(super) fn SaveDC(dc: Handle) -> i32;
    pub(super) fn RestoreDC(dc: Handle, saved: i32) -> i32;
    pub(super) fn IntersectClipRect(
        dc: Handle,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    ) -> i32;
    pub(super) fn BitBlt(
        dst: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        src: Handle,
        sx: i32,
        sy: i32,
        op: u32,
    ) -> i32;
    pub(super) fn GetPixel(dc: Handle, x: i32, y: i32) -> u32;
    pub(super) fn SetPixelV(dc: Handle, x: i32, y: i32, color: u32) -> i32;
    pub(super) fn GdiFlush() -> i32;
}
pub(super) struct Surface {
    pub(super) dc: Handle,
    bitmap: Handle,
    original: Handle,
    pixels: *mut u8,
    pub(super) capacity: [i32; 2],
    pub(super) allocations: usize,
}

impl Surface {
    /// Expose the retained BGRA bitmap after flushing native drawing. The
    /// caller intersects its writes with the damage rectangle and capacity.
    pub(super) fn pixels_for_paint(&mut self) -> &mut [u32] {
        let [width, height] = self.capacity;
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.pixels.cast(), width as usize * height as usize)
        }
    }

    pub(super) fn create(reference: Handle) -> Self {
        Self {
            dc: unsafe { CreateCompatibleDC(reference) },
            bitmap: null_mut(),
            original: null_mut(),
            pixels: null_mut(),
            capacity: [0; 2],
            allocations: 0,
        }
    }

    pub(super) fn ensure(&mut self, needed: [i32; 2]) -> bool {
        if self.dc.is_null() || needed.iter().any(|side| *side <= 0) {
            return false;
        }
        let capacity = buffer_capacity(self.capacity, needed);
        if capacity == self.capacity {
            return !self.bitmap.is_null();
        }
        let info = BitmapInfo {
            header: BitmapHeader {
                size: size_of::<BitmapHeader>() as u32,
                width: capacity[0],
                height: -capacity[1],
                planes: 1,
                bits: 32,
                compression: 0,
                size_image: 0,
                xppm: 0,
                yppm: 0,
                used: 0,
                important: 0,
            },
            colors: [0],
        };
        let mut pixels = null_mut();
        let bitmap = unsafe { CreateDIBSection(self.dc, &info, 0, &mut pixels, null_mut(), 0) };
        if bitmap.is_null() {
            return false;
        }
        let prev = unsafe { SelectObject(self.dc, bitmap) };
        if prev.is_null() || prev as usize == usize::MAX {
            unsafe {
                DeleteObject(bitmap);
            }
            return false;
        }
        if self.bitmap.is_null() {
            self.original = prev;
        } else {
            unsafe {
                DeleteObject(self.bitmap);
            }
        }
        self.bitmap = bitmap;
        self.pixels = pixels.cast();
        self.capacity = capacity;
        self.allocations += 1;
        true
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.bitmap.is_null() {
                SelectObject(self.dc, self.original);
                DeleteObject(self.bitmap);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
        }
    }
}

#[link(name = "msimg32")]
unsafe extern "system" {
    fn AlphaBlend(
        destination: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        source: Handle,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        blend: u32,
    ) -> i32;
}

thread_local! {
    static GRAPH_TINT_SURFACE: std::cell::RefCell<Option<Surface>> = const { std::cell::RefCell::new(None) };
    static ICON_SURFACE: std::cell::RefCell<Option<Surface>> = const { std::cell::RefCell::new(None) };
}

// Empty slots keep shutdown idempotent and avoid creating DCs in non-UI modes.
pub(super) fn release_scratch() {
    drop(GRAPH_TINT_SURFACE.take());
    drop(ICON_SURFACE.take());
}

pub(super) fn verify_scratch(allocate: bool) -> bool {
    let check = |slot: &mut Option<Surface>| {
        if allocate {
            slot.get_or_insert_with(|| Surface::create(null_mut()))
                .ensure([16, 16])
        } else {
            slot.is_none()
        }
    };
    GRAPH_TINT_SURFACE.with_borrow_mut(check) && ICON_SURFACE.with_borrow_mut(check)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_remap_gamepad_icon_draw_v1(
    dc: Handle,
    bounds: &crate::ui_scene::Rect,
    action: u32,
    style: u32,
    pressed: bool,
    padding: f32,
) -> bool {
    use crate::{remap_icons::GamepadIcon, ui_text::Typeface};

    let Some(icon) = GamepadIcon::from_action(action as usize) else {
        return false;
    };
    let (width, height) = (bounds.width(), bounds.height());
    static TYPEFACE: std::sync::OnceLock<Option<Vec<u8>>> = std::sync::OnceLock::new();
    let font = TYPEFACE
        .get_or_init(|| {
            let root = std::env::var_os("SystemRoot").map(std::path::PathBuf::from)?;
            std::fs::read(root.join("Fonts").join("segoeuib.ttf")).ok()
        })
        .as_deref()
        .and_then(Typeface::from_bytes);
    let Some(image) = icon.rasterize(
        width as u32,
        height as u32,
        style as usize,
        pressed,
        padding,
        font.as_ref(),
    ) else {
        return false;
    };
    unsafe { draw_icon_image(dc, bounds, &image) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_remap_power_glyph_draw_v1(
    dc: Handle,
    bounds: &crate::ui_scene::Rect,
    dpi: u32,
    color: u32,
) -> bool {
    let rgb = color.to_le_bytes();
    let Some(image) = crate::remap_icons::power_glyph(
        bounds.width() as u32,
        bounds.height() as u32,
        dpi,
        [rgb[0], rgb[1], rgb[2]],
    ) else {
        return false;
    };
    unsafe { draw_icon_image(dc, bounds, &image) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_combo_icon_draw_v1(
    dc: Handle,
    bounds: &crate::ui_scene::Rect,
    kind: u32,
    color: u32,
) -> bool {
    use crate::combo_popup::icons::Icon;

    let icon = match kind {
        1 => Icon::Save,
        2 => Icon::Revert,
        3 => Icon::Rename,
        4 => Icon::Delete,
        _ => return false,
    };
    let (w, h) = (bounds.width() as u32, bounds.height() as u32);
    unsafe {
        draw_cached_symbol(dc, bounds, Symbol::Action(icon, color), || {
            icon.rasterize(w, h, color)
        })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_reset_draw(
    dc: Handle,
    bounds: &crate::ui_scene::Rect,
    dpi: u32,
    accent: u32,
    hot: bool,
    pressed: bool,
    enabled: bool,
) -> bool {
    unsafe {
        draw_cached_symbol(
            dc,
            bounds,
            Symbol::Reset(dpi, accent, hot, pressed, enabled),
            || {
                crate::configuration_layout::toolbar::reset_image(
                    bounds.width() as u32,
                    bounds.height() as u32,
                    dpi,
                    accent,
                    hot,
                    pressed,
                    enabled,
                )
            },
        )
    }
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum Symbol {
    Action(crate::combo_popup::icons::Icon, u32),
    Reset(u32, u32, bool, bool, bool),
}

unsafe fn draw_cached_symbol(
    dc: Handle,
    bounds: &crate::ui_scene::Rect,
    symbol: Symbol,
    render: impl FnOnce() -> Option<tiny_skia::Pixmap>,
) -> bool {
    use std::{cell::RefCell, collections::HashMap};
    let (w, h) = (bounds.width() as u32, bounds.height() as u32);
    type Key = (Symbol, u32, u32);
    thread_local! {
        static ICONS: RefCell<HashMap<Key, tiny_skia::Pixmap>> = RefCell::default();
    }
    ICONS.with_borrow_mut(|icons| {
        let key = (symbol, w, h);
        if let Some(image) = icons.get(&key) {
            return unsafe { draw_icon_image(dc, bounds, image) };
        }
        let Some(image) = render() else {
            return false;
        };
        let ok = unsafe { draw_icon_image(dc, bounds, &image) };
        if w.max(h) <= 128 {
            if icons.len() >= 64 {
                icons.clear();
            }
            icons.insert(key, image);
        }
        ok
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_combo_face_draw_v1(
    dc: Handle,
    bounds: &crate::ui_scene::Rect,
    dpi: u32,
    colors: &[u32; 5],
    hovered: bool,
    arrow_hot: bool,
    progress: f32,
) -> bool {
    use std::{cell::RefCell, collections::HashMap};

    let (width, height) = (bounds.width() as u32, bounds.height() as u32);
    let raster = || {
        crate::combo_popup::raster_face(width, height, dpi, *colors, hovered, arrow_hot, progress)
    };
    if !(progress == 0.0 || progress == 1.0) || width.saturating_mul(height) > 16_384 {
        return raster().is_some_and(|image| unsafe { draw_icon_image(dc, bounds, &image) });
    }
    type Key = (u32, u32, u32, [u32; 5], bool, bool, bool);
    thread_local! {
        static FACES: RefCell<HashMap<Key, tiny_skia::Pixmap>> = RefCell::default();
    }
    let key = (
        width,
        height,
        dpi,
        *colors,
        hovered,
        arrow_hot,
        progress == 1.0,
    );
    FACES.with_borrow_mut(|faces| {
        if let Some(image) = faces.get(&key) {
            return unsafe { draw_icon_image(dc, bounds, image) };
        }
        let Some(image) = raster() else {
            return false;
        };
        if faces.len() >= 24 {
            faces.clear();
        }
        let drawn = unsafe { draw_icon_image(dc, bounds, &image) };
        faces.insert(key, image);
        drawn
    })
}

fn caption_font(weight: i32) -> Option<crate::ui_text::Typeface<'static>> {
    use std::sync::OnceLock;
    static REGULAR: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    static BOLD: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    let (font, name) = match weight {
        400 => (&REGULAR, "segoeui.ttf"),
        700 => (&BOLD, "segoeuib.ttf"),
        _ => return None,
    };
    font.get_or_init(|| {
        let root = std::env::var_os("SystemRoot").map(std::path::PathBuf::from)?;
        std::fs::read(root.join("Fonts").join(name)).ok()
    })
    .as_deref()
    .and_then(crate::ui_text::Typeface::from_bytes)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_ui_caption_width_v1(
    text: *const u16,
    len: usize,
    glyph_size: i32,
    weight: i32,
) -> i32 {
    if text.is_null() || len > 1024 || !(1..=144).contains(&glyph_size) {
        return -1;
    }
    let text = unsafe { std::slice::from_raw_parts(text, len) };
    let Ok(text) = String::from_utf16(text) else {
        return -1;
    };
    caption_font(weight)
        .and_then(|face| face.caption_width(&text, glyph_size as f32))
        .unwrap_or(-1)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_ui_caption_draw_v1(
    dc: Handle,
    bounds: &crate::ui_scene::Rect,
    text: *const u16,
    len: usize,
    glyph_size: i32,
    weight: i32,
    color: u32,
    flags: u32,
) -> bool {
    use crate::ui_text::CaptionStyle;
    use std::{cell::RefCell, collections::HashMap};

    if text.is_null() || len > 1024 || !(1..=144).contains(&glyph_size) {
        return false;
    }
    let (width, height) = (bounds.width() as u32, bounds.height() as u32);
    if !(1..=2048).contains(&width) || !(1..=144).contains(&height) {
        return false;
    }
    let text = unsafe { std::slice::from_raw_parts(text, len) };
    let Ok(text) = String::from_utf16(text) else {
        return false;
    };
    let [red, green, blue, _] = color.to_le_bytes();
    let style = CaptionStyle {
        centered: flags & 1 != 0,
        ellipsis: flags & 2 != 0,
    };
    let raster = |text: &str| {
        caption_font(weight)?.caption_mask(text, [width, height], glyph_size as f32, style)
    };
    let present = |image: &tiny_skia::Pixmap| unsafe {
        draw_image(dc, bounds, image, Some([blue, green, red]))
    };
    if width * height > 24_576 {
        return raster(&text).as_ref().is_some_and(present);
    }
    type Key = (String, u32, u32, i32, i32, CaptionStyle);
    thread_local! {
        static LABELS: RefCell<HashMap<Key, Option<tiny_skia::Pixmap>>> = RefCell::default();
    }
    let key = (text, width, height, glyph_size, weight, style);
    LABELS.with_borrow_mut(|labels| {
        if labels.len() >= 128 && !labels.contains_key(&key) {
            labels.clear();
        }
        labels
            .entry(key)
            .or_insert_with_key(|(text, ..)| raster(text))
            .as_ref()
            .is_some_and(present)
    })
}

unsafe fn draw_icon_image(
    dc: Handle,
    bounds: &crate::ui_scene::Rect,
    image: &tiny_skia::Pixmap,
) -> bool {
    unsafe { draw_image(dc, bounds, image, None) }
}

unsafe fn draw_image(
    dc: Handle,
    bounds: &crate::ui_scene::Rect,
    image: &tiny_skia::Pixmap,
    tint: Option<[u8; 3]>,
) -> bool {
    let (width, height) = (bounds.width(), bounds.height());
    ICON_SURFACE.with_borrow_mut(|state| {
        let surface = state.get_or_insert_with(|| Surface::create(null_mut()));
        if !surface.ensure([width, height]) {
            return false;
        }
        let stride = surface.capacity[0] as usize * 4;
        let row_bytes = width as usize * 4;
        // The reused top-down DIB uses BGRA. Flush queued GDI reads of this
        // scratch bitmap before replacing its pixels with the shared RGBA image.
        unsafe {
            GdiFlush();
            let bitmap = std::slice::from_raw_parts_mut(surface.pixels, stride * height as usize);
            for (dst, src) in bitmap
                .chunks_exact_mut(stride)
                .zip(image.data().chunks_exact(row_bytes))
            {
                let pixels = dst[..row_bytes]
                    .chunks_exact_mut(4)
                    .zip(src.chunks_exact(4));
                if let Some([blue, green, red]) = tint {
                    for (dst, src) in pixels {
                        let alpha = src[3];
                        let premultiply =
                            |value| ((u16::from(value) * u16::from(alpha) + 127) / 255) as u8;
                        dst.copy_from_slice(&[
                            premultiply(blue),
                            premultiply(green),
                            premultiply(red),
                            alpha,
                        ]);
                    }
                } else {
                    for (dst, src) in pixels {
                        dst.copy_from_slice(&[src[2], src[1], src[0], src[3]]);
                    }
                }
            }
            const SOURCE_OVER_PREMULTIPLIED: u32 = 0x01ff0000;
            AlphaBlend(
                dc,
                bounds.left,
                bounds.top,
                width,
                height,
                surface.dc,
                0,
                0,
                width,
                height,
                SOURCE_OVER_PREMULTIPLIED,
            ) != 0
        }
    })
}

// The graph owns one backing surface per retained bitmap. Logical size may
// change inside the same retained DIB capacity without reallocating its pixels.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_graph_bitmap_prepare(
    slot: *mut Handle,
    width: i32,
    height: i32,
) -> Handle {
    let Some(slot) = (unsafe { slot.as_mut() }) else {
        return null_mut();
    };
    if width <= 0 || height <= 0 {
        return null_mut();
    }
    if slot.is_null() {
        let mut surface = Box::new(Surface::create(null_mut()));
        if !surface.ensure([width, height]) {
            return null_mut();
        }
        let dc = surface.dc;
        *slot = Box::into_raw(surface).cast();
        return dc;
    }
    let surface = unsafe { &mut *slot.cast::<Surface>() };
    if surface.ensure([width, height]) {
        surface.dc
    } else {
        null_mut()
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_graph_bitmap_destroy(surface: Handle) {
    if !surface.is_null() {
        drop(unsafe { Box::from_raw(surface.cast::<Surface>()) });
    }
}

/// The graph supplies two flushed DIBs with matching geometry and backdrop.
/// Their only visible difference is the palette of the active curve.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_graph_paint_tint_v1(
    destination: Handle,
    frame: &crate::ui_scene::Rect,
    plot_height: f32,
    marker: crate::curve_graph::Point,
    input: f32,
    base: Handle,
    alternate: Handle,
) {
    use crate::curve_graph::LiveTint;
    let Some(tint) = LiveTint::new(input, plot_height) else {
        return;
    };
    let (Some(base), Some(alternate)) = (unsafe {
        (
            base.cast::<Surface>().as_ref(),
            alternate.cast::<Surface>().as_ref(),
        )
    }) else {
        return;
    };
    if destination.is_null() || !marker.x.is_finite() || !marker.y.is_finite() {
        return;
    }
    let width = frame.width();
    let height = frame.height();
    if [base, alternate]
        .iter()
        .any(|s| s.capacity[0] < width || s.capacity[1] < height)
    {
        return;
    }
    let left = ((marker.x - tint.radius).floor() as i32).clamp(0, width);
    let right = ((marker.x + tint.radius).ceil() as i32).clamp(0, width);
    let top = ((marker.y - tint.radius).floor() as i32).clamp(0, height);
    let bottom = ((marker.y + tint.radius).ceil() as i32).clamp(0, height);
    let needed = [right - left, bottom - top];
    if needed[0] <= 0 || needed[1] <= 0 || needed[0] as usize > LiveTint::MAX_DIAMETER {
        return;
    }

    GRAPH_TINT_SURFACE.with_borrow_mut(|state| {
        let scratch = state.get_or_insert_with(|| Surface::create(null_mut()));
        if !scratch.ensure(needed) {
            return;
        }
        let row_pixels = needed[0] as usize;
        let row_bytes = row_pixels * 4;
        let mut horizontal_squared = [0.0; LiveTint::MAX_DIAMETER];
        let horizontal_squared = &mut horizontal_squared[..row_pixels];
        for (x, distance) in horizontal_squared.iter_mut().enumerate() {
            let dx = left as f32 + x as f32 + 0.5 - marker.x;
            *distance = dx * dx;
        }
        for y in top..bottom {
            let dy = y as f32 + 0.5 - marker.y;
            let dy_squared = dy * dy;
            let source_offset =
                |surface: &Surface| (y as usize * surface.capacity[0] as usize + left as usize) * 4;
            let out_offset = (y - top) as usize * scratch.capacity[0] as usize * 4;
            let (source, opposite, out) = unsafe {
                (
                    std::slice::from_raw_parts(base.pixels.add(source_offset(base)), row_bytes),
                    std::slice::from_raw_parts(
                        alternate.pixels.add(source_offset(alternate)),
                        row_bytes,
                    ),
                    std::slice::from_raw_parts_mut(scratch.pixels.add(out_offset), row_bytes),
                )
            };
            for (((from, alternate), to), &dx_squared) in source
                .chunks_exact(4)
                .zip(opposite.chunks_exact(4))
                .zip(out.chunks_exact_mut(4))
                .zip(horizontal_squared.iter())
            {
                let base_pixel = [from[0], from[1], from[2], from[3]];
                let opposite_pixel = [alternate[0], alternate[1], alternate[2], alternate[3]];
                let mix = tint.radial_mix(dx_squared + dy_squared);
                to.copy_from_slice(&LiveTint::blend_pixel(base_pixel, opposite_pixel, mix));
            }
        }
        unsafe {
            BitBlt(
                destination,
                frame.left + left,
                frame.top + top,
                needed[0],
                needed[1],
                scratch.dc,
                0,
                0,
                0x00cc0020,
            );
            // The next live paint reuses the buffer and may overwrite these rows.
            GdiFlush();
        }
    });
}
