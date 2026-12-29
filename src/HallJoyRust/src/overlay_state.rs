use std::ffi::c_void;
use std::io::{self, Write};
use std::slice;

const EFFECTS: [&str; 7] = [
    "smoothing",
    "glass",
    "bloom",
    "edgeSweep",
    "microScale",
    "labelContrast",
    "glassRimLight",
];

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Settings {
    pub tick: u64,
    pub accent: u32,
    pub label_color: u32,
    pub flags: u32,
    pub strengths: [u32; EFFECTS.len()],
    pub refresh_ms: u32,
    pub top_down: u32,
    pub raw_depth: u32,
    pub font: u32,
    pub label_size: u32,
    pub shadow: u32,
}

pub struct LayoutKey<'a> {
    pub label: &'a str,
    pub hid: u16,
    pub rect: [u32; 4],
    pub notch: [u32; 2],
    pub raw: u32,
    pub output: u32,
}

enum Label<'a> {
    Utf8(&'a str),
    Utf16(&'a [u16]),
}

#[derive(Default)]
#[repr(C)]
pub struct Key {
    label: *const u16,
    label_len: usize,
    hid: u32,
    row: u32,
    y: u32,
    x: u32,
    w: u32,
    h: u32,
    notch_w: u32,
    notch_y: u32,
    raw: u32,
    output: u32,
}

#[repr(C)]
pub struct Keys {
    context: *const c_void,
    count: usize,
    read: extern "C" fn(*const c_void, usize, &mut Key),
}

fn color(out: &mut impl Write, rgb: u32) -> io::Result<()> {
    write!(
        out,
        r#"{{"r":{},"g":{},"b":{}}}"#,
        (rgb >> 16) & 255,
        (rgb >> 8) & 255,
        rgb & 255
    )
}

fn label(out: &mut impl Write, value: Label<'_>) -> io::Result<()> {
    match value {
        Label::Utf8(text) => escape_label(out, text.chars()),
        Label::Utf16(text) => {
            let chars = char::decode_utf16(text.iter().copied());
            // Preserve the Windows behavior for invalid UTF-16 labels.
            if chars.clone().any(|entry| entry.is_err()) {
                return Ok(());
            }
            escape_label(out, chars.flatten())
        }
    }
}

fn escape_label(out: &mut impl Write, chars: impl Iterator<Item = char>) -> io::Result<()> {
    for ch in chars {
        match ch {
            '"' => out.write_all(br#"\""#)?,
            '\\' => out.write_all(br#"\\"#)?,
            '\n' => out.write_all(br#"\n"#)?,
            '\r' => out.write_all(br#"\r"#)?,
            '\t' => out.write_all(br#"\t"#)?,
            '\0'..='\u{1f}' => write!(out, r"\u{:04x}", ch as u32)?,
            ch => out.write_all(ch.encode_utf8(&mut [0; 4]).as_bytes())?,
        }
    }
    Ok(())
}

/// Write a key label as the content of a JSON string.
pub fn write_label(out: &mut impl Write, text: &str) -> io::Result<()> {
    escape_label(out, text.chars())
}

fn write_state(out: &mut impl Write, settings: &Settings, keys: &Keys) -> io::Result<()> {
    write_keys(
        out,
        settings,
        (0..keys.count).map(|index| {
            let mut key = Key::default();
            (keys.read)(keys.context, index, &mut key);
            let text = if key.label_len == 0 {
                &[]
            } else {
                // The FFI caller keeps the immutable UTF-16 labels alive for this call.
                unsafe { slice::from_raw_parts(key.label, key.label_len) }
            };
            (key, Label::Utf16(text))
        }),
    )
}

pub fn write_layout_state<'a>(
    out: &mut impl Write,
    settings: &Settings,
    keys: impl IntoIterator<Item = LayoutKey<'a>>,
) -> io::Result<()> {
    write_keys(
        out,
        settings,
        keys.into_iter().map(|key| {
            let [x, y, w, h] = key.rect;
            let [notch_w, notch_y] = key.notch;
            let state = Key {
                hid: u32::from(key.hid),
                row: y / 40,
                x,
                y,
                w,
                h,
                notch_w,
                notch_y,
                raw: key.raw,
                output: key.output,
                ..Key::default()
            };
            (state, Label::Utf8(key.label))
        }),
    )
}

fn write_keys<'a>(
    out: &mut impl Write,
    settings: &Settings,
    keys: impl Iterator<Item = (Key, Label<'a>)>,
) -> io::Result<()> {
    let fill = if settings.top_down != 0 {
        "top-down"
    } else {
        "bottom-up"
    };
    let raw = settings.raw_depth != 0;
    let source = if raw { "raw" } else { "output" };
    write!(
        out,
        r#"{{"tick":{},"fillDirection":"{fill}","accent":"#,
        settings.tick
    )?;
    color(out, settings.accent)?;
    out.write_all(br#","effects":{"#)?;
    for (index, effect) in EFFECTS.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }
        write!(out, r#""{effect}":{}"#, settings.flags & (1 << index) != 0)?;
    }
    out.write_all(br#"},"strengths":{"#)?;
    for (index, effect) in EFFECTS.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }
        write!(out, r#""{effect}":{}"#, settings.strengths[index])?;
    }
    write!(
        out,
        r#"}},"settings":{{"refreshMs":{},"depthSource":"{source}","useRawDepth":{raw}}},"labelStyle":{{"font":{},"size":{},"shadow":{},"color":"#,
        settings.refresh_ms, settings.font, settings.label_size, settings.shadow
    )?;
    color(out, settings.label_color)?;
    out.write_all(br#"},"keys":["#)?;
    for (index, (key, text)) in keys.enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }
        out.write_all(br#"{"label":""#)?;
        label(out, text)?;
        write!(
            out,
            r#"","hid":{},"row":{},"y":{},"x":{},"w":{},"h":{}"#,
            key.hid, key.row, key.y, key.x, key.w, key.h
        )?;
        if key.notch_w != 0 {
            write!(out, r#","notchW":{},"notchY":{}"#, key.notch_w, key.notch_y)?;
        }
        write!(out, r#","raw":{},"out":{}}}"#, key.raw, key.output)?;
    }
    out.write_all(b"]}")
}

// The host keeps the immutable layout, callbacks and caller-owned output alive
// until return. The callback provides a UTF-16 label borrowed from that layout.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_overlay_state_json_v1(
    settings: &Settings,
    keys: &Keys,
    output: *mut u8,
    capacity: usize,
) -> usize {
    let mut buffer = io::Cursor::new(unsafe { slice::from_raw_parts_mut(output, capacity) });
    match write_state(&mut buffer, settings, keys) {
        Ok(()) => buffer.position() as usize,
        Err(_) => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_schema_preserves_unicode_geometry_and_both_depths() {
        let settings = Settings {
            tick: 4294967297,
            accent: 0x00ff72,
            label_color: 0xfff0e2,
            flags: 5,
            strengths: [39, 50, 33, 50, 50, 0, 50],
            refresh_ms: 8,
            top_down: 1,
            raw_depth: 0,
            font: 2,
            label_size: 14,
            shadow: 50,
        };
        let labels = [
            "Я😀\"\\\n\u{1}".encode_utf16().collect::<Vec<_>>(),
            vec![0xd800],
        ];
        extern "C" fn read(context: *const c_void, index: usize, target: &mut Key) {
            let item = &unsafe { &*context.cast::<[Vec<u16>; 2]>() }[index];
            *target = Key {
                label: item.as_ptr(),
                label_len: item.len(),
                hid: 40,
                row: 1,
                y: 58,
                x: 27,
                w: 70,
                h: 84,
                notch_w: if index == 0 { 14 } else { 0 },
                notch_y: 40,
                raw: 800,
                output: 650,
            };
        }
        let keys = Keys {
            context: (&raw const labels).cast(),
            count: 2,
            read,
        };
        let mut data = Vec::new();
        write_state(&mut data, &settings, &keys).unwrap();
        assert_eq!(
            String::from_utf8(data).unwrap(),
            concat!(
                r#"{"tick":4294967297,"fillDirection":"top-down","accent":{"r":0,"g":255,"b":114},"effects":{"smoothing":true,"glass":false,"bloom":true,"edgeSweep":false,"microScale":false,"labelContrast":false,"glassRimLight":false},"strengths":{"smoothing":39,"glass":50,"bloom":33,"edgeSweep":50,"microScale":50,"labelContrast":0,"glassRimLight":50},"settings":{"refreshMs":8,"depthSource":"output","useRawDepth":false},"labelStyle":{"font":2,"size":14,"shadow":50,"color":{"r":255,"g":240,"b":226}},"keys":["#,
                r#"{"label":"Я😀\"\\\n\u0001","hid":40,"row":1,"y":58,"x":27,"w":70,"h":84,"notchW":14,"notchY":40,"raw":800,"out":650},"#,
                r#"{"label":"","hid":40,"row":1,"y":58,"x":27,"w":70,"h":84,"raw":800,"out":650}]}"#
            )
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_overlay_refresh_interval_v1(requested: i32) -> i32 {
    requested.clamp(1, 250)
}

#[cfg(test)]
#[test]
fn overlay_defaults_to_display_driven_fetches_and_accepts_saved_intervals() {
    assert_eq!(halljoy_overlay_refresh_interval_v1(0), 1);
    assert_eq!(halljoy_overlay_refresh_interval_v1(8), 8);
    assert_eq!(halljoy_overlay_refresh_interval_v1(100), 100);
    assert_eq!(halljoy_overlay_refresh_interval_v1(251), 250);
}
