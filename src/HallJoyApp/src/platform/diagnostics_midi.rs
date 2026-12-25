//! MIDI evidence belongs to a single desktop engine. Only successful
//! note assignments, Note On and Note Off feed the journal. Both owners
//! use a preallocated queue and never wait for the reporting worker.
use halljoy_mapping::midi_desktop::Attack;
use std::{
    collections::VecDeque,
    fmt::Write,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering::*},
    },
    time::Instant,
};
const LIMIT: usize = 256;

#[derive(Default)]
pub(crate) struct Evidence {
    queue: OnceLock<Arc<Queue>>,
    sessions: AtomicU64,
}

pub(crate) struct Trace {
    queue: Arc<Queue>,
    started: Instant,
    session: u64,
}

struct Queue {
    pending: Mutex<VecDeque<Record>>,
    ready: AtomicBool,
    next: AtomicU64,
    contention: AtomicU64,
    overwritten: AtomicU64,
}

struct Record {
    time: u64,
    id: u64,
    epoch: u64,
    session: u64,
    consumer_us: u64,
    kind: Kind,
}

// A box here would allocate on each attack. The fixed slots are shared
// by the two producers and recycled by the support worker.
#[allow(clippy::large_enum_variant)]
enum Kind {
    Attack(Attack),
    Message { message: u32, result: Option<bool> },
}
impl Evidence {
    pub(crate) fn session(&self, started: Instant) -> Trace {
        // Called before taking the mixer lock. Keep MIDI-off startup free
        // of the queue, motion storage and timer initialization.
        let _ = super::START.elapsed();
        let queue = self.queue.get_or_init(|| {
            Arc::new(Queue {
                pending: Mutex::new(VecDeque::with_capacity(LIMIT)),
                ready: AtomicBool::new(false),
                next: AtomicU64::new(1),
                contention: AtomicU64::new(0),
                overwritten: AtomicU64::new(0),
            })
        });
        Trace {
            queue: Arc::clone(queue),
            started,
            session: self.sessions.fetch_add(1, Relaxed) + 1,
        }
    }

    pub(super) fn pending(&self) -> bool {
        self.queue.get().is_some_and(|q| q.ready.load(Acquire))
    }
}
impl Trace {
    pub(crate) fn attack(&self, epoch: u64, event: Attack) {
        self.push(epoch, Kind::Attack(event));
    }
    pub(crate) fn message(&self, epoch: u64, message: u32, result: Option<bool>) {
        if matches!(message & 0xf0, 0x80 | 0x90) {
            self.push(epoch, Kind::Message { message, result });
        }
    }
    fn push(&self, epoch: u64, kind: Kind) {
        let q = &self.queue;
        if let Ok(mut pending) = q.pending.try_lock() {
            if pending.len() == LIMIT {
                pending.pop_front();
                q.overwritten.fetch_add(1, Relaxed);
            }
            let now = Instant::now();
            pending.push_back(Record {
                time: now.saturating_duration_since(*super::START).as_millis() as u64,
                id: q.next.fetch_add(1, Relaxed),
                epoch,
                session: self.session,
                consumer_us: now.saturating_duration_since(self.started).as_micros() as u64,
                kind,
            });
        } else {
            q.contention.fetch_add(1, Relaxed);
        }
        q.ready.store(true, Release);
    }
}
impl Record {
    fn append(self, out: &mut String) {
        let Self {
            time,
            id,
            epoch,
            session,
            consumer_us,
            kind,
        } = self;
        match kind {
            Kind::Attack(attack) => attack.write(out, time, id, session, epoch, consumer_us),
            Kind::Message { message, result } => {
                let [status, note, velocity, _] = message.to_le_bytes();
                let stage = if result.is_none() { "queued" } else { "driver" };
                let error = u8::from(result == Some(false));
                writeln!(out,"uptime_ms={time} evidence.midi.output id={id} epoch={epoch} stage={stage} note={note} channel={} status={} velocity={velocity} result={error} observed_us={consumer_us} session={session}",
                    1+(status&15), status&0xf0).unwrap();
            }
        }
    }
}

/// Only touched by the ordinary support thread. Retain complete events on
/// a failed save and when the user stops MIDI before choosing Open log.
#[derive(Default)]
pub(super) struct History {
    spare: VecDeque<Record>,
    formatted: VecDeque<String>,
    overwritten: u64,
    contention: u64,
    evicted: u64,
}
impl History {
    pub(super) fn collect(&mut self, evidence: &Evidence) {
        let Some(q) = evidence.queue.get() else {
            return;
        };
        if !q.ready.swap(false, AcqRel) {
            return;
        }
        self.spare.reserve_exact(LIMIT);
        // Keep the lock only for the buffer exchange. Format after release.
        {
            let mut pending = q.pending.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::swap(&mut self.spare, &mut *pending);
        }
        self.overwritten = q.overwritten.load(Relaxed);
        self.contention = q.contention.load(Relaxed);
        for event in self.spare.drain(..) {
            let mut line = if self.formatted.len() >= LIMIT {
                self.evicted += 1;
                self.formatted.pop_front().unwrap()
            } else {
                String::new()
            };
            line.clear();
            event.append(&mut line);
            self.formatted.push_back(line);
        }
    }
    pub(super) fn active(&self) -> bool {
        !self.formatted.is_empty() || self.contention > 0 || self.overwritten > 0
    }

    pub(super) fn append(&self, out: &mut Vec<u8>, time: u128) {
        use std::io::Write;
        if !self.active() {
            return;
        }
        writeln!(out,"uptime_ms={time} evidence.midi.velocity_trace revision=2 autosave=1 scope=midi_bound_input depth_units=permille speed_units=permille_per_second quality=1:publication,2:snapshot,3:sparse,4:unresolved motion_flags=1:snapshot,2:timestamp_known").unwrap();
        writeln!(out,"uptime_ms={time} evidence.midi.trace_batch records={} overwritten={} contention_total={} capacity={LIMIT} evicted={}",
            self.formatted.len(),self.overwritten,self.contention,self.evicted).unwrap();
        for line in &self.formatted {
            out.extend_from_slice(line.as_bytes());
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_scope_contention_wrap_and_export_after_stop() {
        let recorder = Evidence::default();
        let mut history = History::default();
        history.collect(&recorder);
        assert!(recorder.queue.get().is_none() && !recorder.pending() && !history.active());
        let trace = recorder.session(Instant::now());
        for msg in [0x7f3ca0, 0x7f40b0, 0] {
            trace.message(0, msg, None);
        }
        assert!(!recorder.pending());
        let guard = trace.queue.pending.lock().unwrap();
        trace.message(0, 0x7f3c90, None);
        drop(guard);
        for i in 0..LIMIT + 3 {
            trace.message(i as u64, 0x7f3c91, None);
        }
        history.collect(&recorder);
        assert!(!recorder.pending());
        assert_eq!(history.formatted.len(), LIMIT);
        assert!(history.formatted[0].contains("id=4 epoch=3 stage=queued note=60 channel=2"));
        assert!(trace.queue.pending.lock().unwrap().capacity() >= LIMIT);
        trace.message(27, 0x003c81, Some(false));
        drop(trace);
        history.collect(&recorder);
        history.collect(&recorder);
        let mut report = Vec::new();
        history.append(&mut report, 9);
        let report = String::from_utf8(report).unwrap();
        assert!(
            report.contains("records=256 overwritten=3 contention_total=1 capacity=256 evicted=1")
        );
        assert!(report.contains("stage=driver note=60 channel=2 status=128 velocity=0 result=1"));
    }
}
