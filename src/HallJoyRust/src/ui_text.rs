//! Platform-independent text geometry for the application renderer.

use tiny_skia::{Path, PathBuilder, Rect};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

pub struct Typeface<'a>(Face<'a>);

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct CaptionStyle {
    pub centered: bool,
    pub ellipsis: bool,
}

impl<'a> Typeface<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> Option<Self> {
        Face::parse(bytes, 0).ok().map(Self)
    }

    fn glyph(&self, ch: char) -> Option<(GlyphId, f32)> {
        let id = self.0.glyph_index(ch)?;
        Some((id, f32::from(self.0.glyph_hor_advance(id)?)))
    }

    /// Simple left-to-right UI captions. Complex text and missing glyphs are
    /// passed back to the host until shaping and font fallback are shared.
    pub fn caption_width(&self, text: &str, em: f32) -> Option<i32> {
        if !em.is_finite() || em <= 0.0 {
            return None;
        }
        let scale = em / f32::from(self.0.units_per_em());
        let advance = text
            .chars()
            .try_fold(0.0, |sum, ch| Some(sum + self.caption_glyph(ch)?.1))?;
        Some((advance * scale).ceil() as i32)
    }

    /// An untinted mask keeps geometry cached while focus or hover changes its ink.
    pub fn caption_mask(
        &self,
        text: &str,
        [width, height]: [u32; 2],
        em: f32,
        style: CaptionStyle,
    ) -> Option<tiny_skia::Pixmap> {
        if !em.is_finite() || em <= 0.0 || width.checked_mul(height)? > 1_048_576 {
            return None;
        }
        let scale = em / f32::from(self.0.units_per_em());
        let mut line = text
            .chars()
            .map(|ch| self.caption_glyph(ch))
            .collect::<Option<Vec<_>>>()?;
        let room = width as f32 / scale;
        if style.ellipsis && line.iter().map(|(_, width)| width).sum::<f32>() > room {
            let ellipsis = self.glyph('…')?;
            let mut used = ellipsis.1;
            line.retain(|(_, width)| {
                used += width;
                used <= room
            });
            if ellipsis.1 <= room {
                line.push(ellipsis);
            }
        }
        let advance: f32 = line.iter().map(|(_, width)| width).sum();
        let middle = f32::from(self.0.ascender()) + f32::from(self.0.descender());
        let mut outline = Outline {
            path: PathBuilder::new(),
            scale,
            x: if style.centered {
                (width as f32 - advance * scale) * 0.5
            } else {
                0.0
            },
            baseline: ((height as f32 + middle * scale) * 0.5).round(),
        };
        for (glyph, width) in line {
            self.0.outline_glyph(glyph, &mut outline);
            outline.x += width * scale;
        }
        let mut image = tiny_skia::Pixmap::new(width, height)?;
        if let Some(path) = outline.path.finish() {
            crate::ui_raster::fill(&mut image.as_mut(), &path, [255; 4], None);
        }
        Some(image)
    }

    fn caption_glyph(&self, ch: char) -> Option<(GlyphId, f32)> {
        if !matches!(ch, ' '..='~' | '\u{a0}'..='\u{24f}' | '\u{400}'..='\u{52f}' |
            '\u{2000}'..='\u{200a}' | '\u{2010}'..='\u{2027}' | '\u{2030}'..='\u{205e}' |
            '\u{3041}'..='\u{3096}' | '\u{30a1}'..='\u{30fa}' | '\u{3400}'..='\u{9fff}' |
            '\u{ac00}'..='\u{d7a3}')
            || matches!(ch, '\u{483}'..='\u{489}')
        {
            return None;
        }
        self.glyph(ch)
    }

    pub(super) fn centered_label(&self, text: &str, bounds: Rect, em: f32) -> Option<Path> {
        // A binding is one indivisible label. Fit all glyphs with their side
        // bearings instead of showing the same L for both LT and LB.
        let units = f32::from(self.0.units_per_em());
        let advance = text
            .chars()
            .try_fold(0.0, |sum, ch| Some(sum + self.glyph(ch)?.1))?;
        let units_to_pixels = (em / units).min(bounds.width() / (advance + units * 0.36));
        let cap_height = self.0.capital_height().map(f32::from).or_else(|| {
            self.0
                .glyph_bounding_box(self.0.glyph_index('H')?)
                .map(|glyph| f32::from(glyph.y_max))
        })?;
        let mut outline = Outline {
            path: PathBuilder::new(),
            scale: units_to_pixels,
            x: bounds.left() + (bounds.width() - advance * units_to_pixels) * 0.5,
            // The original capital labels share the midpoint of the icon.
            baseline: bounds.top() + (bounds.height() + cap_height * units_to_pixels) * 0.5,
        };
        for ch in text.chars() {
            let (glyph, width) = self.glyph(ch)?;
            self.0.outline_glyph(glyph, &mut outline)?;
            outline.x += width * units_to_pixels;
        }
        outline.path.finish()
    }
}

struct Outline {
    path: PathBuilder,
    scale: f32,
    x: f32,
    baseline: f32,
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path
            .move_to(self.x + x * self.scale, self.baseline - y * self.scale);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.path
            .line_to(self.x + x * self.scale, self.baseline - y * self.scale);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.path.quad_to(
            self.x + x1 * self.scale,
            self.baseline - y1 * self.scale,
            self.x + x * self.scale,
            self.baseline - y * self.scale,
        );
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path.cubic_to(
            self.x + x1 * self.scale,
            self.baseline - y1 * self.scale,
            self.x + x2 * self.scale,
            self.baseline - y2 * self.scale,
            self.x + x * self.scale,
            self.baseline - y * self.scale,
        );
    }

    fn close(&mut self) {
        self.path.close();
    }
}
