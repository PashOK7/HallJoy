use std::sync::OnceLock;

use crate::ui_scene::{Rect, scale};
use tiny_skia::{Paint, PathBuilder, Pixmap, Stroke, Transform};

pub(crate) const WIDTH: i32 = 128;
pub(crate) const HEIGHT: i32 = 252;
const RASTER_SCALE: u32 = 2;
pub const FIRST_HID: u16 = 240;
pub const WHEEL_UP: u16 = 245;
pub const WHEEL_DOWN: u16 = 246;
pub const CAPTIONS: [&str; 7] = ["LMB", "RMB", "MMB", "X1", "X2", "W+", "W-"];

// One presentation clock for the preview, the tabs below it and the
// binding section. A delayed wake must not consume the whole animation.
#[repr(C)]
#[derive(Default)]
pub struct Visibility {
    last: u32,
    elapsed: u32,
    from: f32,
    progress: f32,
    target: bool,
}

impl Visibility {
    const DURATION_MS: u32 = 210;
    pub(crate) const MAX_STEP_MS: u32 = 24;

    pub fn new(visible: bool) -> Self {
        let progress = visible as u8 as f32;
        Self { from: progress, progress, target: visible, ..Self::default() }
    }

    pub fn progress(&self) -> f32 {
        self.progress
    }

    pub fn sample(&mut self, now: u32, visible: bool) -> (f32, bool) {
        let goal = visible as u8 as f32;
        if visible != self.target {
            // Start at the last displayed position, even after a stalled frame.
            self.from = self.progress;
            self.elapsed = 0;
            self.target = visible;
        } else if self.progress != goal {
            let delta = now.wrapping_sub(self.last).min(Self::MAX_STEP_MS);
            self.elapsed = (self.elapsed + delta).min(Self::DURATION_MS);
            self.progress = if self.elapsed == Self::DURATION_MS {
                goal
            } else {
                crate::settings_pages::halljoy_settings_reveal_v1(self.from, visible, self.elapsed)
            };
        }
        self.last = now;
        (self.progress, self.progress != goal)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mouse_visibility_v1(
    motion: &mut Visibility, now: u32, visible: bool, snap: bool,
) -> bool {
    if snap {
        *motion = Visibility::new(visible);
        return false;
    }
    motion.sample(now, visible).1
}

// Shared paint and input rectangles, in mouse HID order.
const SLOTS: [Rect; 7] = [
    Rect::new(16, 26, 46, 80),  // Left click
    Rect::new(82, 26, 112, 80), // Right click
    Rect::new(49, 41, 79, 65),  // Wheel click
    Rect::new(9, 86, 35, 110),  // Front thumb button
    Rect::new(9, 123, 35, 147), // Rear thumb button
    Rect::new(49, 13, 79, 37),  // Wheel up
    Rect::new(49, 69, 79, 93),  // Wheel down
];

#[derive(Default)]
#[repr(C)]
pub struct MousePreviewLayout {
    pub body: Rect,
    pub slots: [Rect; 7],
}

fn layout(panel: Rect, dpi: u32) -> MousePreviewLayout {
    let margin = scale(dpi, 4);
    let available_width = (panel.width() - 2 * margin).max(0);
    let height = (panel.height() - 2 * margin)
        .clamp(0, scale(dpi, HEIGHT))
        .min(available_width * HEIGHT / WIDTH);
    let width = height * WIDTH / HEIGHT;
    let left = panel.left + (panel.width() - width) / 2;
    let top = panel.top + (panel.height() - height) / 2;
    layout_in_body(Rect::new(left, top, left + width, top + height))
}

pub(crate) fn layout_in_body(body: Rect) -> MousePreviewLayout {
    let width = body.width();
    let height = body.height();
    if width == 0 || height == 0 {
        return MousePreviewLayout::default();
    }
    let left = body.left;
    let top = body.top;
    let x = |px| (px * width + WIDTH / 2) / WIDTH;
    let y = |px| (px * height + HEIGHT / 2) / HEIGHT;
    MousePreviewLayout {
        body,
        slots: SLOTS.map(|r| {
            let cx = left + x((r.left + r.right) / 2);
            let cy = top + y((r.top + r.bottom) / 2);
            let half_width = x(r.width() / 2);
            let half_height = y(r.height() / 2);
            Rect::new(
                cx - half_width,
                cy - half_height,
                cx + half_width,
                cy + half_height,
            )
        }),
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_mouse_preview_layout_v1(
    panel: &Rect,
    dpi: u32,
    out: &mut MousePreviewLayout,
) {
    *out = layout(*panel, dpi);
}

pub(crate) fn shell_outline() -> Option<tiny_skia::Path> {

    // Trace the silhouette in photo coordinates. Only gaps open to the
    // background are part of the path.
    let mut outline = PathBuilder::new();
    outline.move_to(304.5, 20.0);
    outline.line_to(304.5, 32.5);
    outline.quad_to(304.5, 34.0, 306.0, 34.0);
    outline.line_to(311.0, 34.0);
    outline.quad_to(312.5, 34.0, 312.5, 32.5);
    outline.line_to(312.5, 20.0);

    // Right front button and the notch where it meets the shell.
    outline.cubic_to(364.0, 21.0, 438.0, 54.0, 454.8, 84.0);
    outline.quad_to(455.9, 88.4, 455.9, 99.0);
    outline.quad_to(455.9, 106.0, 458.9, 103.5);
    outline.line_to(463.6, 96.0);
    outline.quad_to(464.7, 94.7, 466.2, 100.0);
    outline.cubic_to(472.0, 113.0, 475.0, 139.0, 475.0, 177.0);
    outline.cubic_to(476.0, 248.0, 467.0, 354.0, 468.0, 408.0);
    outline.cubic_to(469.0, 438.0, 474.0, 469.0, 474.0, 503.0);
    outline.cubic_to(474.0, 541.0, 470.0, 574.0, 452.0, 611.0);
    outline.cubic_to(427.0, 665.0, 367.0, 704.0, 305.0, 704.0);
    outline.cubic_to(237.0, 704.0, 176.0, 658.0, 152.0, 603.0);
    outline.cubic_to(140.0, 575.0, 135.0, 545.0, 135.0, 511.0);
    outline.cubic_to(135.0, 478.0, 137.5, 455.0, 141.0, 435.0);

    // Follow the two thumb button edges, including the recess between them.
    outline.quad_to(142.0, 429.0, 140.0, 424.0);
    outline.cubic_to(139.0, 402.0, 139.2, 365.0, 139.8, 343.0);
    outline.quad_to(140.0, 336.0, 144.6, 332.0);
    outline.quad_to(145.5, 330.0, 142.1, 327.1);
    outline.cubic_to(137.8, 323.0, 136.0, 274.0, 136.4, 246.0);
    outline.quad_to(136.7, 232.0, 141.0, 230.5);
    outline.cubic_to(140.7, 212.0, 139.5, 190.0, 140.0, 177.0);

    // Left shoulder and front button.
    outline.cubic_to(140.0, 138.0, 145.4, 109.0, 151.0, 97.0);
    outline.quad_to(152.5, 91.0, 153.7, 93.8);
    outline.quad_to(155.0, 97.0, 156.5, 102.0);
    outline.quad_to(158.5, 104.8, 160.3, 98.0);
    outline.quad_to(160.3, 87.6, 161.5, 82.4);
    outline.cubic_to(186.0, 48.0, 259.0, 21.0, 304.5, 20.0);
    outline.close();

    let photo_to_preview =
        Transform::from_row(1.0 / 2.8, 0.0, 0.0, 1.0 / 2.8, -126.0 / 2.8, -9.0 / 2.8);
    outline.finish()?.transform(photo_to_preview)
}

fn draw_shell() -> Option<Vec<u8>> {
    let mut image = Pixmap::new(WIDTH as u32 * RASTER_SCALE, HEIGHT as u32 * RASTER_SCALE)?;
    let outline = shell_outline()?;
    let device_scale = Transform::from_scale(RASTER_SCALE as f32, RASTER_SCALE as f32);
    let mut paint = Paint::default();
    paint.set_color_rgba8(109, 112, 117, 255);
    let stroke = Stroke {
        width: 1.45,
        ..Stroke::default()
    };
    image.stroke_path(&outline, &paint, &stroke, device_scale, None);

    // The Windows canvas uploads premultiplied BGRA, while tiny-skia paints RGBA.
    let mut pixels = image.take();
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(pixels)
}

const SHELL_SIZE: [u32; 2] = [WIDTH as u32 * RASTER_SCALE, HEIGHT as u32 * RASTER_SCALE];

pub fn mouse_shell() -> Option<([u32; 2], &'static [u8])> {
    static PIXELS: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    Some((SHELL_SIZE, PIXELS.get_or_init(draw_shell).as_deref()?))
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_mouse_preview_bgra_v1(width: &mut u32, height: &mut u32) -> *const u8 {
    [*width, *height] = SHELL_SIZE;
    mouse_shell().map_or(std::ptr::null(), |(_, pixels)| pixels.as_ptr())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freshly_loaded_visibility_and_mid_animation_reversals_keep_the_same_geometry() {
        let mut visibility = Visibility::new(true);
        assert_eq!(visibility.sample(0, true), (1.0, false));
        assert_eq!(visibility.sample(20, false), (1.0, true));
        for now in (30..110).step_by(10) {
            assert!(visibility.sample(now, false).1);
        }
        let (halfway, _) = visibility.sample(110, false);
        assert!(halfway > 0.0 && halfway < 1.0);
        assert_eq!(visibility.sample(110, true), (halfway, true));
        for now in (120..320).step_by(10) {
            assert!(visibility.sample(now, true).1);
        }
        assert_eq!(visibility.sample(320, true), (1.0, false));
        assert_eq!(visibility.sample(321, true), (1.0, false));
    }

    #[test]
    fn stalls_and_repeated_reversals_preserve_presented_binding_geometry() {
        let mut motion = Visibility::default();
        let mut now = u32::MAX - 12;
        assert!(halljoy_mouse_visibility_v1(&mut motion, now, true, false));
        for visible in [true, false, true, false] {
            let prior = motion.progress();
            now = now.wrapping_add(500);
            if visible != motion.target {
                assert!(motion.sample(now, visible).1);
                assert_eq!(motion.progress(), prior);
            }
            for _ in 0..5 {
                now = now.wrapping_add(400);
                let last = motion.progress();
                assert!(halljoy_mouse_visibility_v1(&mut motion, now, visible, false));
                let step = motion.progress() - last;
                assert_eq!(step > 0., visible);
                assert!(step.abs() < 0.32);
            }
        }
        for _ in 0..20 {
            now = now.wrapping_add(10);
            motion.sample(now, false);
        }
        assert_eq!(motion.sample(now, false), (0., false));
        assert!(!halljoy_mouse_visibility_v1(&mut motion, now, true, true));
        assert_eq!(motion.progress(), 1.);
    }

    #[test]
    fn mouse_outline_has_a_transparent_interior_and_no_internal_artwork() {
        let pixels = draw_shell().unwrap();
        let stride = WIDTH as usize * RASTER_SCALE as usize;
        assert_eq!(
            pixels.len(),
            stride * HEIGHT as usize * RASTER_SCALE as usize * 4
        );
        assert_eq!(pixels[3], 0);
        for y in [40, 100, 145, 210] {
            let at = y * RASTER_SCALE as usize * stride * 4;
            let row = &pixels[at..at + stride * 4];
            let mut covered = false;
            let mut runs = 0;
            for pixel in row.chunks_exact(4) {
                let next = pixel[3] != 0;
                runs += usize::from(next && !covered);
                covered = next;
            }
            assert_eq!(runs, 2, "scanline {y}");
            assert_eq!(row[(stride / 2) * 4 + 3], 0);
        }
    }

    #[test]
    fn mouse_outline_preserves_front_gaps_and_thumb_button_recess() {
        let pixels = draw_shell().unwrap();
        let stride = WIDTH as usize * RASTER_SCALE as usize;
        let photo_to_raster = |position: f32, origin: f32| {
            ((position - origin) / 2.8 * RASTER_SCALE as f32).round() as usize
        };
        let row = |y| {
            let at = photo_to_raster(y, 9.0) * stride * 4;
            &pixels[at..at + stride * 4]
        };
        let alpha = |x, y| row(y)[photo_to_raster(x, 126.0) * 4 + 3];
        let left_edge = |y| {
            row(y)
                .chunks_exact(4)
                .position(|rgba| rgba[3] >= 128)
                .unwrap()
        };

        // The middle slit is open at the tip and meets the outline at its base.
        assert_eq!(alpha(308.5, 26.0), 0);
        assert!(alpha(304.5, 26.0) >= 128 && alpha(312.5, 26.0) >= 128);
        assert!(alpha(308.5, 34.0) >= 128);

        // At each shoulder, the contour has a visible opening between the
        // main button edge and the start of the outer shell.
        for (outer, gap, inner, y) in [(154.0, 157.0, 160.3, 95.0), (464.0, 459.0, 455.9, 97.0)] {
            assert!(alpha(outer, y) >= 128 && alpha(inner, y) >= 128);
            assert!(
                alpha(gap, y) < 128,
                "shoulder opening at ({gap}, {y}) has alpha {}",
                alpha(gap, y)
            );
        }

        assert!(left_edge(250.0) < left_edge(226.0));
        assert!(left_edge(250.0) < left_edge(331.0));
        assert!(left_edge(356.0) < left_edge(331.0));
    }

    #[test]
    fn mouse_targets_remain_distinct_and_inside_the_shell_at_multiple_scales() {
        for dpi in [96, 144, 192] {
            for height in [170, 230, 300] {
                let panel = Rect::new(3, 5, 3 + scale(dpi, 156), 5 + scale(dpi, height));
                let view = layout(panel, dpi);
                assert_eq!(panel.intersect(view.body), view.body);
                let [left, right, wheel, front, rear, up, down] = view.slots;
                assert_eq!((left.top, left.bottom), (right.top, right.bottom));
                assert_eq!(left.top + left.bottom, wheel.top + wheel.bottom);
                assert!(left.right < wheel.left && wheel.right < right.left);
                assert_eq!((up.left, up.right), (wheel.left, wheel.right));
                assert_eq!((down.left, down.right), (wheel.left, wheel.right));
                assert!(up.bottom < wheel.top && wheel.bottom < down.top);
                assert_eq!((front.left, front.right), (rear.left, rear.right));
                assert!(left.bottom < front.top && front.bottom < rear.top);
                for (i, slot) in view.slots.iter().enumerate() {
                    assert!(slot.width() >= scale(dpi, 16) && slot.height() >= scale(dpi, 12));
                    assert_eq!(view.body.intersect(*slot), *slot);
                    for other in &view.slots[..i] {
                        assert_eq!(
                            slot.intersect(*other).height() * slot.intersect(*other).width(),
                            0
                        );
                    }
                }
            }
        }
    }
}
