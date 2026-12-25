//! Fixed-calibration HERO84 only. Producers do no file I/O, formatting or
//! blocking. Only a regular support snapshot may export this history.
use halljoy_mapping::vendor_hid::hero::Reading;
use std::{
    collections::VecDeque,
    io::Write,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

const CAPACITY: usize = 2048;
#[derive(Clone, Copy)]
struct Sample {
    session: u64,
    ms: u64,
    reading: Reading,
}
pub(super) struct Queue {
    pending: Mutex<VecDeque<Sample>>,
    ready: AtomicBool,
    overwritten: AtomicU64,
    busy: AtomicU64,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            pending: Mutex::new(VecDeque::with_capacity(CAPACITY)),
            ready: AtomicBool::new(false),
            overwritten: AtomicU64::default(),
            busy: AtomicU64::default(),
        }
    }
}

// One producer per device session. Never merge a reconnected position
// with observations made before unplugging or recalibration.
pub(super) struct Writer {
    source: Arc<super::Evidence>,
    session: u64,
    previous: Box<[Option<(u64, Reading)>; 256]>,
}

impl Writer {
    pub(super) fn new(source: Arc<super::Evidence>, session: u64) -> Self {
        source.hero.get_or_init(Queue::default);
        Self {
            source,
            session,
            previous: Box::new([None; 256]),
        }
    }
    pub(super) fn record(&mut self, values: &[Reading]) {
        self.record_at(values, super::START.elapsed().as_millis() as u64);
    }
    fn record_at(&mut self, values: &[Reading], ms: u64) {
        let queue = self.source.hero.get().expect("HERO trace queue");
        // Even for a full poll, try the queue at most once. Leave the last
        // accepted sample intact on contention so the next valid packet retries.
        let mut pending = None;
        let mut missed = 0;
        for &reading in values {
            let last = &mut self.previous[usize::from(reading.position)];
            if last.is_some_and(|(at, old)| !reading.changed_since(old, ms.saturating_sub(at))) {
                continue;
            }
            let Some(rows) = pending.get_or_insert_with(|| queue.pending.try_lock().ok()) else {
                missed += 1;
                continue;
            };
            if rows.len() == CAPACITY {
                rows.pop_front();
                queue.overwritten.fetch_add(1, Ordering::Relaxed);
            }
            rows.push_back(Sample {
                session: self.session,
                ms,
                reading,
            });
            *last = Some((ms, reading));
        }
        if missed != 0 {
            queue.busy.fetch_add(missed, Ordering::Relaxed);
        }
        if pending.is_some() {
            drop(pending);
            queue.ready.store(true, Ordering::Release);
        }
    }
}

#[derive(Default)]
pub(super) struct History {
    spare: VecDeque<Sample>,
    samples: VecDeque<Sample>,
    overwritten: u64,
    busy: u64,
    evicted: u64,
}
impl History {
    pub(super) fn active(&self) -> bool {
        !self.samples.is_empty() || self.busy != 0
    }
    pub(super) fn collect(&mut self, queue: &Queue) {
        if !queue.ready.swap(false, Ordering::AcqRel) {
            return;
        }
        // Allocation, eviction and formatting are all outside the queue lock.
        if self.spare.capacity() < CAPACITY {
            self.spare.reserve_exact(CAPACITY);
        }
        {
            let mut pending = queue.pending.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::swap(&mut self.spare, &mut *pending);
            self.overwritten = queue.overwritten.load(Ordering::Relaxed);
            self.busy = queue.busy.load(Ordering::Relaxed);
        }
        let evict = (self.samples.len() + self.spare.len()).saturating_sub(CAPACITY);
        self.evicted += evict as u64;
        self.samples.drain(..evict);
        self.samples.extend(self.spare.drain(..));
    }
    pub(super) fn append(&self, out: &mut Vec<u8>, time: u128) {
        if self.overwritten != 0 || self.busy != 0 || self.evicted != 0 {
            writeln!(
                out,
                "uptime_ms={time} evidence.hero84.trace_loss overwritten={} busy={} evicted={}",
                self.overwritten, self.busy, self.evicted
            )
            .unwrap();
        }
        for sample in &self.samples {
            let r = sample.reading;
            writeln!(out,"uptime_ms={} evidence.hero84.travel session={} sample_ms={} position={} raw_adc={} saved_released={} saved_bottom={} depth={} published={} scanner_lock={}",sample.ms,sample.session,sample.ms,r.position,r.adc,r.released,r.bottom,r.depth,u8::from(r.adc!=0),u8::from(r.scanner_lock)).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Evidence, Regular, Status, snapshot};
    use super::*;

    fn half() -> Reading {
        Reading {
            position: 43,
            adc: 7500,
            released: 10000,
            bottom: 5000,
            depth: 0.5,
            scanner_lock: false,
        }
    }

    #[test]
    fn sensor_history_is_regular_only_and_per_session() {
        let source = Arc::new(Evidence::default());
        assert!(source.hero.get().is_none());
        let mut first = Writer::new(Arc::clone(&source), 15);
        first.record_at(&[half()], 100);
        let varied = Reading {
            adc: 7499,
            depth: 0.5002,
            ..half()
        };
        first.record_at(&[varied], 131);
        first.record_at(&[varied], 132);
        for (i, sample) in [
            Reading {
                adc: 5000,
                depth: 1.,
                ..half()
            },
            Reading {
                scanner_lock: true,
                ..half()
            },
            Reading {
                adc: 0,
                depth: 0.,
                ..half()
            },
        ]
        .into_iter()
        .enumerate()
        {
            first.record_at(&[sample], 133 + i as u64);
        }
        let mut second = Writer::new(Arc::clone(&source), 16);
        second.record_at(&[half()], 136);
        let mut regular = Regular::default();
        let q = source.hero.get().unwrap();
        regular.hero.collect(q);
        regular.hero.collect(q);
        let report = |trace| {
            String::from_utf8(
                snapshot(4, Status::default(), Ok(vec![]), &Default::default(), trace).0,
            )
            .unwrap()
        };
        let text = report(Some(&regular));
        assert!(
            text.contains("hero84_travel_trace=1")
                && text.contains("privacy=hero84_sensor_positions_")
        );
        assert_eq!(text.matches("evidence.hero84.travel ").count(), 6);
        assert!(!text.contains("sample_ms=131 "));
        assert!(text.contains("session=15 sample_ms=132 position=43 raw_adc=7499 saved_released=10000 saved_bottom=5000 depth=0.5002 published=1 scanner_lock=0"));
        assert!(text.contains("depth=0.5 published=1 scanner_lock=1"));
        assert!(
            text.contains("raw_adc=0 saved_released=10000 saved_bottom=5000 depth=0 published=0")
        );
        assert!(text.contains("session=16 sample_ms=136"));
        let midi_only = report(None);
        assert!(midi_only.contains("hero84_travel_trace=0"));
        assert!(!midi_only.contains("evidence.hero84.") && !midi_only.contains("raw_adc="));
    }
    #[test]
    fn bounded_queue_retries_busy_producer_and_tracks_distinct_history_loss() {
        let source = Arc::new(Evidence::default());
        let mut w = Writer::new(Arc::clone(&source), 2);
        let q = source.hero.get().unwrap();
        let mut h = History::default();
        {
            let _held = q.pending.lock().unwrap();
            w.record_at(
                &[
                    half(),
                    Reading {
                        position: 75,
                        ..half()
                    },
                ],
                0,
            );
        }
        w.record_at(&[half()], 1);
        h.collect(q);
        assert_eq!(h.samples.len(), 1);
        for ms in 2..=(CAPACITY as u64) + 4 {
            w.record_at(
                &[Reading {
                    scanner_lock: ms % 2 == 0,
                    ..half()
                }],
                ms,
            )
        }
        h.collect(q);
        assert_eq!(h.samples.len(), CAPACITY);
        assert_eq!(h.samples.front().unwrap().ms, 5);
        assert_eq!(h.samples.back().unwrap().ms, CAPACITY as u64 + 4);
        assert_eq!((h.busy, h.overwritten, h.evicted), (2, 3, 1));
        assert!(q.pending.lock().unwrap().capacity() >= CAPACITY);
        let mut text = Vec::new();
        h.append(&mut text, 5000);
        assert!(
            String::from_utf8(text)
                .unwrap()
                .contains("evidence.hero84.trace_loss overwritten=3 busy=2 evicted=1")
        );
    }
}
