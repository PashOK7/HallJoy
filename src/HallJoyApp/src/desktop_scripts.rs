//! Draw languages whose script the interface renderer cannot compose itself.
//!
//! A worker shapes the translation of the selected language with an installed
//! font. Until it is ready, or if no installed font covers the language, the
//! interface stays in English instead of showing empty boxes.
use super::{LANGUAGES, egui, faces, language};
use halljoy_mapping::script_shaping::{self as shaping, Face, WordFont};
use std::{borrow::Cow, cell::Cell, collections::HashMap, path::PathBuf, sync::{Arc, Mutex, OnceLock}};

/// Script tag of a language that needs preparation, and its direction.
fn script(code: &str) -> Option<(&'static str, bool)> {
    Some(match code {
        "ar" | "fa" | "ur" | "sd" => ("Arab", true),
        "hi" | "mr" | "bho" | "mai" => ("Deva", false),
        "bn" => ("Beng", false),
        "te" => ("Telu", false),
        "ta" => ("Taml", false),
        "gu" => ("Gujr", false),
        "kn" => ("Knda", false),
        "or" => ("Orya", false),
        "ml" => ("Mlym", false),
        "pa" => ("Guru", false),
        "th" => ("Thai", false),
        "my" => ("Mymr", false),
        "am" => ("Ethi", false),
        _ => return None,
    })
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
/// `None` after a failed search: do not repeat it on every frame.
static PACKS: Mutex<Vec<(usize, Option<&'static Pack>)>> = Mutex::new(Vec::new());
const NAMES_FONT: &str = "halljoy-language-names";
const WORDS_FONT: &str = "halljoy-language-words";

thread_local! {
    static WANTED: Cell<Option<usize>> = const { Cell::new(None) };
    static ACTIVE: Cell<Option<&'static Pack>> = const { Cell::new(None) };
}

#[cfg(windows)]
fn candidates(tag: &str) -> Vec<(PathBuf, u32)> {
    let names: &[&str] = match tag {
        "Arab" => &["segoeui.ttf", "tahoma.ttf", "arial.ttf"],
        "Thai" => &["LeelawUI.ttf", "leelawad.ttf", "tahoma.ttf"],
        "Mymr" => &["mmrtext.ttf"],
        "Ethi" => &["ebrima.ttf", "nyala.ttf"],
        // Nirmala UI covers every Indian script used here.
        _ => &["Nirmala.ttc", "Nirmala.ttf", "NirmalaUI.ttf", "mangal.ttf", "vrinda.ttf", "gautami.ttf",
            "latha.ttf", "shruti.ttf", "tunga.ttf", "kalinga.ttf", "kartika.ttf", "raavi.ttf"],
    };
    crate::os::desktop::font_files(names).map(|path| (path, 0)).collect()
}

#[cfg(target_os = "linux")]
fn candidates(tag: &str) -> Vec<(PathBuf, u32)> {
    let language = match tag {
        "Arab" => "ar", "Deva" => "hi", "Beng" => "bn", "Telu" => "te", "Taml" => "ta", "Gujr" => "gu",
        "Knda" => "kn", "Orya" => "or", "Mlym" => "ml", "Guru" => "pa", "Thai" => "th", "Mymr" => "my",
        _ => "am",
    };
    faces::fontconfig_matches(language)
}

#[cfg(target_os = "macos")]
fn candidates(tag: &str) -> Vec<(PathBuf, u32)> {
    let names: &[&str] = match tag {
        "Arab" => &["GeezaPro", "ArialMT", "TimesNewRomanPSMT"],
        "Deva" => &["KohinoorDevanagari-Regular", "DevanagariSangamMN"],
        "Beng" => &["KohinoorBangla-Regular", "BanglaSangamMN"],
        "Telu" => &["KohinoorTelugu-Regular", "TeluguSangamMN"],
        "Taml" => &["TamilSangamMN"],
        "Gujr" => &["KohinoorGujarati-Regular", "GujaratiSangamMN"],
        "Knda" => &["NotoSansKannada-Regular", "KannadaSangamMN"],
        "Orya" => &["NotoSansOriya", "OriyaSangamMN"],
        "Mlym" => &["MalayalamSangamMN"],
        "Guru" => &["GurmukhiMN", "GurmukhiSangamMN"],
        "Thai" => &["Thonburi", "Ayuthaya"],
        "Mymr" => &["NotoSansMyanmar-Regular", "MyanmarSangamMN"],
        _ => &["Kefa-Regular"],
    };
    use super::super::fonts::apple;
    names.iter().filter_map(|name| {
        let path = apple::font_file(name)?;
        let index = apple::face_index(&faces::read_file(&path)?, name)?;
        Some((path, index))
    }).collect()
}

#[cfg(target_os = "android")]
fn candidates(tag: &str) -> Vec<(PathBuf, u32)> {
    let name = match tag {
        "Arab" => "NotoNaskhArabic", "Deva" => "NotoSansDevanagari", "Beng" => "NotoSansBengali",
        "Telu" => "NotoSansTelugu", "Taml" => "NotoSansTamil", "Gujr" => "NotoSansGujarati",
        "Knda" => "NotoSansKannada", "Orya" => "NotoSansOriya", "Mlym" => "NotoSansMalayalam",
        "Guru" => "NotoSansGurmukhi", "Thai" => "NotoSansThai", "Mymr" => "NotoSansMyanmar",
        _ => "NotoSansEthiopic",
    };
    ["-VF.ttf", "UI-VF.ttf", "UI-Regular.ttf", "-Regular.ttf", "UI-Regular.otf", "-Regular.otf"].into_iter()
        .map(|end| (PathBuf::from("/system/fonts").join(format!("{name}{end}")), 0)).collect()
}

/// Run `use_face` with installed fonts of the script until one succeeds.
fn with_face<T>(tag: &str, mut use_face: impl FnMut(&Face) -> Option<T>) -> Option<T> {
    candidates(tag).into_iter().find_map(|(path, index)| {
        let bytes = faces::read_file(&path)?;
        use_face(&Face::from_slice(&bytes, index)?)
    })
}

fn prepare(index: usize) -> Option<Pack> {
    let (tag, rtl) = script(LANGUAGES.get(index)?.0)?;
    with_face(tag, |face| {
        let mut words = WordFont::new(shaping::FIRST_WORD, super::super::fonts::discover());
        let texts = language::entries(index).iter()
            .map(|&(key, text)| Some((key, words.text(face, text, rtl)?)))
            .collect::<Option<HashMap<_, _>>>()?;
        Some(Pack { language: index, rtl, font: words.font(), words, texts })
    })
}

/// Shape the names shown in the language list. Called by the font worker.
pub(super) fn discover_names() {
    NAMES.get_or_init(|| {
        let mut words = WordFont::new(shaping::FIRST_NAME, super::super::fonts::discover());
        let mut texts = HashMap::new();
        for (code, name) in LANGUAGES {
            if let Some((tag, rtl)) = script(code)
                && let Some(text) = with_face(tag, |face| words.text(face, name, rtl))
            {
                texts.insert(code, text);
            }
        }
        Names { font: words.font(), texts }
    });
}

pub(super) fn names_ready() -> bool { NAMES.get().is_some() }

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
    Some(ACTIVE.get().filter(|pack| pack.language == wanted)
        .and_then(|pack| pack.texts.get(key)).map_or(key, String::as_str))
}

/// Text shown before a worker has prepared the language.
pub(in crate::desktop) fn unprepared(index: usize, key: &str) -> &str {
    if script(LANGUAGES[index].0).is_some() { key } else { language::translate(index, key) }
}

/// Ordinary text for the system: titles, dialogs, notices and the clipboard.
pub(in crate::desktop) fn plain(text: &str) -> Cow<'_, str> {
    match ACTIVE.get() {
        Some(pack) if text.chars().any(|c| u32::from(c) >= shaping::FIRST_WORD) =>
            pack.words.plain(text, pack.rtl).into(),
        _ => text.into(),
    }
}

/// Start shaping if needed. Returns the finished translation once.
pub(super) fn poll(ctx: &egui::Context, index: usize) -> Option<&'static Pack> {
    script(LANGUAGES.get(index)?.0)?;
    let mut packs = PACKS.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((_, pack)) = packs.iter().find(|(known, _)| *known == index) { return *pack; }
    packs.push((index, None));
    let wake = ctx.clone();
    let worker = move || {
        if let Some(pack) = prepare(index) {
            let mut packs = PACKS.lock().unwrap_or_else(|error| error.into_inner());
            if let Some(slot) = packs.iter_mut().find(|(known, _)| *known == index) {
                slot.1 = Some(Box::leak(Box::new(pack)));
            }
            wake.request_repaint();
        }
    };
    let _ = std::thread::Builder::new().name("halljoy-language".into()).spawn(worker);
    None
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
        assert_eq!(text("Keyboard"), Some("Keyboard"));
        assert_eq!(plain("Keyboard"), "Keyboard");
        select(0);
        assert_eq!(text("Keyboard"), None);
    }

    /// Needs installed fonts of every listed script (Noto Sans on Linux).
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires Fontconfig and fonts of all supported scripts"]
    fn installed_fonts_cover_every_translation() {
        for (index, (code, _)) in LANGUAGES.into_iter().enumerate() {
            let Some((_, rtl)) = script(code) else { continue };
            let pack = prepare(index).unwrap_or_else(|| panic!("{code}: no complete font"));
            for &(key, text) in language::entries(index) {
                let spoken: String = text.chars().filter(|&c| c != '\u{200b}').collect();
                assert_eq!(pack.words.plain(&pack.texts[key], rtl), spoken, "{code}: {key}");
            }
            println!("{code}: {} bytes", pack.font.len());
        }
    }
}
