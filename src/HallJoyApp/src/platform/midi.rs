//! MIDI queue and routing. The system driver loads only while MIDI is enabled.
#[cfg(target_os = "linux")]
#[path = "../../../HallJoyLinux/src/platform/midi/alsa.rs"]
mod alsa;
#[cfg(target_os = "linux")]
use alsa as driver;
#[cfg(target_os = "macos")]
#[path = "../../../HallJoyMac/src/midi.rs"]
mod driver;
#[cfg(target_os = "android")]
#[path = "../../../HallJoyAndroid/src/midi.rs"]
mod driver;
#[cfg(windows)]
#[path = "../../../HallJoyWindows/src/midi.rs"]
mod driver;
#[path = "midi_controls.rs"]
pub(super) mod controls;
pub(crate) use driver::VIRTUAL;
#[cfg(all(test, target_os = "linux"))]
use driver::Event;
use halljoy_mapping::gamepad_profile::ProfileDocument;
use halljoy_mapping::{
    Depths,
    midi_desktop::{
        CLEANUP_CAPACITY, Delivery, MAX_PRESSURE_BATCH, MAX_QUEUE_AGE_MS, Meter, OutputLedger,
        Player, Settings, same_pressure,
    },
};
use std::{
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Destination {
    #[default]
    Virtual,
    Monitor,
    Named(String),
}

impl Destination {
    pub(crate) fn load(doc: &ProfileDocument) -> Self {
        match doc.get("Midi", driver::PREFERENCE) {
            None | Some("" | "virtual") if !VIRTUAL.is_empty() => Self::Virtual,
            None | Some("" | "virtual") if !VIRTUAL.is_empty() => Self::Virtual,
            Some("monitor") => Self::Monitor,
            Some(id) if super::input_host::midi_endpoint(id) => Self::Named(id.to_owned()),
            _ => Self::Monitor,
        }
    }

    pub(crate) fn save(&self, doc: &mut ProfileDocument) {
        doc.set("Midi", driver::PREFERENCE, match self {
            Self::Virtual if !VIRTUAL.is_empty() => "virtual",
            Self::Monitor if !VIRTUAL.is_empty() => "monitor",
            Self::Virtual | Self::Monitor => "",
            Self::Named(id) => id.as_str(),
        });
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Endpoint {
    pub id: String,
    pub label: String,
    pub ambiguous: bool,
}

fn choices(mut ports: Vec<Endpoint>) -> Arc<[Endpoint]> {
    ports.sort_by(|a, b| (&a.label, &a.id).cmp(&(&b.label, &b.id)));
    let mut list: Vec<Endpoint> = Vec::with_capacity(ports.len());
    for ep in ports {
        if let Some(last) = list.last_mut() && last.id == ep.id {
            last.ambiguous = true;
        } else {
            list.push(ep);
        }
    }
    list.into()
}

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Status {
    Opening = 0,
    Connected = 1,
    Unavailable = 2,
    Listening = 3,
    Missing = 4,
    Monitor = 5,
}

pub(crate) fn status_text(status: u8, paused: bool) -> &'static str {
    if paused { return "MIDI output paused"; }
    match status {
        n if n == Status::Connected as u8 => "MIDI output connected",
        n if n == Status::Unavailable as u8 => "Monitor only (no output)",
        n if n == Status::Listening as u8 => "Waiting for a MIDI receiver",
        n if n == Status::Missing as u8 => "Port missing or ambiguous. Reconnect it or select another.",
        n if n == Status::Monitor as u8 => "Monitor only. Select a MIDI output.",
        _ => "…",
    }
}

trait Sink {
    fn service(&mut self, refresh: bool) -> (Status, Option<Vec<Endpoint>>);
    fn send(&mut self, message: u32) -> bool;
    fn close(&mut self) {}
    fn retains_old_handle(&self) -> bool { false }
}

struct Sequencer {
    target: Destination,
    port: Option<driver::Port>,
}

impl Sink for Sequencer {
    fn service(&mut self, refresh: bool) -> (Status, Option<Vec<Endpoint>>) {
        // A refresh enumerates on the existing client. Preserve subscriptions
        // and the note ledger when the selected port is still available.
        let opening = self.port.is_none();
        if opening {
            self.port = driver::Port::open(&self.target);
        }
        let Some(port) = &mut self.port else {
            let status = if self.target == Destination::Monitor { Status::Monitor } else { Status::Unavailable };
            return (status, Some(Vec::new()));
        };
        let list = if opening || refresh { port.refresh(&self.target) } else { None };
        let status = port.status(&self.target);
        (status, list)
    }

    fn close(&mut self) { self.port = None; }
    fn retains_old_handle(&self) -> bool { super::input_host::MIDI_HANDLE_STABLE }

    fn send(&mut self, message: u32) -> bool {
        self.port.as_mut().is_some_and(|port| port.send(message))
    }
}

#[cfg(test)]
impl<F: FnMut(u32) -> bool> Sink for F {
    fn service(&mut self, _: bool) -> (Status, Option<Vec<Endpoint>>) {
        (Status::Connected, None)
    }
    fn send(&mut self, msg: u32) -> bool { self(msg) }
}

#[derive(Clone, Copy)]
struct Queued {
    epoch: u64,
    tick: Instant,
    message: u32,
}

#[derive(Default)]
struct Output {
    trace: Option<super::diagnostics::MidiTrace>,
    closed: AtomicBool,
    wake: Option<super::input_wake::Workers>,
    epoch: AtomicU64,
    overflows: AtomicU64,
    status: AtomicU8,
    delivery: Mutex<Delivery>,
    refresh: AtomicBool,
    ports: Mutex<Arc<[Endpoint]>>,
}

impl Output {
    fn publish_status(&self, status: Status) {
        if self.status.swap(status as u8, Ordering::AcqRel) != status as u8 && let Some(wake) = &self.wake {
            wake.notify();
        }
    }

    fn meter(&self) -> std::sync::MutexGuard<'_, Delivery> {
        self.delivery.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn send(&self, epoch: u64, message: u32, write: &mut impl Sink) -> bool {
        // Never hold the statistics lock across a driver call.
        let accepted = write.send(message);
        if let Some(trace) = &self.trace {
            trace.message(epoch, message, Some(accepted));
        }
        if accepted {
            self.meter().accepted(message);
            true
        } else {
            self.meter().stats.errors += 1;
            false
        }
    }

    fn drain<S: Sink>(&self, rx: mpsc::Receiver<Queued>, mut write: S) {
        let mut ledger = OutputLedger::default();
        let mut epoch = 0;
        let mut pending = None;
        let cleanup = |epoch: u64, ledger: &mut OutputLedger, send: &mut S| {
            let mut messages = [0; CLEANUP_CAPACITY];
            let count = ledger.clear(&mut messages);
            // Attempt every release even if one of the messages fails.
            let mut ok = true;
            for &msg in &messages[..count] {
                ok &= self.send(epoch, msg, send);
            }
            ok
        };
        let failed = |epoch: u64, ledger: &mut OutputLedger, send: &mut S| {
            self.publish_status(Status::Unavailable);
            self.epoch.fetch_add(1, Ordering::AcqRel);
            cleanup(epoch, ledger, send);
            self.meter().disconnected();
            send.close();
            // The input mixer never waits on the OS driver or the retry.
            (Status::Unavailable, Instant::now() + Duration::from_secs(1))
        };
        let mut status = Status::Opening;
        let mut check = Instant::now();
        loop {
            if self.closed.load(Ordering::Acquire) { break; }
            let refresh = self.refresh.swap(false, Ordering::AcqRel);
            let now = Instant::now();
            if refresh || now >= check {
                // WinMM has no subscription state. Check the exact name even
                // when a held note is the last event and no more data arrives.
                let scan = write.retains_old_handle() && status == Status::Connected;
                let (next, ports) = write.service(refresh || scan || matches!(status, Status::Missing | Status::Opening));
                if let Some(ports) = ports {
                    let ports = choices(ports);
                    *self.ports.lock().unwrap_or_else(|e| e.into_inner()) = ports;
                }
                if next != status {
                    if status == Status::Connected {
                        // Only an adapter retaining the original handle may
                        // release voices now. Never target a new subscriber.
                        self.publish_status(next);
                        self.epoch.fetch_add(1, Ordering::AcqRel);
                        if write.retains_old_handle() {
                            cleanup(epoch, &mut ledger, &mut write);
                            write.close();
                        } else { ledger = OutputLedger::default(); }
                        self.meter().disconnected();
                    } else if next == Status::Connected && matches!(status, Status::Missing | Status::Unavailable) {
                        self.epoch.fetch_add(1, Ordering::AcqRel);
                    }
                    status = next;
                    self.publish_status(status);
                }
                if status == Status::Unavailable { write.close(); }
                check = Instant::now() + match status {
                    Status::Missing | Status::Unavailable => Duration::from_secs(1),
                    Status::Connected if write.retains_old_handle() => Duration::from_secs(1),
                    Status::Monitor => Duration::from_secs(3600),
                    _ => Duration::from_millis(250),
                };
            }
            let mut item = if let Some(queued) = pending.take() {
                queued
            } else {
                match rx.recv_timeout(check.saturating_duration_since(Instant::now())) {
                    Ok(queued) => queued,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            };
            if status != Status::Connected {
                // Pick up a subscription established just before the first
                // strike or sustain press, without waiting for the next health check.
                let attack = item.message & 0xf0 == 0x90 && item.message & 0x7f0000 != 0;
                let sustain = item.message & 0x40fff0 == 0x4040b0;
                if status != Status::Listening || !(attack || sustain)
                    || write.service(false).0 != Status::Connected
                {
                    continue;
                }
                status = Status::Connected;
                self.publish_status(status);
            }
            let current = self.epoch.load(Ordering::Acquire);
            if current != epoch {
                if !cleanup(epoch, &mut ledger, &mut write) {
                    (status, check) = failed(epoch, &mut ledger, &mut write);
                    continue;
                }
                epoch = current;
            }
            if item.epoch != epoch || item.message == 0 {
                continue;
            }
            let mut merged = 0;
            if item.message & 0xf0 == 0xa0 {
                for _ in 1..MAX_PRESSURE_BATCH {
                    let Ok(next) = rx.try_recv() else {
                        break;
                    };
                    if next.epoch != epoch || !same_pressure(item.message, next.message) {
                        pending = Some(next);
                        break;
                    }
                    item.message = next.message;
                    merged += 1;
                }
            }
            let age = item.tick.elapsed().as_millis() as u64;
            {
                let mut delivery = self.meter();
                delivery.stats.merged += merged;
                delivery.stats.peak_ms = delivery.stats.peak_ms.max(age);
            }
            if age >= MAX_QUEUE_AGE_MS {
                if self
                    .epoch
                    .compare_exchange(epoch, epoch + 1, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
                {
                    self.meter().stats.expired += 1;
                }
                if !cleanup(epoch, &mut ledger, &mut write) {
                    (status, check) = failed(epoch, &mut ledger, &mut write);
                    continue;
                }
                continue;
            }
            if self.epoch.load(Ordering::Acquire) != epoch || !ledger.prepare(item.message) {
                continue;
            }
            if !self.send(epoch, item.message, &mut write) {
                (status, check) = failed(epoch, &mut ledger, &mut write);
                continue;
            }
            ledger.complete(item.message);
        }
        cleanup(epoch, &mut ledger, &mut write);
        self.meter().disconnected();
        self.publish_status(Status::Unavailable);
    }
}

fn messages<'a>(
    queue: &'a mut Option<mpsc::SyncSender<Queued>>, state: &'a Output, epoch: u64, tick: Instant,
) -> impl FnMut(u32) + 'a {
    let mut overflow = false;
    move |message| {
        if overflow || message == 0 { return; }
        let Some(tx) = queue.as_ref() else { return };
        // Computed voices remain available in the tester. An unavailable
        // destination must never receive an attack after it comes back.
        let status = state.status.load(Ordering::Acquire);
        if status != Status::Connected as u8 && status != Status::Listening as u8 { return; }
        match tx.try_send(Queued { epoch, tick, message }) {
            Ok(()) => {
                if let Some(trace) = &state.trace { trace.message(epoch, message, None); }
            }
            Err(mpsc::TrySendError::Disconnected(_)) => *queue = None,
            Err(mpsc::TrySendError::Full(_)) => {
                overflow = true;
                let next = state.epoch.fetch_add(1, Ordering::AcqRel) + 1;
                let _ = tx.try_send(Queued { epoch: next, tick, message: 0 });
                state.overflows.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

// One owner per engine. Rapid A -> B -> A cannot allow the first port's
// cleanup to run against newly pressed notes. If the driver is still busy,
// retain at most the latest unopened destination, with no worker when idle.
type Task = Box<dyn FnOnce() + Send>;
#[derive(Default)]
struct Jobs {
    running: bool,
    next: Option<Task>,
}

#[derive(Default)]
pub(super) struct Runner {
    slot: Option<Arc<Mutex<Jobs>>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Runner {
    fn schedule(&mut self, task: Task) -> io::Result<()> {
        let slot = self.slot.get_or_insert_with(Default::default);
        let mut queue = slot.lock().unwrap_or_else(|e| e.into_inner());
        if queue.running && self.worker.as_ref().is_some_and(|w| !w.is_finished()) {
            queue.next = Some(task);
            return Ok(());
        }
        let shared = slot.clone();
        let worker = thread::Builder::new().name("halljoy-midi".into()).spawn(move || {
            loop {
                let item = {
                    let mut q = shared.lock().unwrap_or_else(|e| e.into_inner());
                    let Some(item) = q.next.take() else { q.running = false; break };
                    item
                };
                item();
            }
        })?;
        queue.running = true;
        queue.next = Some(task);
        self.worker = Some(worker);
        Ok(())
    }

    pub(super) fn join(&mut self) {
        if let Some(worker) = self.worker.take() { let _ = worker.join(); }
    }
}

pub(super) struct Session {
    target: Destination,
    pub(super) digital: Option<Arc<controls::Digital>>,
    player: Player,
    start: Instant,
    output: Option<mpsc::SyncSender<Queued>>,
    state: Arc<Output>,
    has_input: bool,
}
// Retain the matching output through a profile switch. Read its port list
// and delivery counters only after releasing the input mixer.
pub(super) struct Readout(Arc<Output>);
impl Readout {
    pub(super) fn finish(self, meter: &mut Meter) -> (u8, Arc<[Endpoint]>) {
        self.0.meter().annotate(meter);
        meter.output.overflows = self.0.overflows.load(Ordering::Relaxed);
        let ports = self.0.ports.lock().unwrap_or_else(|e| e.into_inner()).clone();
        (self.0.status.load(Ordering::Acquire), ports)
    }
}

impl Session {
    pub(super) fn monitor_fixture(settings: Settings) -> Self {
        Self {
            digital: controls::Digital::new(&settings),
            target: Destination::Monitor, player: Player::new(settings),
            start: Instant::now(), output: None,
            state: Arc::new(Output::default()), has_input: false,
        }
    }

    pub(super) fn open(settings: Settings, target: Destination, evidence: &super::diagnostics::Evidence,
        runner: &mut Runner, wake: super::input_wake::Workers) -> io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel(4096);
        let mut player = Player::new(settings);
        let start = Instant::now();
        let state = Arc::new(Output {
            wake: Some(wake),
            trace: player.enable_diagnostics().then(|| evidence.session(start)),
            ..Default::default()
        });
        let writer = Arc::clone(&state);
        let destination = target.clone();
        runner.schedule(Box::new(move || {
            writer.drain(rx, Sequencer { target: destination, port: None });
        }))?;
        Ok(Self {
            target,
            digital: controls::Digital::new(&player.settings),
            player,
            start,
            output: Some(tx),
            state,
            has_input: false,
        })
    }

    pub(super) fn inputs(&mut self, combined: Option<&Depths>, inputs: &super::Inputs, sample: Option<(u64, Instant)>) {
        let mut active = inputs.values().flatten();
        // One keyboard can have an automatic physical-to-logical map. With
        // multiple keyboards the mixer uses their physical layout consistently.
        let single = active.nth(1).is_none();
        let sources = inputs.values().flatten().map(|frame| {
            (frame.id, if single { combined.unwrap_or(&frame.depths) } else { &frame.depths })
        });
        self.submit(combined, sources, sample);
    }

    fn sample(&mut self, depths: Option<&Depths>) {
        self.submit(depths, depths.map(|d| (1, d)), Some((1, Instant::now())));
    }

    fn submit<'a>(&mut self, depths: Option<&Depths>,
        sources: impl IntoIterator<Item = (u64, &'a Depths)>, sample: Option<(u64, Instant)>) {
        let tick = sample.map_or_else(Instant::now, |(_, tick)| tick);
        let now = tick.saturating_duration_since(self.start).as_micros() as u64;
        if depths.is_none() {
            if let Some(d) = &self.digital { d.reset(); }
            if self.has_input {
                self.has_input = false;
                self.player.frame(None, now, |_| {});
                // Skip queued attacks on pause, unplug or profile replacement.
                // The worker releases exactly the notes and pedals it owns.
                let epoch = self.state.epoch.fetch_add(1, Ordering::AcqRel) + 1;
                if let Some(tx) = &self.output {
                    let _ = tx.try_send(Queued {
                        epoch,
                        tick,
                        message: 0,
                    });
                }
            }
            return;
        }
        self.has_input = true;
        self.flush_controls();
        let epoch = self.state.epoch.load(Ordering::Acquire);
        let trace = self.state.trace.as_ref();
        let emit = messages(&mut self.output, &self.state, epoch, tick);
        self.player.observed_frame(depths, sources, sample.map(|s| s.0), now, emit, &|attack| {
            if let Some(trace) = trace { trace.attack(epoch, attack); }
        });
    }

    pub(super) fn flush_controls(&mut self) {
        use controls::Edge;
        let Some(digital) = self.digital.as_ref().filter(|d| d.ready()) else { return };
        if !self.has_input { digital.reset(); return; }
        let tick = Instant::now();
        let now = tick.saturating_duration_since(self.start).as_micros() as u64;
        let epoch = self.state.epoch.load(Ordering::Acquire);
        let mut emit = messages(&mut self.output, &self.state, epoch, tick);
        for event in digital.take() {
            match event {
                Edge::Release => self.player.release_digital(now, &mut emit),
                Edge::Gate(hid, down) => emit(self.player.digital_control(hid, down, now)),
            }
        }
    }

    pub(super) fn reset_profile(&mut self, combined: Option<&Depths>, inputs: &super::Inputs) {
        self.sample(None);
        if combined.is_some() {
            // Held positions become a baseline, never a new velocity attack.
            self.inputs(combined, inputs, None);
        }
    }

    pub(super) fn bound(&self, hid: u16) -> bool {
        self.player.settings.binding(hid) != 0
    }

    #[cfg(not(target_os = "android"))]
    pub(super) fn connected(&self) -> bool {
        self.state.status.load(Ordering::Acquire) == Status::Connected as u8
    }
    pub(super) fn reusable(&self, target: &Destination) -> bool {
        self.target == *target && self.output.is_some()
            && !self.state.closed.load(Ordering::Acquire)
    }
    pub(super) fn refresh(&self) {
        self.state.refresh.store(true, Ordering::Release);
        if let Some(tx) = &self.output {
            let _ = tx.try_send(Queued { epoch: 0, tick: Instant::now(), message: 0 });
        }
    }
    pub(super) fn readout(&self) -> (Meter, Readout) {
        (self.player.generated(), Readout(self.state.clone()))
    }
    #[cfg(test)]
    pub(super) fn snapshot(&self) -> (Meter, u8) {
        let mut meter = self.player.snapshot(&self.state.meter());
        meter.output.overflows = self.state.overflows.load(Ordering::Relaxed);
        (meter, self.state.status.load(Ordering::Acquire))
    }
    pub(super) fn retain(&mut self, settings: &mut Settings) -> bool {
        if !self.player.settings.retains_voices(settings) { return false; }
        std::mem::swap(&mut self.player.settings, settings);
        true
    }

    pub(super) fn replace(&mut self, player: &mut Player, digital: &mut Option<Arc<controls::Digital>>) {
        self.sample(None);
        std::mem::swap(&mut self.digital, digital);
        std::mem::swap(&mut self.player, player);
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.state.closed.store(true, Ordering::Release);
        self.state.epoch.fetch_add(1, Ordering::AcqRel);
        self.output.take();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "linux")]
    #[test]
    fn alsa_note_pressure_and_sustain() {
        let note = Event::from_message(4, 0x7f3c9f);
        assert_eq!(
            (note.kind, note.source, note.destination, note.queue),
            (6, [0, 4], [254, 0], 253)
        );
        assert_eq!(note.data[..3], [15, 60, 127]);
        assert_eq!(Event::from_message(0, 0x003c80).kind, 7);
        assert_eq!(Event::from_message(0, 0x103ca1).kind, 8);
        let cc = Event::from_message(0, 0x7f40b2);
        assert_eq!(cc.data[0], 2);
        assert_eq!(cc.data[4..8], 64u32.to_ne_bytes());
        assert_eq!(cc.data[8..], 127i32.to_ne_bytes());
    }

    #[test]
    fn disabled_logging_keeps_bound_midi_until_exit_and_driver_cleanup() {
        use super::super::diagnostics::{Evidence, Log};
        let root = std::env::temp_dir().join(format!("halljoy-midi-log-{}",std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let recorder = Arc::new(Evidence::default());
        let log = Log::new(&root,false,recorder.clone()).unwrap();
        let mut doc = ProfileDocument::default();
        for (k,v) in [("Enabled",1),("K4",61),("DepthPressure",0)] {
            doc.set("Midi",k,v);
        }
        let mut session = Session::monitor_fixture(Settings::from_profile(&doc).unwrap());
        assert!(session.player.enable_diagnostics());
        session.state = Arc::new(Output {
            trace: Some(recorder.session(session.start)),
            status: AtomicU8::new(Status::Connected as u8),
            ..Default::default()
        });
        let (tx,rx)=mpsc::sync_channel(32);
        session.output = Some(tx);
        let mut values = [0.; halljoy_mapping::KEY_COUNT];
        session.sample(Some(&values));
        values[9] = 1.;
        session.sample(Some(&values));
        assert!(rx.try_recv().is_err());
        values[4] = 1.;
        session.sample(Some(&values));
        session.output.take();
        // Keep this test independent of scheduler and filesystem delays.
        let messages: Vec<_> = rx.iter().map(|q|q.message).collect();
        assert_eq!(messages, [0x7f3c90]);
        session.state.drain(queued(&messages), |_|true);
        drop(session);
        drop(log);
        let path = root.join("HallJoy.log");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("raw_hid_payload=0 bound_key_trace=0 midi_velocity_trace=1"));
        assert!(text.contains("privacy=midi_bound_only_no_text_no_serials_no_paths"));
        assert!(text.contains("evidence.midi.velocity_trace revision=2 autosave=1"));
        assert_eq!(text.matches("evidence.midi.attack ").count(),1);
        assert!(text.contains("physical=0 hid=4 note=60 channel=1"));
        assert!(!text.contains("hid=9 ") && !text.contains("/dev/"));
        assert!(text.contains("evidence.midi.velocity id=1 velocity=127 "));
        assert!(text.contains("evidence.midi.motion id=1 "));
        assert!(text.contains("stage=queued note=60 channel=1 status=144 velocity=127"));
        assert!(text.contains("stage=driver note=60 channel=1 status=144 velocity=127 result=0"));
        assert!(text.contains("stage=driver note=60 channel=1 status=128 velocity=0 result=0"));
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn slow_port_retirement_serializes_and_skips_superseded_targets() {
        let mut runner = Runner::default();
        let (tx, rx) = mpsc::channel();
        let (go, wait) = mpsc::channel();
        let old = tx.clone();
        runner.schedule(Box::new(move || {
            old.send(1).unwrap();
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
            old.send(2).unwrap();
        })).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), 1);
        for id in 3..=10 {
            let tx = tx.clone();
            runner.schedule(Box::new(move || tx.send(id).unwrap())).unwrap();
        }
        assert!(rx.try_recv().is_err());
        go.send(()).unwrap();
        runner.join();
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [2, 10]);
        runner.schedule(Box::new(move || tx.send(11).unwrap())).unwrap();
        runner.join();
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [11]);
    }

    #[test]
    fn missing_port_and_failed_release_cleanup_only_the_old_handle_and_reopen() {
        struct Mock<'a> {
            state: &'a Output,
            attempts: Vec<(bool, u32)>,
            lost: bool,
            fail_write: bool,
            closed: bool,
        }
        impl Sink for &mut Mock<'_> {
            fn service(&mut self, _: bool) -> (Status, Option<Vec<Endpoint>>) {
                if self.lost && !self.closed { (Status::Missing, None) }
                else { (Status::Connected, None) }
            }
            fn send(&mut self, msg: u32) -> bool {
                self.attempts.push((self.closed, msg));
                if !self.lost && msg == if self.fail_write { 0x3c82 } else { 0x603c92 } {
                    self.lost = true;
                    if !self.fail_write { self.state.refresh.store(true, Ordering::Release); }
                    !self.fail_write
                } else { true }
            }
            fn retains_old_handle(&self) -> bool { true }
            fn close(&mut self) {
                assert!(!self.closed);
                self.closed = true;
                self.state.refresh.store(true, Ordering::Release);
            }
        }
        for fail_write in [false, true] {
            let state = Output::default();
            let mut mock = Mock { state: &state, attempts: vec![], lost: false, fail_write, closed: false };
            let (tx, rx) = mpsc::channel();
            for (epoch, message) in [(0, 0x7f40b2), (0, 0x603c92), (0, 0x3c82),
                (0, 0x703d92), (1, 0x703d92), (2, 0x703e92)] {
                tx.send(Queued { message, epoch, tick: Instant::now() }).unwrap();
            }
            drop(tx);
            state.drain(rx, &mut mock);
            let mut expected = vec![(false,0x7f40b2), (false,0x603c92)];
            if fail_write { expected.push((false,0x3c82)); }
            expected.extend([(false,0x3c82), (false,0x40b2), (true,0x703e92), (true,0x3e82), (true,0x40b2)]);
            assert_eq!(mock.attempts, expected);
            assert_eq!(state.meter().stats.active, 0);
            assert_eq!(state.meter().stats.errors, u64::from(fail_write));
        }
    }

    #[test]
    fn control_only_wake_and_profile_reset_never_replay_a_held_attack() {
        let mut doc = ProfileDocument::default();
        for (k,v) in [
            ("Enabled", 1), ("K4", 61), ("QwertyLayers", 1), ("ShiftK4", 62),
            ("ControlBindings", 1), ("ControlK225", 2049), ("ControlK44", 2053), ("DepthPressure", 0),
        ] { doc.set("Midi", k, v); }
        let mut s = Session::monitor_fixture(Settings::from_profile(&doc).unwrap());
        let (tx, rx) = mpsc::sync_channel(32);
        s.output = Some(tx);
        s.state.publish_status(Status::Connected);
        let mut d = [0.; halljoy_mapping::KEY_COUNT];
        s.sample(Some(&d));
        let controls = s.digital.clone().unwrap();
        assert!(controls.push(44, true, 1, true));
        s.flush_controls();
        assert_eq!(rx.try_recv().unwrap().message, 0x7f40b2);
        controls.push(225, true, 2, false);
        d[4] = 1.;
        s.sample(Some(&d));
        assert_eq!(rx.try_recv().unwrap().message, 0x7f3d90);
        assert!(controls.push(44, false, 4, false));
        s.reset_profile(None, &Default::default());
        let flush = rx.try_recv().unwrap();
        assert_eq!((flush.epoch, flush.message), (1, 0));
        s.sample(Some(&d));
        assert!(!controls.ready());
        assert_eq!(s.snapshot().0.active, 0);
        s.state.publish_status(Status::Missing);
        d[4] = 0.;
        s.sample(Some(&d));
        d[4] = 1.;
        s.sample(Some(&d));
        s.state.publish_status(Status::Connected);
        s.sample(Some(&d));
        assert!(rx.try_recv().is_err());
        d[4] = 0.;
        s.sample(Some(&d));
        // A release of a never-delivered address is filtered in the ledger.
        assert!(rx.try_iter().all(|q| q.message & 0xf0 != 0x90));
        d[4] = 1.;
        s.sample(Some(&d));
        assert_eq!(rx.try_recv().unwrap().message, 0x7f3c90);
    }

    fn queued(messages: &[u32]) -> mpsc::Receiver<Queued> {
        let (tx, rx) = mpsc::channel();
        for &message in messages {
            tx.send(Queued {
                message,
                epoch: 0,
                tick: Instant::now(),
            })
            .unwrap();
        }
        rx
    }

    #[test]
    fn receiver_can_subscribe_just_before_the_first_pedal_press() {
        #[derive(Default)]
        struct Joining { checks: usize, sent: Vec<u32> }
        impl Sink for &mut Joining {
            fn service(&mut self, _: bool) -> (Status, Option<Vec<Endpoint>>) {
                self.checks += 1;
                (if self.checks == 1 { Status::Listening } else { Status::Connected }, None)
            }
            fn send(&mut self, msg: u32) -> bool { self.sent.push(msg); true }
        }
        let mut port = Joining::default();
        Output::default().drain(queued(&[
            0x40b2, 0x603ca2, 0x3c82, 0x7f40b2, 0x603c92, 0x3c82, 0x40b2
        ]), &mut port);
        assert!(port.checks >= 2);
        // The shared ledger also sends a final pedal reset for every used
        // channel at shutdown, even if the player already released it.
        assert_eq!(port.sent, [0x7f40b2, 0x603c92, 0x3c82, 0x40b2, 0x40b2]);
    }

    #[test]
    fn sent_notes_and_pressure_merge_preserve_other_notes_and_releases() {
        let state = Output::default();
        let mut sent = vec![];
        state.drain(
            queued(&[
                0x403c90, 0x103ca0, 0x203ca0, 0x603c91, 0x303ca0, 0x3c80, 0x3c81,
            ]),
            |m| {
                sent.push(m);
                true
            },
        );
        assert_eq!(
            &sent[..6],
            &[0x403c90, 0x203ca0, 0x603c91, 0x303ca0, 0x3c80, 0x3c81]
        );
        let d = state.meter();
        assert_eq!(d.stats.active, 0);
        assert_eq!(d.stats.merged, 1);
        assert_eq!(d.stats.messages, sent.len() as u64);
        assert_eq!(d.stats.last_sent, (96 << 12) + 189);
    }

    #[test]
    fn reset_releases_notes_and_pedal_and_discards_queued_attack() {
        let state = Output::default();
        let mut sent = vec![];
        state.drain(queued(&[0x7f40b2, 0x603c92, 0x643d92]), |m| {
            sent.push(m);
            if m == 0x603c92 {
                state.epoch.store(1, Ordering::Release);
            }
            true
        });
        assert_eq!(sent, [0x7f40b2, 0x603c92, 0x3c82, 0x40b2]);
        assert_eq!(state.meter().stats.active, 0);
    }

    #[test]
    fn failed_attack_is_cleaned_but_not_counted_as_sent() {
        let state = Output::default();
        let mut sent = vec![];
        state.drain(queued(&[0x403c90]), |m| {
            sent.push(m);
            m != 0x403c90
        });
        assert_eq!(sent, [0x403c90, 0x3c80, 0x40b0]);
        let d = state.meter();
        assert_eq!(
            (d.stats.last_sent, d.stats.errors, d.stats.messages),
            (0, 1, 2)
        );
    }

    #[test]
    fn expired_queue_skips_stale_attacks_and_accepts_a_new_epoch() {
        let state = Output::default();
        let (tx, rx) = mpsc::channel();
        let now = Instant::now();
        for (epoch, tick, message) in [
            (
                0,
                now - std::time::Duration::from_millis(MAX_QUEUE_AGE_MS),
                0x703c90,
            ),
            (0, now, 0x703d90),
            (1, now, 0x703e90),
        ] {
            tx.send(Queued {
                epoch,
                tick,
                message,
            })
            .unwrap();
        }
        drop(tx);
        let mut sent = vec![];
        state.drain(rx, |m| {
            sent.push(m);
            true
        });
        assert_eq!(sent, [0x703e90, 0x3e80, 0x40b0]);
        assert_eq!(state.meter().stats.expired, 1);
    }
}
