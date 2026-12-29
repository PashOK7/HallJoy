//! Gamepad-bound samples, kept separately from route sweeps and MIDI.
//! The mapper never waits for a reader. Only the support thread formats
//! numeric samples. A quiet device still gets its trailing release.
use halljoy_mapping::{
    Depths, Frame,
    gamepad_profile::{GamepadProfile, MAX_PADS, MouseValues},
};
use std::{
    collections::VecDeque,
    fmt::Write,
    sync::{
        Arc, Mutex,
        atomic::{
            AtomicBool, AtomicU64,
            Ordering::{AcqRel, Relaxed, Release},
        },
    },
    time::{Duration, Instant},
};

const INTERVAL: Duration = Duration::from_millis(16);
const QUEUE: usize = 320; // four pads at 62.5 Hz, plus profile transitions
const WINDOW: usize = 4000;
const BYTE_LIMIT: usize = 4 * 1024 * 1024;
const VALUES: usize = 96; // 80 analog bindings plus active digital controls

struct Entry {
    time: u64,
    bindings: Arc<str>,
    pad: usize,
    data: Pad,
}

#[derive(Clone, PartialEq, Eq)]
struct Pad {
    frame: Frame,
    values: [(u16, u16, u16); VALUES],
    count: usize,
    truncated: bool,
    onboard: bool,
}

impl Pad {
    fn sample(
        profile: &GamepadProfile,
        index: usize,
        frame: &Frame,
        depths: Option<&Depths>,
        mouse: Option<&MouseValues>,
        onboard: bool,
    ) -> Self {
        let mut sample = Self {
            frame: frame.clone(),
            values: [(0, 0, 0); VALUES],
            count: 0,
            truncated: false,
            onboard,
        };
        // Permille is only the text report unit. Device input and the mapper
        // keep their native precision up to the final controller conversion.
        fn milli(value: f32) -> u16 {
            (value.clamp(0., 1.) * 1000.).round() as u16
        }
        if !onboard {
            profile.trace_values(index, depths, mouse, |key, _, raw, filtered| {
                if sample.count == VALUES {
                    sample.truncated = true;
                    return false;
                }
                sample.values[sample.count] = (key, milli(raw), milli(filtered));
                sample.count += 1;
                true
            });
        }
        sample
    }

    fn line(&self, time: u64, pad: usize) -> String {
        let [lx, ly, rx, ry] = self.frame.axes;
        let [lt, rt] = self.frame.triggers;
        let mut line = format!(
            "uptime_ms={time} trace.pad p={pad} lx={lx} ly={ly} rx={rx} ry={ry} lt={lt} rt={rt} buttons={:04x} keys",
            self.frame.xusb_buttons()
        );
        for &(key, raw, filtered) in &self.values[..self.count] {
            write!(line, " {key:x}={raw}/{filtered}").unwrap();
        }
        if self.truncated {
            line.push_str(" truncated=1");
        }
        if self.onboard {
            line.push_str(" onboard=1");
        }
        line.push('\n');
        line
    }
}

pub(super) struct Queue {
    pending: Mutex<VecDeque<Entry>>,
    dropped: AtomicU64,
    ready: AtomicBool,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            pending: Mutex::new(VecDeque::new()),
            dropped: AtomicU64::new(0),
            ready: AtomicBool::new(false),
        }
    }
}

pub(crate) struct Writer {
    recorder: Arc<super::Evidence>,
    bindings: Arc<str>,
    previous: [Option<Pad>; MAX_PADS],
    dirty: bool,
    last: Option<Instant>,
    changed: Instant,
}

impl Writer {
    pub(crate) fn new(recorder: Arc<super::Evidence>, bindings: Arc<str>) -> Self {
        recorder
            .pads
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reserve_exact(QUEUE);
        let _ = super::START.elapsed();
        Self {
            recorder,
            bindings,
            previous: Default::default(),
            dirty: true,
            last: None,
            changed: Instant::now(),
        }
    }
    pub(crate) fn evidence(&self) -> Arc<super::Evidence> {
        Arc::clone(&self.recorder)
    }
    pub(crate) fn replace(&mut self, bindings: Arc<str>) {
        if self.bindings != bindings {
            self.bindings = bindings;
            self.previous = Default::default();
        }
        self.mark();
    }
    pub(crate) fn mark(&mut self) {
        self.dirty = true;
        self.changed = Instant::now();
    }
    pub(crate) fn publish(
        &mut self,
        profile: &GamepadProfile,
        frames: &[Frame; MAX_PADS],
        depths: Option<&Depths>,
        mouse: Option<&MouseValues>,
        onboard: bool,
        force: bool,
    ) {
        if !self.dirty {
            return;
        }
        let now = Instant::now();
        if !force
            && self
                .last
                .is_some_and(|last| now.duration_since(last) < INTERVAL)
        {
            return;
        }
        self.last = Some(now);
        self.dirty = false;
        let time = self
            .changed
            .saturating_duration_since(*super::START)
            .as_millis() as u64;
        let queue = &self.recorder.pads;
        for (index, frame) in frames.iter().take(profile.pad_count()).enumerate() {
            let item = Pad::sample(profile, index, frame, depths, mouse, onboard);
            if self.previous[index].as_ref() == Some(&item) {
                continue;
            }
            let Ok(mut pending) = queue.pending.try_lock() else {
                self.dirty = true;
                queue.dropped.fetch_add(1, Relaxed);
                continue;
            };
            if pending.len() == QUEUE {
                pending.pop_front();
                queue.dropped.fetch_add(1, Relaxed);
            }
            pending.push_back(Entry {
                time,
                bindings: self.bindings.clone(),
                pad: index,
                data: item.clone(),
            });
            queue.ready.store(true, Release);
            self.previous[index] = Some(item);
        }
    }
}

struct Row {
    bindings: Arc<str>,
    time: u64,
    line: String,
    table: bool,
}

impl Row {
    fn size(&self) -> usize {
        // Account for a binding table even when shared between rows. The
        // allowance also covers the timestamp if eviction promotes this row.
        40 + self.bindings.len() + self.line.capacity()
    }
}

#[derive(Default)]
pub(super) struct History {
    spare: VecDeque<Entry>,
    rows: VecDeque<Row>,
    bytes: usize,
    lines: usize,
    last_table: u64,
    dropped: u64,
    evicted: u64,
}

impl History {
    pub(super) fn collect(&mut self, evidence: &super::Evidence) {
        let queue = &evidence.pads;
        self.dropped = queue.dropped.load(Relaxed);
        if !queue.ready.swap(false, AcqRel) {
            return;
        }
        self.spare.reserve_exact(QUEUE);
        {
            let mut pending = queue.pending.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::swap(&mut self.spare, &mut *pending);
        }
        for item in self.spare.drain(..) {
            let table = self.rows.back().is_none_or(|prev| {
                item.time.saturating_sub(self.last_table) >= 10_000
                    || prev.bindings != item.bindings
            });
            if table {
                self.last_table = item.time;
            }
            let row = Row {
                table,
                bindings: item.bindings,
                time: item.time,
                line: item.data.line(item.time, item.pad),
            };
            self.lines += 1 + usize::from(row.table);
            self.bytes += row.size();
            self.rows.push_back(row);
            while self.lines > WINDOW || self.bytes > BYTE_LIMIT {
                let first = self.rows.pop_front().unwrap();
                self.bytes -= first.size();
                self.lines -= 1 + usize::from(first.table);
                self.evicted += 1;
                // A retained sample must always have its own binding table.
                if let Some(next) = self.rows.front_mut()
                    && !next.table
                {
                    next.table = true;
                    self.lines += 1;
                }
            }
        }
    }
    pub(super) fn active(&self) -> bool {
        !self.rows.is_empty()
    }
    pub(super) fn append(&self, out: &mut Vec<u8>, time: u128) {
        use std::io::Write;
        if !self.active() {
            return;
        }
        writeln!(out,"uptime_ms={time} input.trace scope=gamepad_bound_only source=mapped frame_interval_ms=16 units=permille compound=~ dropped={} evicted={}",self.dropped,self.evicted).unwrap();
        for row in &self.rows {
            if row.table {
                writeln!(out, "uptime_ms={} {}", row.time, row.bindings).unwrap();
            }
            out.extend_from_slice(row.line.as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Evidence, Log, Status};
    use super::*;

    fn profile() -> GamepadProfile {
        GamepadProfile::from_ini(b"[Main]\nVirtualGamepads=1\n[Input]\nDeadzoneLow=0\nDeadzoneHigh=1000\nCp1X=0\nCp1Y=0\nCp2X=1000\nCp2Y=1000\n[Pad1_Axes]\nLX_Plus=7\n[Pad1_Buttons]\nA=4\n",None).unwrap()
    }

    #[test]
    fn quiet_release_is_flushed_once_and_only_bound_controls_are_reported() {
        let recorder = Arc::new(Evidence::default());
        let mut profile = profile();
        let mut writer = Writer::new(recorder.clone(), profile.trace_bindings().into());
        let mut keys = [0.; halljoy_mapping::KEY_COUNT];
        keys[7] = 0.5;
        keys[4] = 1.;
        keys[15] = 1.;
        let active = profile.frames(Some(&keys));
        writer.publish(&profile, &active, Some(&keys), None, false, false);
        keys[7] = 0.;
        keys[4] = 0.;
        let frames = profile.frames(Some(&keys));
        writer.last = Some(Instant::now() + Duration::from_secs(2));
        writer.mark();
        writer.publish(&profile, &frames, Some(&keys), None, false, false);
        assert!(writer.dirty);
        writer.last = Instant::now().checked_sub(Duration::from_millis(32));
        writer.publish(&profile, &frames, Some(&keys), None, false, false);
        assert!(!writer.dirty);
        keys[15] = 0.;
        writer.mark();
        writer.publish(&profile, &frames, Some(&keys), None, false, true);
        let mut history = History::default();
        history.collect(&recorder);
        let text = String::from_utf8(
            super::super::snapshot(
                1,
                Status::default(),
                Ok(vec![]),
                &Default::default(),
                Some(&super::super::Regular {
                    pads: history,
                    ..Default::default()
                }),
            )
            .0,
        )
        .unwrap();
        assert!(text.contains("bound_key_trace=1 midi_velocity_trace=0"));
        assert_eq!(text.matches("trace.bindings ").count(), 1);
        assert!(text.contains("lx=-/7") && text.contains(" A=4"));
        let lines: Vec<_> = text.lines().filter(|l| l.contains("trace.pad ")).collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(
            lines[0].contains("lx=16384 ")
                && lines[0].ends_with("buttons=1000 keys 7=500/500 4=1000/1000"),
            "{}",
            lines[0]
        );
        assert!(lines[1].contains("lx=0 ") && lines[1].ends_with("buttons=0000 keys 7=0/0"));
        assert!(!text.contains(" f=1000"));
        let auto = String::from_utf8(
            super::super::snapshot(1, Status::default(), Ok(vec![]), &Default::default(), None).0,
        )
        .unwrap();
        assert!(
            auto.contains("bound_key_trace=0")
                && !auto.contains("trace.pad ")
                && !auto.contains("trace.bindings ")
        );
    }

    #[test]
    fn oldest_retained_frame_has_a_table_and_both_count_toward_the_limit() {
        let recorder = Arc::new(Evidence::default());
        let profile = profile();
        let data = Pad::sample(&profile, 0, &Frame::default(), None, None, false);
        let mut history = History::default();
        for n in 0..=WINDOW {
            let bindings = if n < WINDOW {
                "trace.bindings old"
            } else {
                "trace.bindings new"
            };
            recorder.pads.pending.lock().unwrap().push_back(Entry {
                time: n as u64 * 16,
                bindings: bindings.into(),
                pad: 0,
                data: data.clone(),
            });
            recorder.pads.ready.store(true, Release);
            if n % 32 == 0 {
                history.collect(&recorder);
            }
        }
        history.collect(&recorder);
        let mut out = Vec::new();
        history.append(&mut out, 99999);
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<_> = text.lines().skip(1).collect();
        assert_eq!(lines.len(), WINDOW);
        assert!(lines[0].ends_with("trace.bindings old"));
        assert!(lines[1].contains("trace.pad "));
        assert!(lines[lines.len() - 2].ends_with("trace.bindings new"));
        assert!(
            lines
                .last()
                .unwrap()
                .starts_with("uptime_ms=64000 trace.pad")
        );
        assert!(text.contains("uptime_ms=10000 trace.bindings old"));
        assert!(history.evicted > 1);
    }

    #[test]
    fn idle_trace_stays_in_memory_until_open_log() {
        let root = std::env::temp_dir().join(format!("halljoy-pad-log-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let recorder = Arc::new(Evidence::default());
        let profile = profile();
        let mut writer = Writer::new(recorder.clone(), profile.trace_bindings().into());
        let path = root.join("HallJoy.log");
        let mut log = Log::new(&root, false, recorder).unwrap();
        writer.publish(&profile, &Default::default(), None, None, false, true);
        assert!(!path.exists());
        log.update(Status::default(), crate::platform::diagnostics::LogAction::Open).unwrap();
        drop(log);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("trace.pad p=0 lx=0 "));
        assert!(text.contains("scope=gamepad_bound_only"));
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
