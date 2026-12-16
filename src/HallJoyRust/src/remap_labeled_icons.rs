use tiny_skia::{Path, PathBuilder, PixmapMut, Rect};

use super::accent;
use crate::{
    ui_raster::{ellipse_arc, fill, stroke},
    ui_text::Typeface,
};

pub(super) fn draw(
    target: &mut PixmapMut<'_>,
    action: usize,
    style: usize,
    pressed: bool,
    padding: f32,
    font: &Typeface<'_>,
) -> Option<()> {
    let cx = target.width() as f32 * 0.5;
    let cy = target.height() as f32 * 0.5;
    let size = target.width().min(target.height()) as f32;
    let pad = (size
        * match action {
            10..=13 => padding.clamp(0.06, 0.20),
            _ => padding.clamp(0.04, 0.30),
        })
    .round()
    .max(1.0);
    let diameter = size - 2.0 * pad;
    let accent = accent(style);
    let brighten = |rgb: [u8; 3]| rgb.map(|c| c.saturating_add(if pressed { 8 } else { 0 }));
    let tint_border = |ordinary| if style == 0 { ordinary } else { accent };
    let base = [124, 132, 141];
    let border = [140, 140, 140];

    let (text, bounds, em) = match action {
        10..=13 => {
            let (text, color, outline) = [
                ("A", [50, 200, 60], [40, 165, 40]),
                ("B", [255, 70, 70], [190, 50, 50]),
                ("X", [65, 120, 255], [30, 75, 210]),
                ("Y", [216, 164, 8], [161, 98, 7]),
            ][action - 10];
            let path = PathBuilder::from_oval(centered(cx, cy, diameter, diameter)?)?;
            let frame = tint_border(outline);
            fill(target, &path, opaque(brighten(color)), None);
            stroke(
                target,
                &path,
                opaque(frame),
                (size * 0.065).round().max(1.0),
            );
            (
                text,
                centered(cx, cy, size, size)?,
                diameter * 0.62,
            )
        }
        8 | 9 | 14 | 15 => {
            let trigger = action < 10;
            let h = diameter * if trigger { 0.90 } else { 0.65 };
            let bounds = centered(cx, cy, diameter, h)?;
            let small = h * 0.12;
            let mut corners = [[small; 2]; 4];
            if trigger {
                corners[0] = [diameter * 0.50, h * 0.85];
                corners[1] = corners[0];
            } else {
                corners[action - 14] = [diameter * 0.42, h * 0.95];
            }
            let path = asymmetric_tile(bounds, corners)?;
            fill(target, &path, opaque(base), None);
            stroke(
                target,
                &path,
                opaque(tint_border(border)),
                (size * if trigger { 0.055 } else { 0.06 }).round().max(1.0),
            );
            let text = match action {
                8 => "LT",
                9 => "RT",
                14 => "LB",
                _ => "RB",
            };
            // The two-letter label is width-limited, including on the taller triggers.
            (text, bounds, diameter * 0.50)
        }
        0..=7 | 19 | 20 => {
            let inner = diameter * 0.62;
            let outer_circle = PathBuilder::from_oval(centered(cx, cy, diameter, diameter)?)?;
            let cap = centered(cx, cy, inner, inner)?;
            let cap_circle = PathBuilder::from_oval(cap)?;
            let width = (size * 0.015).round().max(1.0);
            let active = opaque(brighten(accent));
            fill(target, &outer_circle, [60, 60, 60, 255], None);
            if action < 8 {
                let half = 50.0;
                let angle = [180.0, 0.0, 90.0, 270.0][action % 4] - half;
                let center = [cx, cy];
                let outer_radius = diameter * 0.5;
                let (sine, cosine) = (angle as f32).to_radians().sin_cos();
                let mut sector = PathBuilder::new();
                sector.move_to(cx + outer_radius * cosine, cy + outer_radius * sine);
                ellipse_arc(&mut sector, center, [outer_radius; 2], angle, 100.0);
                ellipse_arc(&mut sector, center, [inner * 0.5; 2], angle + 100.0, -100.0);
                sector.close();
                fill(target, &sector.finish()?, active, None);
            } else {
                fill(target, &outer_circle, active, None);
            }
            fill(target, &cap_circle, opaque(base), None);
            stroke(target, &cap_circle, opaque(border), width);
            stroke(target, &outer_circle, opaque(border), width);
            let text = if action == 19 || action < 4 { "L" } else { "R" };
            (text, cap, inner * 0.80)
        }
        _ => return None,
    };
    fill(
        target,
        &font.centered_label(text, bounds, em)?,
        [255; 4],
        None,
    );
    Some(())
}

fn asymmetric_tile(rect: Rect, mut corners: [[f32; 2]; 4]) -> Option<Path> {
    let (width, height) = (rect.width(), rect.height());
    for r in &mut corners {
        r[0] = r[0].clamp(0.0, width);
        r[1] = r[1].clamp(0.0, height);
    }
    for (a, b, axis, limit) in [
        (0, 1, 0, width),
        (3, 2, 0, width),
        (0, 3, 1, height),
        (1, 2, 1, height),
    ] {
        let sum = corners[a][axis] + corners[b][axis];
        if sum > limit {
            let scale = limit / sum;
            corners[a][axis] *= scale;
            corners[b][axis] *= scale;
        }
    }
    let [tl, tr, br, bl] = corners;
    let (l, t, r, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let mut path = PathBuilder::new();
    path.move_to(l + tl[0], t);
    ellipse_arc(&mut path, [r - tr[0], t + tr[1]], tr, 270.0, 90.0);
    ellipse_arc(&mut path, [r - br[0], b - br[1]], br, 0.0, 90.0);
    ellipse_arc(&mut path, [l + bl[0], b - bl[1]], bl, 90.0, 90.0);
    ellipse_arc(&mut path, [l + tl[0], t + tl[1]], tl, 180.0, 90.0);
    path.close();
    path.finish()
}

fn centered(cx: f32, cy: f32, w: f32, h: f32) -> Option<Rect> {
    Rect::from_xywh(cx - w * 0.5, cy - h * 0.5, w, h)
}

const fn opaque([r, g, b]: [u8; 3]) -> [u8; 4] {
    [r, g, b, 255]
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use tiny_skia::Pixmap;

    #[test]
    fn binding_label_ink_scales_with_the_tile() {
        let path = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("Fonts")
            .join("segoeuib.ttf");
        let bytes = std::fs::read(path).unwrap();
        let face = Typeface::from_bytes(&bytes).unwrap();
        for action in 0..=15 {
            let ink = |side: u32| {
                let mut tile = Pixmap::new(side, side).unwrap();
                draw(&mut tile.as_mut(), action, 0, false, 0.10, &face).unwrap();
                // Weight antialiased edge pixels instead of binarizing the glyph:
                // none of the fills or strokes have all three channels above 140.
                let mut coverage = 0.0;
                for (i, pixel) in tile.pixels().iter().enumerate() {
                    let white = pixel.red().min(pixel.green()).min(pixel.blue());
                    if white > 140 {
                        let x = i as u32 % side;
                        let y = i as u32 / side;
                        assert!(x > 0 && x + 1 < side && y > 0 && y + 1 < side);
                        coverage += f32::from(white - 140) / 115.0;
                    }
                }
                coverage / (side * side) as f32
            };
            let reference = ink(40);
            assert!(reference > 0.01);
            for side in [50, 60, 80, 120] {
                let ratio = ink(side) / reference;
                assert!((0.7..1.4).contains(&ratio), "{action} at {side}: {ratio}");
            }
        }
    }
}
