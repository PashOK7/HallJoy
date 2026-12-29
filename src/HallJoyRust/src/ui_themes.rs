//! Interface themes. The renderer draws the original Classic colors, and a
//! theme translates each finished color. Classic is therefore never changed.
use crate::ui_palette::{ACCENT, BORDER, CONTROL, MUTED, PANEL, TEXT, WINDOW};

type Rgb = [u8; 3];

pub struct Theme {
    /// Stored in settings. Never rename an existing identifier.
    pub id: &'static str,
    pub name: &'static str,
    window: Rgb,
    panel: Rgb,
    control: Rgb,
    border: Rgb,
    muted: Rgb,
    text: Rgb,
    accent: Rgb,
    /// Replaces the orange used for curves, analog depth and highlights.
    signal: Rgb,
}

const fn rgb(value: u32) -> Rgb {
    [(value >> 16) as u8, (value >> 8) as u8, value as u8]
}

/// Colors in the order of the `Theme` fields.
const fn theme(id: &'static str, name: &'static str, colors: [u32; 8]) -> Theme {
    let [window, panel, control, border, muted, text, accent, signal] = colors;
    Theme {
        id, name, window: rgb(window), panel: rgb(panel), control: rgb(control),
        border: rgb(border), muted: rgb(muted), text: rgb(text), accent: rgb(accent),
        signal: rgb(signal),
    }
}

/// Orange of the original curves and depth fill.
const SIGNAL: Rgb = [255, 170, 0];

/// Sources and adjustments are listed in docs/development/INTERFACE_THEMES.md.
#[rustfmt::skip]
pub static THEMES: [Theme; 26] = [
    Theme { id: "classic", name: "Classic", window: WINDOW, panel: PANEL, control: CONTROL,
        border: BORDER, muted: MUTED, text: TEXT, accent: ACCENT, signal: SIGNAL },
    theme("light", "Light", [0xF2F5FB, 0xFFFFFF, 0xE7EDF6, 0x6A778B, 0x465874, 0x142237, 0x004CB3, 0x8C3300]),
    theme("ocean", "Ocean", [0x081422, 0x102438, 0x163149, 0x668BA8, 0xB2C7DC, 0xF2FAFF, 0x5CE4D2, 0xFFD093]),
    theme("forest", "Forest", [0x0F1916, 0x172820, 0x22392E, 0x789681, 0xB7CFBB, 0xF1FAEB, 0xB2EF7E, 0xFFD395]),
    theme("sakura", "Sakura", [0x1D141A, 0x271B23, 0x35242F, 0x8A6577, 0xD3B4C3, 0xFFF1F6, 0xFF9EC4, 0xFFD27A]),
    theme("ember", "Ember", [0x15110F, 0x1F1815, 0x2D221D, 0x80614F, 0xCDB3A2, 0xFFF3EA, 0xFF9A5C, 0xFFD75E]),
    theme("contrast", "High Contrast", [0x000000, 0x000000, 0x0B0B0B, 0xFFFFFF, 0xE6E6E6, 0xFFFFFF, 0xFFEF48, 0xFFB4B4]),
    theme("mono", "Black & White", [0x000000, 0x0A0A0A, 0x161616, 0x5A5A5A, 0xA8A8A8, 0xF5F5F5, 0xFFFFFF, 0xD0D0D0]),
    theme("github-dark", "GitHub Dark", [0x010409, 0x0D1117, 0x212830, 0x3D444D, 0x9198A1, 0xF0F6FC, 0x4493F8, 0xDB6D28]),
    theme("github-light", "GitHub Light", [0xF6F8FA, 0xFFFFFF, 0xF6F8FA, 0xC4CCD3, 0x59636E, 0x1F2328, 0x0969DA, 0xBC4C00]),
    theme("one-dark-pro", "One Dark Pro", [0x21252B, 0x282C34, 0x2C313A, 0x4A4F5C, 0x9398A0, 0xBAC0CB, 0x61AFEF, 0xD19A66]),
    theme("dracula", "Dracula", [0x21222C, 0x282A36, 0x343746, 0x6272A4, 0x97A2C3, 0xF8F8F2, 0xBD93F9, 0xFFB86C]),
    theme("night-owl", "Night Owl", [0x010E1A, 0x011627, 0x0B253A, 0x5F7E97, 0x89A4BB, 0xD6DEEB, 0x82AAFF, 0xF78C6C]),
    theme("tokyo-night", "Tokyo Night", [0x16161E, 0x1A1B26, 0x202330, 0x545C7E, 0x8689A3, 0xA9B1D6, 0x7AA2F7, 0xFF9E64]),
    theme("catppuccin-mocha", "Catppuccin Mocha", [0x181825, 0x1E1E2E, 0x313244, 0x6C7086, 0xA6ADC8, 0xCDD6F4, 0xCBA6F7, 0xFAB387]),
    theme("catppuccin-latte", "Catppuccin Latte", [0xE6E9EF, 0xEFF1F5, 0xCCD0DA, 0x9CA0B0, 0x545768, 0x3A3C50, 0x7230C9, 0xC64E09]),
    theme("nord", "Nord", [0x292E39, 0x2E3440, 0x3B4252, 0x535D70, 0xD8DEE9, 0xECEFF4, 0x88C0D0, 0xD08770]),
    theme("synthwave-84", "SynthWave '84", [0x241B2F, 0x262335, 0x2A2139, 0x495495, 0xB6B1B1, 0xFFFFFF, 0xFF7EDB, 0xFEDE5D]),
    theme("shades-of-purple", "Shades of Purple", [0x1E1E3F, 0x222244, 0x2D2B55, 0x4D21FC, 0xA599E9, 0xFFFFFF, 0xFAD000, 0xFF9D00]),
    theme("ayu-dark", "Ayu Dark", [0x0D1017, 0x10141C, 0x141821, 0x363A43, 0x7B8293, 0xBFBDB6, 0xE6B450, 0xFF8F40]),
    theme("ayu-mirage", "Ayu Mirage", [0x1F2430, 0x242936, 0x282E3B, 0x454950, 0x8D95A3, 0xCCCAC2, 0xFFCC66, 0xFFA659]),
    theme("ayu-light", "Ayu Light", [0xF8F9FA, 0xFCFCFC, 0xEEF0F2, 0xBFC3C7, 0x636C79, 0x4B5054, 0x965E0F, 0xD2702A]),
    theme("gruvbox", "Gruvbox Dark", [0x1D2021, 0x282828, 0x3C3836, 0x665C54, 0xAFA18E, 0xEBDBB2, 0xFABD2F, 0xFE8019]),
    theme("rose-pine", "Rosé Pine", [0x191724, 0x1F1D2E, 0x26233A, 0x524F67, 0x908CAA, 0xE0DEF4, 0xEBBCBA, 0xF6C177]),
    theme("solarized-dark", "Solarized Dark", [0x00212B, 0x002B36, 0x073642, 0x586E75, 0x8D9D9E, 0xB8C1C1, 0x4DA0DA, 0xCE5624]),
    theme("solarized-light", "Solarized Light", [0xEEE8D5, 0xFDF6E3, 0xEEE8D5, 0x93A1A1, 0x576A71, 0x3E4D52, 0x1E6CA4, 0xCB4B16]),
];

/// Unknown and missing identifiers keep the original appearance.
pub fn find(id: Option<&str>) -> usize {
    THEMES.iter().position(|theme| Some(theme.id) == id).unwrap_or(0)
}

/// Lightest neutral fill behind text: a selected or hovered row.
const HIGHLIGHT: f32 = 57.;

const MONO: &str = "mono";
/// Hue windows in degrees: full replacement inside, gradual change outside.
const HUE_FULL: f32 = 14.;
const HUE_EDGE: f32 = 21.;
const ACCENT_HUE: f32 = 212.6;
const SIGNAL_HUE: f32 = 37.;
/// Vivid status colors are darkened to stay readable on a light background.
const LIGHT_VIVID: f32 = 0.62;

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn floats(color: Rgb) -> [f32; 3] {
    color.map(f32::from)
}

fn luma([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG contrast ratio of two opaque colors.
fn contrast(a: Rgb, b: Rgb) -> f32 {
    let light = |c: Rgb| luma(floats(c).map(|v| {
        let v = v / 255.;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    }));
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

impl Theme {
    /// Background, accent and signal, enough to recognize the theme in a list.
    pub fn samples(&self) -> [Rgb; 3] { [self.panel, self.accent, self.signal] }

    /// The original white check mark would disappear on this accent color.
    pub fn dark_mark(&self) -> bool {
        let contrast = |level: Rgb| contrast(self.color(level), self.accent);
        self.id != THEMES[0].id && contrast(WINDOW) > contrast([255; 3])
    }

    pub fn is_light(&self) -> bool {
        luma(floats(self.panel)) > 128.
    }

    /// Neutral colors follow the distance between background and text.
    fn neutral(&self, level: f32) -> [f32; 3] {
        let (dark, bright) = if self.is_light() {
            (floats(self.window), mix(floats(self.text), [0.; 3], 0.4))
        } else {
            (floats(self.window).map(|v| v * 0.6), mix(floats(self.text), [255.; 3], 0.6))
        };
        let stops = [
            (0., dark),
            (f32::from(WINDOW[0]), floats(self.window)),
            (f32::from(PANEL[0]), floats(self.panel)),
            (f32::from(CONTROL[0]), floats(self.control)),
            (HIGHLIGHT, mix(floats(self.control), floats(self.border), 0.3)),
            (f32::from(BORDER[0]), floats(self.border)),
            (f32::from(MUTED[0]), floats(self.muted)),
            (f32::from(TEXT[0]), floats(self.text)),
            (255., bright),
        ];
        let level = level.clamp(0., 255.);
        let end = stops.iter().position(|stop| level <= stop.0).unwrap_or(stops.len() - 1).max(1);
        let ((low, a), (high, b)) = (stops[end - 1], stops[end]);
        mix(a, b, (level - low) / (high - low))
    }

    /// Translate one opaque Classic color.
    pub fn color(&self, source: Rgb) -> Rgb {
        if self.id == THEMES[0].id { return source; }
        let c = floats(source);
        let (low, high) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
        let spread = high - low;
        let result = if spread < 1. {
            self.neutral(low)
        } else {
            let hue = 60. * if high == c[0] { ((c[1] - c[2]) / spread).rem_euclid(6.) }
                else if high == c[1] { (c[2] - c[0]) / spread + 2. }
                else { (c[0] - c[1]) / spread + 4. };
            // Read the color as a neutral background tinted by a vivid color.
            let tint = |vivid: [f32; 3], target: [f32; 3]| {
                let range = vivid.iter().fold(0f32, |a, &b| a.max(b)) - vivid.iter().fold(255f32, |a, &b| a.min(b));
                let amount = (spread / range).min(1.);
                let rest = if amount > 0.995 { 0. } else {
                    luma(std::array::from_fn(|i| (c[i] - vivid[i] * amount) / (1. - amount)))
                };
                mix(self.neutral(rest), target, amount)
            };
            let vivid: [f32; 3] = c.map(|v| (v - low) / spread * 255.);
            let own = if self.id == MONO && (30. ..330.).contains(&hue) { [luma(vivid); 3] }
                else if self.is_light() { vivid.map(|v| v * LIGHT_VIVID) } else { vivid };
            let near = |center: f32| {
                let distance = (hue - center).abs();
                1. - ((distance - HUE_FULL) / (HUE_EDGE - HUE_FULL)).clamp(0., 1.)
            };
            let (accent, signal) = (near(ACCENT_HUE), near(SIGNAL_HUE));
            let own = tint(vivid, own);
            if accent > 0. { mix(own, tint(floats(ACCENT), floats(self.accent)), accent) }
            else if signal > 0. { mix(own, tint(floats(SIGNAL), floats(self.signal)), signal) }
            else { own }
        };
        result.map(|v| v.round().clamp(0., 255.) as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_unique_and_unknown_values_keep_classic() {
        for (i, theme) in THEMES.iter().enumerate() {
            assert_eq!(find(Some(theme.id)), i);
            assert!(theme.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
        }
        for id in [None, Some(""), Some("Dracula"), Some("future")] { assert_eq!(find(id), 0); }
    }

    #[test]
    fn classic_is_exact_and_every_theme_maps_its_own_roles() {
        for value in (0..0x1000000).step_by(9973) {
            assert_eq!(THEMES[0].color(rgb(value)), rgb(value));
        }
        for theme in &THEMES {
            for (from, to) in [(WINDOW, theme.window), (PANEL, theme.panel), (CONTROL, theme.control),
                (BORDER, theme.border), (MUTED, theme.muted), (TEXT, theme.text),
                (ACCENT, theme.accent), (SIGNAL, theme.signal)] {
                assert_eq!(theme.color(from), to, "{}", theme.id);
            }
        }
    }

    #[test]
    fn text_accent_and_warnings_stay_readable() {
        for theme in &THEMES {
            let mark = theme.color(if theme.dark_mark() { WINDOW } else { [255; 3] });
            if theme.id != "classic" {
                assert!(contrast(mark, theme.accent) >= 3., "{} mark", theme.id);
            }
            let selected = theme.color([HIGHLIGHT as u8; 3]);
            assert!(contrast(theme.text, selected) >= 4.5, "{} selected row", theme.id);
            for surface in [theme.window, theme.panel, theme.control] {
                for (role, ink, need) in [("text", theme.text, 7.), ("muted", theme.muted, 4.5),
                    ("accent", theme.accent, 4.5), ("signal", theme.signal, 3.),
                    ("error", theme.color([255, 128, 128]), 3.),
                    ("depth", theme.color([120, 210, 140]), 2.5)] {
                    let ratio = contrast(ink, surface);
                    assert!(ratio >= need, "{} {role} {ratio}", theme.id);
                }
            }
        }
    }
}
