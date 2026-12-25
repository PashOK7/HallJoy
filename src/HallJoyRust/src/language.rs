//! App-wide UI language policy. Profile names and input layouts are never translated.
pub const LANGUAGES: [(&str, &str); 9] = [
    ("en", "English"),
    ("ko", "한국어"),
    ("ja", "日本語"),
    ("ru", "Русский"),
    ("es", "Español"),
    ("it", "Italiano"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("zh-CN", "简体中文"),
];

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

#[cfg(any(feature = "portable-hid-catalog", test))]
pub fn translate(index: usize, key: &str) -> &str {
    if index == 0 || index >= LANGUAGES.len() {
        return key;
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
        for (i, (code, _)) in LANGUAGES.iter().enumerate() {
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
            for i in 0..LANGUAGES.len() {
                assert!(!row[i].is_empty());
                assert_eq!(translate(i, row[0]), row[i]);
            }
        }
        assert_eq!(translate(3, "Keyboard"), "Клавиатура");
        assert_eq!(translate(3, "Unknown profile 123"), "Unknown profile 123");
    }
}
