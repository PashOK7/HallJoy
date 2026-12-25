//! Digital state is evidence of missing samples, never a depth source.
//! A0 only carries one changed descriptor per packet, so global silence
//! while the keys are stationary is normal.
use super::{DESCRIPTORS, FORCED_SWEEP, Matrix, RELEASE_DEBOUNCE, Transport, wasd};
use crate::{KEY_COUNT, madlions::halljoy_mad68pr_edge_matches};
use std::time::Duration;

const LEAD: Duration = Duration::from_millis(250);
const ALIVE: Duration = Duration::from_millis(350);
const STARVED: Duration = Duration::from_secs(3);

#[derive(Clone, Copy)]
pub(super) struct Edge {
    pub at: Duration,
    pub down: bool,
    extended: bool,
}

impl Matrix {
    pub(super) fn transition(&mut self, slot: usize, down: bool, now: Duration) {
        let key = &mut self.values[slot];
        let leading = key.observed
            && now >= key.at
            && now - key.at <= LEAD
            && halljoy_mad68pr_edge_matches(down.into(), key.threshold, key.raw, key.raw) != 0;
        key.edge = (!leading).then_some(Edge {
            at: now,
            down,
            extended: false,
        });
        // Only a valid A0 for this exact position or an agreeing leading
        // value can relinquish the gate. A different key cannot release it.
        let mute = !leading;
        self.dirty |= key.muted != mute && key.raw != 0;
        key.muted = mute;
        if mute {
            self.pending |= 1u128 << slot;
        } else {
            self.pending &= !(1u128 << slot);
        }
    }

    pub(super) fn expire(&mut self, now: Duration) -> bool {
        let age = now.saturating_sub(self.latest);
        let mut recover = false;
        let mut slots = self.pending;
        while slots != 0 {
            let slot = slots.trailing_zeros() as usize;
            slots &= slots - 1;
            let hid = DESCRIPTORS[slot].1;
            let key = &mut self.values[slot];
            let Some(edge) = &mut key.edge else { continue };
            let base = if edge.at < self.start + FORCED_SWEEP {
                Duration::from_millis(1600)
            } else {
                Duration::from_millis(1000)
            };
            let waited = now.saturating_sub(edge.at);
            if waited < base {
                continue;
            }
            edge.extended |= age <= ALIVE;
            if edge.extended && waited < STARVED {
                continue;
            }
            key.edge = None;
            self.pending &= !(1u128 << slot);
            // Keep every healthy channel. Remapped non-WASD positions
            // are not evidence that the whole stream needs restarting.
            recover |= wasd(hid) && age > STARVED;
        }
        recover
    }
}

#[derive(Default)]
pub(super) struct Digital {
    prior: Option<u128>,
    pub available: bool,
}
impl Digital {
    pub fn start(io: &mut impl Transport) -> Self {
        let mut digital = Self::default();
        digital.prior = digital.sample(io);
        digital.available = digital.prior.is_some();
        digital
    }

    fn sample(&self, io: &mut impl Transport) -> Option<u128> {
        let mut down = [false; KEY_COUNT];
        io.keyboard_state(&mut down).ok()?;
        let mut bits = 0u128;
        for (slot, &(_, hid)) in DESCRIPTORS.iter().enumerate() {
            if hid != 0 && down[hid as usize] {
                bits |= 1u128 << slot;
            }
        }
        Some(bits)
    }

    pub fn update(&mut self, io: &mut impl Transport, state: &mut Matrix) -> bool {
        if !self.available {
            return false;
        }
        let Some(next) = self.sample(io) else {
            // Access was lost. Never synthesize releases or rearm from a
            // partial snapshot. A previously gated key still needs fresh A0.
            self.available = false;
            return false;
        };
        let now = io.now();
        let mut changed = self.prior.replace(next).unwrap_or(next) ^ next;
        if state.ready() {
            while changed != 0 {
                let slot = changed.trailing_zeros() as usize;
                changed &= changed - 1;
                if state.full || wasd(DESCRIPTORS[slot].1) {
                    state.transition(slot, next & (1u128 << slot) != 0, now);
                }
            }
        }
        state.expire(now)
    }
}

/// The first arm is separate from the two permitted recovery attempts
/// in a rolling minute. Wait in the normal read loop so input continues
/// while the user is holding a key or the scanner catches up.
#[derive(Default)]
pub(super) struct Recovery {
    history: [Option<Duration>; 2],
    pending: bool,
    idle: Option<Duration>,
}
impl Recovery {
    pub fn schedule(&mut self, now: Duration) {
        if self.history[0].is_none_or(|old| now >= old + Duration::from_secs(60)) {
            self.pending = true;
        }
    }

    pub fn cancel(&mut self) {
        self.pending = false;
        self.idle = None;
    }

    pub fn defer(&mut self) {
        self.idle = None;
    }

    pub fn permitted(&mut self, io: &impl Transport) -> bool {
        if !self.pending {
            return false;
        }
        if !matches!(io.keyboard_released(), Ok(true)) {
            self.idle = None;
            return false;
        }
        let now = io.now();
        now.saturating_sub(*self.idle.get_or_insert(now)) >= RELEASE_DEBOUNCE
    }

    pub fn record(&mut self, now: Duration) {
        self.history = [self.history[1], Some(now)];
        self.cancel();
    }
}
