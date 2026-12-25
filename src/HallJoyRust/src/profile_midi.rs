//! Profile boundary shared by native desktops. Validate the sparse MIDI keys
//! once on input or export. There is no IO or table scan in the input loop.
use super::{ProfileDocument, Result, invalid, unsigned};
use crate::{
    KEY_COUNT,
    midi_performance::{ADDRESSES, CHANNELS, SHIFT_BINDING, SUSTAIN_FIRST},
    midi_settings::{DEFAULT_AXIS, DEFAULT_LEVEL, DEFAULT_SPEED, MAX_SPEED},
};
use std::collections::BTreeMap;

pub fn valid_winmm_id(text: &str) -> bool {
    if text.is_empty()
        || text.len() > 1020
        || !text.len().is_multiple_of(4)
        || !text
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'A'..=b'F').contains(&c))
    {
        return false;
    }
    char::decode_utf16(
        (0..text.len())
            .step_by(4)
            .map(|i| u16::from_str_radix(&text[i..i + 4], 16).expect("checked hex group")),
    )
    .all(|c| c.is_ok_and(|c| !c.is_control()))
}

type Fields = BTreeMap<String, String>;

fn number(key: &str, text: &mut String, max: u32) -> Result<u32> {
    let n = unsigned(text)
        .filter(|v| *v <= max)
        .ok_or_else(|| invalid("Midi", key))?;
    // The Windows reader accepts 0x and surrounding whitespace. Retain the
    // value through all UI and engine consumers, including string comparisons.
    if (text.len() > 1 && text.starts_with('0')) || !text.bytes().all(|c| c.is_ascii_digit()) {
        *text = n.to_string();
    }
    Ok(n)
}

fn field(data: &mut Fields, key: &str, min: u32, max: u32, default: u32) -> Result<u32> {
    let Some(value) = data.get_mut(key).filter(|v| !v.is_empty()) else {
        return Ok(default);
    };
    let n = number(key, value, max)?;
    if n < min {
        return Err(invalid("Midi", key));
    }
    Ok(n)
}

fn curve(midi: &mut Fields) -> Result<()> {
    let explicit = midi.get("touchversion").is_some_and(|v| !v.is_empty());
    let old = [
        "touch",
        "fullspeedmilli",
        "velocity25",
        "velocity50",
        "velocity75",
    ]
    .iter()
    .any(|k| midi.contains_key(*k));
    let version = field(midi, "touchversion", 1, 2, if old { 1 } else { 2 })?;
    let (lo, hi) = if version == 1 { (100, 800) } else { (1, 1000) };
    let attack = field(midi, "attackmilli", lo, hi, 200)?;
    let release = field(midi, "releasemilli", 0, 999, 50)?;
    let noise = field(midi, "noisemilli", 0, 50, 2)?;
    if release >= attack {
        return Err(invalid("Midi", "ReleaseMilli"));
    }
    if noise >= attack - release {
        return Err(invalid("Midi", "NoiseMilli"));
    }
    field(midi, "velocityaxismaximum", 1, MAX_SPEED, DEFAULT_AXIS)?;
    if version == 1 {
        field(midi, "touch", 0, 2, 1)?;
        field(midi, "fullspeedmilli", 0, MAX_SPEED, 0)?;
        let mut last = 0;
        for (k, y) in [
            ("velocity25", 500),
            ("velocity50", 707),
            ("velocity75", 866),
        ] {
            let level = field(midi, k, 0, 1000, y)?;
            if level < last {
                return Err(invalid("Midi", k));
            }
            last = level;
        }
    } else {
        let defaults = if explicit {
            [0, 25000, 50000, 75000, 100000]
        } else {
            DEFAULT_SPEED
        };
        let (mut x, mut y) = (0, 0);
        for i in 0..5 {
            let k = format!("velocityx{i}");
            let l = format!("velocityy{i}");
            let next = field(midi, &k, 0, MAX_SPEED, defaults[i])?;
            let level = field(midi, &l, 0, 1000, DEFAULT_LEVEL[i])?;
            if i != 0 && next <= x {
                return Err(invalid("Midi", &k));
            }
            if level < y {
                return Err(invalid("Midi", &l));
            }
            (x, y) = (next, level);
        }
    }
    Ok(())
}

fn key_id(key: &str, prefix: &str) -> Option<usize> {
    let digits = key.strip_prefix(prefix)?;
    if digits.starts_with('0') || !digits.bytes().all(|n| n.is_ascii_digit()) {
        return None;
    }
    digits
        .parse::<usize>()
        .ok()
        .filter(|n| (1..KEY_COUNT).contains(n))
}

impl ProfileDocument {
    pub(super) fn check_midi(&mut self) -> Result<()> {
        let Some(midi) = self.0.get_mut("midi") else {
            return Ok(());
        };
        for key in ["enabled", "depthpressure", "blockboundkeys"] {
            field(midi, key, 0, 1, 0)?;
        }
        field(midi, "channel", 0, CHANNELS as u32 - 1, 0)?;
        if let Some(octave) = midi.get_mut("octave").filter(|v| !v.is_empty()) {
            let n = octave
                .trim()
                .parse::<i32>()
                .ok()
                .filter(|n| (-1..=9).contains(n))
                .ok_or_else(|| invalid("Midi", "Octave"))?;
            if octave.trim() != octave {
                *octave = n.to_string();
            }
        }
        if midi
            .get("portutf16")
            .is_some_and(|port| !port.is_empty() && !valid_winmm_id(port))
        {
            return Err(invalid("Midi", "PortUtf16"));
        }
        curve(midi)?;
        let controls = field(midi, "controlbindings", 0, 1, 0)? != 0;
        let layers = field(midi, "qwertylayers", 0, 1, 0)? != 0;
        // Don't revive a stale pre-marker control when the user binds a
        // different control later. Extension fields outside the HID range survive.
        if !controls {
            midi.retain(|key, _| key_id(key, "controlk").is_none());
        }
        let mut assigned_controls = Vec::new();
        for (key, value) in midi.iter_mut().filter(|(_, v)| !v.is_empty()) {
            if let Some(id) = key_id(key, "controlk") {
                let code = number(key, value, (SUSTAIN_FIRST + CHANNELS - 1) as u32)?;
                if code != 0 {
                    if code < SHIFT_BINDING as u32 {
                        return Err(invalid("Midi", key));
                    }
                    assigned_controls.push(id);
                }
            } else if key_id(key, "k").is_some() {
                number(key, value, ADDRESSES as u32)?;
            } else if layers
                && key_id(key, "shiftk")
                    .or_else(|| key_id(key, "ctrlk"))
                    .is_some_and(|id| (4..=39).contains(&id))
            {
                number(key, value, ADDRESSES as u32 + 1)?;
            }
        }
        for id in assigned_controls {
            let key = format!("k{id}");
            if midi.get(&key).is_some_and(|v| !v.is_empty() && v != "0") {
                return Err(invalid("Midi", &key));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad_profile::GamepadProfile;

    fn load(body: &str) -> Result<ProfileDocument> {
        ProfileDocument::profile(format!("[Midi]\n{body}\n").as_bytes(), None)
    }

    #[test]
    fn valid_sparse_controls_and_legacy_numbers_roundtrip() {
        let doc=load("Enabled=0x1\nAttackMilli=0200\nVelocityAxisMaximum=70000\nOctave=-1\nControlBindings=1\nK4=0x31\nControlK44=2066\nPortUtf16=0041D83CDFB5\nOtherApp=okay").unwrap();
        assert_eq!(doc.get("Midi", "Enabled"), Some("1"));
        assert_eq!(doc.get("Midi", "K4"), Some("49"));
        assert_eq!(doc.get("Midi", "AttackMilli"), Some("200"));
        let saved = doc.bundle().unwrap();
        let reread = ProfileDocument::profile(&saved, None).unwrap();
        assert_eq!(reread.bundle().unwrap(), saved);
        assert_eq!(reread.get("Midi", "OtherApp"), Some("okay"));
        assert!(GamepadProfile::settings_file(&saved).unwrap());
        for body in [b"".as_slice(), b";comment\n[NoKeys]", b"\xff\xfe"] {
            assert!(GamepadProfile::settings_file(body).is_err());
        }
    }

    #[test]
    fn reject_malformed_performance_before_export_or_import() {
        for fields in [
            "Channel=16",
            "Channel=1.5",
            "Octave=-2",
            "Enabled=2",
            "AttackMilli=0",
            "ReleaseMilli=201",
            "ReleaseMilli=199\nNoiseMilli=1",
            "NoiseMilli=51",
            "VelocityAxisMaximum=0",
            "TouchVersion=0",
            "TouchVersion=3",
            "TouchVersion=1\nAttackMilli=95",
            "TouchVersion=1\nVelocity25=709",
            "Velocity50=498",
            "Velocity75=700",
            "Touch=3",
            "FullSpeedMilli=1000000001",
            "TouchVersion=2\nVelocityX3=100000",
            "TouchVersion=2\nVelocityX2=24999",
            "VelocityY4=1001",
            "VelocityY1=600",
            "DepthPressure=2",
            "ControlBindings=1\nK4=61\nControlK4=2052",
            "ControlBindings=2",
            "ControlBindings=1\nControlK44=11",
            "ControlBindings=1\nControlK5=2067",
            "K4=2049",
            "QwertyLayers=1\nShiftK4=2050",
            "QwertyLayers=1\nCtrlK39=9999",
            "PortUtf16=001F",
            "PortUtf16=004",
            "PortUtf16=D800",
            "PortUtf16=AAAA0000",
        ] {
            let bytes = format!("[Midi]\n{fields}\n");
            let doc = ProfileDocument::parse(bytes.as_bytes()).unwrap();
            let original = doc.serialize();
            assert!(doc.prepare_for_save(true).is_err(), "{fields}");
            assert_eq!(original, doc.serialize());
            assert!(load(fields).is_err(), "{fields}");
            assert!(
                ProfileDocument::profile(&[], Some(bytes.as_bytes())).is_err(),
                "{fields}"
            );
        }
    }

    #[test]
    fn old_control_fields_do_not_activate_after_unrelated_binding_changes() {
        let body = "ControlK58=2053\nK4=0x181\nK44=0\nQwertyLayers=1\nShiftK4=2049";
        let doc = load(body).unwrap();
        assert_eq!(doc.get("Midi", "ControlK58"), None);
        assert_eq!(doc.get("Midi", "ControlK44"), Some("2054"));
        let empty = load("ControlBindings=1\nK4=61\nQwertyLayers=1\nShiftK4=62").unwrap();
        assert!(empty.get("Midi", "ControlK44").is_none());
        let mut bare = load("K4=61\nControlK58=2053").unwrap();
        bare.set("Midi", "ControlBindings", 1);
        bare.set("Midi", "ControlK44", 2051);
        assert!(
            ProfileDocument::profile(&bare.bundle().unwrap(), None)
                .unwrap()
                .get("Midi", "ControlK58")
                .is_none()
        );
    }
}
