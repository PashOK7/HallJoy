//! Decision for one configured key. Quartz tags repeats but cannot
//! identify which keyboard produced one. Keep ordinary presses visible
//! while an independently verified binding on another USB device is held.
use crate::key_codes::same_sample;

#[derive(Clone, Copy, Default)]
pub(super) struct Claim {
    owner: Option<usize>,
    ordinary: bool,
}
impl Claim {
    pub(super) fn idle(&self) -> bool {
        self.owner.is_none() && !self.ordinary
    }

    pub(super) fn repeat(&self, held: impl FnOnce(usize) -> bool) -> bool {
        !self.ordinary && self.owner.is_some_and(held)
    }

    pub(super) fn transition(
        &mut self,
        down: bool,
        block: bool,
        ns: u64,
        clock: (u32, u32),
        devices: impl Iterator<Item = Option<(u64, bool)>>,
    ) -> (bool, bool) {
        let mut matched = None;
        let mut multiple = false;
        let mut still_held = false;
        let mut any_held = false;
        for (index, sample) in devices.enumerate() {
            let Some((ticks, held)) = sample else {
                continue;
            };
            if Some(index) == self.owner {
                still_held = held;
            }
            any_held |= held;
            if held == down && same_sample(ns, ticks, clock.0, clock.1) {
                multiple |= matched.replace(index).is_some();
            }
        }
        let source = if multiple { None } else { matched };
        if !down {
            let paired = self.owner.is_some() && self.owner == source;
            if paired || !still_held {
                self.owner = None;
            }
            if !paired {
                self.ordinary = false;
            }
            return (paired, false);
        }
        if block
            && let Some(source) = source
            && self.owner.is_none_or(|owner| owner == source)
        {
            self.owner = Some(source);
            return (true, false);
        }
        self.ordinary = true;
        // An overlapping key on a second keyboard is not a permission fault.
        (
            false,
            block && (multiple || (any_held && self.owner.is_none())),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn change(claim: &mut Claim, down: bool, ns: u64, ticks: u64, held: bool) -> (bool, bool) {
        claim.transition(down, true, ns, (125, 3), [Some((ticks, held))].into_iter())
    }

    #[test]
    fn exact_pairs_suppress_repeats_until_release() {
        let mut claim = Claim::default();
        assert!(claim.idle());
        assert_eq!(change(&mut claim, true, 125, 3, true), (true, false));
        assert!(claim.repeat(|d| d == 0));
        assert!(!claim.repeat(|_| false));
        assert_eq!(change(&mut claim, false, 250, 6, false), (true, false));
        assert!(claim.idle());
        assert!(!claim.repeat(|_| true));
    }

    #[test]
    fn ordinary_keyboard_can_type_and_repeat_the_same_letter_in_both_orders() {
        for first in [true, false] {
            for release_first in [true, false] {
                let mut claim = Claim::default();
                if first {
                    assert_eq!(change(&mut claim, true, 60, 0, false), (false, false));
                }
                assert_eq!(change(&mut claim, true, 125, 3, true), (true, false));
                if !first {
                    assert_eq!(change(&mut claim, true, 500, 3, true), (false, false));
                }
                assert!(!claim.repeat(|_| true));
                if release_first {
                    assert_eq!(change(&mut claim, false, 750, 3, true), (false, false));
                    assert!(claim.repeat(|_| true));
                }
                assert_eq!(change(&mut claim, false, 1000, 24, false), (true, false));
                if !release_first {
                    assert!(!claim.repeat(|_| true));
                    assert_eq!(change(&mut claim, false, 1250, 24, false), (false, false));
                }
                assert!(claim.idle());
            }
        }
    }

    #[test]
    fn ambiguous_unavailable_or_stale_hardware_is_never_suppressed() {
        let mut claim = Claim::default();
        let same = Some((3, true));
        assert_eq!(
            claim.transition(true, true, 125, (125, 3), [same, same].into_iter()),
            (false, true)
        );
        assert!(!claim.repeat(|_| true));
        assert_eq!(
            claim.transition(false, true, 160, (125, 3), [None, None].into_iter()),
            (false, false)
        );
        assert_eq!(change(&mut claim, true, 130, 3, true), (false, true));
        assert_eq!(change(&mut claim, false, 250, 6, false), (false, false));
        assert_eq!(
            claim.transition(true, false, 125, (125, 3), [same].into_iter()),
            (false, false)
        );
        assert!(!claim.repeat(|_| true));
    }

    #[test]
    fn a_disconnected_reader_cannot_hold_an_old_repeat_claim() {
        let mut claim = Claim::default();
        assert!(change(&mut claim, true, 125, 3, true).0);
        assert!(
            !claim
                .transition(false, true, 250, (125, 3), [None].into_iter())
                .0
        );
        assert!(claim.idle());
        assert!(!claim.repeat(|_| true));
    }
}
