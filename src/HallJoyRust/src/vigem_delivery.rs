use crate::vigem_transport::Report;

pub(crate) const XUSB_BUTTONS: [u16; 15] = [
    0x1000, 0x2000, 0x4000, 0x8000, // A, B, X, Y
    0x0100, 0x0200, 0x0020, 0x0010, 0x0400, // shoulders, Back, Start, Guide
    0x0040, 0x0080, 0x0001, 0x0002, 0x0004, 0x0008, // sticks, D-pad
];

pub fn xusb_buttons(buttons: u64) -> u16 {
    let mut encoded = 0;
    for (index, mask) in XUSB_BUTTONS.into_iter().enumerate() {
        if buttons & (1 << index) != 0 {
            encoded |= mask;
        }
    }
    encoded
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_xusb_encode_v1(
    buttons: u64,
    left_trigger: u8,
    right_trigger: u8,
    lx: i16,
    ly: i16,
    rx: i16,
    ry: i16,
    output: &mut Report,
) {
    *output = Report {
        buttons: xusb_buttons(buttons),
        left_trigger,
        right_trigger,
        lx,
        ly,
        rx,
        ry,
    };
}

#[repr(C)]
struct Scheduler {
    interval: u64,
    last_sent: u64,
    due: u64,
    sent_valid: u8,
    deferred: u8,
}

#[repr(u8)]
#[derive(Debug, PartialEq, Eq)]
enum Decision {
    NoChange,
    SendNow,
    DeferUntilDeadline,
}

impl Scheduler {
    fn reset(&mut self) {
        self.last_sent = 0;
        self.due = 0;
        self.sent_valid = 0;
        self.deferred = 0;
    }

    fn evaluate(&mut self, changed: bool, now: u64) -> Decision {
        let deadline = self.last_sent.saturating_add(self.interval);
        let decision = if !changed {
            Decision::NoChange
        } else if self.sent_valid == 0 || now >= deadline {
            Decision::SendNow
        } else {
            Decision::DeferUntilDeadline
        };
        let deferred = decision == Decision::DeferUntilDeadline;
        self.due = if deferred { deadline } else { 0 };
        self.deferred = u8::from(deferred);
        decision
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_vigem_scheduler_configure_v1(scheduler: &mut Scheduler, interval: u64) {
    scheduler.interval = interval.max(1);
    scheduler.reset();
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_vigem_scheduler_reset_v1(scheduler: &mut Scheduler) {
    scheduler.reset();
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_vigem_scheduler_evaluate_v1(
    scheduler: &mut Scheduler,
    changed: bool,
    now: u64,
) -> u8 {
    scheduler.evaluate(changed, now) as u8
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_vigem_scheduler_sent_v1(scheduler: &mut Scheduler, tick: u64) {
    scheduler.last_sent = tick;
    scheduler.due = 0;
    scheduler.sent_valid = 1;
    scheduler.deferred = 0;
}

const LEASE_TIMEOUT_MS: u64 = 200;

#[repr(u8)]
#[derive(Debug, PartialEq, Eq)]
enum LeaseState {
    Fresh,
    Grace,
    Stalled,
    WrongGeneration,
}

fn lease_state(
    now: u64,
    expected: u64,
    generation: u64,
    sequence: u64,
    tick: u64,
    ready: u64,
) -> LeaseState {
    if expected == 0 || (generation != 0 && generation != expected) {
        return LeaseState::WrongGeneration;
    }
    let current = generation == expected && sequence != 0;
    let anchor = if current { tick } else { ready };
    if now.saturating_sub(anchor) > LEASE_TIMEOUT_MS {
        LeaseState::Stalled
    } else if current {
        LeaseState::Fresh
    } else {
        LeaseState::Grace
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_vigem_lease_state_v1(
    now: u64,
    expected: u64,
    generation: u64,
    sequence: u64,
    tick: u64,
    ready: u64,
) -> u8 {
    lease_state(now, expected, generation, sequence, tick, ready) as u8
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_vigem_snapshot_admitted_v1(
    state: u8,
    snapshot: u64,
    current: u64,
    neutralized: u64,
) -> bool {
    state == LeaseState::Fresh as u8 && snapshot > neutralized && snapshot <= current
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_format_preserves_every_control_and_ignores_unknown_bits() {
        let mut report = Report::default();
        for (index, mask) in XUSB_BUTTONS.into_iter().enumerate() {
            halljoy_xusb_encode_v1(
                (1 << index) | (1 << 63),
                11,
                233,
                i16::MIN,
                i16::MAX,
                23,
                -42,
                &mut report,
            );
            assert_eq!(
                report,
                Report {
                    buttons: mask,
                    left_trigger: 11,
                    right_trigger: 233,
                    lx: i16::MIN,
                    ly: i16::MAX,
                    rx: 23,
                    ry: -42
                }
            );
        }
    }

    #[test]
    fn deferred_sends_saturate_and_return_to_neutral_without_a_stale_deadline() {
        let mut scheduler = Scheduler {
            interval: 100,
            last_sent: u64::MAX - 2,
            due: 0,
            sent_valid: 1,
            deferred: 0,
        };
        assert_eq!(
            scheduler.evaluate(true, u64::MAX - 1),
            Decision::DeferUntilDeadline
        );
        assert_eq!(scheduler.due, u64::MAX);
        assert_eq!(scheduler.evaluate(false, u64::MAX - 1), Decision::NoChange);
        assert_eq!(scheduler.due, 0);
        assert_eq!(scheduler.evaluate(true, u64::MAX), Decision::SendNow);
    }

    #[test]
    fn stale_snapshots_cannot_restore_a_report_after_neutralization() {
        let fresh = LeaseState::Fresh as u8;
        assert!(!halljoy_vigem_snapshot_admitted_v1(
            LeaseState::Stalled as u8,
            8,
            8,
            7
        ));
        assert!(!halljoy_vigem_snapshot_admitted_v1(fresh, 7, 8, 7));
        assert!(!halljoy_vigem_snapshot_admitted_v1(fresh, 9, 8, 7));
        assert!(halljoy_vigem_snapshot_admitted_v1(fresh, 8, 8, 7));
        assert_eq!(lease_state(9, 1, 1, 11, 10, 0), LeaseState::Fresh);
        assert_eq!(lease_state(211, 1, 1, 11, 10, 0), LeaseState::Stalled);
    }
}
