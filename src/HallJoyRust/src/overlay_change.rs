//! The saved direction uses 1 for top-down, but the first menu item has index 0.
//! Stored intervals over 100 ms remain valid until the user actually edits them.
#[derive(Clone, Copy)]
#[repr(u32)]
pub enum Control {
    Strength,
    Size,
    Shadow,
    Interval,
    Direction,
    Depth,
    Font,
    Effect,
}
impl Control {
    pub fn edit(self, current: u32, input: i32) -> Option<u32> {
        let v = match self {
            Self::Strength | Self::Shadow => u32::try_from(input).ok().filter(|v| *v <= 100)?,
            Self::Size => u32::try_from(input).ok().filter(|v| (8..=32).contains(v))?,
            Self::Interval => u32::try_from(input)
                .ok()
                .filter(|v| (1..=100).contains(v))?,
            Self::Direction if matches!(input, 0 | 1) => 1 - input as u32,
            Self::Depth if matches!(input, 0 | 1) => input as u32,
            Self::Font if (0..13).contains(&input) => input as u32,
            Self::Effect if (1..=64).contains(&input) && (input as u32).is_power_of_two() => {
                current ^ input as u32
            }
            _ => return None,
        };
        (current != v).then_some(v)
    }
}
#[unsafe(no_mangle)]
extern "C" fn halljoy_overlay_change_v1(id: u32, current: u32, input: i32) -> i32 {
    use Control::*;
    [
        Strength, Size, Shadow, Interval, Direction, Depth, Font, Effect,
    ]
    .get(id as usize)
    .and_then(|c| c.edit(current, input))
    .map_or(-1, |v| v as i32)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_overlay_strengths_v1(
    version: i32,
    flags: u32,
    rim_default: i32,
    values: &mut [i32; 7],
) -> u32 {
    let legacy = |value: i32, reference: f32| (value as f32 * 50. / reference).round() as i32;
    if version < 2 {
        for (i, reference) in [(2, 204.), (3, 33.), (4, 269.)] {
            values[i] = legacy(values[i], reference);
        }
    }
    if version < 3 {
        values[6] = rim_default;
    } else if version == 3 {
        values[6] = legacy(values[6], 359.);
    }
    if version < 5 {
        values[1] = 50 + values[1].clamp(0, 100) / 2;
    }
    for value in values {
        *value = (*value).clamp(0, 100);
    }
    (flags & 127) | if version < 3 { 64 } else { 0 }
}

#[test]
fn legacy_profiles_preserve_effects_and_never_rescale_twice() {
    for version in 0..=6 {
        let mut v = [-10, -50, 204, 33, 269, 999, 359];
        let f = halljoy_overlay_strengths_v1(version, 0x100, 42, &mut v);
        assert_eq!(f, if version < 3 { 64 } else { 0 });
        assert_eq!(v[1], if version < 5 { 50 } else { 0 });
        if version < 2 {
            assert_eq!(v[2..5], [50, 50, 50]);
        }
        assert_eq!(
            v[6],
            match version {
                0..=2 => 42,
                3 => 50,
                _ => 100,
            }
        );
        let before = v;
        assert_eq!(halljoy_overlay_strengths_v1(5, f, 50, &mut v), f);
        assert_eq!(v, before);
    }
}
#[test]
fn both_hosts_handle_all_controls_and_drop_repeated_values() {
    use Control::*;
    for (control, start, min, max) in [
        (Strength, 50, 0, 100),
        (Shadow, 50, 0, 100),
        (Size, 13, 8, 32),
        (Interval, 220, 1, 100),
        (Direction, 0, 0, 1),
        (Depth, 1, 0, 1),
        (Font, 0, 0, 12),
    ] {
        for input in -1..=251 {
            let win = halljoy_overlay_change_v1(control as u32, start, input);
            let linux = control.edit(start, input);
            assert_eq!(linux, u32::try_from(win).ok());
            let expected = if matches!(control, Direction) {
                1 - input
            } else {
                input
            };
            assert_eq!(
                win,
                if input >= min && input <= max && expected != start as i32 {
                    expected
                } else {
                    -1
                }
            );
        }
    }
    for flag in 0..=128 {
        let changed = Effect.edit(127, flag);
        if matches!(flag, 1 | 2 | 4 | 8 | 16 | 32 | 64) {
            assert_eq!(Effect.edit(changed.unwrap(), flag), Some(127));
        } else {
            assert_eq!(changed, None);
        }
    }
}
