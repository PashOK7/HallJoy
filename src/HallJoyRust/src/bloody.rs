//! Bloody MS98 Plus. Magnetic Axis Esports Assistant 1.0.1.2 selects
//! BA49/MI_01, strips a possible Windows report zero and interprets A0
//! before updating its travel display. Only the passive reader owns this ID.
pub const USB: (u16, u16) = (0x1956, 0xba49);
pub const PRESET: &str = "Bloody MS98 Plus ANSI";

// Input length excludes the Windows report-zero byte. The vendor checks
// MI_01 and the data size, not the top-level vendor page. A keyboard/mouse
// application collection cannot supply samples. No output handle is needed.
#[cfg(feature = "portable-hid-catalog")]
pub(super) fn collection(usage: u32, bytes: usize) -> bool {
    (usage == 0x0001_0000 || usage >> 16 >= 0xff00) && bytes == 64
}

pub(super) fn code(record: &[u8]) -> u16 {
    // The configuration UI calls Print Screen C0 ("Bloody") and Fn FF.
    // Bind these to HallJoy's ordinary Print Screen and physical Fn keys.
    match (record[1], record[2], record[3]) {
        (0x10, 0, 0xc0) => 0x46,
        (0x10, 0, key) => u16::from(key),
        (0x10, mask, _) if mask.is_power_of_two() => 0xe0 + mask.trailing_zeros() as u16,
        (0xf0, 0xff, _) => 0x409,
        _ => 0,
    }
}

// Build the accepted set once from the same physical positions as the UI.
// Several navigation and keypad keys share configurator key_index values.
// Never use those indices as travel identities.
pub(super) fn maps(key: u16) -> bool {
    const PRESENT: [bool; 0x40a] = {
        let mut present = [false; 0x40a];
        let mut i = 0;
        while i < KEYS.len() {
            let code = KEYS[i].0 as usize;
            assert!(code != 0 && !present[code]);
            present[code] = true;
            i += 1;
        }
        present
    };
    PRESENT.get(usize::from(key)).copied().unwrap_or(false)
}

// 99 positions including the logo key and Fn, in row order.
// Rectangles use HallJoy's 46 unit pitch and retain the compact numpad.
pub const KEYS: [(u16, &str, [i32; 4]); 99] = [
    (0x29, "Esc", [0, 0, 42, 42]),
    (0x3a, "F1", [73, 0, 42, 42]),
    (0x3b, "F2", [119, 0, 42, 42]),
    (0x3c, "F3", [165, 0, 42, 42]),
    (0x3d, "F4", [211, 0, 42, 42]),
    (0x3e, "F5", [266, 0, 42, 42]),
    (0x3f, "F6", [312, 0, 42, 42]),
    (0x40, "F7", [358, 0, 42, 42]),
    (0x41, "F8", [404, 0, 42, 42]),
    (0x42, "F9", [460, 0, 42, 42]),
    (0x43, "F10", [506, 0, 42, 42]),
    (0x44, "F11", [552, 0, 42, 42]),
    (0x45, "F12", [598, 0, 42, 42]),
    (0x46, "Bloody", [644, 0, 42, 42]),
    (0x4c, "Del", [702, 0, 42, 42]),
    (0x49, "Ins", [749, 0, 42, 42]),
    (0x4b, "PgUp", [795, 0, 42, 42]),
    (0x4e, "PgDn", [841, 0, 42, 42]),
    (0x35, "`", [0, 50, 42, 42]),
    (0x1e, "1", [46, 50, 42, 42]),
    (0x1f, "2", [92, 50, 42, 42]),
    (0x20, "3", [138, 50, 42, 42]),
    (0x21, "4", [184, 50, 42, 42]),
    (0x22, "5", [230, 50, 42, 42]),
    (0x23, "6", [276, 50, 42, 42]),
    (0x24, "7", [322, 50, 42, 42]),
    (0x25, "8", [368, 50, 42, 42]),
    (0x26, "9", [414, 50, 42, 42]),
    (0x27, "0", [460, 50, 42, 42]),
    (0x2d, "-", [506, 50, 42, 42]),
    (0x2e, "=", [552, 50, 42, 42]),
    (0x2a, "Back", [598, 50, 88, 42]),
    (0x53, "Num", [703, 50, 42, 42]),
    (0x54, "/", [749, 50, 42, 42]),
    (0x55, "*", [795, 50, 42, 42]),
    (0x56, "-", [841, 50, 42, 42]),
    (0x2b, "Tab", [0, 96, 64, 42]),
    (0x14, "Q", [68, 96, 42, 42]),
    (0x1a, "W", [114, 96, 42, 42]),
    (0x08, "E", [160, 96, 42, 42]),
    (0x15, "R", [206, 96, 42, 42]),
    (0x17, "T", [252, 96, 42, 42]),
    (0x1c, "Y", [298, 96, 42, 42]),
    (0x18, "U", [344, 96, 42, 42]),
    (0x0c, "I", [390, 96, 42, 42]),
    (0x12, "O", [436, 96, 42, 42]),
    (0x13, "P", [482, 96, 42, 42]),
    (0x2f, "[", [528, 96, 42, 42]),
    (0x30, "]", [574, 96, 42, 42]),
    (0x31, "\\", [620, 96, 67, 42]),
    (0x5f, "7", [704, 96, 42, 42]),
    (0x60, "8", [750, 96, 42, 42]),
    (0x61, "9", [796, 96, 42, 42]),
    (0x57, "+", [842, 96, 42, 88]),
    (0x39, "Caps", [0, 142, 81, 42]),
    (0x04, "A", [85, 142, 42, 42]),
    (0x16, "S", [131, 142, 42, 42]),
    (0x07, "D", [177, 142, 42, 42]),
    (0x09, "F", [223, 142, 42, 42]),
    (0x0a, "G", [269, 142, 42, 42]),
    (0x0b, "H", [315, 142, 42, 42]),
    (0x0d, "J", [361, 142, 42, 42]),
    (0x0e, "K", [407, 142, 42, 42]),
    (0x0f, "L", [453, 142, 42, 42]),
    (0x33, ";", [499, 142, 42, 42]),
    (0x34, "'", [545, 142, 42, 42]),
    (0x28, "Enter", [591, 142, 95, 42]),
    (0x5c, "4", [704, 142, 42, 42]),
    (0x5d, "5", [750, 142, 42, 42]),
    (0x5e, "6", [796, 142, 42, 42]),
    (0xe1, "Shift", [0, 188, 99, 42]),
    (0x1d, "Z", [102, 188, 42, 42]),
    (0x1b, "X", [148, 188, 42, 42]),
    (0x06, "C", [194, 188, 42, 42]),
    (0x19, "V", [240, 188, 42, 42]),
    (0x05, "B", [286, 188, 42, 42]),
    (0x11, "N", [332, 188, 42, 42]),
    (0x10, "M", [378, 188, 42, 42]),
    (0x36, ",", [424, 188, 42, 42]),
    (0x37, ".", [470, 188, 42, 42]),
    (0x38, "/", [516, 188, 42, 42]),
    (0xe5, "Shift", [562, 188, 80, 42]),
    (0x52, "Up", [647, 188, 42, 42]),
    (0x59, "1", [705, 188, 42, 42]),
    (0x5a, "2", [751, 188, 42, 42]),
    (0x5b, "3", [797, 188, 42, 42]),
    (0x58, "NEnt", [843, 188, 42, 88]),
    (0xe0, "Ctrl", [0, 234, 53, 42]),
    (0xe3, "Win", [56, 234, 53, 42]),
    (0xe2, "Alt", [113, 234, 53, 42]),
    (0x2c, "Space", [169, 234, 291, 42]),
    (0xe6, "Alt", [463, 234, 42, 42]),
    (0x409, "Fn", [509, 234, 42, 42]),
    (0xe4, "Ctrl", [555, 234, 42, 42]),
    (0x50, "Left", [601, 234, 42, 42]),
    (0x51, "Down", [647, 234, 42, 42]),
    (0x4f, "Right", [693, 234, 42, 42]),
    (0x62, "0", [752, 234, 42, 42]),
    (0x63, ".", [798, 234, 42, 42]),
];
