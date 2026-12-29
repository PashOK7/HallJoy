//! Shape translated words with bundled fonts so choosing a language does not
//! depend on OS font packs. Normal input and native strings stay Unicode.
use super::{LANGUAGES, egui, faces, language};
use halljoy_mapping::script_shaping::{self as shaping, Face, WordFont};
use std::{borrow::Cow, cell::Cell, collections::HashMap, sync::{Arc, OnceLock}};

fn script(code: &str) -> Option<(&'static [u8], bool)> {
    match code {
        "ar" | "fa" | "ur" => Some((include_bytes!("../fonts/fallback/arabic.ttf"), true)),
        "hi" => Some((include_bytes!("../fonts/fallback/devanagari.ttf"), false)),
        "bn" => Some((include_bytes!("../fonts/fallback/bengali.ttf"), false)),
        _ => None,
    }
}

/// A shaped translation. Kept for the process: a language is prepared once.
pub(super) struct Pack {
    language: usize,
    rtl: bool,
    words: WordFont,
    texts: HashMap<&'static str, String>,
    font: Vec<u8>,
}

struct Names {
    texts: HashMap<&'static str, String>,
    font: Vec<u8>,
}

static NAMES: OnceLock<Names> = OnceLock::new();
static PACKS: [OnceLock<Pack>; LANGUAGES.len()] = [const { OnceLock::new() }; LANGUAGES.len()];
const NAMES_FONT: &str = "halljoy-language-names";
const WORDS_FONT: &str = "halljoy-language-words";

thread_local! {
    static WANTED: Cell<Option<usize>> = const { Cell::new(None) };
    static ACTIVE: Cell<Option<&'static Pack>> = const { Cell::new(None) };
}

fn prepare(index: usize) -> Option<Pack> {
    let (bytes, rtl) = script(LANGUAGES.get(index)?.0)?;
    let face = Face::from_slice(bytes, 0)?;
    let mut words = WordFont::new(shaping::FIRST_WORD, None);
    let mut texts = HashMap::new();
    for &(key, text) in language::entries(index) {
        // A bad new label must never invalidate the rest of the language.
        if let Some(rendered) = words.text(&face, text, rtl) {
            texts.insert(key, rendered);
        }
    }
    let font = words.font();
    faces::readable(&font, 0).then_some(Pack { language: index, rtl, font, words, texts })
}

/// Shape the names shown in the language list. Shared across all language switches.
pub(super) fn discover_names() {
    NAMES.get_or_init(|| {
        let mut words = WordFont::new(shaping::FIRST_NAME, None);
        let mut texts = HashMap::new();
        for (code, name) in LANGUAGES {
            if let Some((bytes, rtl)) = script(code)
                && let Some(face) = Face::from_slice(bytes, 0)
                && let Some(text) = words.text(&face, name, rtl)
            {
                texts.insert(code, text);
            }
        }
        Names { font: words.font(), texts }
    });
}

/// Name of a language for the list.
pub(super) fn name(index: usize) -> &'static str {
    let (code, name) = LANGUAGES[index];
    match NAMES.get().and_then(|names| names.texts.get(code)) {
        Some(text) => text,
        // Without a suitable font the code is readable and the name is not.
        None if script(code).is_some() => code,
        None => name,
    }
}

pub(super) fn select(index: usize) {
    WANTED.set(script(LANGUAGES[index].0).map(|_| index));
}

/// Shaped text, or `None` if the selected language needs no preparation.
pub(super) fn text<'a>(key: &'a str) -> Option<&'a str> {
    let wanted = WANTED.get()?;
    ACTIVE.get().filter(|pack| pack.language == wanted)
        .and_then(|pack| pack.texts.get(key)).map(String::as_str)
}

/// Ordinary text for the system: titles, dialogs, notices and the clipboard.
pub(in crate::desktop) fn plain(text: &str) -> Cow<'_, str> {
    match ACTIVE.get() {
        Some(pack) if text.chars().any(|c| u32::from(c) >= shaping::FIRST_WORD) =>
            pack.words.plain(text, pack.rtl).into(),
        _ => text.into(),
    }
}

// A single in-memory preparation per selected language. No filesystem
// access, retries or background process needed for missing system fonts.
pub(super) fn pack(index: usize) -> Option<&'static Pack> {
    script(LANGUAGES.get(index)?.0)?;
    let cell = PACKS.get(index)?;
    if let Some(pack) = cell.get() { return Some(pack); }
    let _ = cell.set(prepare(index)?);
    cell.get()
}

/// Add the generated fonts as the last fallbacks.
pub(super) fn add_fonts(fonts: &mut egui::FontDefinitions, pack: Option<&'static Pack>) {
    let generated = [(NAMES_FONT, NAMES.get().map(|names| names.font.as_slice())),
        (WORDS_FONT, pack.map(|pack| pack.font.as_slice()))];
    for (name, bytes) in generated {
        if let Some(bytes) = bytes.filter(|bytes| faces::readable(bytes, 0)) {
            fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
            fonts.families.entry(egui::FontFamily::Proportional).or_default().push(name.into());
        }
    }
}

/// Switch texts only when the renderer can already draw them: new fonts take
/// effect at the next frame. Returns true if the visible texts changed.
pub(super) fn activate(ctx: &egui::Context, pack: Option<&'static Pack>) -> bool {
    let ready = pack.filter(|pack| ctx.fonts(|fonts| fonts.definitions().font_data.get(WORDS_FONT)
        .is_some_and(|data| std::ptr::eq(data.font.as_ptr(), pack.font.as_ptr()))));
    let last = ACTIVE.replace(ready);
    last.map(|pack| pack.language) != ready.map(|pack| pack.language)
}

/// Puts the words of right-to-left lines in reading order.
struct ReadingOrder;

impl egui::Plugin for ReadingOrder {
    fn debug_name(&self) -> &'static str { "HallJoy reading order" }

    fn output_hook(&mut self, output: &mut egui::FullOutput) {
        if ACTIVE.get().is_none_or(|pack| !pack.rtl) { return; }
        for clipped in &mut output.shapes { reorder(&mut clipped.shape); }
    }
}

pub(in crate::desktop) fn install(ctx: &egui::Context) { ctx.add_plugin(ReadingOrder); }

fn reorder(shape: &mut egui::Shape) {
    match shape {
        egui::Shape::Vec(shapes) => shapes.iter_mut().for_each(reorder),
        egui::Shape::Text(text) => {
            let prepared = |c: char| u32::from(c) >= shaping::FIRST_WORD;
            if text.galley.rows.iter().any(|row| row.glyphs.iter().any(|glyph| prepared(glyph.chr))) {
                arrange(Arc::make_mut(&mut text.galley));
            }
        }
        _ => {}
    }
}

fn arrange(galley: &mut egui::Galley) {
    // Wrapped paragraphs start at the right edge. Captions keep their place.
    let right = galley.rows.iter().map(|row| row.pos.x + row.size.x).fold(0., f32::max);
    let paragraph = galley.rows.len() > 1 && galley.job.halign == egui::Align::LEFT;
    for placed in &mut galley.rows {
        let line: Vec<char> = placed.glyphs.iter().map(|glyph| glyph.chr).collect();
        if let Some(order) = shaping::visual_order(&line) {
            let row = Arc::make_mut(&mut placed.row);
            let mut x = row.glyphs[0].pos.x;
            for index in order {
                let glyph = &mut row.glyphs[index];
                let shift = x - glyph.pos.x;
                glyph.pos.x = x;
                x += glyph.advance_width;
                if !glyph.uv_rect.is_nothing() {
                    let first = glyph.first_vertex as usize;
                    for vertex in &mut row.visuals.mesh.vertices[first..first + 4] { vertex.pos.x += shift; }
                }
            }
            row.visuals.mesh_bounds = row.visuals.mesh.calc_bounds();
        }
        if paragraph { placed.pos.x = right - placed.size.x; }
    }
    galley.mesh_bounds = galley.rows.iter().fold(egui::Rect::NOTHING, |bounds, row|
        bounds.union(row.visuals.mesh_bounds.translate(row.pos.to_vec2())));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_with_a_complex_script_are_recognised() {
        for (index, (code, name)) in LANGUAGES.into_iter().enumerate() {
            let complex = |text: &str| text.chars().any(shaping::complex);
            assert_eq!(script(code).is_some(), complex(name), "{code}");
            assert_eq!(script(code).is_some(), language::entries(index).iter().any(|row| complex(row.1)), "{code}");
        }
    }

    #[test]
    fn unprepared_language_stays_readable() {
        let index = LANGUAGES.iter().position(|row| row.0 == "ar").unwrap();
        select(index);
        assert_eq!(text("Keyboard"), None);
        assert_eq!(super::super::language::translate(index, "Keyboard"), "لوحة المفاتيح");
        assert_eq!(plain("Keyboard"), "Keyboard");
        select(0);
        assert_eq!(text("Keyboard"), None);
    }

    #[test]
    fn bundled_fonts_cover_every_translation() {
        for (index, (code, _)) in LANGUAGES.into_iter().enumerate() {
            let Some((_, rtl)) = script(code) else { continue };
            let pack = prepare(index).unwrap_or_else(|| panic!("{code}: no complete font"));
            assert_eq!(pack.texts.len(), language::entries(index).len(), "{code}");
            for &(key, text) in language::entries(index) {
                let spoken: String = text.chars().filter(|&c| c != '\u{200b}').collect();
                assert_eq!(pack.words.plain(&pack.texts[key], rtl), spoken, "{code}: {key}");
            }
            println!("{code}: {} bytes", pack.font.len());
        }
    }
}
