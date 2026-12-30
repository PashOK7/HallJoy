//! Scope suppression to matching transitions on verified USB parents.
//! Quartz does not provide a public USB identity field on keyboard events.
//! Missing, late and ambiguous hardware evidence always fails open.
use super::*;
use super::{
    events::{Event, Handler, Tap},
    hid_host::DigitalDevice,
};
use crate::key_codes::hid;
#[path = "key_gate.rs"]
mod key_gate;
use key_gate::Claim;
include!("../../HallJoyApp/src/platform/filter_policy.rs");

#[repr(C)]
struct Timebase {
    numer: u32,
    denom: u32,
}
unsafe extern "C" {
    fn mach_timebase_info(info: *mut Timebase) -> i32;
}

struct Gate {
    devices: Vec<DigitalDevice>,
    policy: Policy,
    owners: [Claim; 232],
    numer: u32,
    denom: u32,
    mismatch: bool,
}
impl Gate {
    fn new(roots: &BTreeSet<PathBuf>, policy: Policy) -> io::Result<Self> {
        let mut devices = Vec::new();
        for root in roots {
            let group = hid_host::digital_keyboards(root)?;
            if group.is_empty() {
                return Err(io::ErrorKind::NotFound.into());
            }
            devices.extend(group);
        }
        let mut clock = Timebase { numer: 0, denom: 0 };
        // SAFETY: Mach fills the two integers in this live structure.
        if unsafe { mach_timebase_info(&mut clock) } != 0 || clock.denom == 0 {
            return Err(io::Error::other("Missing HID timebase"));
        }
        Ok(Self {
            devices,
            policy,
            owners: [Claim::default(); 232],
            numer: clock.numer,
            denom: clock.denom,
            mismatch: false,
        })
    }
}
impl Handler for Gate {
    // Modifier flags affect other keys in the event stream and cannot be
    // safely rewritten as individual key presses by this adapter.
    const MASK: u64 = (1 << 10) | (1 << 11);
    fn suppress(&mut self, e: Event<'_>) -> bool {
        let Some(key) = hid(e.field(9)) else {
            return false;
        };
        if !matches!(e.kind, 10 | 11) || key >= self.owners.len() {
            return false;
        }
        let block = !PAUSE.load(Relaxed) && self.policy.blocked(key);
        let claim = &mut self.owners[key];
        if claim.idle() && (!block || e.kind == 11) {
            return false;
        }
        if e.kind == 10 && e.field(8) != 0 {
            return claim.repeat(|index| {
                self.devices[index]
                    .transition(key)
                    .is_some_and(|(_, down)| down)
            });
        }
        let (suppress, mismatch) = claim.transition(
            e.kind == 10,
            block,
            e.timestamp(),
            (self.numer, self.denom),
            self.devices.iter().map(|device| device.transition(key)),
        );
        self.mismatch |= mismatch;
        suppress
    }
}
pub(super) fn run(output: Output, wake: input_wake::Wake) {
    let source = wake.install();
    let mut revision = None;
    let mut roots = BTreeSet::new();
    let mut tap: Option<Tap<Gate>> = None;
    let mut retry = Instant::now();
    while !STOP.load(Relaxed) {
        let Ok((policy, focused, changed, previous)) = with_mixer(&output, |m| {
            let state = m.desktop.as_ref().unwrap();
            let changed = revision != Some(state.input_revision);
            if changed {
                revision = Some(state.input_revision);
                roots = m
                    .inputs
                    .iter()
                    .filter(|(_, v)| v.is_some())
                    .map(|(p, _)| p.clone())
                    .collect();
            }
            let policy = Policy::active(m);
            Ok((
                policy,
                policy.passthrough(state.filter_focus) || state.pending.is_some(),
                changed,
                state.filter_error,
            ))
        }) else {
            break;
        };
        let active = policy.keyboard_enabled() && !roots.is_empty() && !focused;
        if !active || changed {
            tap = None;
            retry = Instant::now();
        }
        if tap.as_ref().is_some_and(|t| !t.enabled()) {
            tap = None;
            retry = Instant::now() + Duration::from_secs(2);
        }
        if active && tap.is_none() && Instant::now() >= retry {
            tap = Gate::new(&roots, policy).and_then(Tap::install).ok();
            retry = Instant::now() + Duration::from_secs(2);
        }
        let mismatch = tap.as_ref().is_some_and(|t| {
            let mut gate = t.state();
            gate.policy = policy;
            gate.mismatch
        });
        let failed = active && (tap.is_none() || mismatch || (224..232).any(|h| policy.blocked(h)));
        if failed != previous {
            let _ = with_mixer(&output, |m| {
                m.desktop.as_mut().unwrap().relay_state(failed, false);
                Ok(())
            });
        }
        source.wait(Duration::from_millis(if active { 250 } else { 500 }));
    }
}
