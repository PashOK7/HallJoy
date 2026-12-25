//! Discover installed fonts on the font worker, including assets moved
//! outside /System/Library/Fonts. Never bundle or download a system face.
use core_foundation::{
    base::{CFType, CFTypeRef, TCFType},
    string::{CFString, CFStringRef},
    url::CFURL,
};
use std::path::PathBuf;
#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    static kCTFontURLAttribute: CFStringRef;
    fn CTFontCreateWithName(
        name: CFStringRef,
        size: f64,
        transform: *const std::ffi::c_void,
    ) -> CFTypeRef;
    fn CTFontCopyPostScriptName(font: CFTypeRef) -> CFStringRef;
    fn CTFontCopyAttribute(font: CFTypeRef, key: CFStringRef) -> CFTypeRef;
}
pub(super) fn font_file(name: &str) -> Option<PathBuf> {
    let key = CFString::new(name);
    // SAFETY: Create and Copy return owned objects. Reject substitutions
    // before resolving a URL, or an absent Segoe UI would mask Arial.
    unsafe {
        let raw = CTFontCreateWithName(key.as_concrete_TypeRef(), 14., std::ptr::null());
        if raw.is_null() {
            return None;
        }
        let font = CFType::wrap_under_create_rule(raw);
        let id = CTFontCopyPostScriptName(font.as_CFTypeRef());
        if id.is_null() || CFString::wrap_under_create_rule(id) != key {
            return None;
        }
        let value = CTFontCopyAttribute(font.as_CFTypeRef(), kCTFontURLAttribute);
        if value.is_null() {
            return None;
        }
        CFType::wrap_under_create_rule(value)
            .downcast::<CFURL>()?
            .to_path()
    }
}

pub(in crate::desktop) fn matches(lang: &str) -> Vec<(PathBuf, &'static str)> {
    let names: &[&str] = match lang {
        "ko" => &["AppleSDGothicNeo-Regular", "NotoSansCJKkr-Regular"],
        "ja" => &[
            "HiraginoSans-W3",
            "HiraKakuProN-W3",
            "NotoSansCJKjp-Regular",
        ],
        "zh-cn" => &[
            "PingFangSC-Regular",
            "STHeitiSC-Light",
            "NotoSansCJKsc-Regular",
        ],
        _ => &[],
    };
    names
        .iter()
        .filter_map(|&name| Some((font_file(name)?, name)))
        .collect()
}
pub(in crate::desktop) fn face_index(bytes: &[u8], name: &str) -> Option<u32> {
    use ttf_parser::{Face, fonts_in_collection, name_id};
    let Some(count) = fonts_in_collection(bytes) else {
        return Some(0);
    };
    (0..count.min(256)).find(|&index| {
        let Ok(face) = Face::parse(bytes, index) else {
            return false;
        };
        face.names().into_iter().any(|entry| {
            entry.name_id == name_id::POST_SCRIPT_NAME
                && (entry.name == name.as_bytes() || entry.to_string().as_deref() == Some(name))
        })
    })
}
