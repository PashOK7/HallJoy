//! Reverse lookup for preview, hit testing and drag prediction.
//! Bit order is the profile action order on both desktop hosts.
use crate::{ACTION_COUNT, Configuration, KEY_COUNT, SIDE_COUNT};

const _: () = assert!(ACTION_COUNT <= 32);
const ACTION_BITS: u32 = u32::MAX >> (32 - ACTION_COUNT);
const CAPACITY: usize = 4;

#[repr(transparent)]
pub struct ActionIndex([u32; KEY_COUNT]);

impl ActionIndex {
    pub fn new(config: &Configuration) -> Self {
        let mut index = Self([0; KEY_COUNT]);
        halljoy_remap_index_v1(config, &mut index);
        index
    }

    pub fn mask(&self, hid: u16) -> u32 {
        self.0.get(hid as usize).copied().unwrap_or(0)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_index_v1(config: &Configuration, index: &mut ActionIndex) {
    index.0.fill(0);
    for (action, keys) in config.sides.iter().enumerate() {
        for &hid in keys {
            if let Some(value) = index.0.get_mut(crate::side_hid(hid) as usize) {
                *value |= 1 << action;
            }
        }
    }
    for (button, chunks) in config.button_masks.iter().enumerate() {
        for (chunk, &bits) in chunks.iter().enumerate() {
            let mut keys = bits;
            while keys != 0 {
                let key = chunk * 64 + keys.trailing_zeros() as usize;
                if let Some(value) = index.0.get_mut(key) {
                    *value |= 1 << (SIDE_COUNT + button);
                }
                keys &= keys - 1;
            }
        }
    }
    index.0[0] = 0;
}

pub fn masks(indexes: &[ActionIndex], hid: u16) -> [u32; 4] {
    let mut result = [0; 4];
    for (mask, idx) in result.iter_mut().zip(indexes) {
        *mask = idx.mask(hid);
    }
    result
}

#[repr(C)]
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Badges {
    pub pads: [u8; CAPACITY],
    pub actions: [u8; CAPACITY],
    pub gamepads: u32,
    pub midi: u32,
}

/// A held gamepad icon is hidden after picking the first four actions
/// of its pad, exactly as in the Windows preview. A MIDI badge can use
/// the last free slot, but never displaces a gamepad assignment.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_visible_v1(
    masks: &[u32; 4],
    hidden_pad: u32,
    hidden_action: u32,
    midi: u32,
) -> Badges {
    let mut badges = Badges::default();
    for (pad, &mask) in masks.iter().enumerate() {
        let mut rest = mask & ACTION_BITS;
        for _ in 0..CAPACITY {
            if rest == 0 {
                break;
            }
            let action = rest.trailing_zeros();
            rest &= rest - 1;
            if pad as u32 == hidden_pad && action == hidden_action {
                continue;
            }
            let n = badges.gamepads as usize;
            badges.pads[n] = pad as u8;
            badges.actions[n] = action as u8;
            badges.gamepads += 1;
            if n + 1 == CAPACITY {
                return badges;
            }
        }
    }
    badges.midi = midi;
    badges
}

/// Drag requires a hit on a badge. Right-clicking between badges instead
/// clears the first visible pad on this key, or the note for MIDI-only keys.
#[repr(C)]
#[derive(Debug, PartialEq, Eq)]
pub struct Pick {
    pub slot: i32,
    pub clear_pad: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_pick_v1(
    rects: &[crate::ui_scene::Rect; CAPACITY],
    drawn: i32,
    gamepads: i32,
    midi: bool,
    x: i32,
    y: i32,
    unbind: bool,
) -> Pick {
    let count = (gamepads.clamp(0, 4) + i32::from(midi)).min(4);
    let shown = drawn.clamp(0, count) as usize;
    if let Some(slot) = rects[..shown].iter().position(|rect| rect.contains(x, y)) {
        return Pick {
            slot: slot as i32,
            clear_pad: false,
        };
    }
    if unbind && count > 0 {
        return Pick {
            slot: 0,
            clear_pad: gamepads > 0,
        };
    }
    Pick {
        slot: -1,
        clear_pad: false,
    }
}

pub const REMOVE_MS: u32 = 140;

/// The two desktop hosts use the same physical diameter. A one-pixel
/// remnant is invisible and can end the animation without another frame.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_remove_size_v1(size: i32, elapsed_ms: u32) -> i32 {
    let remaining = 1.0 - (elapsed_ms.min(REMOVE_MS) as f32 / REMOVE_MS as f32);
    // Preserve the easing subtraction before rounding, including half-pixel ties.
    let diameter = (size.clamp(0, 128) as f32 * (1.0 - (1.0 - remaining * remaining * remaining)))
        .round() as i32;
    if diameter <= 1 { 0 } else { diameter }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BUTTON_COUNT, MASK_CHUNKS, SIDE_CAPACITY, gamepad_profile::ProfileDocument};

    #[test]
    fn exact_badge_hit_or_first_pad_only() {
        use crate::ui_scene::Rect;
        let mut rects = [Rect::default(); 4];
        for dpi in [96, 144, 192, 240] {
            for pads in 0..=4 {
                for midi in [false, true] {
                    let count = (pads + i32::from(midi)).min(4);
                    let drawn = crate::keyboard_paint::halljoy_key_icon_rects_v1(
                        &Rect::new(0, 0, 85, 70),
                        12,
                        dpi,
                        37,
                        count,
                        &mut rects,
                    );
                    assert_eq!(drawn, count);
                    for i in 0..drawn {
                        let r = rects[i as usize];
                        for unbind in [false, true] {
                            for (x, y) in [(r.left, r.top), (r.right - 1, r.bottom - 1)] {
                                assert_eq!(
                                    halljoy_remap_pick_v1(&rects, drawn, pads, midi, x, y, unbind),
                                    Pick {
                                        slot: i,
                                        clear_pad: false
                                    }
                                );
                            }
                        }
                        assert_eq!(
                            halljoy_remap_pick_v1(&rects, drawn, pads, midi, r.right, r.top, false)
                                .slot,
                            -1
                        );
                    }
                    assert_eq!(
                        halljoy_remap_pick_v1(&rects, drawn, pads, midi, 2, 2, false).slot,
                        -1
                    );
                    for shown in [drawn, 0] {
                        assert_eq!(
                            halljoy_remap_pick_v1(&rects, shown, pads, midi, 2, 2, true),
                            Pick {
                                slot: if count > 0 { 0 } else { -1 },
                                clear_pad: pads > 0
                            }
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn removal_matches_windows_cubic_at_every_size_and_tick() {
        for size in 12..=128 {
            for dt in 0..=REMOVE_MS {
                let t = 1. - dt as f32 / 140.;
                let old = (size as f32 * (1. - (1. - t * t * t))).round() as i32;
                assert_eq!(
                    halljoy_remap_remove_size_v1(size, dt),
                    if old > 1 { old } else { 0 }
                );
            }
        }
        assert_eq!(halljoy_remap_remove_size_v1(37, u32::MAX), 0);
    }

    fn fixture(seed: usize) -> Configuration {
        let mut c = Configuration {
            sides: [[0; SIDE_CAPACITY]; SIDE_COUNT],
            button_masks: [[0; MASK_CHUNKS]; BUTTON_COUNT],
            snappy_joystick: 0,
            last_key_priority: 0,
            sensitivity: 1.,
        };
        for (i, side) in c.sides.iter_mut().enumerate() {
            side[0] = ((seed * 13 + i * 7) % 100 + 4) as u16;
            side[7] = 0x483;
        }
        for (i, masks) in c.button_masks.iter_mut().enumerate() {
            let k = (seed * 17 + i * 3) % 100 + 4;
            masks[k / 64] |= 1 << (k % 64);
            masks[MASK_CHUNKS - 1] = u64::MAX;
        }
        c
    }

    #[test]
    fn index_matches_profile_for_every_hid_and_after_rebuild() {
        let mut c = fixture(0);
        c.sides[1] = [0, u16::MAX, 0, 63, 64, 64, 65, 0x409];
        c.button_masks[4][0] = u64::MAX;
        let mut idx = ActionIndex::new(&c);
        for seed in 1..=4 {
            for hid in (0..=KEY_COUNT as u16).chain([u16::MAX]) {
                let expected = ProfileDocument::actions(&c, hid).fold(0u32, |m, a| m | (1 << a));
                assert_eq!(idx.mask(hid), expected, "HID {hid}");
            }
            c = fixture(seed);
            halljoy_remap_index_v1(&c, &mut idx);
        }
    }
    #[test]
    fn preview_order_suppression_and_midi_capacity() {
        let masks = [0b11111, 1 << 24, 0, 0];
        let full = halljoy_remap_visible_v1(&masks, 4, 0, 61);
        assert_eq!(
            (full.gamepads, full.midi, full.actions),
            (4, 0, [0, 1, 2, 3])
        );
        let drag = halljoy_remap_visible_v1(&masks, 0, 1, 61);
        assert_eq!(
            (drag.actions, drag.pads, drag.midi),
            ([0, 2, 3, 24], [0, 0, 0, 1], 0)
        );
        let mixed = halljoy_remap_visible_v1(&[0, 1 << 10, 1 << 8, 1], 4, 0, 2051);
        assert_eq!(
            (mixed.gamepads, mixed.midi, mixed.actions),
            (3, 2051, [10, 8, 0, 0])
        );
        assert_eq!(halljoy_remap_visible_v1(&[0; 4], 4, 0, 61).midi, 61);
    }

    #[test]
    #[ignore = "release timing comparison, no device or file I/O"]
    fn preview_lookup_cost() {
        use std::{hint::black_box, time::Instant};
        for pads in [1, 4] {
            let configs: Vec<_> = (0..pads).map(fixture).collect();
            let index: Vec<_> = configs.iter().map(ActionIndex::new).collect();
            let measure = |indexed: bool| {
                let mut sum = 0u64;
                let start = Instant::now();
                for _ in 0..1000 {
                    for hid in 4..104 {
                        let hid = black_box(hid);
                        let mut masks = [0; 4];
                        if indexed {
                            masks = super::masks(black_box(&index), hid);
                        } else {
                            for (mask, config) in masks.iter_mut().zip(black_box(&configs)) {
                                for action in ProfileDocument::actions(config, hid) {
                                    *mask |= 1 << action
                                }
                            }
                        }
                        sum += black_box(halljoy_remap_visible_v1(&masks, 4, 0, 0)).gamepads as u64;
                    }
                }
                (start.elapsed().as_nanos() / 1000, sum)
            };
            let mut old = Vec::new();
            let mut new = Vec::new();
            for run in 0..21 {
                let first = measure(run % 2 == 0);
                let second = measure(run % 2 != 0);
                assert_eq!(first.1, second.1);
                let (a, b) = if run % 2 == 0 {
                    (second, first)
                } else {
                    (first, second)
                };
                old.push(a.0);
                new.push(b.0);
            }
            old.sort();
            new.sort();
            println!(
                "PREVIEW_100_KEYS pads={pads} scan_median_ns={} indexed_median_ns={} scan_p95_ns={} indexed_p95_ns={}",
                old[10], new[10], old[19], new[19]
            );
        }
    }
}
