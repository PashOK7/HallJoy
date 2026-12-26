use crate::ui_scene::Rect;

#[path = "combo_icons.rs"]
pub mod icons;

const DELETE: u32 = 1;
const RENAME: u32 = 2;
const CONFIRMING: u32 = 4;
const HAS_ACTIONS: u32 = 8;
const WHEEL_DELTA: i64 = 120;

#[derive(Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum FaceAction {
    None,
    Activate,
    Close,
}

// A closing press never arms a later release. The native popup can hand that
// release back to the retained page after hiding its anchor window.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_combo_face_click_v1(
    pending: &mut i32,
    hit: i32,
    down: bool,
    dropped: bool,
) -> FaceAction {
    let pressed = std::mem::take(pending);
    if hit == 0 {
        return FaceAction::None;
    }
    if down {
        if dropped {
            return FaceAction::Close;
        }
        *pending = hit;
    } else if pressed == hit && !dropped {
        return FaceAction::Activate;
    }
    FaceAction::None
}

#[repr(C)]
pub struct Popup {
    client: Rect,
    count: i32,
    rows: i32,
    top: i32,
    item_height: i32,
    control_dpi: u32,
    popup_dpi: u32,
}

#[derive(Default)]
#[repr(C)]
pub struct Row {
    pub bounds: Rect,
    pub text: Rect,
    pub edit: Rect,
    pub primary: Rect,
    pub secondary: Rect,
}

impl Row {
    /// A host with a scrolling viewport can lay out just the visible rows.
    pub fn preset(width: i32, height: i32, dpi: u32, create: bool) -> Self {
        Self::actions(width, height, dpi, if create { 0 } else { DELETE | RENAME })
    }

    pub fn layout(width: i32, height: i32, dpi: u32, confirming: bool) -> Self {
        Self::actions(width, height, dpi, if confirming { CONFIRMING | HAS_ACTIONS } else { DELETE })
    }

    fn actions(width: i32, height: i32, dpi: u32, flags: u32) -> Self {
        let popup = Popup {
            client: Rect::new(0, 0, width, height),
            count: 1,
            rows: 1,
            top: 0,
            item_height: height,
            control_dpi: dpi,
            popup_dpi: dpi,
        };
        let mut row = Row::default();
        halljoy_combo_popup_row_v1(&popup, 0, flags, &mut row);
        row
    }
}

#[derive(Default)]
#[repr(C)]
pub struct Scrollbar {
    lane: Rect,
    track: Rect,
    thumb: Rect,
    travel: i32,
}

fn scale(dpi: u32, px: i32) -> i32 {
    ((i64::from(dpi) * i64::from(px) + 48) / 96) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_combo_item_height_v1(anchor: i32, configured: i32, fallback: i32) -> i32 {
    if configured > 0 {
        configured.max(10)
    } else if anchor > 0 {
        anchor.max(10)
    } else {
        fallback.max(10)
    }
}

pub fn row_caption_bounds(row: Rect, dpi: u32) -> Rect {
    let padding = scale(dpi, 10).min(row.width() / 2);
    Rect::new(row.left + padding, row.top, row.right - padding, row.bottom)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_combo_visible_rows_v1(count: i32, limit: i32) -> i32 {
    count.clamp(1, limit.clamp(1, 40))
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_combo_reveal_v1(top: i32, index: i32, rows: i32, max_top: i32) -> i32 {
    let first_for_index = index.saturating_sub(rows.max(1) - 1);
    top.max(first_for_index).min(index).clamp(0, max_top.max(0))
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_combo_move_hot_v1(
    hot: i32,
    selected: i32,
    count: i32,
    delta: i32,
) -> i32 {
    if count <= 0 {
        return -1;
    }
    let base = if hot >= 0 { hot } else { selected.max(0) };
    base.saturating_add(delta).clamp(0, count - 1)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_combo_wheel_v1(
    top: i32,
    rows: i32,
    max_top: i32,
    delta: i32,
    lines: u32,
    remainder: &mut i32,
) -> i32 {
    if max_top <= 0 || lines == 0 {
        *remainder = 0;
        return top;
    }

    let accumulated = i64::from(*remainder) + i64::from(delta);
    let step = if lines == u32::MAX {
        i64::from((rows - 1).max(1))
    } else {
        // Win32's old code treats the non-page setting as a signed row count.
        i64::from((lines as i32).max(1))
    };
    *remainder = (accumulated % WHEEL_DELTA) as i32;
    (i64::from(top) - (accumulated / WHEEL_DELTA) * step).clamp(0, i64::from(max_top)) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_combo_scrollbar_v1(
    client: &Rect,
    dpi: u32,
    count: i32,
    rows: i32,
    top: i32,
    out: &mut Scrollbar,
) -> bool {
    *out = Scrollbar::default();
    let max_top = count - rows;
    if max_top <= 0 {
        return false;
    }

    let width = scale(dpi, 6).clamp(4, 10);
    let track = Rect::new(
        (client.right - width - 2).max(0),
        2,
        client.right - 2,
        client.bottom - 2,
    );
    let height = track.height();
    if height <= 0 || track.width() <= 0 {
        return false;
    }

    let minimum = height.min(scale(dpi, 18));
    let thumb_height = ((f64::from(height) * f64::from(rows) / f64::from(count)).round() as i32)
        .clamp(minimum, height);
    let travel = height - thumb_height;
    let offset =
        (f64::from(travel) * f64::from(top.clamp(0, max_top)) / f64::from(max_top)).round() as i32;
    let thumb_top = track.top + offset;
    *out = Scrollbar {
        lane: Rect::new(track.left - 2, 0, client.right, client.bottom),
        track,
        thumb: Rect::new(
            track.left + 1,
            thumb_top,
            track.right - 1,
            thumb_top + thumb_height,
        ),
        travel,
    };
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_combo_drag_v1(
    current: i32,
    max_top: i32,
    cursor_y: i32,
    grab: i32,
    track_top: i32,
    travel: i32,
) -> i32 {
    if travel <= 0 {
        return current;
    }
    let offset = (cursor_y - grab - track_top).clamp(0, travel);
    (f64::from(offset) * f64::from(max_top) / f64::from(travel)).round() as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_combo_row_at_v1(
    count: i32,
    top: i32,
    rows: i32,
    item_height: i32,
    y: i32,
) -> i32 {
    if y < 0 || item_height <= 0 {
        return -1;
    }
    let relative = y / item_height;
    if relative >= rows {
        return -1;
    }
    let index = top.saturating_add(relative);
    if index >= 0 && index < count {
        index
    } else {
        -1
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_combo_popup_row_v1(
    popup: &Popup,
    index: i32,
    flags: u32,
    out: &mut Row,
) -> bool {
    *out = Row::default();
    let relative = index - popup.top;
    if index < 0 || index >= popup.count || relative < 0 || relative >= popup.rows {
        return false;
    }

    let width = popup.client.width();
    let row_top = relative * popup.item_height;
    let row_bottom = row_top + popup.item_height;
    let bounds = Rect::new(0, row_top, width, row_bottom);
    let control = |px| scale(popup.control_dpi, px);
    let paint = |px| scale(popup.popup_dpi, px);
    let mut text = row_caption_bounds(bounds, popup.popup_dpi);
    let mut row = Row {
        bounds,
        text,
        ..Row::default()
    };
    if width <= 4 || popup.client.height() <= 4 {
        *out = row;
        return true;
    }

    let confirming = flags & CONFIRMING != 0;
    let edge = popup.client.right - 2 - control(6);
    let mut edit = Rect::new(control(10), row_top, width - control(10), row_bottom);
    if confirming {
        if flags & HAS_ACTIONS != 0 {
            let width = control(58);
            let confirm_right = edge - width - control(6);
            row.primary = Rect::new(
                confirm_right - width,
                row_top + 3,
                confirm_right,
                row_bottom - 3,
            );
            row.secondary = Rect::new(edge - width, row_top + 3, edge, row_bottom - 3);
        }
        text.right = text
            .right
            .min(row.primary.left.min(row.secondary.left) - paint(6));
    } else if flags & (DELETE | RENAME) != 0 {
        let size = control(16).clamp(12, (popup.item_height - 4).max(12));
        let top = row_top + (popup.item_height - size) / 2;
        let has_delete = flags & DELETE != 0;
        let has_rename = flags & RENAME != 0;
        let rename_right = if has_delete {
            edge - size - control(6)
        } else {
            edge
        };
        if has_delete {
            row.primary = Rect::new(edge - size, top, edge, top + size);
        }
        if has_rename {
            row.secondary = Rect::new(rename_right - size, top, rename_right, top + size);
        }
        let leftmost = if has_rename {
            row.secondary.left
        } else {
            row.primary.left
        };
        text.right = leftmost - paint(6);
        edit.right = leftmost - control(6);
    }

    let (edit_x, edit_y) = (control(4), control(2));
    edit.left += edit_x;
    edit.right -= edit_x;
    edit.top += edit_y;
    edit.bottom -= edit_y;
    if edit.bottom <= edit.top + 6 {
        edit.top = row_top + 2;
        edit.bottom = row_bottom - 2;
    }
    row.edit = edit;
    row.text = text;
    *out = row;
    true
}

#[derive(Default)]
#[repr(C)]
pub struct FaceGeometry {
    pub arrow: Rect,
    arrow_inner: Rect,
    pub text: Rect,
    pub save: Rect,
    pub revert: Rect,
    pub save_draw: Rect,
    pub revert_draw: Rect,
    radius: i32,
    chevron: i32,
}

fn inset(rect: Rect, pixels: i32) -> Rect {
    Rect::new(
        rect.left + pixels,
        rect.top + pixels,
        rect.right - pixels,
        rect.bottom - pixels,
    )
}

fn scaled_icon(rect: Rect, progress: f32) -> Rect {
    let cx = (rect.left + rect.right) / 2;
    let cy = (rect.top + rect.bottom) / 2;
    let progress = progress.clamp(0.0, 1.0);
    let width = ((rect.width() as f32 * progress).round() as i32).max(1);
    let height = ((rect.height() as f32 * progress).round() as i32).max(1);
    let left = cx - width / 2;
    let top = cy - height / 2;
    Rect::new(left, top, left + width, top + height)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_combo_face_geometry_v1(
    bounds: &Rect,
    dpi: u32,
    icon: u32,
    progress: f32,
    out: &mut FaceGeometry,
) {
    let arrow_left = (bounds.right - scale(dpi, 26).clamp(18, 34)).max(bounds.left);
    let arrow = Rect {
        left: arrow_left,
        ..*bounds
    };
    *out = FaceGeometry {
        arrow,
        arrow_inner: inset(arrow, 1),
        text: Rect::new(
            bounds.left + scale(dpi, 10),
            bounds.top,
            arrow_left,
            bounds.bottom,
        ),
        radius: scale(dpi, 8).clamp(4, 12),
        chevron: scale(dpi, 5).clamp(3, 8),
        ..FaceGeometry::default()
    };

    let height = bounds.height();
    if icon == 0 || progress <= 0.001 || bounds.width() <= 4 || height <= 4 {
        return;
    }
    let size = scale(dpi, 14).clamp(10, (height - 6).max(10));
    let right = arrow_left - scale(dpi, 6);
    let left = right - size;
    let top = bounds.top + (height - size) / 2;
    if left < bounds.left + 2 {
        return;
    }

    let gap = scale(dpi, 6);
    out.save = Rect::new(left, top, right, top + size);
    out.save_draw = scaled_icon(out.save, progress);
    out.text.right = left - gap;
    // The second icon exists only for SaveAndRevert, and only when it fits.
    let revert_right = left - gap;
    if icon == 2 && revert_right - size >= bounds.left + 2 {
        out.revert = Rect::new(revert_right - size, top, revert_right, top + size);
        out.revert_draw = scaled_icon(out.revert, progress);
        out.text.right = out.revert.left - gap;
    }
}

/// The closed face and arrow are drawn from the same bounds as the pointer and caption.
/// `progress` is the current arrow rotation and border accent, from closed to open.
pub fn raster_face(
    width: u32,
    height: u32,
    dpi: u32,
    colors: [u32; 5],
    hovered: bool,
    arrow_hot: bool,
    progress: f32,
) -> Option<tiny_skia::Pixmap> {
    use crate::ui_raster::{fill, rounded_rect, stroke};
    use tiny_skia::{PathBuilder, Pixmap, Rect as RasterRect};

    if width < 2 || height < 2 || width.checked_mul(height)? > 4_194_304 {
        return None;
    }
    let [panel, control, border, accent, muted] = colors.map(|color| {
        let [red, green, blue, _] = color.to_le_bytes();
        [red, green, blue, 255]
    });
    let bounds = Rect::new(0, 0, width as i32, height as i32);
    let mut geometry = FaceGeometry::default();
    halljoy_combo_face_geometry_v1(&bounds, dpi, 0, 0.0, &mut geometry);
    let mut image = Pixmap::new(width, height)?;
    image.fill(tiny_skia::Color::from_rgba8(
        panel[0], panel[1], panel[2], 255,
    ));
    let face = rounded_rect(
        RasterRect::from_xywh(0.5, 0.5, width as f32 - 1.0, height as f32 - 1.0)?,
        geometry.radius as f32 / 2.0,
    )?;
    let brighten = |[r, g, b, a]: [u8; 4], step| {
        [
            r.saturating_add(step),
            g.saturating_add(step),
            b.saturating_add(step),
            a,
        ]
    };
    let mut target = image.as_mut();
    fill(&mut target, &face, control, None);
    if arrow_hot {
        let r = geometry.arrow_inner;
        let clip = RasterRect::from_xywh(
            r.left as f32,
            r.top as f32,
            r.width() as f32,
            r.height() as f32,
        );
        if clip.is_some() {
            fill(&mut target, &face, brighten(control, 10), clip);
        }
    }
    let amount = progress.clamp(0.0, 1.0);
    let border_base = if hovered {
        brighten(border, 18)
    } else {
        border
    };
    let border_color = std::array::from_fn(|i| {
        lerp(f32::from(border_base[i]), f32::from(accent[i]), amount).round() as u8
    });
    stroke(&mut target, &face, border_color, 1.0);
    let arrow = geometry.arrow;
    if arrow.left > 0 && height > 4 {
        let separator = RasterRect::from_xywh(arrow.left as f32, 2.0, 1.0, height as f32 - 4.0)?;
        fill(
            &mut target,
            &PathBuilder::from_rect(separator),
            border,
            None,
        );
    }
    let size = geometry
        .chevron
        .min((arrow.width() - 3) / 2)
        .min((bounds.height() - 3) / 2);
    if size > 0 {
        let x = ((arrow.left + arrow.right) / 2) as f32;
        let y = ((arrow.top + arrow.bottom) / 2) as f32;
        let size = size as f32;
        let (sin, cos) = (amount * std::f32::consts::PI).sin_cos();
        let point = |dx: f32, dy: f32| {
            (
                x + (dx * cos - dy * sin).round(),
                y + (dx * sin + dy * cos).round(),
            )
        };
        let mut path = PathBuilder::new();
        let (px, py) = point(-size, -size / 2.0);
        path.move_to(px, py);
        for (dx, dy) in [(0.0, size / 2.0), (size, -size / 2.0)] {
            let (px, py) = point(dx, dy);
            path.line_to(px, py);
        }
        if let Some(path) = path.finish() {
            let chevron = if arrow_hot {
                brighten(muted, 25)
            } else {
                muted
            };
            stroke(&mut target, &path, chevron, 2.0);
        }
    }
    Some(image)
}

pub fn row_colors(
    accent: u32,
    text: u32,
    hot: bool,
    selected: bool,
    confirming: bool,
) -> (Option<u32>, u32) {
    use crate::ui_palette::colorref;
    let fill = if confirming {
        Some(colorref([61, 34, 40]))
    } else if hot {
        Some(accent)
    } else if selected {
        Some(colorref([55; 3]))
    } else {
        None
    };
    let text = if hot && !confirming {
        colorref([12; 3])
    } else {
        text
    };
    (fill, text)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_combo_row_colors_v1(
    accent: u32,
    text: u32,
    hot: bool,
    selected: bool,
    confirming: bool,
    out_text: &mut u32,
) -> u32 {
    let (fill, text) = row_colors(accent, text, hot, selected, confirming);
    *out_text = text;
    fill.unwrap_or(u32::MAX)
}

fn fraction(start: u32, now: u32, duration: u32) -> f32 {
    (now.wrapping_sub(start) as f32 / duration.max(1) as f32).clamp(0.0, 1.0)
}

fn ease_out(t: f32) -> f32 {
    let rest = 1.0 - t;
    1.0 - rest * rest * rest
}

fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        let u = -2.0 * t + 2.0;
        1.0 - (u * u * u) * 0.5
    }
}

fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

#[repr(C)]
pub struct ScalarFrame {
    value: f32,
    finished: u32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_combo_scalar_frame_v1(
    start: u32,
    now: u32,
    duration: u32,
    from: f32,
    to: f32,
    out: &mut ScalarFrame,
) {
    let t = fraction(start, now, duration);
    let finished = t >= 1.0 - 1e-4;
    *out = ScalarFrame {
        value: if finished {
            to
        } else {
            lerp(from, to, ease_out(t))
        },
        finished: u32::from(finished),
    };
}

#[repr(C)]
pub struct PopupFrame {
    y: i32,
    alpha: u32,
    position: f32,
    finished: u32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_combo_popup_frame_v1(
    start: u32,
    now: u32,
    duration: u32,
    start_y: i32,
    target_y: i32,
    from_position: f32,
    from_alpha: u32,
    closing: bool,
    out: &mut PopupFrame,
) {
    let t = fraction(start, now, duration);
    let finished = t >= 1.0 - 1e-4;
    let phase = if finished { 1.0 } else { ease_out(t) };
    let to_position = if closing { 0.0 } else { 1.0 };
    let to_alpha = if closing { 0.0 } else { 255.0 };
    let position = lerp(from_position, to_position, phase);
    *out = PopupFrame {
        y: lerp(start_y as f32, target_y as f32, position).round() as i32,
        alpha: lerp(from_alpha as f32, to_alpha, phase).round() as u32,
        position,
        finished: u32::from(finished),
    };
}

#[repr(C)]
pub struct SelectionFrame {
    old_y: f32,
    new_y: f32,
    old_alpha: u32,
    new_alpha: u32,
    finished: u32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_combo_selection_frame_v1(
    start: u32,
    now: u32,
    duration: u32,
    distance: f32,
    direction: i32,
    out: &mut SelectionFrame,
) {
    let t = fraction(start, now, duration);
    let e = ease_in_out(t);
    let distance = if distance > 0.0 { distance } else { 22.0 };
    let direction = if direction >= 0 { 1.0 } else { -1.0 };
    *out = SelectionFrame {
        old_y: -direction * distance * e,
        new_y: direction * distance * (1.0 - e),
        old_alpha: ((1.0 - e) * 255.0).round() as u32,
        new_alpha: (e * 255.0).round() as u32,
        finished: u32::from(t >= 1.0 - 1e-4),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_item_metrics_scale_and_leave_safe_bounds_on_narrow_rows() {
        assert_eq!(halljoy_combo_item_height_v1(24, 0, 28), 24);
        assert_eq!(halljoy_combo_item_height_v1(24, 3, 28), 10);
        assert_eq!(halljoy_combo_item_height_v1(0, 0, 28), 28);
        let row = Rect::new(0, 7, 100, 25);
        assert_eq!(row_caption_bounds(row, 96), Rect::new(10, 7, 90, 25));
        assert_eq!(row_caption_bounds(row, 144), Rect::new(15, 7, 85, 25));
        assert_eq!(
            row_caption_bounds(Rect::new(3, 7, 9, 25), 192),
            Rect::new(6, 7, 6, 25)
        );
    }

    #[test]
    fn raster_face_scroll_indicator_rotates_and_keeps_corners() {
        use crate::ui_palette::{ACCENT, BORDER, CONTROL, MUTED, PANEL, colorref};
        let palette = [PANEL, CONTROL, BORDER, ACCENT, MUTED].map(colorref);
        let closed = raster_face(150, 22, 96, palette, false, false, 0.0).unwrap();
        let open = raster_face(150, 22, 96, palette, true, true, 1.0).unwrap();
        assert_eq!(closed.pixel(0, 0), open.pixel(0, 0));
        assert_eq!(closed.pixel(20, 10), open.pixel(20, 10));
        assert_ne!(closed.pixel(130, 9), open.pixel(130, 9));
        assert_ne!(closed.data(), open.data());
        for width in 2..40 {
            assert!(raster_face(width, 22, 192, palette, false, false, 0.0).is_some());
        }
    }

    #[test]
    fn face_reserves_space_for_save_and_revert_without_moving_the_arrow() {
        let bounds = Rect::new(13, 17, 213, 45);
        let mut face = FaceGeometry::default();
        halljoy_combo_face_geometry_v1(&bounds, 96, 2, 0.5, &mut face);
        assert_eq!(face.arrow, Rect::new(187, 17, 213, 45));
        assert_eq!(face.save, Rect::new(167, 24, 181, 38));
        assert_eq!(face.revert, Rect::new(147, 24, 161, 38));
        assert_eq!(face.save_draw, Rect::new(171, 28, 178, 35));
        assert_eq!(face.text.right, 141);
        halljoy_combo_face_geometry_v1(&bounds, 96, 2, 0.0, &mut face);
        assert_eq!(face.text.right, 187);
        assert_eq!(face.save, Rect::default());
    }

    #[test]
    fn popup_close_starts_from_the_last_opening_sample() {
        let mut frame = PopupFrame {
            y: 0,
            alpha: 0,
            position: 0.0,
            finished: 0,
        };
        let start = u32::MAX - 20;
        halljoy_combo_popup_frame_v1(start, 7, 140, -208, -200, 0.0, 0, false, &mut frame);
        let (y, alpha, position) = (frame.y, frame.alpha, frame.position);
        assert!(alpha > 0 && alpha < 255);
        halljoy_combo_popup_frame_v1(7, 7, 110, -208, -200, position, alpha, true, &mut frame);
        assert_eq!((frame.y, frame.alpha), (y, alpha));
        halljoy_combo_popup_frame_v1(7, 117, 110, -208, -200, position, alpha, true, &mut frame);
        assert_eq!((frame.y, frame.alpha, frame.finished), (-208, 0, 1));
    }

    #[test]
    fn retained_face_consumes_the_release_of_a_closing_press() {
        let mut pending = 0;
        let mut step =
            |hit, down, dropped| halljoy_combo_face_click_v1(&mut pending, hit, down, dropped);
        assert_eq!(step(1, false, false), FaceAction::None);
        assert_eq!(step(1, true, true), FaceAction::Close);
        assert_eq!(step(1, false, false), FaceAction::None);
        assert_eq!(step(1, true, false), FaceAction::None);
        assert_eq!(step(2, false, false), FaceAction::None);
        assert_eq!(step(1, true, false), FaceAction::None);
        assert_eq!(step(1, false, false), FaceAction::Activate);
        assert_eq!(step(1, false, false), FaceAction::None);
    }

    #[test]
    fn wheel_accumulates_detents_and_clamps_only_the_viewport() {
        let mut partial = 0;
        assert_eq!(halljoy_combo_wheel_v1(0, 5, 15, -90, 2, &mut partial), 0);
        assert_eq!(partial, -90);
        assert_eq!(halljoy_combo_wheel_v1(0, 5, 15, -30, 2, &mut partial), 2);
        assert_eq!(partial, 0);
        assert_eq!(
            halljoy_combo_wheel_v1(2, 5, 15, -240, u32::MAX, &mut partial),
            10
        );
        assert_eq!(halljoy_combo_wheel_v1(10, 5, 15, -960, 3, &mut partial), 15);
        assert_eq!(halljoy_combo_wheel_v1(0, 5, 0, -120, 3, &mut partial), 0);
        assert_eq!(halljoy_combo_wheel_v1(3, 5, 15, -120, 0, &mut partial), 3);
        assert_eq!(partial, 0);
    }

    #[test]
    fn popup_rows_keep_one_geometry_for_labels_actions_and_inline_edit() {
        let popup = Popup {
            client: Rect::new(0, 0, 300, 102),
            count: 15,
            rows: 5,
            top: 4,
            item_height: 20,
            control_dpi: 96,
            popup_dpi: 96,
        };
        let mut row = Row::default();
        assert!(!halljoy_combo_popup_row_v1(&popup, 3, 0, &mut row));
        assert!(halljoy_combo_popup_row_v1(
            &popup,
            6,
            DELETE | RENAME,
            &mut row
        ));
        assert_eq!(row.bounds, Rect::new(0, 40, 300, 60));
        assert_eq!(row.primary, Rect::new(276, 42, 292, 58));
        assert_eq!(row.secondary, Rect::new(254, 42, 270, 58));
        assert_eq!(row.text, Rect::new(10, 40, 248, 60));
        assert_eq!(row.edit, Rect::new(14, 42, 244, 58));
        assert!(halljoy_combo_popup_row_v1(
            &popup,
            6,
            CONFIRMING | HAS_ACTIONS,
            &mut row
        ));
        assert_eq!(row.primary, Rect::new(170, 43, 228, 57));
        assert_eq!(row.secondary, Rect::new(234, 43, 292, 57));
        assert_eq!(halljoy_combo_row_at_v1(15, 4, 5, 20, 59), 6);
        assert_eq!(halljoy_combo_row_at_v1(15, 4, 5, 20, 101), -1);
        assert_eq!(halljoy_combo_reveal_v1(4, 10, 5, 10), 6);
    }
}
