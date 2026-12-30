//! Compile only profiles that the K4 can represent without dropping bindings.
use super::GamepadProfile;
use crate::keychron_depth::{
    SLOTS,
    onboard::{
        CAP_KEEP_ALT_TAB, MAX,
        wire::{Mapping, Profile},
    },
};

impl GamepadProfile {
    pub fn k4_profile(
        &self,
        slots: &[u16; SLOTS],
        caps: u8,
        keep_alt_tab: bool,
    ) -> Result<Vec<u8>, &'static str> {
        let [pad] = self.pads.as_slice() else {
            return Err("K4 onboard mode requires one enabled gamepad");
        };
        if self.mouse_stick().is_some() || self.has_mouse_bindings() {
            return Err("K4 onboard mode cannot map the mouse");
        }
        if !self.button_ranges.is_empty() {
            return Err("K4 HE: button ranges require software mode");
        }
        let slot = |hid: u16| -> Result<u8, &'static str> {
            if hid == 0 {
                return Ok(255);
            }
            slots
                .iter()
                .position(|&id| id == hid)
                .map(|i| i as u8)
                .ok_or("K4 profile contains a key outside the physical layout")
        };
        let mut m = Mapping {
            sides: [[255; 8]; 8],
            triggers: [255; 2],
            flags: pad.snappy_joystick
                | (pad.last_key_priority << 1)
                | (u8::from(self.block_keys) << 2)
                | (u8::from(self.block_keys && keep_alt_tab && caps & CAP_KEEP_ALT_TAB != 0) << 3),
            sensitivity: pad.sensitivity,
            buttons: [0; SLOTS],
            thresholds: [0; SLOTS],
        };
        for (index, encoded) in pad.sides.iter().enumerate() {
            if encoded.iter().filter(|&&key| key & crate::COMPOUND_KEY != 0).count() > 1 {
                return Err("K4 onboard mode cannot average compound groups");
            }
            let side = encoded.map(crate::side_hid);
            if index < 8 {
                for (dst, &key) in m.sides[index].iter_mut().zip(&side) {
                    *dst = slot(key)?
                }
            } else {
                if side[1..].iter().any(|&v| v != 0) {
                    return Err("K4 onboard mode supports one key per trigger");
                }
                m.triggers[index - 8] = slot(side[0])?;
            }
        }
        for (button, mask) in pad.button_masks.iter().enumerate() {
            for (index, &bits) in mask.iter().enumerate() {
                let mut rest = bits;
                while rest != 0 {
                    let key = index * 64 + rest.trailing_zeros() as usize;
                    let i = slot(key as u16)? as usize;
                    if i >= SLOTS {
                        return Err("Invalid K4 button key");
                    }
                    m.buttons[i] |= 1 << button;
                    rest &= rest - 1;
                }
            }
        }
        let mut curves = [self.global_curve; SLOTS];
        let mut dictionary = Vec::new();
        let mut records = Vec::new();
        for (i, &hid) in slots.iter().enumerate() {
            let key = hid as usize;
            if key >= self.thresholds.len() {
                return Err("Invalid K4 physical layout");
            }
            m.thresholds[i] = (self.thresholds[key] * 1000.).round() as u16;
            if hid == 0 {
                continue;
            }
            if let Ok(index) = self.keys.binary_search_by_key(&key, |pair| pair.0) {
                curves[i] = self.keys[index].1.wire
            }
            if self.overrides.is_empty() {
                continue;
            }
            for action in 0..25 {
                let bound = match action {
                    0..=7 => m.sides[action].contains(&(i as u8)),
                    8..=9 => m.triggers[action - 8] == i as u8,
                    _ => m.buttons[i] & (1 << (action - 10)) != 0,
                };
                if !bound {
                    continue;
                }
                let Some(curve) = self.overrides.get(&(0, action, key)) else {
                    continue;
                };
                let bytes = curve.wire.bytes();
                if bytes == curves[i].bytes() {
                    continue;
                }
                let pos = dictionary
                    .iter()
                    .position(|v| *v == bytes)
                    .unwrap_or_else(|| {
                        dictionary.push(bytes);
                        dictionary.len() - 1
                    });
                if 4 + dictionary.len() * 42 + records.len() + 3 > 3072 {
                    return Err("K4 binding curve capacity exceeded");
                }
                records.extend_from_slice(&[i as u8, action as u8, pos as u8]);
            }
        }
        let mut overrides = [0; 3072];
        overrides[..2].copy_from_slice(&(dictionary.len() as u16).to_le_bytes());
        overrides[2..4].copy_from_slice(&((records.len() / 3) as u16).to_le_bytes());
        let mut end = 4;
        for entry in dictionary {
            overrides[end..end + 42].copy_from_slice(&entry);
            end += 42
        }
        overrides[end..end + records.len()].copy_from_slice(&records);
        let profile = Profile {
            mapping: m,
            curves,
            overrides,
        };
        let mut wire = [0; MAX];
        let len = profile
            .encode(&mut wire)
            .ok_or("K4 onboard profile rejected")?;
        Ok(wire[..len].to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn smallest_compatible_wire_and_no_silent_drops() {
        let mut slots = [0; SLOTS];
        slots[5] = 4;
        slots[6] = 5;
        let encode = |text: &str, caps| {
            GamepadProfile::from_ini(text.as_bytes(), None)
                .unwrap()
                .k4_profile(&slots, caps, true)
        };
        let base = "[Input]\nBlockBoundKeys=1\n[Pad1_Axes]\nLX_Minus=4\n";
        let v1 = encode(base, 0).unwrap();
        assert_eq!(v1.len(), 5044);
        assert_eq!((v1[6], v1[12], v1[13]), (4, 5, 255));
        let v2 = encode(&format!("{base}LX_Minus2=5"), 32).unwrap();
        assert_eq!((v2.len(), v2[6], v2[5040]), (5100, 12, 6));
        assert_eq!(encode("[Input]\nButtonReleaseThreshold=700\n[Pad1_Buttons]\nA=4", 0),
            Err("K4 HE: button ranges require software mode"));
        assert_eq!(encode("[RapidTrigger]\nGlobal=1\n[Pad1_Buttons]\nA=4", 0),
            Err("K4 HE: button ranges require software mode"));
        let v3 = encode("[Input]\nButtonPressThreshold=375\n[Pad1_Buttons]\nA=4", 0).unwrap();
        assert_eq!(v3.len(), 5328);
        assert_eq!(&v3[5106..5108], &375u16.to_le_bytes());
        let v4 = encode("[Pad1_Axes]\nLX_Minus=4\nLY_Plus=4\n[KeyDeadzone]\n4_Use=1\n4_Inv=1\n4_H=1000\n4_SeparateBindings=1\n[BindingCurves]\n4_0_3=0,1,0,1000,0,1000,0,0,1000,1000,1000,1000\n4_0_0=0,1,0,1000,0,1000,0,0,1000,1000,1000,1000", 0).unwrap();
        assert_eq!(v4.len(), 8400);
        assert_eq!(&v4[5324..5328], &[1,0,2,0]);
        assert_eq!(&v4[5370..5376], &[5,0,0,5,3,0]);
        assert!(encode("[Pad1_Axes]\nLX_Plus=8", 0).is_err());
        assert!(encode("[Pad1_Triggers]\nLT=4\nLT2=5", 0).is_err());
        assert!(encode("[Main]\nVirtualGamepads=2", 0).is_err());
    }
}
