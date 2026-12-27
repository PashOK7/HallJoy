//! App-wide UI language policy. Profile names and input layouts are never translated.
///
/// The order is fixed: hosts exchange indices, and the first nine match the
/// native Windows catalog. Append new languages at the end.
pub const LANGUAGES: [(&str, &str); 12] = [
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
];

/// Columns of the shared catalog, which are always offered.
#[cfg(any(feature = "portable-hid-catalog", test))]
const CATALOG_LANGUAGES: usize = 9;

/// Languages after this index are complete drafts waiting for a native review.
/// Raise it, in order, once a review is recorded in INTERFACE_LANGUAGES.md.
const REVIEWED_LANGUAGES: usize = 9;

/// Set to `1` to offer the drafts for review in this process.
const DRAFTS_VARIABLE: &str = "HALLJOY_DRAFT_LANGUAGES";

/// Number of leading `LANGUAGES` entries the user may select.
pub fn available() -> usize {
    static COUNT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *COUNT.get_or_init(|| {
        let drafts = std::env::var(DRAFTS_VARIABLE).is_ok_and(|value| value.trim() == "1");
        if drafts { LANGUAGES.len() } else { REVIEWED_LANGUAGES }
    })
}

pub fn lookup(locale: &str) -> Option<usize> {
    let tag = locale.trim().split(['.', '@']).next()?;
    let mut parts = tag.split(['-', '_']);
    let base = parts.next()?;
    if base.eq_ignore_ascii_case("zh") {
        let mut simplified = false;
        for value in parts {
            if value.eq_ignore_ascii_case("Hant") {
                return None;
            }
            if value.eq_ignore_ascii_case("Hans") {
                return Some(8);
            }
            simplified |= value.eq_ignore_ascii_case("CN") || value.eq_ignore_ascii_case("SG");
        }
        return simplified.then_some(8);
    }
    LANGUAGES
        .iter()
        .position(|(code, _)| code.eq_ignore_ascii_case(base))
}

pub fn select(saved: Option<&str>, preferred: &str) -> usize {
    select_among(available(), saved, preferred)
}

fn select_among(available: usize, saved: Option<&str>, preferred: &str) -> usize {
    let offered = |index: &usize| *index < available;
    if let Some(value) = saved.filter(|s| !s.trim().is_empty()) {
        return LANGUAGES
            .iter()
            .position(|(code, _)| *code == value)
            .filter(offered)
            .unwrap_or(0);
    }
    preferred.split(':').find_map(|tag| lookup(tag).filter(offered)).unwrap_or(0)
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
#[cfg(any(feature = "portable-hid-catalog", test))]
static PACKS: [&[(&str, &str)]; LANGUAGES.len() - CATALOG_LANGUAGES] = [
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/languages/uk.rs")),
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/languages/pl.rs")),
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/languages/pt.rs")),
];

#[cfg(any(feature = "portable-hid-catalog", test))]
pub fn translate(index: usize, key: &str) -> &str {
    if index == 0 || index >= LANGUAGES.len() {
        return key;
    }
    if let Some(pack) = index.checked_sub(CATALOG_LANGUAGES).map(|slot| PACKS[slot]) {
        return pack.binary_search_by_key(&key, |row| row.0).map_or(key, |i| pack[i].1);
    }
    CATALOG
        .binary_search_by_key(&key, |row| row[0])
        .ok()
        .map(|i| CATALOG[i][index])
        .filter(|text| !text.is_empty())
        .unwrap_or(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_survives_language_and_region_changes() {
        for (i, (code, _)) in LANGUAGES.iter().enumerate().take(REVIEWED_LANGUAGES) {
            assert_eq!(select(None, code), i);
            assert_eq!(select(Some(code), "ru_RU.UTF-8"), i);
        }
        assert_eq!(select(None, "ru-RU"), 3);
        assert_eq!(select(Some(""), "ru_RU.UTF-8"), 3);
        assert_eq!(select(Some("en"), "de-AT"), 0);
        assert_eq!(select(Some("unknown"), "de"), 0);
        assert_eq!(select(None, "zh-Hant-HK"), 0);
        assert_eq!(select(None, "zh_Hans_SG"), 8);
        assert_eq!(select(None, "zh-TW:es-MX"), 4);
        assert_eq!(select(None, ""), 0);
        assert_eq!(select(None, "pl-PL"), 0);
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
    fn drafts_are_offered_only_on_request_and_never_replace_a_saved_choice() {
        for (tag, code) in [("uk_UA.UTF-8", "uk"), ("pl-PL", "pl"), ("pt-BR", "pt"), ("pt_PT", "pt")] {
            assert_eq!(select_among(REVIEWED_LANGUAGES, None, tag), 0);
            assert_eq!(select_among(REVIEWED_LANGUAGES, Some(code), "ru-RU"), 0);
            let index = select_among(LANGUAGES.len(), None, tag);
            assert_eq!(LANGUAGES[index].0, code);
            assert_eq!(select_among(LANGUAGES.len(), Some(code), "ru-RU"), index);
        }
        assert_eq!(select_among(REVIEWED_LANGUAGES, None, "uk-UA:ru-RU"), 3);
        assert_eq!(select_among(LANGUAGES.len(), Some("en"), "uk-UA"), 0);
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
        assert_eq!(translate(9, "Keyboard"), "Клавіатура");
    }
}
