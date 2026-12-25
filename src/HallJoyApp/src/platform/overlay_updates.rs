//! Single publisher (the input mixer), independent loopback readers. No
//! reader, not even a descheduled one, can retain a lock on the input path.
//! A scene change can invalidate cursors concurrently with a depth report.
use halljoy_mapping::{Depths, KEY_COUNT, overlay_http::CLIENT_LIMIT};
use std::sync::{
    Mutex, atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*, fence},
    mpsc::{self, Receiver, SyncSender},
};
use std::time::{Duration, Instant};

pub(crate) const OVERLAY_WINDOW: usize = 16;
const SCENE: u64 = 1 << 48;
const INDEX: u64 = SCENE - 1;
const BUSY: u64 = u64::MAX;
const TIMEOUT: Duration = Duration::from_secs(1);
const _: () = assert!(OVERLAY_WINDOW.is_power_of_two() && CLIENT_LIMIT <= 32);

struct Report {
    number: AtomicU64,
    time: AtomicU64,
    available: AtomicBool,
    values: [AtomicU32; KEY_COUNT],
}

impl Report {
    fn empty() -> Self {
        Self {
            number: AtomicU64::new(BUSY),
            time: 0.into(),
            available: false.into(),
            values: [const { AtomicU32::new(0) }; KEY_COUNT],
        }
    }

    fn store(&self, revision: u64, elapsed: Duration, value: Option<&Depths>) {
        // Every payload word is atomic. If a reader sees *any* word from the
        // new write, the paired fences force its final tag check past BUSY.
        self.number.store(BUSY, Relaxed);
        fence(Release);
        self.time.store(elapsed.as_nanos() as u64, Relaxed);
        self.available.store(value.is_some(), Relaxed);
        if let Some(depths) = value {
            for (dst, src) in self.values.iter().zip(depths) { dst.store(src.to_bits(), Relaxed); }
        }
        self.number.store(revision & INDEX, Release);
    }

    fn load(&self, revision: u64) -> Option<(Option<Depths>, Duration)> {
        let tag = revision & INDEX;
        if self.number.load(Acquire) != tag { return None; }
        let time = Duration::from_nanos(self.time.load(Relaxed));
        let sample = self.available.load(Relaxed).then(|| {
            std::array::from_fn(|i| f32::from_bits(self.values[i].load(Relaxed)))
        });
        fence(Acquire);
        (self.number.load(Relaxed) == tag).then_some((sample, time))
    }
}

// One coalescing wake token per concurrent HTTP request. The receiver mutex
// only allocates slots among readers. No publisher ever takes this mutex.
struct Waiter {
    tx: SyncSender<()>,
    rx: Mutex<Receiver<()>>,
}

impl Default for Waiter {
    fn default() -> Self {
        let (tx, rx) = mpsc::sync_channel(1);
        Self { tx, rx: Mutex::new(rx) }
    }
}

pub(crate) struct OverlayUpdates {
    start: Instant,
    revision: AtomicU64,
    reports: Box<[Report]>,
    waiting: AtomicU32,
    waiters: [Waiter; CLIENT_LIMIT],
}

impl Default for OverlayUpdates {
    fn default() -> Self {
        Self {
            start: Instant::now(),
            revision: 0.into(),
            reports: (0..OVERLAY_WINDOW).map(|_| Report::empty()).collect(),
            waiting: 0.into(),
            waiters: std::array::from_fn(|_| Waiter::default()),
        }
    }
}

impl OverlayUpdates {
    pub(crate) fn attach(&self, sample: Option<Depths>) {
        self.reports[0].store(0, self.start.elapsed(), sample.as_ref());
    }

    fn report(&self, n: u64) -> &Report { &self.reports[n as usize % OVERLAY_WINDOW] }

    // Only the mixer writes the low bits. advance() never changes them.
    pub(crate) fn publish(&self, sample: Option<Depths>) {
        let next = self.revision.load(Relaxed).wrapping_add(1);
        self.report(next).store(next, self.start.elapsed(), sample.as_ref());
        self.signal(1);
    }

    pub(crate) fn advance(&self) { self.signal(SCENE); }

    fn signal(&self, step: u64) {
        self.revision.fetch_add(step, SeqCst);
        let mut bits = self.waiting.swap(0, SeqCst);
        while bits != 0 {
            let slot = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            let _ = self.waiters[slot].tx.try_send(());
        }
    }

    fn wait_after(&self, after: u64, stopped: &AtomicBool) {
        if self.revision.load(Acquire) != after || stopped.load(Relaxed) { return; }
        for (i, waiter) in self.waiters.iter().enumerate() {
            let Ok(rx) = waiter.rx.try_lock() else { continue };
            let bit = 1 << i;
            let until = Instant::now() + TIMEOUT;
            // Publish interest before rechecking. Either the producer sees
            // this bit, or this client sees the newer revision before parking.
            self.waiting.fetch_or(bit, SeqCst);
            while self.revision.load(SeqCst) == after && !stopped.load(Relaxed) {
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() || rx.recv_timeout(left).is_err() { break; }
            }
            self.waiting.fetch_and(!bit, SeqCst);
            return;
        }
    }

    #[cfg(test)]
    pub(crate) fn current(&self) -> u64 { self.revision.load(Acquire) }

    pub(crate) fn receive(&self, after: Option<u64>, stopped: &AtomicBool,
        mut missed: Option<&mut Vec<Depths>>) -> (u64, Option<Depths>, Option<Instant>) {
        if let Some(frames) = &mut missed { frames.clear(); }
        if let Some(n) = after { self.wait_after(n, stopped); }
        let (revision, sample, time) = loop {
            let revision = self.revision.load(Acquire);
            if let Some((sample, time)) = self.report(revision).load(revision) {
                break (revision, sample, time);
            }
            // The producer lapped this reader. Retry only the newest report.
            if stopped.load(Relaxed) || self.revision.load(Acquire) == revision {
                return (revision, None, None);
            }
        };
        if let (Some(after), Some(frames), Some(_)) = (after, missed, &sample) {
            let count = revision.wrapping_sub(after);
            if (2..OVERLAY_WINDOW as u64).contains(&count) && count <= frames.capacity() as u64 {
                // The first sample is the old visible level. Refuse a partial
                // history, a scene change, a disconnect or a stale excursion.
                for i in 0..count {
                    let n = after.wrapping_add(i);
                    let Some((Some(data), at)) = self.report(n).load(n) else { frames.clear(); break };
                    if i == 1 && (self.start + at).elapsed() > Duration::from_millis(40) {
                        frames.clear();
                        break;
                    }
                    frames.push(data);
                }
            }
        }
        (revision, sample, after.filter(|n| *n != revision).map(|_| self.start + time))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::Barrier, thread};

    #[test]
    fn publisher_can_wrap_while_every_loopback_receiver_is_suspended() {
        let q = OverlayUpdates::default();
        q.attach(None);
        // Keep every reader-side guard and token occupied on this thread.
        let held: Vec<_> = q.waiters.iter().map(|w| w.rx.lock().unwrap()).collect();
        for n in 1..=OVERLAY_WINDOW * 4 {
            q.waiting.store(u32::MAX >> (32 - CLIENT_LIMIT), Release);
            q.publish(Some([n as f32; KEY_COUNT]));
        }
        for r in &held { assert_eq!(r.try_iter().count(), 1); }
        drop(held);
        let mut history = Vec::with_capacity(OVERLAY_WINDOW);
        let (rev, sample, _) = q.receive(Some(0), &AtomicBool::new(false), Some(&mut history));
        assert_eq!(rev, (OVERLAY_WINDOW * 4) as u64);
        assert!(history.is_empty());
        assert_eq!(sample.unwrap(), [rev as f32; KEY_COUNT]);
        q.publish(None);
        q.publish(Some([0.; KEY_COUNT]));
        q.receive(Some(rev), &AtomicBool::new(false), Some(&mut history));
        assert!(history.is_empty(), "never join a tap across a disconnect");
        let before = q.current();
        q.publish(Some([1.; KEY_COUNT]));
        q.advance();
        q.publish(Some([0.; KEY_COUNT]));
        q.receive(Some(before), &AtomicBool::new(false), Some(&mut history));
        assert!(history.is_empty(), "never join a tap across scenes");
    }

    #[test]
    fn readers_never_mix_different_frames_or_miss_the_final_release() {
        let q = OverlayUpdates::default();
        let start = Barrier::new(3);
        let stopped = AtomicBool::new(false);
        q.attach(Some([0.; KEY_COUNT]));
        thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    start.wait();
                    let mut cursor = 0;
                    while cursor < 513 {
                        let (revision, sample, _) = q.receive(Some(cursor), &stopped, None);
                        assert!(revision >= cursor);
                        if revision == 513 {
                            assert_eq!(sample.unwrap(), [0.; KEY_COUNT]);
                        } else {
                            assert!(sample.unwrap().iter().all(|n| *n == revision as f32));
                        }
                        cursor = revision;
                    }
                });
            }
            start.wait();
            for index in 1..=512 {
                q.publish(Some([index as f32; KEY_COUNT]));
                if index % 20 == 0 { thread::yield_now(); }
            }
            q.publish(Some([0.; KEY_COUNT]));
        });
    }
}
