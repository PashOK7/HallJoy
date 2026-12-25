//! Platform-independent preview and Remap state. Times are wrapping milliseconds.
use crate::ui_scene::scale;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hint {
    pub progress: f32,
    pub opacity: f32,
    pub finished: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_hint_v1(elapsed: u64) -> Hint {
    fn ease(t: f32) -> f32 {
        let t = f64::from(t.clamp(0., 1.));
        (t * t * t * (t * (t * 6. - 15.) + 10.)) as f32
    }
    let ms = elapsed.min(1800) as f32;
    Hint {
        progress: ease((ms - 180.) / 1000.),
        opacity: ease(ms / 150.).min(ease((1800. - ms) / 300.)),
        finished: elapsed >= 1800,
    }
}

#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct CardChange {
    pub count: i32,
    pub style: i32,
    pub compact: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_card_v1(count: i32, remove: i32, styles: &[i32; 4]) -> CardChange {
    let count = count.clamp(0, 4);
    let valid = remove >= 0 && remove < count;
    let add = remove == -1 && count < 4;
    let style = if add {
        (1..=4)
            .find(|n| !styles[..count as usize].contains(n))
            .unwrap_or(4)
    } else {
        0
    };
    CardChange {
        count: count + i32::from(add) - i32::from(valid),
        style,
        compact: valid && count > 1,
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Detach {
    pub show: i32,
    pub hide: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_detach_v1(dpi: u32, ghost: i32, button: i32) -> Detach {
    let px = |n| scale(dpi, n);
    let threshold = |min, pad| {
        let overlap = if button > 0 {
            button / 2 + (ghost / 2).max(1) + px(pad)
        } else {
            0
        };
        (px(min).max(ghost / 2).max(overlap) as f32 * 1.5)
            .round()
            .max(1.) as i32
    };
    let hide = threshold(24, 10);
    Detach {
        show: threshold(28, 20).max(hide + px(6).max(2)),
        hide,
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SourceScale {
    pub value: f32,
    pub target: f32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_source_v1(
    threshold: Detach,
    dist: f32,
    old: SourceScale,
    dt: f32,
) -> SourceScale {
    let detached = if old.target < 0.5 {
        dist >= threshold.show as f32
    } else {
        dist > threshold.hide as f32
    };
    let target = u8::from(detached) as f32;
    let a = 1. - (-22. * dt.max(0.)).exp();
    SourceScale {
        value: (old.value + (target - old.value) * a).clamp(0., 1.),
        target,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_hide_source_v1(action: u32, ctrl: bool) -> bool {
    !(ctrl && (10..25).contains(&action))
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_key_selection_v1(selected: bool, elapsed: u32) -> f32 {
    let duration = if selected { 80 } else { 170 };
    let t = 1. - elapsed.min(duration) as f32 / duration as f32;
    if selected { 1. - t * t * t } else { t * t * t }
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_key_impact_v1(elapsed: u32) -> f32 {
    let t = 1. - elapsed.min(250) as f32 / 250.;
    t * t
}

#[derive(Default, Clone, Copy)]
pub struct KeyMotion {
    selected: bool,
    selected_since: Option<u32>,
    full: bool,
    impact_since: Option<u32>,
}
impl KeyMotion {
    pub fn sample(&mut self, now: u32, selected: bool, depth: f32) -> (f32, f32, bool) {
        if self.selected != selected {
            self.selected_since = Some(now);
            self.selected = selected;
        }
        let full = depth >= 0.999;
        if full && !self.full {
            self.impact_since = Some(now);
        }
        self.full = full;
        let s = self.selected_since.map_or(u8::from(selected) as f32, |t| {
            halljoy_key_selection_v1(selected, now.wrapping_sub(t))
        });
        let f = self
            .impact_since
            .map_or(0., |t| halljoy_key_impact_v1(now.wrapping_sub(t)));
        if s == u8::from(selected) as f32 {
            self.selected_since = None;
        }
        if f <= 0.001 {
            self.impact_since = None;
        }
        (
            s,
            f,
            self.selected_since.is_some() || self.impact_since.is_some(),
        )
    }
}

/// Keep the saved manual selection independent from the startup preview.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_layout_choice_v1(
    automatic: bool,
    live: i32,
    cached: i32,
    manual: i32,
    default_index: i32,
) -> i32 {
    if automatic && live >= 0 {
        live
    } else if automatic && cached >= 0 {
        cached
    } else if manual >= 0 {
        manual
    } else {
        default_index
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_layout_shape_v1(w: i32, h: i32, cut: i32, step: i32) -> bool {
    (cut == 0 && step == 0) || (cut > 0 && cut < w && step > 0 && step < h)
}

#[repr(C)]
#[derive(Default, Debug, PartialEq)]
pub struct PackedKey {
    pub hid: i32,
    pub row: i32,
    pub x: i32,
    pub width: i32,
    pub height: i32,
}

pub fn unpack(line: &str) -> Option<(PackedKey, String)> {
    if line.is_empty() || line.encode_utf16().count() >= 1023 {
        return None;
    }
    let mut fields = Vec::with_capacity(6);
    let mut field = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '|' if fields.len() < 5 => fields.push(std::mem::take(&mut field)),
            '\\' => field.push(match chars.next() {
                Some('n') => '\n',
                Some('r') => '\r',
                Some(c) => c,
                None => '\\',
            }),
            _ => field.push(c),
        }
    }
    if fields.len() < 4 {
        return None;
    }
    let n = |i: usize, low, high| {
        fields[i]
            .trim_start()
            .parse::<i64>()
            .ok()
            .map(|v| v.clamp(low, high) as i32)
    };
    Some((
        PackedKey {
            hid: n(0, 0, 65535)?,
            row: n(1, 0, 20)?,
            x: n(2, 0, 4000)?,
            width: n(3, i64::from(crate::editor_geometry::COMPACT_MIN), 600)?,
            height: if fields.len() == 5 {
                n(4, i64::from(crate::editor_geometry::COMPACT_MIN), 600)?
            } else {
                40
            },
        },
        field,
    ))
}

/// The host always supplies two distinct, fixed-size UTF-16 buffers.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_layout_unpack_v1(
    input: &[u16; 1024],
    key: &mut PackedKey,
    label: &mut [u16; 1024],
) -> bool {
    let len = input.iter().position(|&n| n == 0).unwrap_or(1024);
    if len >= 1023 {
        return false;
    }
    let Ok(line) = String::from_utf16(&input[..len]) else {
        return false;
    };
    let Some((parsed, text)) = unpack(&line) else {
        return false;
    };
    *key = parsed;
    for (out, ch) in label.iter_mut().zip(text.encode_utf16().chain([0])) {
        *out = ch;
    }
    true
}

/// Only standard HIDs through Right Shift are used by the two factory presets.
#[repr(C)]
pub struct Piano {
    pub base: [u16; 230],
    pub shift: [u16; 36],
    pub control: [u16; 36],
}

pub(crate) fn piano_controls(channel: u16) -> [(usize, u16); 5] {
    use crate::midi_performance::{CTRL_BINDING, SHIFT_BINDING, SUSTAIN_FIRST};
    [
        (225, SHIFT_BINDING as u16),
        (229, SHIFT_BINDING as u16),
        (224, CTRL_BINDING as u16),
        (228, CTRL_BINDING as u16),
        (44, SUSTAIN_FIRST as u16 + channel.min(15)),
    ]
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_piano_v1(channel: i32, octave: i32, virtual_piano: bool) -> Piano {
    let channel = channel.clamp(0, 15) as u16;
    let offset = channel * 128 + 1;
    let mut preset = Piano {
        base: [0; 230],
        shift: [0; 36],
        control: [0; 36],
    };
    if !virtual_piano {
        let start = (octave.clamp(-1, 9) + 1) as u16 * 12;
        for (i, hid) in [
            29, 22, 27, 7, 6, 25, 10, 5, 11, 17, 13, 16, 20, 31, 26, 32, 8, 21, 34, 23, 35, 28, 36,
            24, 12,
        ]
        .into_iter()
        .enumerate()
        {
            let note = start + i as u16;
            if note < 128 {
                preset.base[hid] = offset + note;
            }
        }
        return preset;
    }
    for (hid, code) in piano_controls(channel) {
        preset.base[hid] = code;
    }
    for (i, &key) in b"1234567890QWERTYUIOPASDFGHJKLZXCVBNM".iter().enumerate() {
        let hid = match key {
            b'0' => 39,
            b'1'..=b'9' => 30 + key - b'1',
            _ => 4 + key - b'A',
        } as usize;
        let white = 36 + 12 * (i / 7) as u16 + [0, 2, 4, 5, 7, 9, 11][i % 7];
        preset.base[hid] = offset + white;
        if i != 35 && !matches!(i % 7, 2 | 6) {
            preset.shift[hid - 4] = offset + white + 1;
        }
        preset.control[hid - 4] = match i {
            0..=14 => offset + 21 + i as u16,
            15..=26 => offset + 97 + (i - 15) as u16,
            _ => 2049,
        };
    }
    preset
}

/// Gear motion belongs to the selected HID, even when the layout has
/// several keys sharing that HID. Events: 0 frame, 1 click, 2 deselect.
#[repr(C)]
#[derive(Default)]
pub struct GearSpin {
    pub hid: u16,
    phase: u16,
    last: u32,
    start: u32,
    pub angle: f32,
    velocity: f32,
    stop_from: f32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_spin_v1(state: &mut GearSpin, event: u32, hid: u16, now: u32) {
    if event == 1 && hid != 0 {
        let angle = if state.hid == hid { state.angle } else { 0. };
        *state = GearSpin {
            hid,
            phase: 1,
            last: now,
            start: now,
            angle,
            ..Default::default()
        };
        return;
    }
    if state.hid == 0 {
        return;
    }
    if event == 2 {
        if state.phase != 4 {
            state.phase = 4;
            state.start = now;
            state.last = now;
            state.stop_from = state.velocity;
        }
        return;
    }
    let dt = now.wrapping_sub(state.last).min(50) as f32 * 0.001;
    state.last = now;
    let elapsed = now.wrapping_sub(state.start);
    let ease = |duration: u32| 1. - (1. - elapsed.min(duration) as f32 / duration as f32).powi(3);
    const BURST: f32 = 16.;
    const IDLE: f32 = 1.15;
    state.velocity = match state.phase {
        1 => {
            if elapsed >= 80 {
                state.phase = 2;
                state.start = now;
            }
            BURST * ease(80)
        }
        2 => {
            if elapsed >= 420 {
                state.phase = 3;
            }
            BURST + (IDLE - BURST) * ease(420)
        }
        3 => IDLE,
        4 if elapsed < 320 => state.stop_from * (1. - ease(320)),
        _ => {
            *state = GearSpin::default();
            return;
        }
    };
    state.angle = (state.angle + state.velocity * dt) % std::f32::consts::TAU;
}

#[test]
fn repeated_gear_click_keeps_angle_and_deselect_stops_once() {
    let mut spin = GearSpin::default();
    let step = halljoy_remap_spin_v1;
    step(&mut spin, 1, 4, u32::MAX - 39);
    step(&mut spin, 0, 0, 40);
    assert_eq!(spin.velocity, 16.);
    let angle = spin.angle;
    assert!(angle > 0.);
    step(&mut spin, 1, 4, 41);
    assert_eq!(spin.angle, angle);
    step(&mut spin, 0, 0, 121);
    step(&mut spin, 0, 0, 541);
    step(&mut spin, 2, 0, 542);
    step(&mut spin, 2, 0, 600);
    step(&mut spin, 0, 0, 861);
    assert_eq!(spin.hid, 4);
    step(&mut spin, 0, 0, 862);
    assert_eq!(spin.hid, 0);
}

#[repr(C)]
#[derive(Default)]
pub struct Gear {
    pub center: [f32; 2],
    pub hole: f32,
    pub points: [[f32; 2]; 18],
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_gear_v1(
    dpi: u32,
    left: i32,
    top: i32,
    right: i32,
    mode: u32,
    elapsed: u32,
    spin: f32,
) -> Gear {
    let d = scale(dpi, 11).clamp(7, 24);
    let half = d as f32 * 0.5;
    let ease = |duration: f32| 1. - (1. - (elapsed as f32 / duration).min(1.)).powi(3);
    let (size, angle) = match mode {
        1 => (ease(180.), spin + 2. * std::f32::consts::TAU * ease(1000.)),
        2 => (1. - ease(160.), spin),
        _ => (1., spin),
    };
    if size <= 0.001 {
        return Gear::default();
    }
    let cx = (right - d).max(left + 1) as f32 + half;
    let cy = (top + 1) as f32 + half;
    let radius = half * size;
    let mut gear = Gear {
        center: [cx, cy],
        hole: radius * 0.23,
        ..Default::default()
    };
    for (i, pt) in gear.points.iter_mut().enumerate() {
        let sector = (i / 3) as f32 + [0., 0.25, 0.75][i % 3];
        let (sin, cos) = (sector * std::f32::consts::TAU / 6. + angle).sin_cos();
        let r = if i % 3 == 0 { radius * 0.6 } else { radius };
        *pt = [cx + r * cos, cy + r * sin];
    }
    gear
}

#[test]
fn factory_pianos_cover_all_channels_and_keys() {
    for channel in 0..16 {
        let v = halljoy_remap_piano_v1(channel, 4, true);
        let mut notes: Vec<_> = v
            .base
            .iter()
            .chain(&v.shift)
            .chain(&v.control)
            .copied()
            .filter(|n| (1..=2048).contains(n))
            .collect();
        notes.sort_unstable();
        let offset = channel as u16 * 128 + 1;
        assert_eq!(notes, (offset + 21..=offset + 108).collect::<Vec<_>>());
        assert_eq!(v.base[44], 2051 + channel as u16);
        assert_eq!(v.shift[17], 0); // R has no sharp
        assert_eq!(v.control[9], offset + 108); // Ctrl+J
        let top = halljoy_remap_piano_v1(channel, 9, false);
        assert_eq!(top.base.iter().filter(|&&n| n > 0).count(), 8);
        assert_eq!(top.base[5], offset + 127);
    }
}
#[test]
fn gear_is_scaled_and_finishes_appear_and_disappear() {
    let shape = |dpi, m, t| halljoy_remap_gear_v1(dpi, 0, 0, 48, m, t, 0.);
    assert_eq!(shape(96, 1, 0).hole, 0.);
    assert_eq!(shape(96, 2, 160).hole, 0.);
    assert_eq!(shape(192, 1, 180).hole, shape(96, 0, 0).hole * 2.);
    assert_eq!(shape(96, 0, 0).center, [42.5, 6.5]);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restores_layout_without_losing_manual_choice() {
        for (auto, live, cache, manual, result) in [
            (true, 1, 2, 3, 1),
            (true, -1, 2, 3, 2),
            (false, 1, 2, 3, 3),
            (true, -1, -1, 3, 3),
            (true, -1, -1, -1, 0),
        ] {
            assert_eq!(
                halljoy_layout_choice_v1(auto, live, cache, manual, 0),
                result
            );
        }
    }
    #[test]
    fn windows_keys_legacy_escaping_and_iso() {
        let (k, l) = unpack("40|2|55|85|80|Enter\\|Return\\nISO").unwrap();
        assert_eq!(l, "Enter|Return\nISO");
        assert_eq!(k.height, 80);
        assert_eq!(unpack("4|1|0|38|A").unwrap().0.height, 40);
        assert!(unpack("4|2|wrong|5|A").is_none());
        assert!(halljoy_layout_shape_v1(k.width, k.height, 12, 40));
        assert!(!halljoy_layout_shape_v1(k.width, k.height, 0, 40));
    }
    #[test]
    fn detach_hysteresis_and_repeated_frames() {
        let t = halljoy_remap_detach_v1(96, 46, 40);
        let far = halljoy_remap_source_v1(t, t.show as f32, SourceScale::default(), 0.05);
        assert!(far.value > 0.5);
        assert_eq!(
            halljoy_remap_source_v1(t, t.hide as f32 + 1., far, 0.01).target,
            1.
        );
        assert_eq!(
            halljoy_remap_source_v1(t, t.hide as f32, far, 0.01).target,
            0.
        );
        assert!(!halljoy_remap_hide_source_v1(10, true));
        assert!(halljoy_remap_hide_source_v1(8, true));
    }
    #[test]
    fn hint_and_key_motion_wrap_and_settle() {
        let mut m = KeyMotion::default();
        assert_eq!(m.sample(u32::MAX - 5, true, 1.), (0., 1., true));
        assert_eq!(m.sample(300, true, 1.), (1., 0., false));
        assert_eq!(m.sample(301, false, 0.), (1., 0., true));
        assert_eq!(m.sample(471, false, 1.), (0., 1., true));
        assert_eq!(halljoy_remap_hint_v1(680).progress, 0.5);
        assert!(halljoy_remap_hint_v1(1800).finished);
    }
    #[test]
    fn card_identity_and_last_disable() {
        let f = |count, remove| halljoy_remap_card_v1(count, remove, &[1, 3, 4, 0]);
        assert_eq!(f(3, -1).style, 2);
        assert_eq!(f(4, -1).count, 4);
        assert!(f(3, 1).compact);
        assert!(!f(1, 0).compact);
        assert_eq!(f(1, 0).count, 0);
    }
}
