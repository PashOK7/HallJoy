//! Digital feedback for the keyboard drawing only. Keep the current ownership
//! per device on its input thread. Only the aggregate reaches the UI.
use super::commands::Commands;
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock, Weak, atomic::{AtomicBool, AtomicU64, Ordering}},
    time::{Duration, Instant},
};

#[derive(Default)]
pub(in crate::platform) struct Preview {
    held: [AtomicU64; 4],
    pending: AtomicBool,
    pub(super) target: OnceLock<Weak<Commands>>,
}

impl Preview {
    pub(in crate::platform) fn snapshot(&self, visible: bool) -> [u64; 4] {
        // Rearm before sampling so a racing release always gets another frame.
        self.pending.swap(!visible, Ordering::AcqRel);
        std::array::from_fn(|i| self.held[i].load(Ordering::Acquire))
    }

    fn publish(&self, keys: [u64; 4]) {
        let mut changed = false;
        for (word, next) in self.held.iter().zip(keys) {
            if word.load(Ordering::Relaxed) != next {
                word.store(next, Ordering::Release);
                changed = true;
            }
        }
        if changed && !self.pending.swap(true, Ordering::AcqRel)
            && let Some(target) = self.target.get().and_then(Weak::upgrade)
        {
            target.notify();
        }
    }
}

#[derive(Default)]
struct Keyboard {
    keys: [u64; 4],
    pause_until: Option<Instant>,
}

pub(super) struct Owners {
    devices: BTreeMap<usize, Keyboard>,
    display: Arc<Preview>,
}

impl Owners {
    pub(super) fn new(display: Arc<Preview>) -> Self {
        Self { devices: BTreeMap::new(), display }
    }

    pub(super) fn key(&mut self, device: usize, hid: u16, down: bool, now: Instant) -> bool {
        if device == 0 || !(1..256).contains(&hid) { return false; }
        let keyboard = if down {
            self.devices.entry(device).or_default()
        } else if let Some(keyboard) = self.devices.get_mut(&device) {
            keyboard
        } else { return false };
        // Pause has no dependable break packet. A repeat renews the pulse.
        if hid == 72 {
            if !down { return true; }
            keyboard.pause_until = Some(now + Duration::from_millis(150));
        }
        let word = &mut keyboard.keys[usize::from(hid / 64)];
        let mask = 1u64 << (hid % 64);
        if down { *word |= mask; } else { *word &= !mask; }
        // A release from one keyboard cannot release another owner's pedal.
        down || !self.held(hid)
    }

    pub(super) fn held(&self, hid: u16) -> bool {
        hid < 256 && self.devices.values().any(|d|
            d.keys[usize::from(hid / 64)] & (1 << (hid % 64)) != 0)
    }

    pub(super) fn removed(&mut self, device: usize) {
        self.devices.remove(&device);
    }

    pub(super) fn reset(&mut self) {
        self.devices.clear();
        self.display.publish([0; 4]);
    }

    // Publish once per bounded drain, including removal and timer-only wakes.
    pub(super) fn flush(&mut self, now: Instant) -> u32 {
        let mut delay = 500;
        let mut keys = [0; 4];
        for device in self.devices.values_mut() {
            if let Some(until) = device.pause_until {
                if now >= until {
                    device.keys[1] &= !(1 << (72 - 64));
                    device.pause_until = None;
                } else {
                    delay = delay.min((until - now).as_millis().max(1) as u32);
                }
            }
            for (dst, src) in keys.iter_mut().zip(device.keys) { *dst |= src; }
        }
        self.display.publish(keys);
        delay
    }
}

impl Drop for Owners {
    fn drop(&mut self) { self.display.publish([0; 4]); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digital_preview_tracks_owners_removal_pause_and_sink_loss() {
        let display = Arc::new(Preview::default());
        let target = Arc::new(Commands::default());
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        target.wake.set(tx).unwrap();
        display.target.set(Arc::downgrade(&target)).unwrap();
        let mut owners = Owners::new(display.clone());
        let now = Instant::now();
        for device in [1, 1, 2] { owners.key(device, 26, true, now); }
        owners.key(1, 229, true, now);
        owners.key(0, 5, true, now);
        owners.key(2, 0x409, true, now);
        assert_eq!(owners.flush(now), 500);
        rx.try_recv().unwrap();
        assert_eq!(display.snapshot(true), [1 << 26, 0, 0, 1 << 37]);
        owners.key(1, 26, false, now);
        owners.flush(now);
        assert!(rx.try_recv().is_err());
        owners.removed(2);
        owners.flush(now);
        rx.try_recv().unwrap();
        assert_eq!(display.snapshot(false), [0, 0, 0, 1 << 37]);
        owners.removed(1);
        owners.key(3, 72, true, now);
        owners.key(3, 72, false, now);
        assert_eq!(owners.flush(now), 150);
        assert!(rx.try_recv().is_err());
        assert_eq!(display.snapshot(true), [0, 256, 0, 0]);
        assert_eq!(owners.flush(now + Duration::from_millis(150)), 500);
        rx.try_recv().unwrap();
        assert_eq!(display.snapshot(true), [0; 4]);
        owners.key(3, 4, true, now);
        owners.flush(now);
        owners.reset();
        assert_eq!(display.snapshot(true), [0; 4]);
        owners.flush(now);
        assert_eq!(display.snapshot(true), [0; 4]);
        owners.key(3, 5, true, now);
        owners.flush(now);
        drop(owners);
        assert_eq!(display.snapshot(true), [0; 4]);
    }
}
