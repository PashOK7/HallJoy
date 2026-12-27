//! Prepare words of scripts whose letters join, stack or change order.
//!
//! The interface renderer places one glyph per character from left to right.
//! Each word of such a script is shaped here with an installed font and stored
//! as one glyph of a small font in memory, under a private use character. The
//! renderer then measures, wraps and draws those words like ordinary letters.
pub use rustybuzz::Face;
use rustybuzz::{UnicodeBuffer, ttf_parser};
use std::collections::HashMap;

/// Private use characters of planes 15 and 16. Neither range occurs in text.
pub const FIRST_NAME: u32 = 0xF_0000;
pub const FIRST_WORD: u32 = 0x10_0000;
const MAX_WORDS: usize = 0xFFF0;
/// Units per em of the generated font. Longest possible word: 32 em.
const EM: f32 = 1000.;
/// Marks a permitted line break in a script written without spaces.
const BREAK: char = '\u{200b}';

/// Characters handled here. General punctuation stays in the main font.
pub fn complex(c: char) -> bool {
    matches!(u32::from(c), 0x0590..=0x10FF | 0x1200..=0x139F | 0x1780..=0x17FF | 0x200C..=0x200D
        | 0x2D80..=0x2DDF | 0xA8E0..=0xA8FF | 0xA9E0..=0xA9FF | 0xAA60..=0xAA7F | 0xAB00..=0xAB2F
        | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFC)
}

fn prepared(c: char) -> bool {
    (FIRST_NAME..FIRST_NAME + MAX_WORDS as u32).contains(&u32::from(c))
        || (FIRST_WORD..FIRST_WORD + MAX_WORDS as u32).contains(&u32::from(c))
}

struct Glyph {
    outline: Vec<u8>,
    advance: u16,
    left: i16,
}

/// One generated font and the words that its characters stand for.
pub struct WordFont {
    first: u32,
    ascent: i16,
    descent: i16,
    glyphs: Vec<Glyph>,
    words: Vec<String>,
    known: HashMap<String, char>,
}

impl WordFont {
    /// `primary` is the main interface font: its line box keeps one baseline.
    pub fn new(first: u32, primary: Option<&[u8]>) -> Self {
        let line = primary.and_then(|bytes| ttf_parser::Face::parse(bytes, 0).ok()).map(|face| {
            let em = f32::from(face.units_per_em());
            (f32::from(face.ascender()) * EM / em, f32::from(face.descender()) * EM / em)
        });
        let (ascent, descent) = line.unwrap_or((1079., -251.));
        Self { first, ascent: ascent as i16, descent: descent as i16,
            glyphs: Vec::new(), words: Vec::new(), known: HashMap::new() }
    }

    /// Replace every word with its prepared character. Returns `None` if the
    /// font lacks a letter. Spaces, digits and Latin text are left as they are.
    pub fn text(&mut self, face: &Face, text: &str, rtl: bool) -> Option<String> {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            if c == BREAK {
                rest = &rest[c.len_utf8()..];
            } else if complex(c) {
                let end = rest.find(|c| !complex(c)).unwrap_or(rest.len());
                out.push(self.word(face, &rest[..end])?);
                rest = &rest[end..];
            } else {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
        Some(if rtl { mirror(&out) } else { out })
    }

    fn word(&mut self, face: &Face, word: &str) -> Option<char> {
        if let Some(&known) = self.known.get(word) { return Some(known); }
        if self.words.len() >= MAX_WORDS { return None; }
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(word);
        buffer.guess_segment_properties();
        let shaped = rustybuzz::shape(face, &[], buffer);
        let mut pen = Pen::new(EM / face.units_per_em() as f32);
        for (info, place) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            if info.glyph_id == 0 { return None; }
            pen.offset = (pen.x + place.x_offset as f32, place.y_offset as f32);
            face.outline_glyph(ttf_parser::GlyphId(info.glyph_id as u16), &mut pen);
            pen.x += place.x_advance as f32;
        }
        let glyph = pen.finish()?;
        let c = char::from_u32(self.first + self.words.len() as u32)?;
        self.glyphs.push(glyph);
        self.words.push(word.to_owned());
        self.known.insert(word.to_owned(), c);
        Some(c)
    }

    /// Restore ordinary text for window titles, dialogs and the clipboard.
    pub fn plain(&self, text: &str, rtl: bool) -> String {
        let text = if rtl { mirror(text) } else { text.to_owned() };
        let mut out = String::with_capacity(text.len() * 2);
        for c in text.chars() {
            match u32::from(c).checked_sub(self.first).and_then(|i| self.words.get(i as usize)) {
                Some(word) => out.push_str(word),
                None => out.push(c),
            }
        }
        out
    }

    /// Minimal TrueType file with one glyph per word.
    pub fn font(&self) -> Vec<u8> {
        let count = self.glyphs.len() as u16 + 1;
        let (mut glyf, mut loca, mut hmtx) = (Vec::new(), vec![0; 8], vec![0, 0, 0, 0]);
        for glyph in &self.glyphs {
            glyf.extend(&glyph.outline);
            loca.extend((glyf.len() as u32).to_be_bytes());
            hmtx.extend(glyph.advance.to_be_bytes());
            hmtx.extend(glyph.left.to_be_bytes());
        }
        let widest = self.glyphs.iter().map(|g| g.advance).max().unwrap_or(0);

        let mut head = Vec::new();
        for value in [1, 0, 1, 0, 0, 0, 0x5F0F, 0x3CF5, 0, EM as u16] { be(&mut head, value); }
        head.extend([0; 16]);
        for value in [0, 0, 0, 0, 0, 8, 2, 1, 0] { be(&mut head, value); }

        let mut hhea = Vec::new();
        for value in [1, 0, self.ascent as u16, self.descent as u16, 0, widest] { be(&mut hhea, value); }
        hhea.extend([0; 22]);
        be(&mut hhea, count);

        let mut maxp = vec![0, 1, 0, 0];
        be(&mut maxp, count);
        maxp.extend([0; 26]);

        // One format 12 group: consecutive characters, consecutive glyphs.
        let mut cmap = Vec::new();
        for value in [0, 1, 3, 10, 0, 12, 12, 0] { be(&mut cmap, value); }
        for value in [28, 0, u32::from(count > 1)] { cmap.extend(u32::to_be_bytes(value)); }
        if count > 1 {
            for value in [self.first, self.first + u32::from(count) - 2, 1] { cmap.extend(value.to_be_bytes()); }
        }

        let tables = [(b"cmap", cmap), (b"glyf", glyf), (b"head", head), (b"hhea", hhea),
            (b"hmtx", hmtx), (b"loca", loca), (b"maxp", maxp)];
        let mut file = vec![0, 1, 0, 0];
        for value in [tables.len() as u16, 64, 2, tables.len() as u16 * 16 - 64] { be(&mut file, value); }
        let mut offset = 12 + 16 * tables.len();
        for (tag, data) in &tables {
            file.extend(*tag);
            for value in [0, offset as u32, data.len() as u32] { file.extend(value.to_be_bytes()); }
            offset += data.len().next_multiple_of(4);
        }
        for (_, data) in &tables {
            file.extend(data);
            file.resize(file.len().next_multiple_of(4), 0);
        }
        file
    }
}

fn be(out: &mut Vec<u8>, value: u16) { out.extend(value.to_be_bytes()); }

/// Collects the outlines of a word as one TrueType glyph.
struct Pen {
    scale: f32,
    x: f32,
    offset: (f32, f32),
    last: (f32, f32),
    contours: Vec<Vec<(i16, i16, bool)>>,
}

impl Pen {
    fn new(scale: f32) -> Self {
        Self { scale, x: 0., offset: (0., 0.), last: (0., 0.), contours: Vec::new() }
    }

    fn add(&mut self, x: f32, y: f32, on: bool) {
        let point = (((x + self.offset.0) * self.scale).round() as i16,
            ((y + self.offset.1) * self.scale).round() as i16, on);
        if let Some(contour) = self.contours.last_mut() { contour.push(point); }
        if on { self.last = (x, y); }
    }

    fn finish(mut self) -> Option<Glyph> {
        for contour in &mut self.contours {
            if contour.len() > 1 && contour.first() == contour.last() { contour.pop(); }
        }
        self.contours.retain(|contour| contour.len() > 2);
        let advance = (self.x * self.scale).round();
        if !(0. ..=32767.).contains(&advance) { return None; }
        let points: Vec<_> = self.contours.iter().flatten().copied().collect();
        let mut outline = Vec::new();
        let mut left = 0;
        if !points.is_empty() {
            let bounds = |f: fn(&(i16, i16, bool)) -> i16| {
                let values = || points.iter().map(f);
                (values().min().unwrap_or(0), values().max().unwrap_or(0))
            };
            let ((x0, x1), (y0, y1)) = (bounds(|p| p.0), bounds(|p| p.1));
            left = x0;
            for value in [i16::try_from(self.contours.len()).ok()?, x0, y0, x1, y1] { be(&mut outline, value as u16); }
            let mut end = 0;
            for contour in &self.contours {
                end += contour.len();
                be(&mut outline, u16::try_from(end - 1).ok()?);
            }
            be(&mut outline, 0);
            outline.extend(points.iter().map(|p| u8::from(p.2)));
            for axis in [|p: &(i16, i16, bool)| p.0, |p: &(i16, i16, bool)| p.1] {
                let mut last = 0i16;
                for point in &points {
                    be(&mut outline, axis(point).wrapping_sub(last) as u16);
                    last = axis(point);
                }
            }
            outline.resize(outline.len().next_multiple_of(4), 0);
        }
        Some(Glyph { outline, advance: advance as u16, left })
    }
}

impl ttf_parser::OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.contours.push(Vec::new());
        self.add(x, y, true);
    }
    fn line_to(&mut self, x: f32, y: f32) { self.add(x, y, true); }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.add(x1, y1, false);
        self.add(x, y, true);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        // Four quadratic pieces stay within a fraction of a unit at this size.
        const PIECES: usize = 4;
        let start = self.last;
        let axis = |p: [f32; 4], t: f32| {
            let u = 1. - t;
            (u * u * u * p[0] + 3. * u * u * t * p[1] + 3. * u * t * t * p[2] + t * t * t * p[3],
             3. * (u * u * (p[1] - p[0]) + 2. * u * t * (p[2] - p[1]) + t * t * (p[3] - p[2])))
        };
        let (px, py) = ([start.0, x1, x2, x], [start.1, y1, y2, y]);
        let step = 1. / PIECES as f32;
        for i in 0..PIECES {
            let (t0, t1) = (i as f32 * step, (i + 1) as f32 * step);
            let control = |p| {
                let ((a, da), (b, db)) = (axis(p, t0), axis(p, t1));
                (a + b) / 2. + (da - db) * step / 4.
            };
            self.quad_to(control(px), control(py), axis(px, t1).0, axis(py, t1).0);
        }
    }
    fn close(&mut self) {}
}

/// Which characters of a right-to-left line read from left to right.
/// Covers the interface texts: words, Latin names, numbers and paths.
fn left_to_right(line: &[char]) -> Vec<bool> {
    let strong = |c: char| if prepared(c) || complex(c) { Some(false) } else { c.is_alphanumeric().then_some(true) };
    let mut ltr = vec![false; line.len()];
    let mut last = None;
    let mut i = 0;
    while i < line.len() {
        if let Some(kind) = strong(line[i]) {
            ltr[i] = kind;
            last = Some(kind);
            i += 1;
            continue;
        }
        let end = (i..line.len()).find(|&n| strong(line[n]).is_some()).unwrap_or(line.len());
        let next = line.get(end).copied().and_then(strong);
        if last == Some(true) && next == Some(true) {
            ltr[i..end].fill(true);
        } else {
            // Signs that belong to the number, path or pattern they touch.
            if last == Some(true) {
                let mut n = i;
                while n < end && matches!(line[n], '%' | '#' | '+' | '*' | '°') { ltr[n] = true; n += 1; }
            }
            if next == Some(true) {
                let mut n = end;
                while n > i && matches!(line[n - 1], '%' | '#' | '+' | '-' | '*' | '.' | '/') { n -= 1; ltr[n] = true; }
            }
        }
        i = end;
    }
    // A pair of brackets reads in the direction of its contents and context.
    // Either orientation counts, so that `mirror` also undoes itself.
    let mut waiting: Vec<usize> = Vec::new();
    for close in 0..line.len() {
        let Some(open) = other_bracket(line[close]) else { continue };
        if waiting.last().is_none_or(|&i| line[i] != open) {
            waiting.push(close);
            continue;
        }
        let Some(start) = waiting.pop() else { continue };
        let latin = !line[start..close].iter().any(|&c| strong(c) == Some(false))
            && line[..start].iter().rev().find_map(|&c| strong(c)) == Some(true);
        ltr[start] = latin;
        ltr[close] = latin;
    }
    ltr
}

/// Indices of a right-to-left line in the order they are drawn from the left.
/// `None` if the line contains no right-to-left word.
pub fn visual_order(line: &[char]) -> Option<Vec<usize>> {
    if !line.iter().any(|&c| prepared(c)) { return None; }
    let ltr = left_to_right(line);
    let mut order: Vec<usize> = (0..line.len()).rev().collect();
    let mut start = 0;
    while start < order.len() {
        let kind = ltr[order[start]];
        let end = (start..order.len()).find(|&n| ltr[order[n]] != kind).unwrap_or(order.len());
        if kind { order[start..end].reverse(); }
        start = end;
    }
    Some(order)
}

fn other_bracket(c: char) -> Option<char> {
    Some(match c {
        '(' => ')', ')' => '(', '[' => ']', ']' => '[', '<' => '>', '>' => '<', '«' => '»', '»' => '«',
        _ => return None,
    })
}

/// Brackets open towards the text that follows them.
fn mirror(text: &str) -> String {
    let line: Vec<char> = text.chars().collect();
    let ltr = left_to_right(&line);
    line.iter().zip(ltr).map(|(&c, ltr)| if ltr { c } else { other_bracket(c).unwrap_or(c) }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(text: &str) -> String {
        // Capital letters stand for right-to-left words.
        let line: Vec<char> = text.chars().map(|c| if c.is_ascii_uppercase() {
            char::from_u32(FIRST_WORD + c as u32).unwrap()
        } else { c }).collect();
        let line: Vec<char> = mirror(&line.iter().collect::<String>()).chars().collect();
        visual_order(&line).unwrap().into_iter().map(|i| {
            let c = line[i];
            u32::from(c).checked_sub(FIRST_WORD).map_or(c, |n| n as u8 as char)
        }).collect()
    }

    #[test]
    fn right_to_left_lines_keep_names_numbers_and_brackets_readable() {
        assert_eq!(draw("A B C"), "C B A");
        assert_eq!(draw("A halljoy usb 2.0 B."), ".B halljoy usb 2.0 A");
        assert_eq!(draw("A: 50% (B)"), "(B) 50% :A");
        assert_eq!(draw("A (*.exe)"), "(*.exe) A");
        assert_eq!(draw("A halljoy (usb)"), "halljoy (usb) A");
        assert_eq!(draw("A (B usb)"), "(usb B) A");
        assert_eq!(draw("A #4a90d9, B"), "B ,#4a90d9 A");
        assert_eq!(visual_order(&['a', ' ', '1']), None);
        for text in ["\u{100000} (1)", "x (88 \u{100000})", "\u{100000} (x) (\u{100000}) [2]"] {
            assert_eq!(mirror(&mirror(text)), text);
        }
        // Placeholders survive until the values are inserted.
        assert_eq!(mirror("\u{100000} {0} ({1})"), "\u{100000} {0} ({1})");
    }

    #[test]
    fn generated_font_is_readable_and_maps_each_word_once() {
        // The bundled interface font stands in for a script font.
        let bytes = include_bytes!("../../HallJoyApp/fonts/selawk.ttf");
        let face = Face::from_slice(bytes, 0).unwrap();
        let mut font = WordFont::new(FIRST_WORD, Some(bytes));
        let a = font.word(&face, "Words").unwrap();
        let b = font.word(&face, "No").unwrap();
        assert_eq!(font.word(&face, "Words"), Some(a));
        assert_ne!(a, b);
        assert_eq!(font.text(&face, "العربية", true), None, "a missing letter rejects the font");
        assert_eq!(font.plain(&format!("{a} 1 {b}"), false), "Words 1 No");

        let file = font.font();
        let made = ttf_parser::Face::parse(&file, 0).unwrap();
        assert_eq!(made.number_of_glyphs(), 3);
        let id = made.glyph_index(a).unwrap();
        let expected: u32 = "Words".chars()
            .map(|c| u32::from(face.glyph_hor_advance(face.glyph_index(c).unwrap()).unwrap())).sum();
        let expected = expected as f32 * EM / face.units_per_em() as f32;
        assert!((f32::from(made.glyph_hor_advance(id).unwrap()) - expected).abs() < 40.);
        assert!(made.glyph_bounding_box(id).unwrap().width() > 0);
        assert!(made.glyph_index('W').is_none());
        assert!(ttf_parser::Face::parse(&WordFont::new(FIRST_NAME, None).font(), 0).is_ok());
    }
}
