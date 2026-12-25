//! Per-session counters. A report, a feature read, a decoded matrix row,
//! a complete scan and a published control change are different events.
//! No USB payload, key identity, depth or path is accepted by this API.
use std::{
    cell::RefCell,
    marker::PhantomData,
    rc::Rc,
    sync::{Arc, atomic::{AtomicU64, Ordering::Relaxed}},
    time::Instant,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { HidInput, FeatureRead, MatrixRow, MatrixScan }

impl Kind {
    pub const ALL: [Self; 4] = [Self::HidInput, Self::FeatureRead, Self::MatrixRow, Self::MatrixScan];
    pub fn id(self) -> &'static str {
        match self {
            Self::HidInput => "hid_input",
            Self::FeatureRead => "feature_read",
            Self::MatrixRow => "matrix_row",
            Self::MatrixScan => "matrix_scan",
        }
    }
}

#[derive(Default, Debug, Copy, Clone, PartialEq, Eq)]
pub struct Reading {
    pub count: u64,
    pub hz: u64,
    pub peak_hz: u64,
    pub age_ms: u64,
    pub max_gap_ms: u64,
}

// The HID worker and optional feature worker can both finish a GET.
// A packed window lets them advance one shared counter without a mutex.
const COUNT_BITS: u32 = 20;
const COUNT_MASK: u64 = (1 << COUNT_BITS) - 1;

#[derive(Default)]
struct Meter {
    count: AtomicU64,
    last: AtomicU64,
    window: AtomicU64,
    rate: AtomicU64,
    peak: AtomicU64,
    longest: AtomicU64,
}

impl Meter {
    fn push(&self, ms: u64) {
        let stamp = ms + 1;
        let last = self.last.fetch_max(stamp, Relaxed);
        if last != 0 && stamp > last {
            self.longest.fetch_max(stamp - last, Relaxed);
        }
        let mut old = self.window.load(Relaxed);
        loop {
            let since = old >> COUNT_BITS;
            let n = old & COUNT_MASK;
            let gap = stamp.saturating_sub(since);
            let fresh = n == 0 || gap >= 1000;
            let next = if fresh { (stamp << COUNT_BITS) | 1 } else { old + u64::from(n < COUNT_MASK) };
            match self.window.compare_exchange_weak(old, next, Relaxed, Relaxed) {
                Ok(_) => {
                    if n > 0 && fresh {
                        let hz = (n * 1000 + gap/2) / gap;
                        self.rate.store(hz, Relaxed);
                        self.peak.fetch_max(hz, Relaxed);
                    }
                    break;
                }
                Err(value) => old = value,
            }
        }
        self.count.fetch_add(1, Relaxed);
    }

    fn read(&self, now: u64) -> Reading {
        let count = self.count.load(Relaxed);
        if count == 0 { return Reading::default(); }
        let age_ms = (now + 1).saturating_sub(self.last.load(Relaxed));
        Reading {
            count,
            hz: if age_ms < 1000 { self.rate.load(Relaxed) } else { 0 },
            peak_hz: self.peak.load(Relaxed),
            age_ms,
            max_gap_ms: self.longest.load(Relaxed),
        }
    }
}

pub struct Session {
    start: Instant,
    meters: [Meter; Kind::ALL.len()],
}

impl Default for Session {
    fn default() -> Self {
        Self { start: Instant::now(), meters: Default::default() }
    }
}

impl Session {
    pub fn read(&self, kind: Kind) -> Reading {
        self.meters[kind as usize].read(self.start.elapsed().as_millis() as u64)
    }

    #[must_use]
    pub fn enter(self: &Arc<Self>) -> Scope {
        Scope { previous: LOCAL.replace(Some(self.clone())), same_thread: PhantomData }
    }

    pub fn current() -> Option<Arc<Self>> {
        LOCAL.with(|s| s.borrow().clone())
    }
}

thread_local! {
    static LOCAL: RefCell<Option<Arc<Session>>> = const { RefCell::new(None) };
}

pub struct Scope {
    previous: Option<Arc<Session>>,
    same_thread: PhantomData<Rc<()>>,
}

impl Drop for Scope {
    fn drop(&mut self) {
        LOCAL.replace(self.previous.take());
    }
}

#[inline]
pub fn received(kind: Kind) {
    LOCAL.with(|slot| {
        if let Some(session) = slot.borrow().as_ref() {
            session.meters[kind as usize].push(session.start.elapsed().as_millis() as u64);
        }
    });
}

#[test]
fn frequency_is_not_a_counter_of_published_changes() {
    let source = Meter::default();
    assert_eq!(source.read(1234), Reading::default());
    for tick in 0..=1000 {
        for _ in 0..4 { source.push(tick); }
    }
    assert_eq!(source.read(1008), Reading {
        count: 4004, hz: 4000, peak_hz: 4000, age_ms: 8, max_gap_ms: 1,
    });
    assert_eq!(source.read(2000).hz, 0);
    source.push(3210);
    assert_eq!(source.read(3210).max_gap_ms, 2210);
    assert_eq!(source.read(3210).peak_hz, 4000);
}

#[test]
fn scopes_are_local_and_background_feature_counts_are_not_lost() {
    let a = Arc::<Session>::default();
    let b = Arc::<Session>::default();
    let _a = a.enter();
    received(Kind::HidInput);
    let cloned = Session::current().unwrap();
    let worker = std::thread::spawn(move || {
        assert!(Session::current().is_none());
        let _attached = cloned.enter();
        for _ in 0..1000 { received(Kind::FeatureRead); }
    });
    {
        let _b = b.enter();
        received(Kind::MatrixRow);
        assert_eq!(Session::current().unwrap().read(Kind::HidInput).count, 0);
    }
    for _ in 0..1000 { received(Kind::FeatureRead); }
    worker.join().unwrap();
    assert_eq!(a.read(Kind::FeatureRead).count, 2000);
    assert_eq!(a.read(Kind::HidInput).count, 1);
    assert_eq!(a.read(Kind::MatrixRow).count, 0);
    assert_eq!(b.read(Kind::MatrixRow).count, 1);
}
