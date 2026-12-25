// Pure state machines of the macOS mouse adapter.
use std::collections::BTreeMap;

const LIMIT: usize = 256;
#[derive(Default)]
struct State {
    devices: BTreeMap<usize, u8>,
    counts: [i32; 2],
    reports: Vec<(u8, i32)>,
    removed: bool,
    failed: bool,
}
impl State {
    fn buttons(&self) -> u8 {
        self.devices.values().fold(0, |all, bits| all | bits)
    }
    fn report(&mut self, scroll: i32) {
        if self.reports.len() == LIMIT {
            self.failed = true;
        } else {
            self.reports.push((self.buttons(), scroll));
        }
    }
    fn value(&mut self, key: usize, page: u32, usage: u32, relative: bool, value: i32) {
        if self.failed {
            return;
        }
        match (page, usage) {
            (1, 0x30 | 0x31) if relative => {
                self.devices.entry(key).or_default();
                let delta = &mut self.counts[(usage - 0x30) as usize];
                *delta = delta.saturating_add(value);
            }
            (1, 0x38) if relative && value != 0 => {
                self.devices.entry(key).or_default();
                self.report(value.saturating_mul(120));
            }
            (9, 1..=5) => {
                let bit = 1u8 << (usage - 1);
                let before = self.buttons();
                let buttons = self.devices.entry(key).or_default();
                if value != 0 {
                    *buttons |= bit;
                } else {
                    *buttons &= !bit;
                }
                if before != self.buttons() {
                    self.report(0);
                }
            }
            _ => {}
        }
    }
    fn detach(&mut self, key: usize) {
        let before = self.buttons();
        if self.devices.remove(&key).is_none() {
            return;
        }
        // The worker clears its aggregate wheel when a mouse disappears.
        // Replaying older deltas afterwards would latch a zero-decay axis.
        // Preserve the button sequence, including other devices' releases.
        for (_, scroll) in &mut self.reports {
            *scroll = 0;
        }
        if before != self.buttons() {
            self.report(0);
        }
        self.removed = true;
        self.counts = [0; 2];
    }
}

#[derive(Default)]
pub(super) struct Buttons {
    pub(super) mask: u8,
    pub(super) held: u8,
}
impl Buttons {
    pub(super) fn new(mask: u8, _down: u8) -> Self { Self { mask, held: 0 } }
    pub(super) fn discrete_scroll(vertical: i64, horizontal: i64, continuous: i64) -> i64 {
        // A Quartz event cannot be suppressed one axis at a time.
        if horizontal == 0 && continuous == 0 {
            vertical
        } else {
            0
        }
    }
    // All parts of the drag follow the decision made at button-down time.
    pub(super) fn suppress(&mut self, kind: u32, slot: i64, lines: i64) -> bool {
        if kind == 22 {
            return lines != 0 && self.mask & (if lines > 0 { 32 } else { 64 }) != 0;
        }
        let bit = match kind {
            1 | 2 | 6 => 1,
            3 | 4 | 7 => 2,
            25..=27 if (2..=4).contains(&slot) => 1 << slot,
            _ => return false,
        };
        if matches!(kind, 1 | 3 | 25) {
            self.held = (self.held & !bit) | (self.mask & bit);
        }
        let suppressed = self.held & bit != 0;
        if matches!(kind, 2 | 4 | 26) {
            self.held &= !bit;
        }
        suppressed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_devices_release_only_their_own_keys() {
        let mut s = State::default();
        s.value(1, 9, 1, false, 1);
        s.value(2, 9, 1, false, 1);
        s.value(2, 9, 5, false, 1);
        s.detach(2);
        s.value(1, 9, 1, false, 0);
        assert_eq!(s.reports, [(1, 0), (17, 0), (1, 0), (0, 0)]);
        assert!(s.removed);
    }
    #[test]
    fn only_relative_deltas_and_one_wheel_unit_per_detent() {
        let mut s = State::default();
        s.value(1, 1, 0x30, false, 1245);
        s.value(1, 1, 0x31, true, -17);
        s.value(1, 1, 0x30, true, 12);
        s.value(1, 1, 0x38, true, 2);
        s.value(1, 1, 0x38, true, -1);
        assert_eq!(s.counts, [12, -17]);
        assert_eq!(s.reports, [(0, 240), (0, -120)]);
        for _ in 2..LIMIT {
            s.value(1, 1, 0x38, true, 1);
        }
        assert!(!s.failed);
        s.value(1, 1, 0x38, true, 1);
        assert!(s.failed);
        assert_eq!(s.reports.len(), LIMIT);
    }
    #[test]
    fn detach_forgets_earlier_wheel_deltas_and_motion_but_keeps_fresh_input() {
        let mut s = State::default();
        s.value(7, 1, 0x30, false, 245);
        assert!(s.devices.is_empty());
        s.value(1, 1, 0x31, true, 10);
        s.value(2, 1, 0x38, true, -2);
        s.value(3, 9, 2, false, 1);
        assert_eq!(s.devices.len(), 3);
        s.detach(7);
        assert!(!s.removed);
        assert_eq!(s.reports[0].1, -240);
        s.detach(2);
        s.value(1, 1, 0x30, true, 8);
        s.value(1, 1, 0x38, true, 1);
        assert_eq!(s.counts, [8, 0]);
        assert_eq!(s.reports, [(0, 0), (2, 0), (2, 120)]);
        s.detach(3);
        s.detach(1);
        assert!(s.devices.is_empty());
        assert_eq!(s.reports.last(), Some(&(0, 0)));
        assert!(s.reports.iter().all(|&(_, v)| v == 0));
    }
    #[test]
    fn trackpad_or_diagonal_scroll_keeps_the_whole_event() {
        assert_eq!(Buttons::discrete_scroll(4, 0, 1), 0);
        assert_eq!(Buttons::discrete_scroll(-1, -2, 0), 0);
        assert_eq!(Buttons::discrete_scroll(-1, 0, 0), -1);
    }
    #[test]
    fn held_drag_and_release_follow_press_despite_policy_change() {
        // The original button-down preceded the event tap. Its drag and
        // release must still reach the app that received the press.
        let mut d = Buttons::new(1 | 4 | 32, 1);
        assert!(!d.suppress(6, 0, 0));
        assert!(!d.suppress(2, 0, 0));
        assert_eq!(d.held, 0);
        assert!(d.suppress(1, 0, 0));
        assert!(!d.suppress(3, 1, 0));
        assert!(d.suppress(25, 2, 0));
        assert!(!d.suppress(25, 9, 0));
        assert!(d.suppress(22, 0, 1));
        assert!(!d.suppress(22, 0, -1));
        assert!(!d.suppress(22, 0, 0));
        d.mask = 2;
        assert!(d.suppress(6, 0, 0));
        assert!(!d.suppress(7, 1, 0));
        assert!(d.suppress(27, 2, 0));
        assert!(d.suppress(2, 0, 0));
        assert!(!d.suppress(4, 1, 0));
        assert!(d.suppress(26, 2, 0));
        assert_eq!(d.held, 0);
        assert!(!d.suppress(1, 0, 0));
    }
}
