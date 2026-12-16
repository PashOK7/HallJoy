//! Colors of the original HallJoy desktop theme.

pub const WINDOW: [u8; 3] = [18; 3];
pub const PANEL: [u8; 3] = [26; 3];
pub const CONTROL: [u8; 3] = [34; 3];
pub const TEXT: [u8; 3] = [235; 3];
pub const MUTED: [u8; 3] = [160; 3];
pub const BORDER: [u8; 3] = [70; 3];
pub const ACCENT: [u8; 3] = [80, 160, 255];

pub const fn colorref([red, green, blue]: [u8; 3]) -> u32 {
    red as u32 | ((green as u32) << 8) | ((blue as u32) << 16)
}

#[repr(C)]
pub struct Palette {
    window: u32,
    panel: u32,
    control: u32,
    text: u32,
    muted: u32,
    border: u32,
    accent: u32,
}

#[cfg(windows)]
#[unsafe(no_mangle)]
pub static halljoy_ui_palette_v1: Palette = Palette {
    window: colorref(WINDOW),
    panel: colorref(PANEL),
    control: colorref(CONTROL),
    text: colorref(TEXT),
    muted: colorref(MUTED),
    border: colorref(BORDER),
    accent: colorref(ACCENT),
};
