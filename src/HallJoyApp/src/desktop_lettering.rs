//! Use the same proportional outline atlas for ordinary captions, hints,
//! paragraphs and text fields. Keep the desktop's 16-point paragraph pitch.
//! Only labels that must shrink into a physical control use a fitted mask.
use super::egui::{self, Color32, FontId, Galley, Painter, Pos2, Vec2};
use std::sync::Arc;

pub(super) fn font() -> FontId {
    FontId::proportional(14.)
}

fn line(p: &Painter, text: &str, limit: f32) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(
        text.to_owned(), font(), Color32::PLACEHOLDER,
    );
    job.wrap = egui::text::TextWrapping {
        max_width: limit,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    p.layout_job(job)
}

pub(super) fn width(p: &Painter, text: &str) -> i32 {
    (line(p, text, f32::INFINITY).size().x * p.ctx().pixels_per_point()).ceil() as i32
}

pub(super) fn paint(p: &Painter, rect: egui::Rect, text: &str, color: Color32, centered: bool) {
    let glyphs = line(p, text, rect.width());
    let x = if centered { rect.center().x - glyphs.size().x * 0.5 } else { rect.left() };
    let origin = Pos2::new(x, rect.center().y - glyphs.size().y * 0.5);
    // A compact row sets the baseline and width. Its nominal height can
    // cut off descenders after egui snaps the text origin to device pixels.
    // Keep the parent clip (scrolling, transitions) and horizontal elision.
    use egui::emath::GuiRounding;
    let y = origin.y.round_to_pixels(p.ctx().pixels_per_point());
    let mut clip = rect;
    clip.min.y = clip.min.y.min(y + glyphs.mesh_bounds.top());
    clip.max.y = clip.max.y.max(y + glyphs.mesh_bounds.bottom());
    p.with_clip_rect(clip).galley(origin, glyphs, color);
}

pub(super) struct Paragraph(Arc<Galley>);

impl Paragraph {
    pub(super) fn new(p: &Painter, text: &str, _color: Color32, limit: f32) -> Self {
        let mut job = egui::text::LayoutJob::simple(
            text.to_owned(), font(), Color32::PLACEHOLDER, limit.max(1.),
        );
        job.sections[0].format.line_height = Some(16.);
        Self(p.layout_job(job))
    }

    pub(super) fn size(&self) -> Vec2 { self.0.size() }

    pub(super) fn paint(self, p: &Painter, at: Pos2, color: Color32) {
        p.galley(at, self.0, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_captions_keep_descenders_and_obey_the_parent_clip() {
        use egui::{Rect, emath::GuiRounding};
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::fonts::proportional_fonts(super::super::fonts::discover()));
        for pixels in [1., 1.25, 1.5, 1.75, 2.] {
            let mut input = egui::RawInput::default();
            input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap()
                .native_pixels_per_point = Some(pixels);
            let area = Rect::from_min_size(Pos2::new(10., 26.), Vec2::new(225., 16.));
            let parent = Rect::from_min_max(Pos2::ZERO, Pos2::new(300., 40.));
            let out = ctx.run(input, |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                paint(&p, area, "HallJoy в Discord", Color32::WHITE, false);
                paint(&p, area, "gjpqy Ёруф", Color32::WHITE, true);
                paint(&p.with_clip_rect(parent), area, "HallJoy", Color32::WHITE, false);
            });
            let mut count = 0;
            for shape in out.shapes {
                let egui::Shape::Text(text) = shape.shape else { continue };
                let clip = shape.clip_rect;
                assert_eq!(clip.x_range(), area.x_range());
                if count < 2 {
                    let y = text.pos.y.round_to_pixels(pixels);
                    assert!(clip.top() <= y + text.galley.mesh_bounds.top());
                    assert!(clip.bottom() >= y + text.galley.mesh_bounds.bottom());
                } else {
                    assert_eq!(clip.bottom(), parent.bottom());
                }
                count += 1;
            }
            assert_eq!(count, 3);
        }
    }

    #[test]
    fn body_and_editor_use_the_same_font_and_keep_dpi_rounded_widths() {
        let ctx = egui::Context::default();
        let data = super::super::fonts::discover();
        ctx.set_fonts(super::super::fonts::proportional_fonts(data));
        for pixels in [1., 1.25, 1.5, 2.] {
            let mut input = egui::RawInput::default();
            input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap()
                .native_pixels_per_point = Some(pixels);
            let _ = ctx.run(input, |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                for text in ["Mouse", "Движение мыши", "Driver / Ёж №4 · Café", "Испытание …"] {
                    let one = line(&p, text, f32::INFINITY);
                    let edit = p.layout_no_wrap(text.into(), font(), Color32::WHITE);
                    assert_eq!(one.size(), edit.size());
                    let natural = width(&p, text) as f32 / pixels;
                    assert!(!line(&p, text, natural).elided);
                    assert!(line(&p, text, natural * 0.5).elided);
                }
                let paragraph = Paragraph::new(&p, "Name\n\nЁлка", Color32::WHITE, 100.);
                assert_eq!(paragraph.0.rows.len(), 3);
                let path = "C:\\Games\\Игры\\World\\Game.exe";
                let wrapped = Paragraph::new(&p, path, Color32::WHITE, 55.);
                assert!(wrapped.0.rows.len() > 1);
                assert!(!wrapped.0.elided);
                assert_eq!(wrapped.0.text(), path);
            });
        }
    }
}
