//! Gamepad Tester only. A connection number joins real frames to reader
//! statistics, even for two keyboards with identical VID/PID. No key list,
//! key travel or connection identifier is sent to the support report.
use super::{Observation, RouteId, Source, START, state};
use crate::{layouts::Catalog, platform::Mixer};
use halljoy_mapping::{Depths, KEY_COUNT};
use std::{fmt::Write, sync::{Arc, atomic::{AtomicU64, Ordering::Relaxed}}, time::Instant};

#[derive(Default, Debug, Copy, Clone)]
pub(super) struct Reading {
    id: u64,
    mapped: Option<usize>,
    scale: Option<u32>,
}

fn mapped(values: impl Iterator<Item = u16>) -> usize {
    let mut keys = [false; KEY_COUNT];
    for key in values.filter(|&k| k != 0) {
        if let Some(item) = keys.get_mut(usize::from(key)) { *item = true; }
    }
    keys.iter().filter(|&&key| key).count()
}

impl Observation {
    pub(super) fn identify(&self, id: u64, hjo1: bool, keychron_full: Option<u16>) {
        let activity = &self.activity;
        activity.reading.get_or_init(|| {
            let mut r = Reading { id, ..Default::default() };
            // HJO1 must actually have won the handshake. The same USB ID
            // can fall back to the regular Keychron travel protocol.
            if hjo1 || self.group == RouteId::KeychronOnboard as usize {
                r.mapped = Some(mapped(halljoy_mapping::route::K4_SLOTS.into_iter()));
                r.scale = Some(u16::MAX as u32);
            } else if self.group == RouteId::Madlions as usize {
                if let Some((matrix, full)) = halljoy_mapping::madlions_hid::encoding(self.usb()) {
                    r.mapped = Some(mapped(matrix.iter().copied()));
                    r.scale = Some(u32::from(full));
                }
            } else if self.group == RouteId::KeychronTravel as usize
                || self.group == RouteId::KeychronDepth as usize
            {
                r.scale = keychron_full.map(u32::from);
                r.mapped = halljoy_mapping::keychron_hid::model(self.usb())
                    .map(|m| mapped(m.matrix().iter().copied()));
            } else if self.group == RouteId::A0 as usize {
                let (vid, pid) = self.usb();
                r.scale = halljoy_mapping::nuphy::fixed_travel_scale(vid, pid).map(u32::from);
            } else if self.group == RouteId::Tartarus as usize {
                r.mapped = Some(20);
                r.scale = Some(255);
            } else if self.group == RouteId::Razer as usize {
                r.scale = Some(255);
            } else if self.group == RouteId::Wooting as usize {
                r.scale = activity.wooting_scale(self.usb());
            }
            r
        });
    }
}

struct Frame {
    id: u64,
    depths: Depths,
    assignments: Option<Arc<[(u16, u16)]>>,
    layout: Option<&'static str>,
}

impl Frame {
    fn append(&self, out: &mut String, reading: &Reading, catalog: &Catalog) {
        let mut active = 0;
        let mut peak = 0f32;
        for &value in self.depths[1..].iter().filter(|v| v.is_finite() && **v > 0.) {
            active += 1;
            peak = peak.max(value);
        }
        let count = self.assignments.as_ref().map(|pairs| mapped(pairs.iter()
            .filter_map(|&(physical, logical)| (logical != 0).then_some(physical))))
            .or(reading.mapped);
        if let Some(count) = count {
            let _ = write!(out, " | mapped {count}");
        } else if let Some(layout) = self.layout.and_then(|key| catalog.index(key)) {
            // A preset is not proof of the number of firmware report slots.
            let count = mapped(catalog.items[layout].keys.iter().map(|k| k.hid));
            let _ = write!(out, " | layout {count}");
        }
        let _ = write!(out, " | active {active}");
        if let Some(max) = reading.scale {
            let _ = write!(out, " | raw 0…{max} → 0…1");
        } else {
            out.push_str(" | 0…1");
        }
        let _ = write!(out, " | max {:.1}%", peak.clamp(0., 1.) * 100.);
    }
}

// UI timing only, independent of the output driver and of the 16 ms trace.
// While the tab is visible the mixer just copies already acquired timestamps.
#[derive(Default)]
pub(crate) struct PadChanges {
    span: Option<(Instant, Instant)>,
    changes: u64,
}

impl PadChanges {
    pub(in crate::platform) fn record(&mut self, acquired: Option<Instant>) {
        let Some(at) = acquired else {
            // Profile edits, pause, disconnect and mouse-only updates have
            // no keyboard timestamp. Never attribute those to an older key.
            *self = Self::default();
            return;
        };
        let (first, last) = self.span.get_or_insert((at, at));
        *first = (*first).min(at);
        *last = (*last).max(at);
        self.changes = self.changes.saturating_add(1);
    }
}

#[derive(Default)]
struct Timing {
    draws: AtomicU64,
    coalesced: AtomicU64,
    latest_to_snapshot: AtomicU64,
    snapshot_to_draw: AtomicU64,
    first_to_draw: AtomicU64,
    latest_to_draw: AtomicU64,
    over_4ms: AtomicU64,
    over_8ms: AtomicU64,
    over_16ms: AtomicU64,
}

static TIMING: std::sync::LazyLock<Timing> = std::sync::LazyLock::new(Timing::default);

impl Timing {
    fn record(&self, updates: PadChanges, snapshot: Instant, drawn: Instant) {
        let Some((first, last)) = updates.span else { return };
        let us = |a: Instant, b: Instant| b.saturating_duration_since(a).as_micros() as u64;
        let total = us(last, drawn);
        self.coalesced.fetch_add(updates.changes.saturating_sub(1), Relaxed);
        self.latest_to_snapshot.fetch_add(us(last, snapshot), Relaxed);
        self.snapshot_to_draw.fetch_add(us(snapshot, drawn), Relaxed);
        self.first_to_draw.fetch_max(us(first, drawn), Relaxed);
        self.latest_to_draw.fetch_max(total, Relaxed);
        for (limit, counter) in [(4000, &self.over_4ms), (8000, &self.over_8ms), (16000, &self.over_16ms)] {
            if total > limit { counter.fetch_add(1, Relaxed); }
        }
        self.draws.fetch_add(1, Relaxed);
    }

    fn append(&self, out: &mut Vec<u8>, time: u128) {
        use std::io::Write;
        let n = self.draws.load(Relaxed);
        if n == 0 { return; }
        let avg = |sum: &AtomicU64| sum.load(Relaxed) / n;
        writeln!(out, "uptime_ms={time} tester.ui draws={n} coalesced={} avg_latest_to_snapshot_us={} avg_snapshot_to_scene_us={} max_first_to_scene_us={} max_latest_to_scene_us={} latest_over_4ms={} latest_over_8ms={} latest_over_16ms={}",
            self.coalesced.load(Relaxed), avg(&self.latest_to_snapshot), avg(&self.snapshot_to_draw),
            self.first_to_draw.load(Relaxed), self.latest_to_draw.load(Relaxed),
            self.over_4ms.load(Relaxed), self.over_8ms.load(Relaxed), self.over_16ms.load(Relaxed)).unwrap();
    }
}

pub(super) fn append_timing(out: &mut Vec<u8>, time: u128) {
    TIMING.append(out, time);
}

#[test]
fn tester_timing_separates_wait_scene_and_coalescing_without_key_data() {
    let stats = Timing::default();
    let t = Instant::now();
    let at = |ms| t + std::time::Duration::from_millis(ms);
    let mut batch = PadChanges::default();
    batch.record(Some(t));
    batch.record(None);
    stats.record(batch, at(7), at(8));
    let mut report = vec![];
    stats.append(&mut report, 400);
    assert!(report.is_empty());
    let mut batch = PadChanges::default();
    for ms in [9, 3, 10] { batch.record(Some(at(ms))); }
    stats.record(batch, at(17), at(19));
    stats.append(&mut report, 407);
    assert_eq!(String::from_utf8(report).unwrap(),
        "uptime_ms=407 tester.ui draws=1 coalesced=2 avg_latest_to_snapshot_us=7000 avg_snapshot_to_scene_us=2000 max_first_to_scene_us=16000 max_latest_to_scene_us=9000 latest_over_4ms=1 latest_over_8ms=1 latest_over_16ms=0\n");
}

#[derive(Default)]
pub(crate) struct Tester {
    drawing: Option<(PadChanges, Instant)>,
    frames: Vec<Frame>,
    needed: usize,
}

impl Tester {
    pub(in crate::platform) fn prepare(&mut self) {
        // Allocate before taking the mixer. Newly attached devices beyond
        // the current reservation appear on the next UI tick.
        self.drawing = None;
        self.frames.reserve(self.needed.max(2).saturating_sub(self.frames.len()));
    }

    pub(in crate::platform) fn capture(&mut self, mixer: &mut Mixer) {
        self.frames.clear();
        let Some(d) = mixer.desktop.as_mut() else { return };
        self.drawing = d.tester_changes.replace(PadChanges::default())
            .filter(|pending| pending.span.is_some()).map(|pending| (pending, Instant::now()));
        self.needed = mixer.inputs.len();
        for (port, input) in &mixer.inputs {
            if self.frames.len() == self.frames.capacity() { break; }
            if let Some(frame) = input {
                self.frames.push(Frame {
                    id: frame.id, depths: frame.depths,
                    assignments: d.assignments.get(port).cloned(),
                    layout: d.layouts.get(port).copied(),
                });
            }
        }
    }

    // The CPU scene is complete here. This does not measure GPU swap,
    // desktop composition or monitor scanout. Count a captured batch once.
    pub(crate) fn scene_ready(&mut self) {
        if let Some((changes, snapshot)) = self.drawing.take() {
            TIMING.record(changes, snapshot, Instant::now());
        }
    }

    pub(crate) fn append_sources(&self, text: &mut String, catalog: &Catalog) {
        // Release the diagnostics lock before doing UI lookups/formatting.
        let sources = state().sources.clone();
        let now = START.elapsed().as_millis() as u64;
        for source in &sources {
            self.append(text, catalog, source, now);
        }
    }

    fn append(&self, text: &mut String, catalog: &Catalog, source: &Source, now: u64) {
        use halljoy_mapping::report_rates::Kind;
        let (updates, rate, peak, age) = source.stats(now);
        let _ = write!(text, "\n{}", source.protocol);
        if let Some((vid, pid)) = source.usb {
            let _ = write!(text, " | VID/PID {vid:04X}:{pid:04X}");
        }
        if let Some(reading) = source.activity.reading.get()
            && let Some(frame) = self.frames.iter().find(|f| f.id == reading.id)
        {
            frame.append(text, reading, catalog);
        }
        let _ = write!(text, " | updates {rate} Hz (max {peak}) Δ {age} ms | Σ {updates}");
        for (kind, name) in [
            (Kind::HidInput, "HID IN"),
            (Kind::FeatureRead, "HID GET"),
            (Kind::MatrixRow, "ROW"),
            (Kind::MatrixScan, "SCAN"),
        ] {
            let r = source.activity.transport.read(kind);
            if r.count == 0 { continue; }
            let _ = write!(text, " | {name} {} Hz (max {}) Δ {} ms", r.hz, r.peak_hz, r.age_ms);
        }
        source.activity.append_hid(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    #[test]
    fn tester_uses_only_fixed_a0_scales_and_never_legacy_presence_markers() {
        for (pid, expected) in [
            (0xfee0, Some(1600)), (0x6112, Some(800)), (0xfb3e, Some(400)), (0x6131, Some(341)),
            (0x9054, None), (0xfb3a, None), (0xfb52, None), (0x6120, None), (0xffff, None),
        ] {
            let mut reader = Observation::open(RouteId::A0 as usize, "test", &PathBuf::from("a0"));
            reader.usb = Some((0x19f5, pid));
            reader.identify(1, false, None);
            let reading = reader.activity.reading.get().unwrap();
            assert_eq!(reading.scale, expected, "{pid:04x}");
            assert_eq!(reading.mapped, None);
        }
    }
    #[test]
    fn tester_uses_negotiated_travel_even_for_identical_usb_ids() {
        for full in [174, 235, 3200] {
            let mut reader = Observation::open(RouteId::KeychronTravel as usize, "test", &PathBuf::from("travel"));
            reader.usb = Some((0x3434, 0x0e40));
            reader.identify(1, false, Some(full));
            assert_eq!(reader.activity.reading.get().unwrap().scale, Some(u32::from(full)));
        }
    }

    #[test]
    fn tester_distinguishes_real_source_ids_and_never_guesses_k4_scale_from_vid() {
        let catalog = Catalog { items: Vec::new(), warnings: Vec::new() };
        let mut a = [0.; KEY_COUNT];
        a[4] = 0.125;
        a[7] = 1.;
        let mut b = [0.; KEY_COUNT];
        b[4] = 0.25;
        let mut tester = Tester::default();
        tester.prepare();
        for (depths, id, hjo1) in [(a, 1, true), (b, 2, false)] {
            let port = PathBuf::from(id.to_string());
            let mut reader = Observation::open(RouteId::KeychronDepth as usize, "test", &port);
            reader.usb = Some((0x3434, 0x0e40));
            reader.identify(id, hjo1, None);
            tester.frames.push(Frame { id, depths, assignments: (!hjo1).then(||
                Arc::from([(4, 7), (4, 7), (8, 0), (12, 4)])), layout: None });
            let source = Source {
                generation: 1, protocol: "test", usb: reader.usb, activity: reader.activity.clone(),
            };
            let mut text = String::new();
            tester.append(&mut text, &catalog, &source, 1);
            if hjo1 {
                assert!(text.contains("mapped 100 | active 2 | raw 0…65535 → 0…1 | max 100.0%"), "{text}");
            } else {
                assert!(text.contains("mapped 2 | active 1 | 0…1 | max 25.0%"), "{text}");
                assert!(!text.contains("65535"));
            }
            assert!(text.contains("updates 0 Hz"));
        }
    }
}
