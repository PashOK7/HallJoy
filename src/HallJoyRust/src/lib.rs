#![deny(unsafe_op_in_unsafe_fn)]

mod addressed;
mod aula;
mod corsair;
#[cfg(any(windows, test))]
mod combo_popup;
#[cfg(any(windows, test))]
mod curve_graph;
mod driveall;
mod drunkdeer;
mod ffi;
mod game_profiles;
mod hex80;
mod hid_claims;
mod hid_session;
mod input_shortcuts;
#[cfg(windows)]
mod keyboard_hook;
#[cfg(any(windows, test))]
mod keyboard_window_layout;
#[cfg(any(windows, test))]
mod keyboard_paint;
pub mod keychron;
mod keychron_depth;
mod logitech;
mod madlions;
mod mchose;
mod melgeek;
mod midi;
mod midi_performance;
mod midi_delivery;
#[cfg(windows)]
mod winmm_midi;
mod neo65;
mod nuphy;
mod overlay_http;
#[cfg(any(windows, test))]
mod overlay_palette;
mod overlay_state;
#[cfg(any(windows, test))]
mod page_controls;
#[cfg(any(windows, test))]
mod page_scroll;
#[cfg(any(windows, test))]
mod profile_strip;
mod profile_storage;
mod razer;
mod rongyuan;
pub mod runtime_command;
mod sayo;
mod sparklink;
mod steelseries;
mod support_report;
mod system_input;
#[cfg(any(windows, test))]
mod tab_transition;
mod tray;
mod vigem_delivery;
mod vigem_transport;
mod wooting;
#[cfg(windows)]
mod windows_host;
#[cfg(windows)]
mod windows_hid_io;
#[cfg(any(windows, test))]
mod ui_scene;
#[cfg(windows)]
mod windows_ui_preview;
#[cfg(windows)]
mod windows_ui_surface;
#[cfg(windows)]
mod windows_page_cache;
#[cfg(windows)]
mod windows_ui_compositor;
#[cfg(windows)]
mod windows_tab_strip;
#[cfg(windows)]
mod windows_messages;
#[cfg(windows)]
mod windows_frame_pacer;
#[cfg(windows)]
mod windows_display_pacer;

pub const KEY_COUNT: usize = 0x484;
pub const AXIS_COUNT: usize = 4;
pub const BUTTON_COUNT: usize = 15;
pub const SIDE_COUNT: usize = AXIS_COUNT * 2 + 2;
pub const ACTION_COUNT: usize = SIDE_COUNT + BUTTON_COUNT;
pub const SIDE_CAPACITY: usize = 8;
pub const MASK_CHUNKS: usize = KEY_COUNT.div_ceil(u64::BITS as usize);
pub const DEFAULT_BUTTON_THRESHOLD: f32 = 0.1;

pub type Depths = [f32; KEY_COUNT];

#[repr(C)]
pub struct Configuration {
    /// Axis sides in LX, LY, RX, RY order, minus then plus, followed by LT and RT.
    /// A stick side may set bit 15 on each member of its compound group.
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
#[derive(Debug, Default, PartialEq, Eq)]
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

    fn stick_side(&self, keys: &[u16; SIDE_CAPACITY], action: usize) -> f32 {
        const COMPOUND_KEY: u16 = 0x8000;
        let mut strongest = None;
        let mut sum = 0.0;
        let mut members = 0;
        for &encoded in keys.iter().filter(|&&key| key != 0) {
            let key = usize::from(encoded & !COMPOUND_KEY);
            if encoded & COMPOUND_KEY != 0 && key != 0 && key < KEY_COUNT {
                let depth = finite_or_zero(self.depth(key, action));
                sum += depth.clamp(0.0, 1.0);
                members += 1;
            } else {
                let depth = self.depth(usize::from(encoded), action);
                strongest = Some(match strongest {
                    Some(previous) => {
                        if depth > previous { depth } else { previous }
                    }
                    None => depth,
                });
            }
        }
        let strongest = strongest.unwrap_or(0.0);
        if members == 0 {
            strongest
        } else {
            (sum / members as f32).max(strongest)
        }
    }

    fn strongest(&self, keys: &[u16; SIDE_CAPACITY], action: usize) -> f32 {
        let mut depths = keys
            .iter()
            .copied()
            .filter(|&key| key != 0)
            .map(|key| self.depth(usize::from(key), action));
        let first = depths.next().unwrap_or(0.0);
        depths.fold(
            first,
            |strongest, depth| {
                if strongest < depth { depth } else { strongest }
            },
        )
    }
}

pub fn build_frame(config: &Configuration, input: &Input<'_>, state: &mut State) -> Frame {
    let mut axes = core::array::from_fn(|axis| {
        let minus = input.stick_side(&config.sides[axis * 2], axis * 2);
        let plus = input.stick_side(&config.sides[axis * 2 + 1], axis * 2 + 1);
        stick(resolve_axis(axis, minus, plus, config, state))
    });
    if let Some(mouse) = &input.mouse {
        let first_axis = if mouse.right_stick { 2 } else { 0 };
        for (axis, value) in axes[first_axis..first_axis + 2].iter_mut().zip(mouse.axes) {
            *axis = merge_mouse(*axis, value);
        }
    }

    let triggers = core::array::from_fn(|trigger| {
        let side = AXIS_COUNT * 2 + trigger;
        (finite_or_zero(input.strongest(&config.sides[side], side)).clamp(0.0, 1.0) * 255.0).round()
            as u8
    });
    let mut buttons = 0;
    for (button, mask) in config.button_masks.iter().enumerate() {
        if button_pressed(mask, input, SIDE_COUNT + button) {
            buttons |= 1 << button;
        }
    }
    Frame {
        buttons,
        axes,
        triggers,
    }
}

fn button_pressed(mask: &[u64; MASK_CHUNKS], input: &Input<'_>, action: usize) -> bool {
    for (chunk, mut bits) in mask.iter().copied().enumerate() {
        while bits != 0 {
            let key = chunk * u64::BITS as usize + bits.trailing_zeros() as usize;
            bits &= bits - 1;
            if let Some(&threshold) = input.button_thresholds.get(key) {
                let depth = input.depth(key, action);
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
