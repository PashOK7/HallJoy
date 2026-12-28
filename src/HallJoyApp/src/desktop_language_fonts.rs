//! Pick a regional face before deduplicating a collection. The locale can
//! change after startup. Discovery and file reads run only on a worker.
use super::{LANGUAGES, egui};
use std::{io::Read, path::PathBuf, sync::OnceLock};

const REGIONS: [&str; 3] = ["ko", "ja", "zh-cn"];
const PROBES: [char; 3] = ['한', 'あ', '简'];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Face {
    file: usize,
    index: u32,
    coverage: u8,
}

#[derive(Default)]
struct Cache {
    primary: Option<&'static [u8]>,
    files: Vec<(PathBuf, Vec<u8>)>,
    faces: [Option<Face>; 3],
}

static INSTALLED: OnceLock<Cache> = OnceLock::new();

// Match installed CJK fonts once, including the face index of a collection.
// Fontconfig also returns bitmap fonts, nonzero collection indices and named
// instances. Validate with the exact parser used by epaint before set_fonts.
pub(super) fn readable(bytes: &[u8], index: u32) -> bool {
    ab_glyph::FontRef::try_from_slice_and_index(bytes, index).is_ok()
}
#[cfg(target_os = "linux")]
fn fontconfig_matches(lang: &str) -> Vec<(std::path::PathBuf, u32)> {
    let Ok(found) = std::process::Command::new("fc-match")
        .args([
            "-s",
            "--format=%{file}\t%{index}\t%{lang}\n",
            &format!("sans-serif:lang={lang}"),
        ])
        .output()
    else {
        return Vec::new();
    };
    if !found.status.success() {
        return Vec::new();
    }
    let Ok(output) = String::from_utf8(found.stdout) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for entry in output.lines() {
        let mut fields = entry.split('\t');
        let Some(path) = fields.next() else { continue };
        let Some(index) = fields.next().and_then(|n| n.parse::<u32>().ok()) else {
            continue;
        };
        if !fields
            .next()
            .is_some_and(|tags| tags.split('|').any(|item| item == lang))
        {
            continue;
        }
        files.push((std::path::PathBuf::from(path), index));
    }
    files
}

fn read_file(path: &std::path::Path) -> Option<Vec<u8>> {
    const LIMIT: u64 = 128 * 1024 * 1024;
    let font = std::fs::File::open(path).ok()?;
    let meta = font.metadata().ok()?;
    if !meta.is_file() || meta.len() > LIMIT {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    font.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= LIMIT).then_some(bytes)
}

fn coverage(bytes: &[u8], index: u32) -> u8 {
    use ab_glyph::{Font, FontRef};
    let Ok(face) = FontRef::try_from_slice_and_index(bytes, index) else {
        return 0;
    };
    let mut mask = 0;
    for (slot, sample) in PROBES.into_iter().enumerate() {
        if face.glyph_id(sample).0 != 0 {
            mask |= 1 << slot;
        }
    }
    mask
}

fn discover() -> Cache {
    let mut cache = Cache {
        primary: super::super::fonts::discover().filter(|bytes| readable(bytes, 0)),
        ..Default::default()
    };
    for (slot, lang) in REGIONS.into_iter().enumerate() {
        #[cfg(target_os = "linux")]
        let candidates = fontconfig_matches(lang);
        #[cfg(target_os = "macos")]
        let candidates = super::super::fonts::apple::matches(lang);
        #[cfg(target_os = "android")]
        let candidates = {
            let face = match lang {
                "ko" => 1,
                "zh-cn" => 2,
                _ => 0,
            };
            [
                (PathBuf::from("/system/fonts/NotoSansCJK-Regular.ttc"), face),
                (PathBuf::from("/system/fonts/NotoSansCJK-Regular.ttc"), 0),
                (PathBuf::from("/system/fonts/NotoSansSC-Regular.otf"), 0),
            ]
        };
        #[cfg(windows)]
        let candidates = crate::os::desktop::fallback_fonts(lang);
        for (path, face) in candidates {
            let existing = cache.files.iter().position(|(key, _)| key == &path);
            let fresh = if existing.is_none() {
                read_file(&path)
            } else {
                None
            };
            let Some(bytes) = fresh
                .as_ref()
                .or_else(|| existing.map(|i| &cache.files[i].1))
            else {
                continue;
            };
            #[cfg(any(target_os = "linux", target_os = "android", windows))]
            let index = face;
            #[cfg(target_os = "macos")]
            let Some(index) = super::super::fonts::apple::face_index(bytes, face) else {
                continue;
            };
            let mask = coverage(bytes, index);
            if mask & (1 << slot) == 0 {
                continue;
            }
            let file = if let Some(i) = existing {
                i
            } else {
                cache.files.push((path, fresh.expect("newly loaded font")));
                cache.files.len() - 1
            };
            cache.faces[slot] = Some(Face {
                file,
                index,
                coverage: mask,
            });
            break;
        }
    }
    cache
}

pub(in crate::desktop) fn install_fonts(ctx: &egui::Context) {
    INSTALLED.get_or_init(discover);
    ctx.request_repaint();
}

fn priority(language: usize) -> usize {
    let code = LANGUAGES.get(language).map_or("en", |v| v.0);
    REGIONS
        .iter()
        .position(|tag| code.eq_ignore_ascii_case(tag))
        .unwrap_or(0)
}

fn selected(faces: &[Option<Face>; 3], first: usize) -> impl Iterator<Item = (usize, Face)> + '_ {
    let mut order = [0, 1, 2];
    order[..=first].rotate_right(1);
    let mut covered = 0;
    order.into_iter().filter_map(move |slot| {
        let face = faces[slot]?;
        if covered & (1 << slot) != 0 {
            return None;
        }
        covered |= face.coverage;
        Some((slot, face))
    })
}

// The fallback faces cover the actual catalog even on a minimal OS image.
// Put the current CJK region first when system fonts are absent.
fn add_fallbacks(fonts: &mut egui::FontDefinitions, region: usize) {
    let faces: [(&str, &'static [u8]); 5] = [
        ("ko", include_bytes!("../fonts/fallback/kr.ttf")),
        ("ja", include_bytes!("../fonts/fallback/jp.ttf")),
        ("zh-CN", include_bytes!("../fonts/fallback/sc.ttf")),
        ("zh-TW", include_bytes!("../fonts/fallback/tc.ttf")),
        ("latin", include_bytes!("../fonts/fallback/latin.ttf")),
    ];
    let mut order = [0, 1, 2, 3, 4];
    order[..=region].rotate_right(1);
    for i in order {
        let (tag, bytes) = faces[i];
        let name = format!("halljoy-fallback-{tag}");
        let data = egui::FontData::from_static(bytes);
        fonts.font_data.insert(name.clone(), std::sync::Arc::new(data));
        fonts.families.entry(egui::FontFamily::Proportional).or_default().push(name);
    }
}

pub(in crate::desktop) fn apply(ctx: &egui::Context, language: usize, active: &mut Option<Applied>) -> bool {
    use super::scripts;
    let installed = INSTALLED.get();
    let wanted = Applied { language, installed: installed.is_some() };
    if active.replace(wanted) != Some(wanted) {
        queue(ctx, language, installed);
    }
    let pack = scripts::pack(language);
    scripts::activate(ctx, pack)
}

// set_fonts is deferred until the next pass. Queue the embedded faces before
// the first pass, and on the same pass that accepts a language selection.
pub(super) fn prime(ctx: &egui::Context, language: usize) {
    queue(ctx, language, INSTALLED.get());
}

fn queue(ctx: &egui::Context, language: usize, installed: Option<&'static Cache>) {
    static EMPTY: OnceLock<Cache> = OnceLock::new();
    super::scripts::discover_names();
    let cache = installed.unwrap_or_else(|| EMPTY.get_or_init(Cache::default));
    set_fonts(ctx, cache, language, super::scripts::pack(language));
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::desktop) struct Applied {
    language: usize,
    installed: bool,
}

fn set_fonts(ctx: &egui::Context, cache: &'static Cache, language: usize, pack: Option<&'static super::scripts::Pack>) {
    let mut fonts = super::super::fonts::proportional_fonts(cache.primary);
    let first = priority(language);
    let traditional = LANGUAGES[language].0 == "zh-TW";
    if traditional { add_fallbacks(&mut fonts, 3); }
    for (slot, face) in selected(&cache.faces, first) {
        let mut data = egui::FontData::from_static(&cache.files[face.file].1);
        data.index = face.index;
        let name = format!("halljoy-{}", REGIONS[slot]);
        fonts
            .font_data
            .insert(name.clone(), std::sync::Arc::new(data));
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .push(name);
    }
    if !traditional { add_fallbacks(&mut fonts, first); }
    super::scripts::add_fonts(&mut fonts, pack);
    ctx.set_fonts(fonts);
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embedded_fallbacks_cover_names_and_catalog_without_installed_fonts() {
        use super::super::scripts;
        scripts::discover_names();
        let context = egui::Context::default();
        for (index, (code, _)) in LANGUAGES.into_iter().enumerate() {
            let mut fonts = super::super::super::fonts::proportional_fonts(None);
            add_fallbacks(&mut fonts, priority(index));
            let pack = scripts::pack(index);
            scripts::add_fonts(&mut fonts, pack);
            context.set_fonts(fonts);
            let _ = context.run(Default::default(), |ctx| {
                scripts::select(index);
                scripts::activate(ctx, pack);
                ctx.fonts_mut(|f| {
                    let font = egui::FontId::proportional(14.);
                    for i in 0..LANGUAGES.len() {
                        assert!(f.has_glyphs(&font, scripts::name(i)), "{code} name {i}");
                    }
                    for &(key, _) in super::super::language::entries(9) {
                        let text = scripts::text(key).unwrap_or_else(|| super::super::language::translate(index, key));
                        let missing: Vec<_> = text.chars().filter(|c| !c.is_control() && !f.has_glyph(&font, *c)).collect();
                        assert!(missing.is_empty(), "{code} {key}: {missing:?}");
                    }
                });
            });
        }
        scripts::select(0);
        scripts::activate(&context, None);
    }

    #[test]
    fn regional_choice_precedes_collection_deduplication() {
        let mut faces = [1, 0, 2].map(|index| {
            Some(Face {
                file: 0,
                index,
                coverage: 7,
            })
        });
        let indices = |faces: &[Option<Face>; 3], code: &str| {
            let i = LANGUAGES.iter().position(|row| row.0 == code).unwrap();
            selected(faces, priority(i))
                .map(|(_, f)| f.index)
                .collect::<Vec<_>>()
        };
        for (code, expected) in [("ko", 1), ("zh-CN", 2), ("ja", 0), ("ko", 1)] {
            assert_eq!(indices(&faces, code), vec![expected]);
        }
        // A collection with script-specific faces must retain additional
        // fallback slots so all three language names stay visible.
        for (i, face) in faces.iter_mut().enumerate() {
            face.as_mut().unwrap().coverage = 1 << i;
        }
        assert_eq!(indices(&faces, "ja"), vec![0, 1, 2]);
        faces[1] = None;
        assert_eq!(indices(&faces, "ja"), vec![1, 2]);
        assert_eq!(coverage(&[], 0), 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires Fontconfig and a private copy of Noto Sans CJK Regular TTC"]
    fn installed_noto_collection_follows_changes_in_the_open_app() {
        assert_eq!(std::env::var("HALLJOY_FONT_CHECK").as_deref(), Ok("1"));
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        let mut active = None;
        let cache = INSTALLED.get().unwrap();
        assert_eq!(cache.files.len(), 1);
        for (code, expected) in [("ja", 0), ("ko", 1), ("zh-CN", 2), ("ja", 0)] {
            let language = LANGUAGES.iter().position(|row| row.0 == code).unwrap();
            let first = selected(&cache.faces, priority(language)).next().unwrap().1;
            assert_eq!(first.index, expected, "face mismatch for {code}");
            apply(&ctx, language, &mut active);
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                ctx.fonts_mut(|fonts| {
                    let font = egui::FontId::proportional(14.);
                    for (i, (n, _)) in LANGUAGES.into_iter().enumerate() {
                        let name = super::super::scripts::name(i);
                        assert!(
                            fonts.has_glyphs(&font, name),
                            "missing {n} while using {code}"
                        );
                    }
                    let name = format!("halljoy-{}", REGIONS[priority(language)]);
                    assert_eq!(fonts.definitions().font_data[&name].index, expected);
                });
            });
        }
        println!("CJK_FONT_CHECK=PASS");
    }
}
