//! Only mapped MIDI controls may enter this short-lived queue. The desktop
//! filter and source reader can both publish the same physical edge. Consume
//! those edges before an attack or on a control-only wake, never in the UI.
use super::Settings;
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}};

const CAPACITY: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(in crate::platform) enum Edge {
    #[default]
    Release,
    Gate(u16, bool),
}

#[derive(Default, Clone, Copy)]
struct Physical {
    tick: Option<u32>,
    // Per-edge producer bits suppress a late raw echo of a complete tap in
    // the same millisecond without rejecting a second tap on the first path.
    sources: [u8; 2],
    held: bool,
}

impl Physical {
    fn changed(&mut self, tick: u32, down: bool, raw: bool) -> bool {
        if let Some(last) = self.tick && (tick.wrapping_sub(last) as i32) < 0 { return false; }
        if self.tick != Some(tick) {
            self.tick = Some(tick);
            self.sources = [0; 2];
        }
        let bit = 1 << (raw as u8);
        let seen = &mut self.sources[usize::from(down)];
        if *seen != 0 && *seen & bit == 0 {
            *seen |= bit;
            return false;
        }
        *seen |= bit;
        std::mem::replace(&mut self.held, down) != down
    }
}

struct Pending {
    gates: [Physical; 232],
    items: [Edge; CAPACITY],
    len: usize,
}

pub(in crate::platform) struct Digital {
    keys: [u64; 4],
    pending: AtomicBool,
    #[cfg(windows)]
    needs_seed: AtomicBool,
    state: Mutex<Pending>,
}

impl Digital {
    pub(in crate::platform) fn new(settings: &Settings) -> Option<Arc<Self>> {
        let mut keys = [0; 4];
        for hid in settings.digital_controls() { keys[hid as usize / 64] |= 1 << (hid % 64); }
        if keys == [0; 4] { return None; }
        Some(Arc::new(Self {
            #[cfg(windows)]
            needs_seed: AtomicBool::new(true),
            keys, pending: AtomicBool::new(false),
            state: Mutex::new(Pending {
                gates: [Physical::default(); 232], items: [Edge::Release; CAPACITY], len: 0,
            }),
        }))
    }

    fn accepts(&self, hid: u16) -> bool {
        hid < 232 && self.keys[hid as usize / 64] & (1 << (hid % 64)) != 0
    }

    pub(in crate::platform) fn seed(&self, hid: u16) {
        if !self.accepts(hid) { return; }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let gate = &mut state.gates[hid as usize];
        if gate.tick.is_none() { gate.held = true; }
    }

    // Only the first pending edge wakes the pump. The consumer moves the
    // batch out before touching a player, output queue, or diagnostic state.
    pub(in crate::platform) fn push(&self, hid: u16, down: bool, tick: u32, raw: bool) -> bool {
        if !self.accepts(hid) { return false; }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !state.gates[hid as usize].changed(tick, down, raw) { return false; }
        let i = state.len;
        if i == CAPACITY {
            // An incomplete pedal history must resolve to released. A held
            // key cannot turn auto-repeat into an attack after this reset.
            state.items[0] = Edge::Release;
            state.len = 1;
        } else {
            state.items[i] = Edge::Gate(hid, down);
            state.len += 1;
        }
        !self.pending.swap(true, Ordering::Release)
    }

    pub(in crate::platform) fn removed(&self, tick: u32) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        // Ignore an older removal arriving after a replacement keyboard has
        // already delivered fresh events. Release each earlier owner only.
        let mut wake = false;
        for hid in 4..232 {
            let key = &mut state.gates[hid];
            if !key.held || key.tick.is_some_and(|t| (tick.wrapping_sub(t) as i32) < 0) { continue; }
            *key = Physical { tick: Some(tick), ..Default::default() };
            let i = state.len;
            if i == CAPACITY {
                state.items[0] = Edge::Release;
                state.len = 1;
            } else {
                state.items[i] = Edge::Gate(hid as u16, false);
                state.len += 1;
            }
            wake = true;
        }
        wake && !self.pending.swap(true, Ordering::Release)
    }

    pub(super) fn take(&self) -> impl Iterator<Item = Edge> {
        let mut items = [Edge::Release; CAPACITY];
        let mut len = 0;
        if self.pending.load(Ordering::Acquire) {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            len = std::mem::take(&mut state.len);
            items[..len].copy_from_slice(&state.items[..len]);
            self.pending.store(false, Ordering::Release);
        }
        items.into_iter().take(len)
    }

    pub(super) fn reset(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.len = 0;
        state.gates.fill(Physical::default());
        #[cfg(windows)]
        self.needs_seed.store(true, Ordering::Release);
        self.pending.store(false, Ordering::Release);
    }

    #[cfg(windows)]
    pub(in crate::platform) fn rearm(&self) -> bool { self.needs_seed.swap(false, Ordering::AcqRel) }

    pub(in crate::platform) fn ready(&self) -> bool { self.pending.load(Ordering::Acquire) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use halljoy_mapping::gamepad_profile::ProfileDocument;

    fn mapped() -> Arc<Digital> {
        let mut d = ProfileDocument::default();
        for (key, value) in [("Enabled", 1), ("ControlBindings", 1), ("K4", 61),
                              ("ControlK44", 2051), ("ControlK225", 2049)] {
            d.set("Midi", key, value);
        }
        Digital::new(&Settings::from_profile(&d).unwrap()).unwrap()
    }

    #[test]
    fn digital_controls_filter_repeats_raw_echoes_and_older_ticks_across_wrap() {
        let q = mapped();
        q.seed(44);
        assert!(!q.push(4, true, 1, false));
        assert!(!q.push(44, true, u32::MAX - 1, true));
        assert!(q.push(44, false, u32::MAX, false));
        assert_eq!(q.take().collect::<Vec<_>>(), [Edge::Gate(44, false)]);
        assert!(q.push(44, true, 0, false));
        q.push(44, false, 0, false);
        q.push(44, true, 0, true);
        q.push(44, false, 0, true);
        q.push(44, true, u32::MAX, true);
        assert_eq!(q.take().collect::<Vec<_>>(), [Edge::Gate(44, true), Edge::Gate(44, false)]);
        assert!(!q.ready());
        q.push(225, true, 2, false);
        q.push(225, true, 3, true);
        q.removed(1);
        q.removed(4);
        assert_eq!(q.take().collect::<Vec<_>>(), [Edge::Gate(225, true), Edge::Gate(225, false)]);
    }

    #[test]
    fn overflow_and_profile_reset_never_leave_the_pedal_down() {
        let q = mapped();
        for i in 0..=CAPACITY { q.push(44, i % 2 == 0, i as u32, false); }
        assert_eq!(q.take().collect::<Vec<_>>(), [Edge::Release]);
        assert!(!q.push(44, true, 500, false));
        assert!(q.push(44, false, 501, false));
        q.reset();
        assert!(!q.ready());
        assert_eq!(q.take().count(), 0);
    }
}
