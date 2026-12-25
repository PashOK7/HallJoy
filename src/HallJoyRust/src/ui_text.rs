//! Platform-independent text geometry for the application renderer.

use tiny_skia::{Path, PathBuilder, Rect};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

/// Segoe UI line metrics as fractions of the em. Both the outline renderer
/// and the screen glyph atlas share this line box for the substitute.
pub const DESKTOP_ASCENT: f32 = 2210. / 2048.;
pub const DESKTOP_DESCENT: f32 = -514. / 2048.;

pub struct Typeface<'a> {
    face: Face<'a>,
    tracking: f32,
    line_height: f32,
    baseline_span: f32,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct CaptionStyle {
    pub centered: bool,
    pub ellipsis: bool,
}

impl<'a> Typeface<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> Option<Self> {
        let face = Face::parse(bytes, 0).ok()?;
        let ascent = f32::from(face.ascender());
        let descent = f32::from(face.descender());
        Some(Self {
            line_height: ascent - descent + f32::from(face.line_gap()).max(0.),
            baseline_span: ascent + descent,
            face,
            tracking: 0.,
        })
    }

    /// Font substitution can return a different family even for a successful
    /// OS lookup. Check the actual face once, including its requested weight.
    pub fn matches_face(&self, family: &str, bold: bool) -> bool {
        use ttf_parser::name_id::{FAMILY, TYPOGRAPHIC_FAMILY};
        !self.face.is_italic()
            && self.face.is_bold() == bold
            // Light, Semibold and Black can all share the typographic
            // family and lack the OS/2 bold flag. Accept the exact weights.
            && self.face.weight().to_number() == if bold { 700 } else { 400 }
            && self.face.names().into_iter().any(|name| {
                matches!(name.name_id, FAMILY | TYPOGRAPHIC_FAMILY)
                    && name.is_unicode()
                    && name.name.len() % 2 == 0
                    && name
                        .name
                        .chunks_exact(2)
                        .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                        .eq(family.encode_utf16())
            })
    }

    /// Give the bundled substitute the same baseline and fitting constraints
    /// as Segoe UI (2210 ascent, -514 descent, zero line gap, 2048 UPM).
    /// The outlines and the installed fonts' own line boxes stay untouched.
    pub fn with_desktop_line_box(mut self) -> Self {
        let units = f32::from(self.face.units_per_em());
        self.line_height = (DESKTOP_ASCENT - DESKTOP_DESCENT) * units;
        self.baseline_span = (DESKTOP_ASCENT + DESKTOP_DESCENT) * units;
        self
    }

    pub fn covers_caption(&self, text: &str) -> bool {
        text.chars().all(|ch| self.caption_glyph(ch).is_some())
    }

    /// Keep very wide desktop substitutes close to the reference caption
    /// rhythm. Adjust inter-letter space only, never glyph size or weight.
    pub fn with_desktop_spacing(mut self) -> Self {
        const SAMPLE: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
        if !self.face.is_monospaced()
            && let Some(width) = SAMPLE
                .chars()
                .try_fold(0., |sum, ch| Some(sum + self.glyph(ch)?.1))
        {
            let em = f32::from(self.face.units_per_em());
            self.tracking = compact_spacing(width / (SAMPLE.len() as f32 * em)) * em;
        }
        self
    }

    fn caption_spacing(&self, text: &str) -> f32 {
        if self.tracking > 0.
            && text
                .chars()
                .all(|ch| ch <= '\u{52f}' || ('\u{2000}'..='\u{205e}').contains(&ch))
        {
            self.tracking
        } else {
            0.
        }
    }

    fn glyph(&self, ch: char) -> Option<(GlyphId, f32)> {
        let id = self.face.glyph_index(ch)?;
        Some((id, f32::from(self.face.glyph_hor_advance(id)?)))
    }

    /// Simple left-to-right UI captions. Complex text and missing glyphs are
    /// passed back to the host until shaping and font fallback are shared.
    pub fn caption_width(&self, text: &str, em: f32) -> Option<i32> {
        if !em.is_finite() || em <= 0.0 {
            return None;
        }
        let scale = em / f32::from(self.face.units_per_em());
        let gap = self.caption_spacing(text);
        let mut advance = 0.;
        let mut count = 0usize;
        for ch in text.chars() {
            advance += self.caption_glyph(ch)?.1;
            count += 1;
        }
        advance -= count.saturating_sub(1) as f32 * gap;
        Some((advance * scale).ceil() as i32)
    }

    /// One-line labels for physical controls must retain every glyph. Match
    /// the desktop preview's quarter-pixel steps, including at fractional DPI.
    pub fn fitted_caption_em(&self, text: &str, [w, h]: [u32; 2], nominal: f32) -> Option<f32> {
        if w == 0 || h == 0 || !nominal.is_finite() || nominal <= 0. {
            return None;
        }
        let mut advance = 0.;
        let gap = self.caption_spacing(text);
        for (i, ch) in text.chars().enumerate() {
            advance += self.caption_glyph(ch)?.1;
            if i != 0 {
                advance -= gap;
            }
        }
        let units = f32::from(self.face.units_per_em());
        let available =
            (w as f32 * units / advance.max(1.)).min(h as f32 * units / self.line_height.max(1.));
        if available >= nominal {
            return Some(nominal);
        }
        Some(((available * 4.).floor() * 0.25).max(0.25))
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
        let scale = em / f32::from(self.face.units_per_em());
        let mut line = text
            .chars()
            .map(|ch| self.caption_glyph(ch))
            .collect::<Option<Vec<_>>>()?;
        let room = width as f32 / scale;
        let gap = self.caption_spacing(text);
        let measure = |line: &[(GlyphId, f32)]| {
            line.iter().map(|(_, width)| width).sum::<f32>()
                - line.len().saturating_sub(1) as f32 * gap
        };
        if style.ellipsis && measure(&line) > room {
            let ellipsis = self.glyph('…')?;
            let mut used = ellipsis.1;
            line.retain(|(_, width)| {
                used += width - gap;
                used <= room
            });
            if ellipsis.1 <= room {
                line.push(ellipsis);
            }
        }
        let advance = measure(&line);
        let mut outline = Outline {
            path: PathBuilder::new(),
            scale,
            x: if style.centered {
                (width as f32 - advance * scale) * 0.5
            } else {
                0.0
            },
            baseline: ((height as f32 + self.baseline_span * scale) * 0.5).round(),
        };
        for (glyph, width) in line {
            self.face.outline_glyph(glyph, &mut outline);
            outline.x += (width - gap) * scale;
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
        let units = f32::from(self.face.units_per_em());
        let advance = text
            .chars()
            .try_fold(0.0, |sum, ch| Some(sum + self.glyph(ch)?.1))?;
        let units_to_pixels = (em / units).min(bounds.width() / (advance + units * 0.36));
        let cap_height = self.face.capital_height().map(f32::from).or_else(|| {
            self.face
                .glyph_bounding_box(self.face.glyph_index('H')?)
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
            self.face.outline_glyph(glyph, &mut outline)?;
            outline.x += width * units_to_pixels;
        }
        outline.path.finish()
    }
}

// Average advance of the reference body alphabet is below 0.59 em.
fn compact_spacing(mean: f32) -> f32 {
    (mean - 0.59).clamp(0., 0.03)
}

#[test]
fn desktop_caption_tracking_only_compacts_wide_substitutes() {
    assert_eq!(compact_spacing(0.55), 0.);
    assert_eq!(compact_spacing(0.59), 0.);
    assert!((compact_spacing(0.60) - 0.01).abs() < 0.0001);
    assert_eq!(compact_spacing(0.65), 0.03);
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
