//! Translate the digital half of a configured command to the same HID identity
//! used by the analog reader. Preserve the extended bit for right modifiers,
//! numpad Enter and the dedicated navigation cluster.
use crate::os::raw;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_VSC_EX, MapVirtualKeyW};

pub(super) fn hid(scan: u32, extended: bool, vk: u32) -> Option<u16> {
    if scan != 0 { return raw::hid(scan, extended, vk); }
    // Remote desktop / accessibility events can lack a hardware scan code.
    // Keep an explicit side when the producer supplied one.
    match vk {
        0xA0 => Some(225),
        0xA1 => Some(229),
        0xA2 => Some(224),
        0xA3 => Some(228),
        0xA4 => Some(226),
        0xA5 => Some(230),
        0x5B => Some(227),
        0x5C => Some(231),
        0x60 => Some(98),
        0x61..=0x69 => Some((vk - 0x61 + 89) as u16),
        0x0D | 0x21..=0x28 | 0x2D | 0x2E => raw::hid(0, extended, vk),
        _ => {
            let code = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_VSC_EX) };
            raw::hid(code & 255, extended || code >> 8 == 0xe0, vk)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use halljoy_mapping::settings_pages::shortcut_code;
    #[test]
    fn native_keys_keep_legacy_modifier_encoding() {
        assert_eq!(shortcut_code("Ctrl+Alt+F9"), Some((3 << 8) | 66));
        assert_eq!(shortcut_code("Shift+Win+K"), Some((12 << 8) | 14));
        assert_eq!(shortcut_code("Ctrl+ArrowDown"), Some((2 << 8) | 81));
        assert_eq!(shortcut_code("Ctrl+Ctrl+0"), None);
    }
    #[test]
    fn sides_and_numpad_do_not_collapse_on_scanless_events() {
        for (vk, key) in [(0xa2,224), (0xa3,228), (0xa1,229), (0x26,82), (0x68,96)] {
            assert_eq!(hid(0, false, vk), Some(key));
        }
        assert_eq!(hid(0x1c, true, 13), Some(88));
        assert_eq!(hid(0x48, false, 0x68), Some(96));
        assert_eq!(hid(0x48, true, 0x26), Some(82));
    }
}
