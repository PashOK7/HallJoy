//! Preset actions. All sizes are physical pixels, already scaled by the combo.
use crate::ui_raster::{ellipse_arc, fill, quarter_arc, stroke};
use tiny_skia::{PathBuilder, Pixmap, Rect};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u32)]
pub enum Icon {
    Save = 1,
    Revert,
    Rename,
    Delete,
}

impl Icon {
    pub fn rasterize(self, width: u32, height: u32, color: u32) -> Option<Pixmap> {
        if width.min(height) < 6 || width.max(height) > 512 {
            return None;
        }
        let mut bitmap = Pixmap::new(width, height)?;
        let mut target = bitmap.as_mut();
        let s = width.min(height) as f32;
        let (cx, cy) = (width as f32 * 0.5, height as f32 * 0.5);
        let [r, g, b, _] = color.to_le_bytes();
        let ink = [r, g, b, 255];
        let mut path = PathBuilder::new();
        match self {
            Self::Save => {
                let pen = (s * 0.08).max(1.0);
                let radius = s * 0.12;
                let corner = s * 0.28;
                let l = cx - (s - pen) * 0.5;
                let t = cy - (s - pen) * 0.5;
                let right = cx + (s - pen) * 0.5;
                let bottom = cy + (s - pen) * 0.5;
                path.move_to(l + radius, t);
                path.line_to(right - corner, t);
                path.line_to(right, t + corner);
                quarter_arc(&mut path, right - radius, bottom - radius, radius, 0, true);
                quarter_arc(&mut path, l + radius, bottom - radius, radius, 90, true);
                quarter_arc(&mut path, l + radius, t + radius, radius, 180, true);
                path.close();
                let body = path.finish()?;
                fill(&mut target, &body, [50, 50, 55, 255], None);
                for (offset, w, h) in [(0.0, 0.54, 0.4), (0.75, 0.7, 0.25)] {
                    let bar =
                        Rect::from_xywh(cx - s * 0.35, cy + s * (offset - 0.5), s * w, s * h)?;
                    fill(&mut target, &body, [255, 140, 0, 230], Some(bar));
                }
                stroke(&mut target, &body, [160, 160, 170, 255], pen);
            }
            Self::Revert => {
                let cy = cy + s * 0.06;
                let radius = s * 0.34;
                let (sin, cos) = 30f32.to_radians().sin_cos();
                path.move_to(cx + radius * cos, cy + radius * sin);
                ellipse_arc(&mut path, [cx, cy], [radius, radius], 30.0, -250.0);
                stroke(&mut target, &path.finish()?, ink, (s * 0.13).max(1.2));
                let (sin, cos) = (-220f32).to_radians().sin_cos();
                let (x, y) = (cx + radius * cos, cy + radius * sin);
                let h = s * 0.30;
                let mut head = PathBuilder::new();
                head.move_to(x + sin * h * 0.8, y - cos * h * 0.8);
                for d in [0.6, -0.6] {
                    head.line_to(
                        x - sin * h * 0.2 + cos * h * d,
                        y + cos * h * 0.2 + sin * h * d,
                    );
                }
                head.close();
                fill(&mut target, &head.finish()?, ink, None);
            }
            Self::Delete => {
                path.move_to(0., 0.);
                path.line_to(s, s);
                path.move_to(s, 0.);
                path.line_to(0., s);
                stroke(&mut target, &path.finish()?, ink, 2.);
            }
            Self::Rename => {
                let half = ((s * 0.65).round().max(6.) * 0.5).floor();
                let y = cy - (s * 0.18).round().max(2.);
                let (x1, y1) = (cx + half, y - half);
                let (a, b) = ((s / 8.).floor().max(2.), (s / 10.).floor().max(2.));
                path.move_to(cx - half, y + half);
                path.line_to(x1, y1);
                path.move_to(x1 - a, y1 + b);
                path.line_to(x1, y1);
                path.line_to(x1 + b, y1 + a);
                let base = s - (s / 6.).floor().max(2.);
                path.move_to(3., base);
                path.line_to(s - 3., base);
                stroke(&mut target, &path.finish()?, ink, 2.);
            }
        }
        Some(bitmap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn icons_have_distinct_ink_and_transparent_pixels_at_all_scales() {
        for size in [10, 14, 16, 18, 21, 28, 32, 42, 48] {
            let mut images = Vec::new();
            for icon in [Icon::Save, Icon::Revert, Icon::Delete, Icon::Rename] {
                let pixels = icon.rasterize(size, size, 0x005050ff).unwrap();
                let count = pixels.pixels().iter().filter(|p| p.alpha() > 100).count();
                assert!(
                    count >= size as usize && count < (size * size) as usize,
                    "{icon:?} {size}"
                );
                if icon == Icon::Save {
                    assert!(
                        pixels
                            .pixels()
                            .iter()
                            .any(|p| p.red() > 180 && p.blue() < 48)
                    );
                } else {
                    assert!(
                        pixels
                            .pixels()
                            .iter()
                            .any(|p| p.red() > 180 && p.green() <= 80)
                    );
                }
                assert!(images.iter().all(|p: &Pixmap| p.data() != pixels.data()));
                images.push(pixels);
            }
        }
        assert!(Icon::Save.rasterize(1, 1, 0).is_none());
        assert!(Icon::Rename.rasterize(u32::MAX, 32, 0).is_none());
    }
}
