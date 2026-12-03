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

#[repr(C)]
pub struct Settings {
    tick: u64,
    accent: u32,
    label_color: u32,
    flags: u32,
    strengths: [u32; EFFECTS.len()],
    refresh_ms: u32,
    top_down: u32,
    raw_depth: u32,
    font: u32,
    label_size: u32,
    shadow: u32,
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

fn label(out: &mut impl Write, utf16: &[u16]) -> io::Result<()> {
    let chars = char::decode_utf16(utf16.iter().copied());
    // The Windows serializer returned an empty label on invalid UTF-16.
    if chars.clone().any(|entry| entry.is_err()) {
        return Ok(());
    }
    for ch in chars.flatten() {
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

fn write_state(out: &mut impl Write, settings: &Settings, keys: &Keys) -> io::Result<()> {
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
    for index in 0..keys.count {
        let mut key = Key::default();
        (keys.read)(keys.context, index, &mut key);
        if index != 0 {
            out.write_all(b",")?;
        }
        out.write_all(br#"{"label":""#)?;
        if key.label_len != 0 {
            label(out, unsafe {
                slice::from_raw_parts(key.label, key.label_len)
            })?;
        }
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
