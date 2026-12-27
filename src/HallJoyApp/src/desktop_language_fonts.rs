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
pub(super) fn fontconfig_matches(lang: &str) -> Vec<(std::path::PathBuf, u32)> {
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

// Installed fonts to try for a script that `scripts` has to shape.
#[cfg(windows)]
pub(super) fn script_fonts(tag: &str) -> Vec<(PathBuf, u32)> {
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
pub(super) fn script_fonts(tag: &str) -> Vec<(PathBuf, u32)> {
    let language = match tag {
        "Arab" => "ar", "Deva" => "hi", "Beng" => "bn", "Telu" => "te", "Taml" => "ta", "Gujr" => "gu",
        "Knda" => "kn", "Orya" => "or", "Mlym" => "ml", "Guru" => "pa", "Thai" => "th", "Mymr" => "my",
        _ => "am",
    };
    fontconfig_matches(language)
}

#[cfg(target_os = "macos")]
pub(super) fn script_fonts(tag: &str) -> Vec<(PathBuf, u32)> {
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
        let index = apple::face_index(&read_file(&path)?, name)?;
        Some((path, index))
    }).collect()
}

#[cfg(target_os = "android")]
pub(super) fn script_fonts(tag: &str) -> Vec<(PathBuf, u32)> {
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

pub(super) fn read_file(path: &std::path::Path) -> Option<Vec<u8>> {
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
    super::scripts::discover_names();
    ctx.request_repaint();
}

fn priority(language: usize) -> usize {
    let code = match LANGUAGES.get(language).map_or("en", |v| v.0) {
        // The simplified faces also contain the traditional characters.
        "zh-TW" => "zh-CN",
        code => code,
    };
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

// Only called on a language change or until discovery has finished. The
// bytes live in the once-per-process cache, including on activity recreation.
pub(in crate::desktop) fn apply(ctx: &egui::Context, language: usize, active: &mut Option<Applied>) -> bool {
    use super::scripts;
    let Some(cache) = INSTALLED.get() else {
        return false;
    };
    let pack = scripts::poll(ctx, language);
    let wanted = Applied {
        region: priority(language),
        names: scripts::names_ready(),
        words: pack.map(|_| language),
    };
    if active.replace(wanted) != Some(wanted) {
        set_fonts(ctx, cache, wanted.region, pack);
    }
    scripts::activate(ctx, pack)
}

/// What the current font set was built for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::desktop) struct Applied {
    region: usize,
    names: bool,
    words: Option<usize>,
}

fn set_fonts(ctx: &egui::Context, cache: &'static Cache, first: usize, pack: Option<&'static super::scripts::Pack>) {
    let mut fonts = super::super::fonts::proportional_fonts(cache.primary);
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
    super::scripts::add_fonts(&mut fonts, pack);
    ctx.set_fonts(fonts);
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;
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
                    for (n, name) in LANGUAGES {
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
