//! The same conventions apply to numeric edits, drag gestures and legacy files.
pub const MAX_SPEED: u32 = 1_000_000_000;
pub const DEFAULT_AXIS: u32 = 70000;
pub const DEFAULT_SPEED: [u32; 5] = [0, 17500, 35000, 52500, 70000];
pub const DEFAULT_LEVEL: [u32; 5] = [0, 250, 500, 750, 1000];

#[repr(C)]
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Limits {
    pub min: u32,
    pub max: u32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_midi_limits_v1(
    field: u32,
    attack: u32,
    release: u32,
    noise: u32,
    legacy: u32,
) -> Limits {
    let span = attack.min(1000).saturating_sub(1);
    match field {
        0 => {
            let floor = release.saturating_add(noise).saturating_add(1).min(1000);
            let min = floor.max(if legacy != 0 { 100 } else { 1 });
            Limits {
                min,
                max: if legacy != 0 { 800.max(min) } else { 1000 },
            }
        }
        1 => Limits {
            min: 0,
            max: span.saturating_sub(noise),
        },
        _ => Limits {
            min: 0,
            max: span.saturating_sub(release).min(50),
        },
    }
}

pub fn move_threshold(
    start: bool,
    value: u32,
    attack: u32,
    release: u32,
    noise: u32,
    legacy: bool,
) -> (u32, u32) {
    let bounds = halljoy_midi_limits_v1(u32::from(!start), attack, release, noise, legacy.into());
    let v = value.clamp(bounds.min, bounds.max);
    if start { (v, release) } else { (attack, v) }
}

#[repr(C)]
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Point {
    pub speed: u32,
    pub level: i32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_midi_point_v1(
    point: u32,
    speed: u32,
    level: i32,
    left: u32,
    right: u32,
    bottom: i32,
    top: i32,
    clamp: u32,
) -> Point {
    let lo = if point == 0 {
        0
    } else {
        left.saturating_add(1)
    };
    let hi = if point == 4 {
        MAX_SPEED
    } else {
        right.saturating_sub(1)
    };
    let bottom = if point == 0 { 0 } else { bottom };
    let top = if point == 4 { 1000 } else { top };
    if point > 4
        || lo > hi
        || hi > MAX_SPEED
        || bottom > top
        || bottom < 0
        || top > 1000
        || (clamp == 0 && (!(lo..=hi).contains(&speed) || !(bottom..=top).contains(&level)))
    {
        return Point {
            speed: 0,
            level: -1,
        };
    }
    Point {
        speed: speed.clamp(lo, hi),
        level: level.clamp(bottom, top),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_midi_full_speed_v1(explicit: u32, touch: u32) -> u32 {
    if explicit > 0 {
        explicit.min(MAX_SPEED)
    } else {
        match touch {
            0 => 15000,
            2 => 65000,
            _ => 35000,
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_midi_legacy_point_v1(full: u32, levels: &[i32; 5], point: u32) -> Point {
    let full = u64::from(full.clamp(1, MAX_SPEED));
    let speed = full.max(4) * u64::from(point.min(4)) / 4;
    let x = ((speed * 1000 + full / 2) / full).min(1000) as i32;
    let i = (x / 250).min(3) as usize;
    let low = levels[i].clamp(0, 1000);
    let high = levels[i + 1].clamp(low, 1000);
    let v = low + ((high - low) * (x - 250 * i as i32) + 125) / 250;
    Point {
        speed: speed as u32,
        level: (1000 + 126 * v + 63) / 127,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_clamps_and_typing_rejects_crossed_points() {
        let edit = |s, y, clamp| halljoy_midi_point_v1(2, s, y, 7, 11, 37, 92, clamp);
        assert_eq!(edit(7, 37, 0).level, -1);
        assert_eq!(edit(9, 93, 0).level, -1);
        assert_eq!(
            edit(11, -1, 1),
            Point {
                speed: 10,
                level: 37
            }
        );
        assert_eq!(
            edit(8, 92, 0),
            Point {
                speed: 8,
                level: 92
            }
        );
        assert_eq!(halljoy_midi_limits_v1(2, 53, 50, 0, 0).max, 2);
    }
    #[test]
    fn legacy_display_preserves_minimum_velocity_and_extreme_speeds() {
        let y = [0, 500, 707, 866, 1000];
        for (touch, full) in [15000, 35000, 65000].into_iter().enumerate() {
            assert_eq!(halljoy_midi_full_speed_v1(0, touch as u32), full);
        }
        for full in [1, 15000, 35000, 65000, MAX_SPEED] {
            let point = |i| halljoy_midi_legacy_point_v1(full, &y, i);
            assert_eq!(point(0).level, 8);
            assert_eq!(
                point(4),
                Point {
                    speed: full.max(4),
                    level: 1000
                }
            );
            for i in 1..=4 {
                assert!(point(i).speed > point(i - 1).speed);
                assert!(point(i).level >= point(i - 1).level);
            }
        }
    }
}
