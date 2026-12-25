//! Android foreground input. Keep only the current physical state and the
//! unconsumed key edges required for HID++ pairing. No text or event log.
use std::{
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant},
};

/// Linux keyboard scan code to physical USB usage. Never derive a physical
/// key from a Unicode character, an IME event or Android's logical key code.
pub(crate) fn usb_usage(scan: i32) -> Option<u16> {
    let hid = match scan {
        1 => 41,
        2..=11 => 30 + scan - 2,
        12 => 45,
        13 => 46,
        14 => 42,
        15 => 43,
        16..=25 => [20, 26, 8, 21, 23, 28, 24, 12, 18, 19][(scan - 16) as usize],
        26 => 47,
        27 => 48,
        28 => 40,
        29 => 224,
        30..=38 => [4, 22, 7, 9, 10, 11, 13, 14, 15][(scan - 30) as usize],
        39 => 51,
        40 => 52,
        41 => 53,
        42 => 225,
        43 => 49,
        44..=50 => [29, 27, 6, 25, 5, 17, 16][(scan - 44) as usize],
        51 => 54,
        52 => 55,
        53 => 56,
        54 => 229,
        55 => 85,
        56 => 226,
        57 => 44,
        58 => 57,
        59..=68 => scan - 1,
        69 => 83,
        70 => 71,
        71..=73 => 95 + scan - 71,
        74 => 86,
        75..=77 => 92 + scan - 75,
        78 => 87,
        79..=81 => 89 + scan - 79,
        82 => 98,
        83 => 99,
        86 => 100,
        87 => 68,
        88 => 69,
        89 => 135,
        90 => 146,
        91 => 147,
        92 => 138,
        93 => 136,
        94 => 139,
        95 => 140,
        96 => 88,
        97 => 228,
        98 => 84,
        99 => 70,
        100 => 230,
        102 => 74,
        103 => 82,
        104 => 75,
        105 => 80,
        106 => 79,
        107 => 77,
        108 => 81,
        109 => 78,
        110 => 73,
        111 => 76,
        117 => 103,
        119 => 72,
        121 => 133,
        122 => 144,
        123 => 145,
        124 => 137,
        125 => 227,
        126 => 231,
        127 => 101,
        183..=194 => 104 + scan - 183,
        _ => return None,
    };
    Some(hid as u16)
}

#[derive(Default)]
pub(crate) struct Keyboard {
    held: [u64; 4],
    presses: BTreeMap<u16, Instant>,
}
impl Keyboard {
    pub fn down(&self) -> bool {
        self.held.iter().any(|&v| v != 0)
    }
    pub fn press_seen(&self) -> bool {
        self.down() || !self.presses.is_empty()
    }
    pub fn change(&mut self, usage: u16, down: bool, at: Instant) {
        let Some(word) = self.held.get_mut((usage / 64) as usize) else {
            return;
        };
        let bit = 1_u64 << (usage % 64);
        if down {
            if *word & bit == 0 {
                self.presses.insert(usage, at);
            }
            *word |= bit;
        } else {
            *word &= !bit;
        }
    }
    pub fn drain(&mut self, now: Duration, emit: &mut dyn FnMut(u16, Duration)) {
        for (key, stamp) in std::mem::take(&mut self.presses) {
            if let Some(at) = now.checked_sub(stamp.elapsed()) {
                emit(key, at);
            }
        }
    }
    pub fn collect(&self, down: &mut [bool]) {
        for (word, &value) in self.held.iter().enumerate() {
            let mut bits = value;
            while bits != 0 {
                if let Some(state) = down.get_mut(64 * word + bits.trailing_zeros() as usize) {
                    *state = true;
                }
                bits &= bits - 1;
            }
        }
    }
}

#[derive(Default)]
struct Pointer {
    buttons: u8,
    previous: Option<[f32; 2]>,
    remainder: [f32; 2],
    wheel_remainder: f32,
}
#[derive(Default)]
pub(crate) struct Batch {
    pub reset: bool,
    pub counts: [i32; 2],
    pub transitions: VecDeque<(u8, i32)>,
}
#[derive(Default)]
pub(crate) struct Pointers {
    devices: BTreeMap<i32, Pointer>,
    mask: u8,
    batch: Batch,
}
impl Pointers {
    pub fn reset(&mut self) {
        self.devices.clear();
        self.mask = 0;
        self.batch.counts = [0; 2];
        self.batch.transitions.clear();
        self.batch.reset = true;
    }
    pub fn remove(&mut self, id: i32) {
        if self.devices.remove(&id).is_some() {
            self.batch.counts = [0; 2];
            self.batch.transitions.clear();
            self.batch.reset = true;
            self.mask = self.devices.values().fold(0, |mask, p| mask | p.buttons);
            if self.mask != 0 {
                self.batch.transitions.push_back((self.mask, 0));
            }
        }
    }
    /// Return true only if a worker needs waking. Preserve fractional wheel
    /// detents and motion, order all button edges, skip pure hover repeats.
    pub fn report(
        &mut self,
        id: i32,
        point: [f32; 2],
        relative: Option<[f32; 2]>,
        buttons: u8,
        scroll: f32,
    ) -> bool {
        if !point
            .into_iter()
            .chain(relative.into_iter().flatten())
            .chain([scroll])
            .all(f32::is_finite)
        {
            return false;
        }
        if self.devices.len() >= 32 && !self.devices.contains_key(&id) {
            self.reset();
        }
        let p = self.devices.entry(id).or_default();
        let delta = relative.unwrap_or_else(|| {
            p.previous
                .map_or([0.; 2], |pos| [point[0] - pos[0], point[1] - pos[1]])
        });
        p.previous = Some(point);
        let mut changed = false;
        for (i, d) in delta.into_iter().enumerate() {
            let total = (p.remainder[i] + d).clamp(-1e6, 1e6);
            let counts = total.trunc() as i32;
            p.remainder[i] = total - counts as f32;
            self.batch.counts[i] = self.batch.counts[i].saturating_add(counts);
            changed |= counts != 0;
        }
        let ticks = (p.wheel_remainder + scroll * 120.).clamp(-1e6, 1e6);
        let scroll = ticks.trunc() as i32;
        p.wheel_remainder = ticks - scroll as f32;
        let old = self.mask;
        if p.buttons != buttons {
            p.buttons = buttons;
            self.mask = self.devices.values().fold(0, |mask, p| mask | p.buttons);
        }
        if old != self.mask || scroll != 0 {
            if self.batch.transitions.len() >= 256 {
                self.batch.reset = true;
                self.batch.transitions.clear();
            }
            self.batch.transitions.push_back((self.mask, scroll));
            changed = true;
        }
        changed
    }
    pub fn drain(&mut self, to: &mut Batch) {
        to.transitions.clear();
        to.counts = [0; 2];
        to.reset = false;
        std::mem::swap(&mut self.batch, to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn physical_state_has_no_synthetic_repeats() {
        let mut k = Keyboard::default();
        for code in [17, 30, 31, 32, 17] {
            k.change(usb_usage(code).unwrap(), true, Instant::now());
        }
        let mut held = [false; 256];
        k.collect(&mut held);
        assert!(held[26] && held[4] && held[22] && held[7]);
        let mut keys = vec![];
        k.drain(Duration::from_secs(30), &mut |key, _| keys.push(key));
        assert_eq!(keys, [4, 7, 22, 26]);
        for code in [17, 30, 31, 32] {
            k.change(usb_usage(code).unwrap(), false, Instant::now());
        }
        assert!(!k.press_seen());
        assert_eq!(usb_usage(0), None);
        assert_eq!(usb_usage(-1), None);
    }
    #[test]
    fn independent_pointer_origins_edges_fractional_input_and_detach() {
        let mut p = Pointers::default();
        let mut batch = Batch::default();
        assert!(!p.report(1, [42., 13.], None, 0, 0.));
        assert!(!p.report(2, [900., 3.], None, 0, 0.));
        for n in 1..=4 {
            p.report(1, [42. + n as f32 * 0.25, 13.], None, 1, 1. / 480.);
        }
        p.report(2, [899., 3.], Some([2., -3.]), 3, -1.);
        p.report(1, [43., 13.], None, 0, 0.);
        p.drain(&mut batch);
        assert_eq!(batch.counts, [3, -3]);
        assert_eq!(
            batch.transitions.into_iter().collect::<Vec<_>>(),
            [(1, 0), (1, 1), (3, -120)]
        );
        p.remove(2);
        let mut batch = Batch::default();
        p.drain(&mut batch);
        assert!(batch.reset && batch.transitions.is_empty());
        p.reset();
        assert!(!p.report(1, [1e3, 1e3], None, 0, 0.));
    }
    #[test]
    fn overload_preserves_up_and_cannot_replay_stale_motion() {
        let mut p = Pointers::default();
        for i in 0..900 {
            p.report(2, [11., 33.], None, 1 - (i % 2) as u8, 0.);
        }
        let mut b = Batch::default();
        p.drain(&mut b);
        assert!(b.reset);
        assert_eq!(b.transitions.back(), Some(&(0, 0)));
        assert!(b.transitions.len() <= 256);
    }
}
