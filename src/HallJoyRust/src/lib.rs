#![deny(unsafe_op_in_unsafe_fn)]

mod addressed;
mod addressed_schedule;
mod aula;
pub mod cloud98;
#[cfg(feature = "portable-hid-catalog")]
pub mod w669;
#[cfg(feature = "portable-hid-catalog")]
pub mod vendor_hid;
#[cfg(feature = "portable-hid-catalog")]
pub mod descriptor;
#[cfg(feature = "portable-hid-catalog")]
pub mod route;
#[cfg(feature = "portable-hid-catalog")]
pub mod rongyuan_stream;
#[cfg(feature = "portable-hid-catalog")]
pub mod qualification;
#[cfg(feature = "portable-hid-catalog")]
pub mod report_rates;
#[cfg(feature = "portable-hid-catalog")]
pub mod verified_layout;
#[cfg(feature = "portable-hid-catalog")]
pub mod support_advisory;
#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
pub mod button_threshold_ui;
mod corsair;
mod k70_session;
mod vanguard_session;
pub mod combo_popup;
#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
pub mod configuration_bindings;
#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
pub mod configuration_layout;
#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
pub mod curve_graph;
#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
pub mod curve_history;
#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
pub mod curve_presets;
mod driveall;
mod drunkdeer;
mod ffi;
pub mod game_profiles;
mod hex80;
#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
mod rs6;
#[cfg(any(test, all(windows, feature = "win32-reference")))]
mod backend_lifecycle;
#[cfg(any(test, all(windows, feature = "win32-reference")))]
mod hid_discovery;
mod hid_claims;
mod hid_session;
pub mod hid_registry;
pub mod input_shortcuts;
#[cfg(feature = "portable-hid-catalog")]
pub mod io_status;
#[cfg(all(windows, any(test, feature = "win32-reference")))]
mod keyboard_hook;
pub mod keyboard_window_layout;
pub mod window_placement;
pub mod keyboard_paint;
pub mod preview_glow;
pub mod keychron;
pub mod keychron_depth;
mod keychron_round;
#[cfg(feature = "portable-hid-catalog")]
pub mod keychron_hid;
mod logitech;
#[path = "magcore87_hid.rs"]
pub mod magcore87;
mod madlions;
#[cfg(feature = "portable-hid-catalog")]
pub use madlions::session as madlions_hid;
mod mchose;
mod melgeek;
mod midi;
pub mod midi_settings;
pub mod output_plan;
#[cfg(feature = "portable-hid-catalog")]
pub use midi::desktop as midi_desktop;
mod midi_performance;
pub mod midi_palette;
mod midi_delivery;
#[cfg(windows)]
pub mod winmm_midi;
mod neo65;
#[cfg(feature = "portable-hid-catalog")]
pub use neo65::session as neo65_hid;
pub mod mouse_preview;
pub mod mouse_speed;
pub mod mouse_wheel;
pub mod nuphy;
pub mod open_air75;
pub mod overlay_http;
pub mod overlay_palette;
pub mod editor_canvas;
pub mod editor_geometry;
pub mod layout_spacing;
pub mod overlay_state;
pub mod page_controls;
pub mod page_scroll;
pub mod language;
#[cfg(feature = "portable-hid-catalog")]
pub mod script_shaping;
pub mod profile_strip;
#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
pub mod gamepad_profile;
pub mod profile_storage;
#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
pub mod profile_catalog;
pub mod profiles_page;
pub mod profile_files;
#[cfg(any(test, feature = "portable-hid-catalog"))]
pub mod profile_autosave;
pub mod razer;
#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
pub mod remap_drop;
#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
pub mod remap_index;
#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
pub mod remap_edit;
#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
pub mod remap_scene;
#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
pub mod settings_pages;
pub mod remap_layout;
pub mod remap_icons;
pub mod rongyuan;
pub mod runtime_command;
mod sayo;
pub mod sparklink;
mod steelseries;
pub mod support_report;
pub mod physical_binding;
pub mod support_banner_layout;
pub mod system_input;
pub mod tab_transition;
pub mod tester_view;
pub mod tray;
mod vigem_delivery;
pub use vigem_delivery::xusb_buttons;
mod vigem_transport;
pub mod wooting;
#[cfg(windows)]
pub mod windows_host;
#[cfg(windows)]
pub mod windows_hid_io;
pub mod ui_scene;
pub mod ui_palette;
pub mod ui_themes;
#[cfg(feature = "portable-hid-catalog")]
pub mod update_check;
#[cfg(feature = "portable-hid-catalog")]
pub mod update_install;
mod ui_raster;
pub mod ui_text;
// The previous Win32 window is still a reference for the comparison suite.
// None of its surfaces or frame schedulers belong to the shared desktop.
#[cfg(all(windows, any(test, feature = "win32-reference")))]
mod windows_ui_preview;
#[cfg(all(windows, any(test, feature = "win32-reference")))]
mod windows_ui_surface;
#[cfg(all(windows, any(test, feature = "win32-reference")))]
mod windows_page_cache;
#[cfg(all(windows, any(test, feature = "win32-reference")))]
mod windows_ui_compositor;
#[cfg(all(windows, any(test, feature = "win32-reference")))]
mod windows_tab_strip;
#[cfg(all(windows, any(test, feature = "win32-reference")))]
mod windows_messages;
#[cfg(all(windows, any(test, feature = "win32-reference")))]
mod windows_frame_pacer;
#[cfg(all(windows, any(test, feature = "win32-reference")))]
mod windows_display_pacer;

pub const KEY_COUNT: usize = 0x484;
pub const AXIS_COUNT: usize = 4;
pub const BUTTON_COUNT: usize = 15;
pub const SIDE_COUNT: usize = AXIS_COUNT * 2 + 2;
pub const ACTION_COUNT: usize = SIDE_COUNT + BUTTON_COUNT;
pub const SIDE_CAPACITY: usize = 8;
/// Private ABI: keep membership and HID together when compacting a side.
pub const COMPOUND_KEY: u16 = 0x8000;
pub fn side_hid(slot: u16) -> u16 { slot & !COMPOUND_KEY }
pub fn side_contains(side: &[u16; SIDE_CAPACITY], hid: u16) -> bool {
    side.iter().any(|&v| side_hid(v) == hid)
}
pub const MASK_CHUNKS: usize = KEY_COUNT.div_ceil(u64::BITS as usize);
pub const DEFAULT_BUTTON_THRESHOLD: f32 = 0.1;

pub type Depths = [f32; KEY_COUNT];

#[unsafe(no_mangle)]
pub extern "C" fn calibrated_depth(raw: u32, low: u16, high: u16) -> f32 {
    halljoy_depth_ratio(raw.saturating_sub(u32::from(low)), u32::from(high.saturating_sub(low)))
}

/// Scale a device's native reading without quantizing its travel.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_depth_ratio(raw: u32, full: u32) -> f32 {
    if full == 0 { 0.0 } else { raw.min(full) as f32 / full as f32 }
}

#[repr(C)]
pub struct Configuration {
    /// Axis sides in LX, LY, RX, RY order, minus then plus, followed by LT and RT.
    /// A stick direction or trigger may set bit 15 on each compound group member.
    pub sides: [[u16; SIDE_CAPACITY]; SIDE_COUNT],
    pub button_masks: [[u64; MASK_CHUNKS]; BUTTON_COUNT],
    pub snappy_joystick: u8,
    pub last_key_priority: u8,
    pub sensitivity: f32,
}

pub struct Input<'a> {
    pub filtered: &'a Depths,
    pub action_filtered: [Option<&'a Depths>; ACTION_COUNT],
    pub button_thresholds: &'a Depths,
    pub mouse: Option<Mouse>,
}

pub struct Mouse {
    pub right_stick: bool,
    pub axes: [f32; 2],
}

#[repr(C)]
#[derive(Default)]
pub struct State {
    pub minus_valley: [f32; AXIS_COUNT],
    pub plus_valley: [f32; AXIS_COUNT],
    pub previous_minus: [u8; AXIS_COUNT],
    pub previous_plus: [u8; AXIS_COUNT],
    pub last_direction: [i8; AXIS_COUNT],
}

#[repr(C)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub buttons: u64,
    pub axes: [i16; AXIS_COUNT],
    pub triggers: [u8; 2],
}

pub fn normalize_button_threshold(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.001, 1.0)
    } else {
        DEFAULT_BUTTON_THRESHOLD
    }
}

impl Input<'_> {
    fn depth(&self, key: usize, action: usize) -> f32 {
        if key == 0 || key >= KEY_COUNT {
            return 0.0;
        }
        self.action_filtered[action].unwrap_or(self.filtered)[key]
    }


}

pub fn build_frame(config: &Configuration, input: &Input<'_>, state: &mut State) -> Frame {
    build_frame_from(config, state, |key, action| input.depth(key, action),
        input.button_thresholds, input.mouse.as_ref(), u16::MAX)
}

fn build_frame_from(
    config: &Configuration,
    state: &mut State,
    depth: impl Fn(usize, usize) -> f32,
    thresholds: &Depths,
    mouse: Option<&Mouse>,
    bound_buttons: u16,
) -> Frame {
    let strongest = |action: usize| {
        let mut strongest = None;
        let mut sum = 0.0;
        let mut members = 0;
        for &encoded in &config.sides[action] {
            let key = usize::from(side_hid(encoded));
            if key == 0 || key >= KEY_COUNT { continue; }
            let value = depth(key, action);
            if encoded & COMPOUND_KEY != 0 {
                sum += finite_or_zero(value).clamp(0.0, 1.0);
                members += 1;
            } else if strongest.is_none_or(|old| old < value) {
                strongest = Some(value);
            }
        }
        let independent = strongest.unwrap_or(0.0);
        if members == 0 { independent } else { (sum / members as f32).max(independent) }
    };
    let mut axes = core::array::from_fn(|axis| {
        let minus = strongest(axis * 2);
        let plus = strongest(axis * 2 + 1);
        stick(resolve_axis(axis, minus, plus, config, state))
    });
    if let Some(mouse) = mouse {
        let first_axis = if mouse.right_stick { 2 } else { 0 };
        for (axis, value) in axes[first_axis..first_axis + 2].iter_mut().zip(mouse.axes) {
            *axis = merge_mouse(*axis, value);
        }
    }

    let triggers = core::array::from_fn(|trigger| {
        let side = AXIS_COUNT * 2 + trigger;
        (finite_or_zero(strongest(side)).clamp(0.0, 1.0) * 255.0).round()
            as u8
    });
    let mut buttons = 0;
    for (button, mask) in config.button_masks.iter().enumerate() {
        if bound_buttons & (1 << button) != 0
            && button_pressed(mask, &depth, thresholds, SIDE_COUNT + button)
        {
            buttons |= 1 << button;
        }
    }
    Frame {
        buttons,
        axes,
        triggers,
    }
}

fn button_pressed(
    mask: &[u64; MASK_CHUNKS],
    depth: &impl Fn(usize, usize) -> f32,
    thresholds: &Depths,
    action: usize,
) -> bool {
    for (chunk, mut bits) in mask.iter().copied().enumerate() {
        while bits != 0 {
            let key = chunk * u64::BITS as usize + bits.trailing_zeros() as usize;
            bits &= bits - 1;
            if let Some(&threshold) = thresholds.get(key) {
                let depth = depth(key, action);
                if depth.is_finite() && depth >= normalize_button_threshold(threshold) {
                    return true;
                }
            }
        }
    }
    false
}

fn resolve_axis(
    axis: usize,
    minus: f32,
    plus: f32,
    config: &Configuration,
    state: &mut State,
) -> f32 {
    let snappy = config.snappy_joystick != 0;
    let priority = config.last_key_priority != 0;
    if !snappy && !priority {
        return plus - minus;
    }

    let minus_down = minus.is_finite() && minus >= DEFAULT_BUTTON_THRESHOLD;
    let plus_down = plus.is_finite() && plus >= DEFAULT_BUTTON_THRESHOLD;
    let previous_minus = state.previous_minus[axis] != 0;
    let previous_plus = state.previous_plus[axis] != 0;
    let direction = &mut state.last_direction[axis];
    if minus_down && !previous_minus {
        *direction = -1;
    }
    if plus_down && !previous_plus {
        *direction = 1;
    }

    if priority {
        let delta = config.sensitivity.clamp(0.02, 0.95);
        if retrigger(
            &mut state.minus_valley[axis],
            minus,
            minus_down,
            previous_minus,
            delta,
        ) {
            *direction = -1;
        }
        if retrigger(
            &mut state.plus_valley[axis],
            plus,
            plus_down,
            previous_plus,
            delta,
        ) {
            *direction = 1;
        }
    }
    state.previous_minus[axis] = u8::from(minus_down);
    state.previous_plus[axis] = u8::from(plus_down);

    // Keep the first operand when unordered, matching the native builder.
    let maximum = if minus < plus { plus } else { minus };
    if maximum <= 0.0001 {
        return 0.0;
    }
    if priority {
        match (minus_down, plus_down) {
            (true, false) => return -minus,
            (false, true) => return plus,
            (true, true) => {
                let use_plus = *direction > 0 || (*direction == 0 && plus >= minus);
                return match (snappy, use_plus) {
                    (true, true) => maximum,
                    (true, false) => -maximum,
                    (false, true) => plus,
                    (false, false) => -minus,
                };
            }
            (false, false) => {}
        }
    }

    let difference = plus - minus;
    if snappy {
        if difference.abs() > 0.002 {
            return if difference > 0.0 { maximum } else { -maximum };
        }
        return match direction.signum() {
            1 => maximum,
            -1 => -maximum,
            _ => 0.0,
        };
    }
    difference
}

fn retrigger(valley: &mut f32, value: f32, down: bool, previous: bool, delta: f32) -> bool {
    if !down {
        *valley = 1.0;
    } else if !previous {
        *valley = value;
    } else {
        if value < *valley {
            *valley = value;
        }
        if value - *valley >= delta {
            *valley = value;
            return true;
        }
    }
    false
}

fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

fn stick(value: f32) -> i16 {
    let value = finite_or_zero(value).clamp(-1.0, 1.0);
    let scale = if value < 0.0 { 32768.0 } else { 32767.0 };
    (value * scale).round() as i16
}

fn merge_mouse(keyboard: i16, mouse: f32) -> i16 {
    let mouse = stick(mouse);
    let magnitude = |axis: i16| i32::from(axis).abs() * if axis < 0 { 32767 } else { 32768 };
    if mouse != 0 && magnitude(mouse) >= magnitude(keyboard) {
        mouse
    } else {
        keyboard
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_endpoints_and_rounding() {
        for code in i16::MIN..=i16::MAX {
            let scale = if code < 0 { 32768.0 } else { 32767.0 };
            assert_eq!(stick(f32::from(code) / scale), code);
        }
        assert_eq!(stick(f32::NAN), 0);
        assert_eq!(merge_mouse(i16::MIN, 1.0), i16::MAX);
        assert_eq!(merge_mouse(i16::MAX, -1.0), i16::MIN);
    }

    #[test]
    fn button_threshold_bounds_and_defaults() {
        assert_eq!(normalize_button_threshold(f32::NAN), 0.1);
        assert_eq!(normalize_button_threshold(f32::INFINITY), 0.1);
        assert_eq!(normalize_button_threshold(-1.0), 0.001);
        assert_eq!(normalize_button_threshold(2.0), 1.0);
    }
}
