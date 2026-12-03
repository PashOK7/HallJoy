const FN: u16 = 0x409;

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mhub_hid(kind: u8, modifier: u8, key: u8, extended: bool) -> u16 {
    if extended && (kind, modifier, key) == (0xf0, 0xff, 1) {
        return FN;
    }
    if kind != 0x10 {
        return 0;
    }
    if modifier != 0 {
        return if key == 0 && modifier.is_power_of_two() {
            0xe0 + modifier.trailing_zeros() as u16
        } else {
            0
        };
    }
    let high = if extended { 0xa4 } else { 0x73 };
    if (4..=high).contains(&key) {
        key.into()
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mhub_fields(report: &[u8; 64], output: &mut [u16; 2]) {
    *output = [
        u16::from_be_bytes([report[6], report[7]]),
        u16::from_be_bytes([report[14], report[15]]),
    ];
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mhub_milli(raw: u32, maximum: u32) -> u16 {
    if maximum == 0 {
        return 0;
    }
    let raw = u64::from(raw);
    let maximum = u64::from(maximum);
    ((raw * 1000 + maximum / 2) / maximum) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_legacy_and_gt75_descriptors() {
        for bit in 0..8 {
            assert_eq!(halljoy_mhub_hid(0x10, 1 << bit, 0, false), 0xe0 + bit);
        }
        assert_eq!(halljoy_mhub_hid(0x10, 1, 4, false), 0);
        assert_eq!(halljoy_mhub_hid(0x10, 3, 0, true), 0);
        assert_eq!(halljoy_mhub_hid(0x10, 0, 0x80, false), 0);
        assert_eq!(halljoy_mhub_hid(0x10, 0, 0x80, true), 0x80);
        assert_eq!(halljoy_mhub_hid(0xf0, 0xff, 1, true), FN);
    }

    #[test]
    fn decodes_big_endian_sample_and_release() {
        let mut report = [0; 64];
        report[6..8].copy_from_slice(&171u16.to_be_bytes());
        report[14..16].copy_from_slice(&341u16.to_be_bytes());
        let mut fields = [0; 2];
        halljoy_mhub_fields(&report, &mut fields);
        assert_eq!(fields, [171, 341]);
        assert_eq!(halljoy_mhub_milli(fields[0].into(), fields[1].into()), 501);
        assert_eq!(halljoy_mhub_milli(0, fields[1].into()), 0);
    }
}
