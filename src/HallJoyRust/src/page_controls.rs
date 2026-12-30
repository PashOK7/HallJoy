#[path = "slider_row.rs"]
pub mod slider_row;

use crate::{
    ui_raster::{fill, rounded_rect, stroke},
    ui_scene::Rect,
};
use tiny_skia::{PathBuilder, Pixmap, Rect as RasterRect};

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct BoxF {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl From<Rect> for BoxF {
    fn from(rect: Rect) -> Self {
        Self {
            x: rect.left as f32,
            y: rect.top as f32,
            width: (rect.right - rect.left) as f32,
            height: (rect.bottom - rect.top) as f32,
        }
    }
}

#[derive(Clone, Copy, Default)]
#[repr(u32)]
enum Shape {
    #[default]
    Rounded,
    Ellipse,
    Line,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Command {
    shape: Shape,
    bounds: BoxF,
    radius: f32,
    fill: u32,
    stroke: u32,
    stroke_width: f32,
}

fn rounded(bounds: BoxF, radius: f32, fill: u32, stroke: u32, stroke_width: f32) -> Command {
    Command {
        shape: Shape::Rounded,
        bounds,
        radius,
        fill,
        stroke,
        stroke_width,
    }
}

#[derive(Clone, Copy, Default)]
#[repr(u32)]
enum CaptionAlign {
    #[default]
    None,
    Left,
    Center,
}

#[derive(Default)]
#[repr(C)]
struct Caption {
    bounds: Rect,
    color: u32,
    align: CaptionAlign,
}

#[derive(Default)]
#[repr(C)]
pub struct PaintPlan {
    count: u32,
    commands: [Command; 3],
    caption: Caption,
}

impl PaintPlan {
    pub fn raster_bounds(&self) -> Rect {
        let mut raster = Rect::default();
        for (index, item) in self.commands[..self.count as usize].iter().enumerate() {
            let b = item.bounds;
            let x2 = b.x + b.width;
            let y2 = b.y + b.height;
            let pad = (item.stroke_width * 0.5).ceil();
            let rect = Rect::new(
                (b.x.min(x2) - pad).floor() as i32,
                (b.y.min(y2) - pad).floor() as i32,
                (b.x.max(x2) + pad).ceil() as i32,
                (b.y.max(y2) + pad).ceil() as i32,
            );
            raster = if index == 0 {
                rect
            } else {
                Rect::new(
                    raster.left.min(rect.left),
                    raster.top.min(rect.top),
                    raster.right.max(rect.right),
                    raster.bottom.max(rect.bottom),
                )
            };
        }
        raster
    }

    /// Faces already inset their one-pixel stroke by half a pixel.
    /// Sliders use integer track coordinates and need the extra offset.
    pub fn rasterize(&self, region: Rect) -> Option<Pixmap> {
        self.rasterize_at(region, true)
    }

    pub fn rasterize_slider(&self, region: Rect) -> Option<Pixmap> {
        self.rasterize_at(region, false)
    }

    /// Keep the rail cache independent of hover animation. Return the
    /// handle centre and radius in the same pixel space as the raster.
    pub fn slider_rail(mut self, region: Rect) -> Option<(Pixmap, [f32; 3])> {
        self.count = self.count.checked_sub(1)?;
        let last = self.commands.get(self.count as usize)?;
        if !matches!(last.shape, Shape::Ellipse) { return None; }
        let b = last.bounds;
        let x = b.x + b.width * 0.5 - region.left as f32 + 0.5;
        let y = b.y + b.height * 0.5 - region.top as f32 + 0.5;
        Some((self.rasterize_slider(region)?, [x, y, b.width * 0.5]))
    }

    fn rasterize_at(&self, region: Rect, aligned: bool) -> Option<Pixmap> {
        let width = u32::try_from(region.width()).ok()?;
        let height = u32::try_from(region.height()).ok()?;
        if width.checked_mul(height)? > 4_194_304 {
            return None;
        }
        let mut image = Pixmap::new(width, height)?;
        self.paint(&mut image.as_mut(), region, aligned);
        Some(image)
    }

    fn paint(&self, surface: &mut tiny_skia::PixmapMut<'_>, region: Rect, half_pixel_aligned: bool) {
        let pixel_offset = if half_pixel_aligned { 0.0 } else { 0.5 };
        let rgba = |argb: u32| {
            let [a, r, g, b] = argb.to_be_bytes();
            [r, g, b, a]
        };
        for item in &self.commands[..self.count as usize] {
            let b = item.bounds;
            let x = b.x - region.left as f32 + pixel_offset;
            let y = b.y - region.top as f32 + pixel_offset;
            let path = match item.shape {
                Shape::Rounded => RasterRect::from_xywh(x, y, b.width, b.height)
                    .and_then(|rect| rounded_rect(rect, item.radius)),
                Shape::Ellipse => {
                    RasterRect::from_xywh(x, y, b.width, b.height).and_then(PathBuilder::from_oval)
                }
                Shape::Line => {
                    let mut line = PathBuilder::new();
                    line.move_to(x, y);
                    line.line_to(x + b.width, y + b.height);
                    line.finish()
                }
            };
            let Some(path) = path else {
                continue;
            };
            if item.fill != 0 {
                fill(surface, &path, rgba(item.fill), None);
            }
            if item.stroke_width > 0.0 {
                stroke(surface, &path, rgba(item.stroke), item.stroke_width);
            }
        }
    }

    fn push(&mut self, command: Command) {
        self.commands[self.count as usize] = command;
        self.count += 1;
    }
}

#[repr(C)]
pub struct Theme {
    background: u32,
    border: u32,
    accent: u32,
    text: u32,
    muted: u32,
}

#[cfg(windows)]
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_raster_bounds_v1(plan: &PaintPlan) -> Rect {
    plan.raster_bounds()
}

#[cfg(windows)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_page_raster_paint_v1(
    plan: &PaintPlan,
    bounds: &Rect,
    bytes: *mut u8,
    length: usize,
    half_pixel_aligned: bool,
) -> bool {
    let (width, height) = (bounds.width(), bounds.height());
    if bytes.is_null()
        || width <= 0
        || height <= 0
        || width as u64 * height as u64 > 4_194_304
        || width as usize * height as usize * 4 != length
    {
        return false;
    }
    let pixels = unsafe { std::slice::from_raw_parts_mut(bytes, length) };
    pixels.fill(0);
    let Some(mut surface) = tiny_skia::PixmapMut::from_bytes(pixels, width as u32, height as u32)
    else {
        return false;
    };
    plan.paint(&mut surface, *bounds, half_pixel_aligned);
    for bgra in pixels.chunks_exact_mut(4) {
        bgra.swap(0, 2);
    }
    true
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            background: crate::ui_palette::colorref(crate::ui_palette::CONTROL),
            border: crate::ui_palette::colorref(crate::ui_palette::BORDER),
            accent: crate::ui_palette::colorref(crate::ui_palette::ACCENT),
            text: crate::ui_palette::colorref(crate::ui_palette::TEXT),
            muted: crate::ui_palette::colorref(crate::ui_palette::MUTED),
        }
    }
}

impl Theme {
    fn caption(&self, bounds: Rect, align: CaptionAlign, enabled: bool) -> Caption {
        Caption {
            bounds,
            color: if enabled { self.text } else { self.muted },
            align,
        }
    }
}

pub const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}

fn argb(color: u32, alpha: u32) -> u32 {
    (alpha << 24) | ((color & 0xff) << 16) | (color & 0xff00) | ((color >> 16) & 0xff)
}

fn face(rect: Rect, radius: f32, fill: u32, border: u32, alpha: u32) -> Command {
    let mut bounds = BoxF::from(rect);
    bounds.x += 0.5;
    bounds.y += 0.5;
    bounds.width -= 1.0;
    bounds.height -= 1.0;
    rounded(bounds, radius, argb(fill, alpha), argb(border, alpha), 1.0)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_round_box_plan_v1(
    bounds: &Rect,
    fill: u32,
    border: u32,
    radius: f32,
    alpha: u32,
    out: &mut PaintPlan,
) {
    *out = PaintPlan::default();
    out.push(face(*bounds, radius, fill, border, alpha));
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_button_plan_v1(
    bounds: &Rect,
    theme: &Theme,
    hot: bool,
    pressed: bool,
    enabled: bool,
    chip: bool,
    out: &mut PaintPlan,
) {
    let fill = if pressed {
        rgb(42, 42, 44)
    } else if hot {
        rgb(40, 40, 42)
    } else {
        theme.background
    };
    let radius = if chip { 10.0 } else { 3.0 };
    let alpha = if enabled { 255 } else { 150 };
    *out = PaintPlan::default();
    out.push(face(*bounds, radius, fill, theme.border, alpha));
    out.caption = theme.caption(*bounds, CaptionAlign::Center, enabled);
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_checkbox_plan_v1(
    bounds: &Rect,
    theme: &Theme,
    dpi: u32,
    checked: bool,
    enabled: bool,
    out: &mut PaintPlan,
) {
    let scale = |px| ((i64::from(dpi) * px + 48) / 96) as i32;
    let height = bounds.bottom - bounds.top;
    let side = (height - 6).min(scale(18));
    let box_rect = Rect::new(
        bounds.left + 1,
        bounds.top + (height - side) / 2,
        bounds.left + 1 + side,
        bounds.top + (height + side) / 2,
    );
    let (fill, border) = if checked {
        (theme.accent, theme.accent)
    } else {
        (theme.background, theme.border)
    };
    let alpha = if enabled { 255 } else { 150 };
    *out = PaintPlan::default();
    out.push(face(box_rect, 2.0, fill, border, alpha));

    if checked {
        let line = |x1, y1, x2, y2| Command {
            shape: Shape::Line,
            bounds: BoxF {
                x: x1 as f32,
                y: y1 as f32,
                width: (x2 - x1) as f32,
                height: (y2 - y1) as f32,
            },
            stroke: 0xffffffff,
            stroke_width: 2.0,
            ..Command::default()
        };
        let joint_x = box_rect.left + side / 2 - 1;
        let joint_y = box_rect.bottom - side / 4;
        out.push(line(
            box_rect.left + side / 4,
            box_rect.top + side / 2,
            joint_x,
            joint_y,
        ));
        out.push(line(
            joint_x,
            joint_y,
            box_rect.right - side / 5,
            box_rect.top + side / 4,
        ));
    }
    out.caption = theme.caption(
        Rect::new(
            box_rect.right + scale(8),
            bounds.top,
            bounds.right,
            bounds.bottom,
        ),
        CaptionAlign::Left,
        enabled,
    );
}

pub fn slider_span(bounds: Rect) -> (i32, i32) {
    let height = bounds.bottom - bounds.top;
    let pad = (height / 3).clamp(8, 14);
    let left = bounds.left + pad;
    let width = (bounds.right - pad - left).max(1);
    (left, width)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_slider_plan_v1(
    bounds: &Rect,
    accent: u32,
    border: u32,
    minimum: i32,
    maximum: i32,
    value: i32,
    out: &mut PaintPlan,
) {
    let (left, width) = slider_span(*bounds);
    let height = bounds.bottom - bounds.top;
    let center = (bounds.top + bounds.bottom) / 2;
    let track_height = (height / 5).clamp(6, 10);
    let range = (i64::from(maximum) - i64::from(minimum)).max(0);
    let progress =
        (i64::from(value) - i64::from(minimum)).clamp(0, range) as f32 / range.max(1) as f32;

    let track = BoxF {
        x: left as f32,
        y: (center - track_height / 2) as f32,
        width: width as f32,
        height: track_height as f32,
    };
    let radius = track.height * 0.5;
    let progress_width = track.width * progress;
    *out = PaintPlan::default();
    out.push(rounded(
        track,
        radius,
        argb(rgb(55, 55, 55), 255),
        argb(border, 255),
        1.0,
    ));
    if progress > 0.0 {
        let fill = BoxF {
            width: progress_width,
            ..track
        };
        out.push(rounded(fill, radius, argb(accent, 255), 0, 0.0));
    }

    let knob_x = track.x + progress_width;
    let knob_radius = (height as f32 * 0.22).clamp(7.0, 12.0);
    let diameter = knob_radius * 2.0;
    out.push(Command {
        shape: Shape::Ellipse,
        bounds: BoxF {
            x: knob_x - knob_radius,
            y: center as f32 - knob_radius,
            width: diameter,
            height: diameter,
        },
        fill: argb(rgb(235, 235, 235), 255),
        stroke: argb(rgb(15, 15, 15), 220),
        stroke_width: 1.5,
        ..Command::default()
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_slider_value_v1(
    bounds: &Rect,
    minimum: i32,
    maximum: i32,
    x: i32,
) -> i32 {
    let (left, width) = slider_span(*bounds);
    let delta = i64::from(x) - i64::from(left);
    let t = (delta as f64 / f64::from(width)).clamp(0.0, 1.0);
    let range = (i64::from(maximum) - i64::from(minimum)).max(0);
    (i64::from(minimum) + (t * range as f64).round() as i64) as i32
}

pub fn parse_slider_number(text: &str, decimals: u32, minimum: i32, maximum: i32) -> Option<i32> {
    if text.len() > 32 {
        return None;
    }
    let scale = 10_i32.checked_pow(decimals)?;
    let (whole, fraction) = match text.trim().split_once(['.', ',']) {
        Some((whole, fraction)) if decimals != 0 && !fraction.is_empty() => (whole, fraction),
        Some(_) => return None,
        None => (text.trim(), ""),
    };
    if (whole.is_empty() && fraction.is_empty())
        || !whole.bytes().all(|c| c.is_ascii_digit())
        || !fraction.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let whole = if whole.is_empty() { 0 } else { whole.parse::<i32>().ok()? };
    // Trailing zeroes do not change the value, so allow e.g. 12.50 for a tenths slider.
    let fraction = fraction.trim_end_matches('0');
    let fraction_scale = 10_i32.checked_pow(decimals.checked_sub(fraction.len() as u32)?)?;
    let ticks = whole.checked_mul(scale)?.checked_add(
        if fraction.is_empty() { 0 } else { fraction.parse::<i32>().ok()?.checked_mul(fraction_scale)? }
    )?;
    (minimum..=maximum).contains(&ticks).then_some(ticks)
}

/// The caller provides a readable UTF-16 buffer and an output for one validated tick value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_page_parse_slider_number_v1(
    text: *const u16,
    len: usize,
    decimals: u32,
    minimum: i32,
    maximum: i32,
    output: *mut i32,
) -> bool {
    if text.is_null() || output.is_null() || !(1..=32).contains(&len) {
        return false;
    }
    let Ok(text) = String::from_utf16(unsafe { std::slice::from_raw_parts(text, len) }) else {
        return false;
    };
    if let Some(ticks) = parse_slider_number(&text, decimals, minimum, maximum) {
        unsafe { output.write(ticks) };
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligned_button_stroke_matches_the_native_surface_at_four_scales() {
        let mut plan = PaintPlan::default();
        for (w, h) in [(210, 28), (263, 35), (315, 42), (420, 56)] {
            let region = Rect::new(13, 29, 13 + w, 29 + h);
            halljoy_page_button_plan_v1(&region, &Theme::default(), false, false, true, false, &mut plan);
            let image = plan.rasterize(region).unwrap();
            // The Windows host uses an expanded clip and aligned pixels. Compare every
            // pixel, including partial coverage on the closing segment of the path.
            let full = plan.raster_bounds();
            let mut reference = Pixmap::new(full.width() as u32, full.height() as u32).unwrap();
            plan.paint(&mut reference.as_mut(), full, true);
            for y in 0..h {
                for x in 0..w {
                    let expected = reference.pixel(
                        (x + region.left - full.left) as u32,
                        (y + region.top - full.top) as u32,
                    );
                    assert_eq!(image.pixel(x as u32, y as u32), expected, "{x},{y} in {w}x{h}");
                }
            }
            for (y, ink) in [(0, crate::ui_palette::BORDER), (1, crate::ui_palette::CONTROL)] {
                let p = image.pixel((w / 2) as u32, y).unwrap();
                assert_eq!([p.red(), p.green(), p.blue()], ink);
                assert_eq!(p.alpha(), 255);
            }
        }
    }

    #[test]
    fn exact_slider_input_validates_units_range_and_precision() {
        for (text, expected) in [
            ("12,5", Some(125)), (" 12.50 ", Some(125)), (".1", Some(1)),
            ("100", Some(1000)), ("0", None), ("-6.1", None), ("100.1", None),
            ("12.55", None), ("1,2.3", None), ("1e2", None), ("12%", None),
            ("99999999999", None), ("", None), ("NaN", None), ("12.", None),
        ] {
            assert_eq!(parse_slider_number(text, 1, 1, 1000), expected, "{text}");
        }
        assert_eq!(parse_slider_number("0", 0, 0, 1000), Some(0));
        assert_eq!(parse_slider_number("1000", 0, 0, 1000), Some(1000));
        assert_eq!(parse_slider_number("1001", 0, 0, 1000), None);
        assert_eq!(parse_slider_number("10.2", 0, 0, 1000), None);
        assert_eq!(parse_slider_number("3.1", 1, 0, 30), None);
    }

    #[test]
    fn animated_handle_matches_the_original_slider_at_each_scale() {
        for height in [24, 30, 36, 48] {
            let bounds = Rect::new(4, 7, 4 + height * 8, 7 + height);
            for ticks in [0, 37, 100] {
                let mut plan = PaintPlan::default();
                halljoy_page_slider_plan_v1(&bounds, 0, 0, 0, 100, ticks, &mut plan);
                let full = plan.rasterize_slider(bounds).unwrap();
                let (rail, [x, y, radius]) = plan.slider_rail(bounds).unwrap();
                let at = (x.floor() as u32, y.floor() as u32);
                assert_eq!(y, height as f32 / 2. + 0.5);
                assert_eq!(radius, (height as f32 * 0.22).clamp(7., 12.));
                assert_eq!(full.pixel(at.0, at.1).unwrap().red(), 235);
                assert_ne!(rail.pixel(at.0, at.1).unwrap().red(), 235);
                assert_eq!(halljoy_page_slider_value_v1(&bounds, 0, 100, bounds.left + at.0 as i32), ticks);
            }
        }
    }

    #[test]
    fn slider_render_and_pointer_share_the_range_and_endpoints() {
        let bounds = Rect::new(0, 0, 126, 40);
        let mut plan = PaintPlan::default();
        for (x, expected) in [(0, -50), (13, -50), (63, 0), (113, 50), (126, 50)] {
            let value = halljoy_page_slider_value_v1(&bounds, -50, 50, x);
            assert_eq!(value, expected);
            halljoy_page_slider_plan_v1(&bounds, 0, 0, -50, 50, value, &mut plan);
            let knob = plan.commands[(plan.count - 1) as usize].bounds;
            assert_eq!(knob.x + knob.width * 0.5, x.clamp(13, 113) as f32);
        }

        let narrow = Rect::new(3, -7, 11, 25);
        assert_eq!(halljoy_page_slider_value_v1(&narrow, 1, 1000, 13), 1);
        assert_eq!(halljoy_page_slider_value_v1(&narrow, 1, 1000, 14), 1000);
        assert_eq!(halljoy_page_slider_value_v1(&narrow, 4, 4, 14), 4);
    }
}
