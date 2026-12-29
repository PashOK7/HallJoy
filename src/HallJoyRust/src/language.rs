//! App-wide UI language policy. Profile names and input layouts are never translated.
/// The order is fixed: hosts exchange indices, and the first nine match the
/// native Windows catalog. Append new languages at the end.
pub const LANGUAGES: [(&str, &str); 23] = [
    ("en", "English"),
    ("ko", "한국어"),
    ("ja", "日本語"),
    ("ru", "Русский"),
    ("es", "Español"),
    ("it", "Italiano"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("zh-CN", "简体中文"),
    ("uk", "Українська"),
    ("pl", "Polski"),
    ("pt", "Português"),
    ("zh-TW", "繁體中文"),
    ("ar", "العربية"),
    ("hi", "हिन्दी"),
    ("id", "Bahasa Indonesia"),
    ("tr", "Türkçe"),
    ("vi", "Tiếng Việt"),
    ("bn", "বাংলা"),
    ("ur", "اردو"),
    ("fa", "فارسی"),
    ("nl", "Nederlands"),
    ("ro", "Română"),
];

/// Languages stored as columns of the shared catalog.
#[cfg(any(feature = "portable-hid-catalog", test))]
const CATALOG_LANGUAGES: usize = 9;

pub fn lookup(locale: &str) -> Option<usize> {
    let tag = locale.trim().split(['.', '@']).next()?;
    let mut parts = tag.split(['-', '_']);
    let base = parts.next()?;
    if base.eq_ignore_ascii_case("zh") {
        // The script decides. Without it, the region does.
        let parts: Vec<_> = parts.collect();
        let any = |tags: &[&str]| parts.iter().any(|part| tags.iter().any(|tag| part.eq_ignore_ascii_case(tag)));
        let code = if any(&["Hant"]) {
            "zh-TW"
        } else if any(&["Hans", "CN", "SG"]) {
            "zh-CN"
        } else if any(&["TW", "HK", "MO"]) {
            "zh-TW"
        } else {
            return None;
        };
        return LANGUAGES.iter().position(|row| row.0 == code);
    }
    // Older systems report former codes and the national variety.
    let base = match base {
        "in" => "id",
        "tl" => "fil",
        base => base,
    };
    LANGUAGES
        .iter()
        .position(|(code, _)| code.eq_ignore_ascii_case(base))
}

pub fn select(saved: Option<&str>, preferred: &str) -> usize {
    if let Some(value) = saved.filter(|s| !s.trim().is_empty()) {
        return LANGUAGES
            .iter()
            .position(|(code, _)| *code == value)
            .unwrap_or(0);
    }
    preferred.split(':').find_map(lookup).unwrap_or(0)
}

#[cfg(windows)]
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_startup_language_v1(tag: &[u16; 85]) -> u32 {
    let len = tag.iter().position(|&c| c == 0).unwrap_or(tag.len());
    select(None, &String::from_utf16_lossy(&tag[..len])) as u32
}

#[cfg(any(feature = "portable-hid-catalog", test))]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/ui_catalog.rs"));

/// One table per language after the shared catalog, in the `LANGUAGES` order.
/// `build.rs` creates them from `catalog/languages/<code>.json`.
#[cfg(feature = "portable-hid-catalog")]
macro_rules! packs {
    ($($code:literal)*) => { [$(include!(concat!(env!("OUT_DIR"), "/languages/", $code, ".rs"))),*] };
}
#[cfg(feature = "portable-hid-catalog")]
static PACKS: [&[(&str, &str)]; LANGUAGES.len() - CATALOG_LANGUAGES] = packs!["uk" "pl" "pt" "zh-TW" "ar" "hi" "id" "tr" "vi" "bn" "ur" "fa" "nl" "ro"];
#[cfg(all(test, not(feature = "portable-hid-catalog")))]
static PACKS: [&[(&str, &str)]; LANGUAGES.len() - CATALOG_LANGUAGES] = [&[]; LANGUAGES.len() - CATALOG_LANGUAGES];

/// Texts of a language that has its own file. Empty for the others.
#[cfg(feature = "portable-hid-catalog")]
pub fn entries(index: usize) -> &'static [(&'static str, &'static str)] {
    index.checked_sub(CATALOG_LANGUAGES).and_then(|slot| PACKS.get(slot)).copied().unwrap_or_default()
}

#[cfg(any(feature = "portable-hid-catalog", test))]
pub fn translate(index: usize, key: &str) -> &str {
    if index == 0 { return key; }
    catalog_text(index, key).unwrap_or(key)
}

/// Support messages require an actual row, even in English. Never expose a raw OS error.
#[cfg(any(feature = "portable-hid-catalog", test))]
pub fn catalog_text(index: usize, key: &str) -> Option<&'static str> {
    if let Some(slot) = index.checked_sub(CATALOG_LANGUAGES) {
        let pack = PACKS.get(slot)?;
        let i = pack.binary_search_by_key(&key, |row| row.0).ok()?;
        return Some(pack[i].1).filter(|text| !text.trim().is_empty());
    }
    let i = CATALOG.binary_search_by_key(&key, |row| row[0]).ok()?;
    CATALOG[i].get(index).copied().filter(|text| !text.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_survives_language_and_region_changes() {
        for (i, (code, _)) in LANGUAGES.iter().enumerate() {
            assert_eq!(select(None, code), i);
            assert_eq!(select(Some(code), "ru_RU.UTF-8"), i);
        }
        assert_eq!(select(None, "ru-RU"), 3);
        assert_eq!(select(Some(""), "ru_RU.UTF-8"), 3);
        assert_eq!(select(Some("en"), "de-AT"), 0);
        assert_eq!(select(Some("unknown"), "de"), 0);
        let traditional = LANGUAGES.iter().position(|row| row.0 == "zh-TW").unwrap();
        for tag in ["zh-Hant-HK", "zh-TW", "zh_HK.UTF-8", "zh-Hant-CN"] {
            assert_eq!(select(None, tag), traditional);
        }
        assert_eq!(select(None, "zh"), 0);
        assert_eq!(select(None, "zh_Hans_SG"), 8);
        assert_eq!(select(None, "zh:es-MX"), 4);
        assert_eq!(select(None, ""), 0);
        assert_eq!(select(None, "eo"), 0);
    }

    #[test]
    fn catalog_has_all_columns_and_unique_keys() {
        assert!(CATALOG.len() >= 775);
        assert!(CATALOG.windows(2).all(|p| p[0][0] < p[1][0]));
        for row in CATALOG {
            for i in 0..CATALOG_LANGUAGES {
                assert!(!row[i].is_empty());
                assert_eq!(translate(i, row[0]), row[i]);
            }
        }
        assert_eq!(translate(3, "Keyboard"), "Клавиатура");
        assert_eq!(translate(3, "Unknown profile 123"), "Unknown profile 123");
    }

    #[test]
    fn regional_tags_choose_the_added_languages_without_replacing_a_saved_choice() {
        for (tag, code) in [("uk_UA.UTF-8", "uk"), ("pl-PL", "pl"), ("pt-BR", "pt"), ("pt_PT", "pt")] {
            let index = select(None, tag);
            assert_eq!(LANGUAGES[index].0, code);
            assert_eq!(select(Some(code), "ru-RU"), index);
            assert_eq!(select(Some("en"), tag), 0);
        }
    }

    #[test]
    fn packs_are_sorted_translate_known_keys_and_fall_back_to_english() {
        for (slot, pack) in PACKS.iter().enumerate() {
            let index = CATALOG_LANGUAGES + slot;
            assert!(pack.windows(2).all(|p| p[0].0 < p[1].0));
            for &(key, text) in *pack {
                assert!(CATALOG.binary_search_by_key(&key, |row| row[0]).is_ok(), "{key}");
                assert!(!text.is_empty());
                assert_eq!(translate(index, key), text);
            }
            assert_eq!(translate(index, "Unknown profile 123"), "Unknown profile 123");
        }
        #[cfg(feature = "portable-hid-catalog")]
        assert_eq!(translate(9, "Keyboard"), "Клавіатура");
    }
}
