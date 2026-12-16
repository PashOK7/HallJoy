//! Positions and miniature reset graphs for both response curve editors.
use super::{EditorWidths, halljoy_config_editor_layout};
use crate::ui_raster::{fill, rounded_rect, stroke};
use crate::ui_scene::{Rect, scale};
use tiny_skia::{PathBuilder, Pixmap, Rect as BoxF};

#[repr(C)]
pub struct Toolbar {
    pub mode_label: Rect,
    pub mode: Rect,
    pub preset_label: Rect,
    pub preset: Rect,
    pub reset: Rect,
}

impl Toolbar {
    pub fn keyboard(dpi: u32, width: i32, labels: [i32; 2], contents: [i32; 2]) -> Self {
        let s = |n| scale(dpi, n);
        let x = s(12);
        // The page adapter has already applied the outer margins.
        let row = halljoy_config_editor_layout(
            dpi,
            width + x + s(21),
            s(252),
            width,
            0,
            &EditorWidths {
                mode_label: labels[0],
                preset_label: labels[1],
                mode: contents[0] + s(48),
                preset: contents[1] + s(64),
            },
        );
        let local = |r: Rect| Rect::new(r.left - x, r.top, r.right - x, r.bottom);
        Self {
            mode_label: local(row.mode_label),
            mode: local(row.mode),
            preset_label: local(row.preset_label),
            preset: local(row.preset),
            reset: local(row.reset),
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_mouse_toolbar(
    dpi: u32,
    x: i32,
    y: i32,
    width: i32,
    label: i32,
    mode: i32,
) -> Toolbar {
    let s = |n| scale(dpi, n);
    let w = width.max(0);
    let size = s(28).min(w);
    let gap = s(8).min(w - size);
    let available = w - size - gap;
    let left = x + (label + s(8)).min((available - s(28)).max(0));
    let right = (left + s(160).max(mode + s(28))).min(x + available);
    Toolbar {
        mode_label: Rect::new(x, y + s(6), left, y + s(28)),
        mode: Rect::new(left, y, right, y + s(28)),
        preset_label: Rect::default(),
        preset: Rect::default(),
        reset: Rect::new(right + gap, y, right + gap + size, y + s(28)),
    }
}

pub fn reset_enabled(curve: &crate::curve_graph::Definition) -> bool {
    let mut line = *curve;
    crate::curve_history::reset_curve(&mut line);
    !crate::curve_history::same_curve(curve, &line, 1e-3)
}

pub fn reset_image(
    width: u32,
    height: u32,
    dpi: u32,
    accent: u32,
    hot: bool,
    pressed: bool,
    enabled: bool,
) -> Option<Pixmap> {
    use tiny_skia::{
        Color, FillRule, GradientStop, LinearGradient, Paint, Point, SpreadMode, Transform,
    };
    if width.min(height) < 4 || width.max(height) > 256 {
        return None;
    }
    let mut bitmap = Pixmap::new(width, height)?;
    let (w, h) = (width as f32, height as f32);
    let mut target = bitmap.as_mut();
    let hot = enabled && hot;
    let pressed = enabled && pressed;
    let body = rounded_rect(
        BoxF::from_xywh(0.5, 0.5, w - 1., h - 1.)?,
        scale(dpi, 4).clamp(2, 6) as f32,
    )?;
    let gray = |v| [v, v, v, 255];
    fill(
        &mut target,
        &body,
        gray(if pressed {
            40
        } else if hot {
            44
        } else {
            34
        }),
        None,
    );
    stroke(&mut target, &body, gray(if hot { 88 } else { 70 }), 1.);
    let [r, g, b, _] = accent.to_le_bytes();
    let inset = w.min(h) * 0.24;
    let nudge = if pressed { 0.5 } else { 0.0 };
    let (top, bottom) = (inset + nudge, h - inset + nudge);
    let mut path = PathBuilder::new();
    path.move_to(inset, bottom);
    path.line_to(w - inset, top);
    let diagonal = path.finish()?;
    let mut path = PathBuilder::new();
    path.move_to(inset, bottom);
    path.line_to(w - inset, top);
    path.line_to(w - inset, bottom);
    path.close();
    let mut paint = Paint::default();
    paint.shader = LinearGradient::new(
        Point::from_xy(0., top - 0.5),
        Point::from_xy(0., bottom + 0.5),
        vec![
            GradientStop::new(
                0.,
                Color::from_rgba8(r, g, b, if enabled { 200 } else { 60 }),
            ),
            GradientStop::new(
                1.,
                Color::from_rgba8(r, g, b, if enabled { 25 } else { 10 }),
            ),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    )?;
    target.fill_path(
        &path.finish()?,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    let alpha = if !enabled {
        70
    } else if hot {
        255
    } else {
        200
    };
    stroke(
        &mut target,
        &diagonal,
        [r, g, b, alpha],
        (scale(dpi, 2) as f32).max(1.5),
    );
    Some(bitmap)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_toolbars_keep_actions_inside_the_editor() {
        for dpi in [96, 120, 144, 192, 288] {
            let s = |n| scale(dpi, n);
            for w in [110, 220, 375, 520, 835].map(s) {
                let k = Toolbar::keyboard(dpi, w, [s(67), s(84)], [s(110), s(70)]);
                let m = halljoy_config_mouse_toolbar(dpi, 0, 0, w, s(89), s(90));
                for bar in [&k, &m] {
                    assert!(bar.mode_label.right <= bar.mode.left && bar.mode.right <= w);
                    assert!(bar.reset.right <= w && bar.reset.width() == s(28));
                    assert_eq!(
                        bar.mode.intersect(bar.reset).width()
                            * bar.mode.intersect(bar.reset).height(),
                        0
                    );
                }
                assert!(k.preset.right <= k.reset.left && k.preset_label.right <= k.preset.left);
                assert_eq!(k.preset.top > 0, w < s(500));
            }
        }
    }

    #[test]
    fn reset_graph_uses_the_editor_color_and_fades_downwards() {
        for size in [28, 42, 56, 84] {
            for color in [0x00aaff, 0xffa658] {
                let image =
                    reset_image(size, size, size * 96 / 28, color, false, false, true).unwrap();
                let channel = |y| {
                    let p = image.pixel(size * 7 / 10, y).unwrap();
                    if color == 0x00aaff { p.red() } else { p.blue() }
                };
                assert!(channel(size * 4 / 10) > channel(size * 6 / 10));
                assert!(channel(size * 6 / 10) > channel(size * 9 / 10));
                assert_eq!(image.pixel(0, 0).unwrap().alpha(), 0);
            }
        }
    }
}
