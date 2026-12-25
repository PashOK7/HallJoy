use crate::KEY_COUNT;

#[repr(C)]
pub struct PressRoutes {
    routes: [u8; KEY_COUNT],
    held: u32,
}

impl Default for PressRoutes {
    fn default() -> Self { Self { routes:[0;KEY_COUNT], held:0 } }
}
impl PressRoutes {
    pub fn idle(&self) -> bool { self.held == 0 }
    pub fn filter(&mut self, hid: usize, down: bool, block: bool) -> bool {
        if hid == 0 || hid >= self.routes.len() {
            return false;
        }
        let route = &mut self.routes[hid];
        if down && *route == 0 {
            *route = if block { 2 } else { 1 };
            self.held += 1;
        }
        let swallow = *route == 2;
        if !down && *route != 0 {
            *route = 0;
            self.held -= 1;
        }
        swallow
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_block_filter_v1(
    state: &mut PressRoutes,
    hid: u32,
    down: bool,
    block: bool,
) -> bool {
    state.filter(hid as usize, down, block)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_block_should_block_v1(
    paused: bool,
    enabled: bool,
    own_foreground: bool,
    rescue: bool,
    reserved: bool,
    bound: bool,
) -> bool {
    !paused && enabled && !own_foreground && !rescue && !reserved && bound
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_raw_contains_payload_v1(
    copied: usize,
    declared: usize,
    offset: usize,
    payload: usize,
) -> bool {
    declared <= copied
        && offset
            .checked_add(payload)
            .is_some_and(|end| end <= declared)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_keyboard_synthetic_shift_v1(scan: u32, extended: bool) -> bool {
    extended && matches!(scan & 255, 0x2a | 0x36)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_keyboard_scan_hid_v1(scan: u32, extended: bool, vk: u32) -> u16 {
    // Win32 virtual-key overrides for Pause and F13..F24.
    match vk {
        0x13 => return 72,
        0x7c..=0x87 => return (104 + vk - 0x7c) as u16,
        _ => {}
    }
    match scan & 255 {
        0x01 => 41, // Esc
        0x02 => 30, // 1
        0x03 => 31, // 2
        0x04 => 32, // 3
        0x05 => 33, // 4
        0x06 => 34, // 5
        0x07 => 35, // 6
        0x08 => 36, // 7
        0x09 => 37, // 8
        0x0a => 38, // 9
        0x0b => 39, // 0
        0x0c => 45, // -
        0x0d => 46, // =
        0x0e => 42, // Backspace
        0x0f => 43, // Tab
        0x10 => 20, // Q
        0x11 => 26, // W
        0x12 => 8,  // E
        0x13 => 21, // R
        0x14 => 23, // T
        0x15 => 28, // Y
        0x16 => 24, // U
        0x17 => 12, // I
        0x18 => 18, // O
        0x19 => 19, // P
        0x1a => 47, // [
        0x1b => 48, // ]
        0x1c => {
            if extended {
                88
            } else {
                40
            }
        } // Enter / Numpad Enter
        0x1d => {
            if extended {
                228
            } else {
                224
            }
        } // RCtrl / LCtrl
        0x1e => 4,  // A
        0x1f => 22, // S
        0x20 => 7,  // D
        0x21 => 9,  // F
        0x22 => 10, // G
        0x23 => 11, // H
        0x24 => 13, // J
        0x25 => 14, // K
        0x26 => 15, // L
        0x27 => 51, // ;
        0x28 => 52, // '
        0x29 => 53, // `
        0x2a => 225, // LShift
        0x2b => 49, // Backslash
        0x2c => 29, // Z
        0x2d => 27, // X
        0x2e => 6,  // C
        0x2f => 25, // V
        0x30 => 5,  // B
        0x31 => 17, // N
        0x32 => 16, // M
        0x33 => 54, // ,
        0x34 => 55, // .
        0x35 => {
            if extended {
                84
            } else {
                56
            }
        } // Numpad / or /
        0x36 => 229, // RShift
        0x37 => {
            if extended {
                70
            } else {
                85
            }
        } // PrintScreen / Numpad *
        0x38 => {
            if extended {
                230
            } else {
                226
            }
        } // RAlt / LAlt
        0x39 => 44, // Space
        0x3a => 57, // CapsLock
        0x3b => 58, // F1
        0x3c => 59, // F2
        0x3d => 60, // F3
        0x3e => 61, // F4
        0x3f => 62, // F5
        0x40 => 63, // F6
        0x41 => 64, // F7
        0x42 => 65, // F8
        0x43 => 66, // F9
        0x44 => 67, // F10
        0x45 => 83, // NumLock
        0x46 => 71, // ScrollLock
        0x47 => {
            if extended {
                74
            } else {
                95
            }
        } // Home / Numpad 7
        0x48 => {
            if extended {
                82
            } else {
                96
            }
        } // Up / Numpad 8
        0x49 => {
            if extended {
                75
            } else {
                97
            }
        } // PgUp / Numpad 9
        0x4a => 86, // Numpad -
        0x4b => {
            if extended {
                80
            } else {
                92
            }
        } // Left / Numpad 4
        0x4c => 93, // Numpad 5
        0x4d => {
            if extended {
                79
            } else {
                94
            }
        } // Right / Numpad 6
        0x4e => 87, // Numpad +
        0x4f => {
            if extended {
                77
            } else {
                89
            }
        } // End / Numpad 1
        0x50 => {
            if extended {
                81
            } else {
                90
            }
        } // Down / Numpad 2
        0x51 => {
            if extended {
                78
            } else {
                91
            }
        } // PgDn / Numpad 3
        0x52 => {
            if extended {
                73
            } else {
                98
            }
        } // Insert / Numpad 0
        0x53 => {
            if extended {
                76
            } else {
                99
            }
        } // Delete / Numpad .
        0x56 => 100, // ISO extra key (non-US backslash)
        0x57 => 68, // F11
        0x58 => 69, // F12
        0x5b => 227, // LWin
        0x5c => 231, // RWin
        0x5d => 101, // Menu/App
        _ => fallback_virtual_key(vk, extended),
    }
}

fn fallback_virtual_key(vk: u32, extended: bool) -> u16 {
    match vk {
        0x41..=0x5a => (vk - 0x41 + 4) as u16, // A..Z
        0x31..=0x39 => (vk - 0x31 + 30) as u16,
        0x30 => 39,
        0x20 => 44, // Space
        0x09 => 43, // Tab
        0x0d => {
            if extended {
                88
            } else {
                40
            }
        }
        0x08 => 42, // Backspace
        0x1b => 41, // Escape
        0x25 => 80, // Left
        0x26 => 82, // Up
        0x27 => 79, // Right
        0x28 => 81, // Down
        0x24 => 74, // Home
        0x23 => 77, // End
        0x21 => 75, // Page Up
        0x22 => 78, // Page Down
        0x2d => 73, // Insert
        0x2e => 76, // Delete
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_keeps_the_down_route_when_policy_changes() {
        let mut routes = PressRoutes {
            routes: [0; KEY_COUNT],
            held: 0,
        };
        assert!(!routes.filter(26, true, false));
        assert!(routes.filter(22, true, true));
        assert!(!routes.filter(26, true, true));
        assert!(!routes.filter(26, false, true));
        assert!(routes.filter(22, false, false));
        assert_eq!(routes.held, 0);
    }

    #[test]
    fn raw_packet_requires_the_declared_and_received_payload() {
        assert!(halljoy_raw_contains_payload_v1(40, 40, 24, 16));
        assert!(!halljoy_raw_contains_payload_v1(39, 40, 24, 16));
        assert!(!halljoy_raw_contains_payload_v1(40, 39, 24, 16));
        assert!(!halljoy_raw_contains_payload_v1(
            usize::MAX,
            usize::MAX,
            usize::MAX,
            1
        ));
    }
}
