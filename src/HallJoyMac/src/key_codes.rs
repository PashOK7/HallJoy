//! macOS hardware key codes, indexed by USB keyboard usage. No text
//! translation, keyboard-layout API, or system-wide key-state scan.
const NONE: u8 = 255;
const fn codes() -> [u8; 232] {
    let mut keys = [NONE; 232];
    let letters = [
        0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16,
        6,
    ];
    let numbers = [18, 19, 20, 21, 23, 22, 26, 28, 25, 29];
    let typing = [
        36, 53, 51, 48, 49, 27, 24, 33, 30, 42, NONE, 41, 39, 50, 43, 47, 44, 57,
    ];
    let function = [
        122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90,
    ];
    let nav = [114, 115, 116, 117, 119, 121, 124, 123, 125, 126];
    let keypad = [
        71, 75, 67, 78, 69, 76, 83, 84, 85, 86, 87, 88, 89, 91, 92, 82, 65,
    ];
    let mods = [59, 56, 58, 55, 62, 60, 61, 54];
    let mut i = 0;
    while i < letters.len() {
        keys[4 + i] = letters[i];
        i += 1;
    }
    i = 0;
    while i < numbers.len() {
        keys[30 + i] = numbers[i];
        i += 1;
    }
    i = 0;
    while i < typing.len() {
        keys[40 + i] = typing[i];
        i += 1;
    }
    i = 0;
    while i < function.len() {
        keys[if i < 12 { 58 + i } else { 104 + i - 12 }] = function[i];
        i += 1;
    }
    i = 0;
    while i < nav.len() {
        keys[73 + i] = nav[i];
        i += 1;
    }
    i = 0;
    while i < keypad.len() {
        keys[83 + i] = keypad[i];
        i += 1;
    }
    i = 0;
    while i < mods.len() {
        keys[224 + i] = mods[i];
        i += 1;
    }
    keys[100] = 10; // ISO key beside left Shift
    keys[103] = 81;
    keys[135] = 94; // JIS underscore
    keys[137] = 93; // JIS yen
    keys[133] = 95; // JIS keypad comma
    keys
}
const KEYS: [u8; 232] = codes();
const fn inverse() -> [u8; 128] {
    let mut ret = [0; 128];
    let mut i = 0;
    while i < KEYS.len() {
        let v = KEYS[i] as usize;
        if v < ret.len() {
            ret[v] = i as u8;
        }
        i += 1;
    }
    ret
}
const HID: [u8; 128] = inverse();
pub(crate) fn hid(code: i64) -> Option<usize> {
    let key = *HID.get(usize::try_from(code).ok()?)?;
    (key != 0).then_some(usize::from(key))
}
pub(crate) fn carbon(packed: u32) -> Option<(u32, u32)> {
    let code = *KEYS.get((packed & 255) as usize)?;
    if code == NONE {
        return None;
    }
    let mut flags = 0;
    for (src, dest) in [(1, 0x800), (2, 0x1000), (4, 0x200), (8, 0x100)] {
        if packed & (src << 8) != 0 {
            flags |= dest;
        }
    }
    Some((u32::from(code), flags))
}

// Require the same hardware timestamp. Quartz uses nanoseconds, IOKit uses
// Mach timebase ticks. Only allow the rounding of one nanosecond.
pub(crate) fn same_sample(ns: u64, ticks: u64, numer: u32, denom: u32) -> bool {
    if ns == 0 || ticks == 0 || numer == 0 || denom == 0 {
        return false;
    }
    let nanos = u128::from(ticks) * u128::from(numer) / u128::from(denom);
    nanos.abs_diff(u128::from(ns)) <= 1
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcut_codes_and_quartz_are_inverse() {
        for (i, &code) in KEYS.iter().enumerate() {
            if code != NONE {
                assert_eq!(hid(i64::from(code)), Some(i));
            }
        }
        assert_eq!(carbon(0x0204), Some((0, 4096)));
        assert_eq!(carbon(0x0941), Some((100, 0x900)));
        assert_eq!(hid(123), Some(80));
        assert_eq!(hid(-1), None);
        assert_eq!(hid(128), None);
        assert_eq!(carbon(255), None);
    }
    #[test]
    fn only_a_matching_physical_report_can_claim_an_event() {
        assert!(same_sample(1_000_000_000, 24_000_000, 125, 3));
        assert!(same_sample(1_000_000_001, 24_000_000, 125, 3));
        assert!(same_sample(10, 10, 1, 1));
        assert!(!same_sample(0, 0, 1, 1));
        assert!(!same_sample(1_000_040_000, 24_000_000, 125, 3));
        assert!(!same_sample(1, u64::MAX, u32::MAX, 0));
    }
}
