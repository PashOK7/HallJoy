//! Describe only mapped controls for the ordinary support report. No
//! conversion back to input is performed. Keep the mapping hot path and the
//! report on the same wheel, per-action curve and XUSB rules.
use super::*;
use std::fmt::Write;

impl Frame {
    pub fn xusb_buttons(&self) -> u16 {
        crate::vigem_delivery::xusb_buttons(self.buttons)
    }
}

impl GamepadProfile {
    fn key_curve(&self, key: usize, pad: usize, action: usize) -> Option<&KeyCurve> {
        self.overrides.get(&(pad, action, key)).or_else(|| {
            self.keys
                .binary_search_by_key(&key, |pair| pair.0)
                .ok()
                .map(|i| &self.keys[i].1)
        })
    }

    /// Build fixed labels on the settings owner, before the mixer lock.
    pub fn trace_bindings(&self) -> String {
        let first = self.pads.first();
        let invert = self.global_curve.invert;
        let mut text = format!(
            "trace.bindings pads={} global_invert={invert} snappy={} last_key={}",
            self.pads.len(),
            first.map_or(0, |p| p.snappy_joystick),
            first.map_or(0, |p| p.last_key_priority)
        );
        for (pad, config) in self.pads.iter().enumerate() {
            write!(text, " | p={pad}").unwrap();
            let append = |out: &mut String, action, encoded: u16| {
                let key = usize::from(crate::side_hid(encoded));
                let curve = self.key_curve(key, pad, action);
                write!(out, "{key:x}").unwrap();
                if curve.is_some_and(|c| c.wire.invert != 0) {
                    out.push('!');
                }
                if curve.is_some_and(|c| c.custom) {
                    out.push('*');
                }
                if encoded & crate::COMPOUND_KEY != 0 {
                    out.push('~');
                }
            };
            for (action, side) in config.sides.iter().enumerate() {
                text.push_str(
                    [
                        " lx=", "/", " ly=", "/", " rx=", "/", " ry=", "/", " lt=", " rt=",
                    ][action],
                );
                let mut first = true;
                for &key in side.iter().filter(|&&key| crate::side_hid(key) != 0) {
                    if !first {
                        text.push('+');
                    }
                    append(&mut text, action, key);
                    first = false;
                }
                if first {
                    text.push('-');
                }
            }
            for (button, mask) in config.button_masks.iter().enumerate() {
                let mut first = true;
                for (chunk, mut bits) in mask.iter().copied().enumerate() {
                    while bits != 0 {
                        if text.len() >= 2048 {
                            text.push_str(" truncated=1");
                            return text;
                        }
                        let key = chunk * 64 + bits.trailing_zeros() as usize;
                        bits &= bits - 1;
                        if key == 0 || key >= KEY_COUNT {
                            continue;
                        }
                        if first {
                            write!(text, " {}=", BUTTONS[button]).unwrap();
                        } else {
                            text.push(',');
                        }
                        append(&mut text, SIDE_COUNT + button, key as u16);
                        first = false;
                    }
                }
            }
        }
        text
    }

    /// Off the mapping path and rate limited by the caller. Analog bindings
    /// include zero. Buttons contribute only while pressed or past zero.
    pub fn trace_values(
        &self,
        pad: usize,
        depths: Option<&Depths>,
        mouse: Option<&MouseValues>,
        mut emit: impl FnMut(u16, usize, f32, f32) -> bool,
    ) {
        let Some(config) = self.pads.get(pad) else {
            return;
        };
        let mut record = |key: usize, action: usize| {
            if key == 0 || key >= KEY_COUNT {
                return true;
            }
            let (raw, filtered) = if let Some(value) =
                mouse_value(self.paired_wheel[pad], key, action, mouse)
            {
                (value, value)
            } else if let Some(raw) = depths.map(|values| values[key]).filter(|v| v.is_finite()) {
                let value = self
                    .key_curve(key, pad, action)
                    .map_or(0., |curve| curve.apply(raw));
                (raw, value)
            } else {
                (0., 0.)
            };
            if action >= SIDE_COUNT && raw <= 0. && filtered <= 0. {
                return true;
            }
            emit(key as u16, action, raw, filtered)
        };
        for (action, side) in config.sides.iter().enumerate() {
            for &encoded in side {
                if !record(usize::from(crate::side_hid(encoded)), action) {
                    return;
                }
            }
        }
        for (button, mask) in config.button_masks.iter().enumerate() {
            for (chunk, mut bits) in mask.iter().copied().enumerate() {
                while bits != 0 {
                    let key = chunk * 64 + bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    if !record(key, SIDE_COUNT + button) {
                        return;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_bound_keys_profile_flags_and_exact_outputs() {
        let mut p=GamepadProfile::from_ini(b"[Main]\nVirtualGamepads=1\n[Input]\nDeadzoneLow=0\nDeadzoneHigh=1000\nCp1X=0\nCp1Y=0\nCp2X=1000\nCp2Y=1000\n[Pad1_Axes]\nLX_Plus=7\n[Pad1_Buttons]\nA=4\nB=11\n[KeyDeadzone]\n7_Use=1\n7_Inv=1\n",None).unwrap();
        let text = p.trace_bindings();
        assert!(text.contains("lx=-/7!*"), "{text}");
        assert!(text.contains(" A=4 B=b"));
        let mut depths = [0.; KEY_COUNT];
        depths[4] = 1.;
        depths[7] = 0.24283;
        depths[9] = 1.;
        let before = p.frames(Some(&depths));
        let mut values = Vec::new();
        p.trace_values(0, Some(&depths), None, |k, a, r, v| {
            values.push((k, a, r, v));
            true
        });
        assert_eq!(values.len(), 2);
        assert_eq!(values[0].0, 7);
        assert_eq!(values[0].2, 0.24283);
        assert_eq!(values[1].0, 4);
        assert_eq!(before[0].xusb_buttons(), 0x1000);
        assert!((values[0].3 * 32767. - f32::from(before[0].axes[0])).abs() < 1.);
        assert_eq!(before, p.frames(Some(&depths)));
    }
}
