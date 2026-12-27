//! Native protocol routes. Only fixed labels and numeric USB identity
//! reach the report. Never forward a driver error string or a sysfs path.
use super::{Device, Snapshot, hidraw};
use halljoy_mapping::{profile_files, report_rates::{Kind, Session as TransportSession}, support_report::History};
use std::{
    io,
    path::PathBuf,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[path = "diagnostics_hid.rs"]
mod hid;
#[path = "diagnostics_tester.rs"]
mod tester;
pub(crate) use tester::Tester;
pub(super) use hid::verified_open;

#[path = "diagnostics_midi.rs"]
mod music;
pub(crate) use music::Trace as MidiTrace;
#[path = "diagnostics_pads.rs"]
mod pads;
pub(crate) use pads::Writer as PadTrace;
#[path = "diagnostics_hero.rs"]
mod hero;
#[path = "diagnostics_overlay.rs"]
pub(crate) mod overlay;

#[derive(Default)]
struct Regular {
    pads: pads::History,
    hero: hero::History,
}

#[derive(Default)]
pub(crate) struct Evidence {
    midi: music::Evidence,
    pads: pads::Queue,
    hero: std::sync::OnceLock<hero::Queue>,
}

impl Evidence {
    pub(crate) fn session(&self, started: Instant) -> MidiTrace {
        self.midi.session(started)
    }
}

// Separate transport variants with distinct startup/cleanup behavior. A
// mixed RongYuan candidate has one owner before it proves a wire protocol.
macro_rules! routes {
    ($($name:ident),+ $(,)?) => {
        #[repr(usize)]
        pub(super) enum RouteId { $($name),+ }
        pub(super) const GROUPS: &[&str] = &[$(stringify!($name)),+];
    };
}
routes! {
    KeychronDepth, KeychronOnboard, KeychronTravel, Neo65, RongYuanCombined, RongYuanPoll,
    RongYuanRadio, RongYuanStream, Wooting, A0, Razer, Tartarus, W669, Madlions,
    He80, BkX68, Boom68, Yotei104, Magcore87, OpenAir75, Hero,
    Witmod, CorsairK70, CorsairVanguard, DrunkDeer, ApexLegacy,
    ApexTklGen3, ApexMiniUsb, ApexMiniRadio, Mini60, MelGeek,
    SparkLink, LogitechRapid, Addressed, MHub, Nano68,
    Gt75, Ace68Gt, Ace60, FuryM30, Mad68Dual,
    Mad68ProR, Rm6x21, Hex, Sayo, JingTai,
}
// Keep entire sweeps. Never report a partially evicted catalog as complete.
const KEEP: usize = 512 / (GROUPS.len() + 4);
impl Device {
    pub(super) fn advisory_protocol(&self) -> u8 {
        match self {
            Self::Vendor(device) => device.advisory_protocol(),
            Self::W669(_) => 7,
            Self::RongYuan { .. } => 22, // polled protocols override with board proof
            Self::RawTravel(device) => match device.report_route() {
                RouteId::Neo65 => 24,
                _ => 38,
            },
            Self::Passive(device) => match device.report_route() {
                RouteId::Tartarus => 23,
                RouteId::A0 => 41,
                _ => 0,
            },
            _ => 0,
        }
    }

    fn group(&self) -> usize {
        let route = match self {
            Self::K4(_) => RouteId::KeychronDepth,
            Self::RawTravel(device) => device.report_route(),
            Self::RongYuan { stream: Some(s), .. } if s.receiver() => RouteId::RongYuanRadio,
            Self::RongYuan { stream: Some(_), polled: Some(_), .. } => RouteId::RongYuanCombined,
            Self::RongYuan { polled: Some(_), .. } => RouteId::RongYuanPoll,
            Self::RongYuan { .. } => RouteId::RongYuanStream,
            Self::Passive(device) => device.report_route(),
            Self::W669(_) => RouteId::W669,
            Self::Madlions(_) => RouteId::Madlions,
            Self::Vendor(device) => device.report_route(),
        };
        route as usize
    }
}

#[derive(Default, Clone, Copy)]
struct Route {
    present: usize,
    active: usize,
    starts: u64,
    failures: u64,
}

// Count only what an adapter publishes, including legitimate zero travel.
// Some adapters suppress unchanged reports, so this is not the USB poll rate.
#[derive(Default)]
struct Activity {
    reading: std::sync::OnceLock<tester::Reading>,
    transport: Arc<TransportSession>,
    #[cfg(windows)]
    scheduling: AtomicU64,
    #[cfg(windows)]
    lock_us: AtomicU64,
    #[cfg(windows)]
    work_us: AtomicU64,
    #[cfg(windows)]
    late_frames: AtomicU64,
    interfaces: std::sync::OnceLock<Vec<hid::Interface>>,
    last_ms: AtomicU64,
    updates: AtomicU64,
    rate: AtomicU64,
    peak: AtomicU64,
}
#[derive(Default)]
struct RateWindow {
    since: Option<u64>,
    samples: u64,
}
impl RateWindow {
    fn sample(&mut self, data: &Activity, now: u64) {
        data.last_ms.store(now, Relaxed);
        data.updates.fetch_add(1, Relaxed);
        let since = *self.since.get_or_insert(now);
        let elapsed = now.saturating_sub(since);
        if elapsed >= 1000 {
            let rate = (self.samples * 1000 + elapsed / 2) / elapsed;
            data.rate.store(rate, Relaxed);
            data.peak.fetch_max(rate, Relaxed);
            self.since = Some(now);
            self.samples = 0;
        }
        self.samples += 1;
    }
}
#[derive(Clone)]
struct Source {
    generation: u64,
    protocol: &'static str,
    usb: Option<(u16, u16)>,
    activity: Arc<Activity>,
}
impl Source {
    fn stats(&self, now: u64) -> (u64, u64, u64, u64) {
        let age = now.saturating_sub(self.activity.last_ms.load(Relaxed));
        let current = if age >= 1000 {
            0
        } else {
            self.activity.rate.load(Relaxed)
        };
        (
            self.activity.updates.load(Relaxed),
            current,
            self.activity.peak.load(Relaxed),
            age,
        )
    }
}
#[cfg(all(test, target_os = "linux"))]
pub(super) fn live_report_count(usb: (u16, u16), kind: Kind) -> u64 {
    state().sources.iter().filter(|source| source.usb == Some(usb))
        .map(|source| source.activity.transport.read(kind).count).sum()
}

fn transport_lines(
    activity: &Activity, protocol: &str, usb: Option<(u16, u16)>, generation: u64,
    time: u128, mut emit: impl FnMut(&[u8]),
) {
    let (vid, pid) = usb.unwrap_or_default();
    activity.hid_log(time, (vid, pid), generation, protocol, &mut emit);
    #[cfg(windows)]
    {
        let flags = activity.scheduling.load(Relaxed);
        emit(format!("uptime_ms={time} input.mixer generation={generation} priority={} high_qos={} max_lock_us={} max_work_us={} late_frames={} late_us=8000\n",
            flags & 1, (flags >> 1) & 1, activity.lock_us.load(Relaxed),
            activity.work_us.load(Relaxed), activity.late_frames.load(Relaxed)).as_bytes());
    }
    for kind in Kind::ALL {
        let r = activity.transport.read(kind);
        if r.count == 0 { continue; }
        emit(format!(
            "uptime_ms={time} input.transport protocol={protocol:?} vid={vid:04X} pid={pid:04X} generation={generation} kind={} count={} hz={} peak_hz={} age_ms={} max_gap_ms={}\n",
            kind.id(), r.count, r.hz, r.peak_hz, r.age_ms, r.max_gap_ms
        ).as_bytes());
    }
}

struct Registry {
    sources: Vec<Source>,
    routes: [Route; GROUPS.len()],
    events: History,
    incident: u64,
}
impl Default for Registry {
    fn default() -> Self {
        Self { routes: [Route::default(); GROUPS.len()], sources: Vec::new(),
               events: History::default(), incident: 0 }
    }
}
static START: LazyLock<Instant> = LazyLock::new(Instant::now);
static STATE: LazyLock<Mutex<Registry>> = LazyLock::new(Default::default);
fn state() -> std::sync::MutexGuard<'static, Registry> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(not(target_os="android"))]
pub(super) fn resume_failed(error: io::ErrorKind, delay: Option<Duration>) {
    let mut registry = state();
    registry.incident += 1;
    registry.events.push(format!(
        "uptime_ms={} engine.resume_failed kind={error:?} retry_ms={}\n",
        START.elapsed().as_millis(), delay.map_or(0, |d| d.as_millis()),
    ).as_bytes());
}

pub(super) fn guard_unavailable(id:(u16,u16),error:&io::Error){
    state().events.push(format!("uptime_ms={} mad68pr.restore_guard vid={:04X} pid={:04X} mode=passive error={:?}\n",
        START.elapsed().as_millis(),id.0,id.1,error.kind()).as_bytes());
}

pub(super) fn w669_event(fields: std::fmt::Arguments<'_>) {
    state().events.push(format!("uptime_ms={} trace.w669 {fields}\n",
        START.elapsed().as_millis()).as_bytes());
}

pub(super) fn rongyuan_busy(id:(u16,u16),error:&io::Error){
    state().events.push(format!("uptime_ms={} rongyuan.open vid={:04X} pid={:04X} busy=1 error={:?}\n",
        START.elapsed().as_millis(),id.0,id.1,error.kind()).as_bytes());
}

pub(super) fn wireless(event:crate::rongyuan::receiver::Progress){
    state().events.push(format!("uptime_ms={} rongyuan.rf {event:?}\n",START.elapsed().as_millis()).as_bytes());
}

pub(super) fn womier(event:crate::rongyuan::womier::Evidence){
    state().events.push(format!("uptime_ms={} womier.3719 {event:?}\n",START.elapsed().as_millis()).as_bytes());
}

pub(super) fn nano68(result:halljoy_mapping::vendor_hid::mhub::Inspection,version:u16) {
    state().events.push(format!("uptime_ms={} evidence.nano68 access_probe mode=shared_ro settings={result:?} firmware={version:04x}\n",START.elapsed().as_millis()).as_bytes());
}

pub(super) fn sonix(data:&halljoy_mapping::vendor_hid::sonix::Summary,connected:bool) {
    let now=START.elapsed().as_millis();
    data.lines(connected,|line|{state().events.push(format!("uptime_ms={now} {line}\n").as_bytes());});
}

pub(super) fn yotei(s:halljoy_mapping::vendor_hid::alumix104::Summary) {
    state().events.push(format!(
        "uptime_ms={} alumix104.selected reports={} samples={} unique={} zero={} invalid={} other={} idle={} gap_ms={} on_ack={} off_ack={} final_write={} final_ack={} gamepad=0 midi=0\n",
        START.elapsed().as_millis(),s.reports,s.samples,s.positions,s.released,s.invalid,s.other,
        s.idle,s.max_gap_ms,s.ack_on,s.ack_off,s.final_write as u8,s.final_ack as u8
    ).as_bytes());
}

pub(super) fn inventory(devices: &[(PathBuf, Device)]) {
    let mut counts = [0usize; GROUPS.len()];
    for (_, device) in devices {
        counts[device.group()] += 1;
    }
    for (r, n) in state().routes.iter_mut().zip(counts) {
        r.present = n;
    }
}

pub(super) struct Observation {
    generation: u64,
    group: usize,
    name: &'static str,
    active: bool,
    usb: Option<(u16, u16)>,
    activity: Arc<Activity>,
    rate: RateWindow,
}
impl Observation {
    // No recording buffers for other HERO variants. The shared protocol
    // emits observations only after an exact HERO84 UUID and matching reply.
    pub(super) fn observe_hero(
        &self, source: Option<Arc<Evidence>>,
    ) -> impl FnMut(&[halljoy_mapping::vendor_hid::hero::Reading]) + use<> {
        let session = self.generation;
        let mut writer = None;
        move |rows| {
            if let Some(source) = &source {
                writer.get_or_insert_with(|| hero::Writer::new(Arc::clone(source), session)).record(rows);
            }
        }
    }

    pub(super) fn usb(&self) -> (u16, u16) {
        self.usb.unwrap_or_default()
    }

    pub(super) fn start(device: &Device, root: &std::path::Path) -> Self {
        Self::open(device.group(), device.name(), root)
    }
    pub(super) fn onboard(root: &std::path::Path) -> Self {
        Self::open(RouteId::KeychronOnboard as usize, "Keychron HJO1 onboard", root)
    }
    fn open(group: usize, name: &'static str, root: &std::path::Path) -> Self {
        let usb = hidraw::hex(&root.join("idVendor")).zip(hidraw::hex(&root.join("idProduct")));
        let mut registry = state();
        registry.routes[group].starts += 1;
        let o = Self {
            generation: registry.routes[group].starts,
            group,
            name,
            active: false,
            usb,
            activity: Arc::default(),
            rate: RateWindow::default(),
        };
        o.record(&mut registry, "probe", None);
        o
    }
    fn record(&self, r: &mut Registry, stage: &str, error: Option<&io::Error>) {
        let now = START.elapsed().as_millis();
        let kind = error.map(io::Error::kind);
        let code = error.and_then(io::Error::raw_os_error).unwrap_or_default();
        let (vid, pid) = self.usb.unwrap_or_default();
        let updates = self.activity.updates.load(Relaxed);
        let peak = self.activity.peak.load(Relaxed);
        let age = (now as u64).saturating_sub(self.activity.last_ms.load(Relaxed));
        let age = if updates == 0 { 0 } else { age };
        r.events.push(
            format!(
                "uptime_ms={now} hid.{stage} route={} protocol=\"{}\" vid={vid:04X} pid={pid:04X} generation={} updates={updates} peak_hz={peak} age_ms={age} error={code} kind={kind:?}\n",
                GROUPS[self.group], self.name, self.generation
            )
            .as_bytes(),
        );
    }
    #[cfg(windows)]
    pub(super) fn scheduling(&self, flags: u32) {
        self.activity.scheduling.store(u64::from(flags), Relaxed);
    }

    #[cfg(windows)]
    pub(super) fn timing(&self, wait: Duration, total: Duration) {
        // Per-source counters have one writer. No logging locks on the HID thread.
        let work = total.saturating_sub(wait);
        for (peak, elapsed) in [(&self.activity.lock_us, wait), (&self.activity.work_us, work)] {
            let us = elapsed.as_micros() as u64;
            if us > peak.load(Relaxed) { peak.store(us, Relaxed); }
        }
        if total >= Duration::from_millis(8) { self.activity.late_frames.fetch_add(1, Relaxed); }
    }

    pub(super) fn sample(&mut self, id: u64, hjo1: bool) {
        self.rate
            .sample(&self.activity, START.elapsed().as_millis() as u64);
        if !self.active {
            self.active = true;
            self.publish_interfaces();
            // The scale can depend on the exact HID usage. Resolve it once
            // after proof, outside both the mixer and the diagnostics lock.
            self.identify(id, hjo1);
            let mut r = state();
            r.routes[self.group].active += 1;
            r.sources.push(Source {
                generation: self.generation,
                protocol: self.name,
                usb: self.usb,
                activity: self.activity.clone(),
            });
            self.record(&mut r, "active", None);
        }
    }
    fn detach(&mut self, r: &mut Registry) {
        if self.active {
            r.routes[self.group].active -= 1;
            r.sources
                .retain(|s| !Arc::ptr_eq(&self.activity, &s.activity));
            self.active = false;
        }
    }
    pub(super) fn finish(&mut self, stopped: bool, err: Option<&io::Error>) {
        let mut r = state();
        if !stopped && err.is_some() {
            r.routes[self.group].failures += 1;
            r.incident += 1;
        }
        transport_lines(&self.activity, self.name, self.usb, self.generation, START.elapsed().as_millis(),
            |line| { r.events.push(line); });
        self.record(
            &mut r,
            if stopped {
                "stop"
            } else if self.active {
                "end"
            } else {
                "refused"
            },
            err,
        );
        self.detach(&mut r);
    }
}
impl Drop for Observation {
    fn drop(&mut self) {
        if self.active {
            self.detach(&mut state());
        }
    }
}

#[derive(Default, Copy, Clone, PartialEq, Eq)]
pub(crate) struct Status {
    paused: bool,
    warning: bool,
    mouse_denied: bool,
    pads: usize,
    midi: u8,
    send_errors: u64,
    resets: u64,
    midi_capacity_loss: u64,
    midi_invalid: u64,
    overlay: bool,
}
impl Status {
    pub fn from_live(live: &Snapshot, pads: usize, overlay: bool) -> Self {
        let out = live.midi.0.output;
        Self {
            paused: live.paused,
            warning: live.notice.is_some(),
            mouse_denied: live.mouse_denied,
            pads,
            midi: live.midi.1,
            send_errors: out.errors,
            resets: out.expired + out.overflows,
            midi_capacity_loss: live.midi.0.capacity_loss,
            midi_invalid: live.midi.0.invalid,
            overlay,
        }
    }

    /// Text for a public support request. It is built only from these flags and
    /// counters, never from the log, and so cannot carry keys, paths or tokens.
    pub fn summary(&self) -> String {
        format!("HallJoy {} {}\npaused={}\nwarning={}\noverlay={}\npads={}\nresets={}\nsend_errors={}",
            env!("HALLJOY_VERSION"), crate::OS_NAME, u8::from(self.paused), u8::from(self.warning),
            u8::from(self.overlay), self.pads, self.resets, self.send_errors)
    }
}
fn snapshot(
    seq: u64,
    live: Status,
    inventory: io::Result<Vec<super::access::Interface>>,
    midi: &music::History,
    regular: Option<&Regular>,
) -> (Vec<u8>, u64, usize) {
    use std::io::Write;
    let mut out = Vec::with_capacity(4096);
    let time = START.elapsed().as_millis();
    let bound = regular.is_some_and(|r| r.pads.active());
    let sensor = regular.is_some_and(|r| r.hero.active());
    writeln!(out,"HallJoy {} {} support report schema=2 bounded_history=512 bounded_state=512 no_keyboard_text=1 raw_hid_payload=0 bound_key_trace={} midi_velocity_trace={} hero84_travel_trace={}",env!("HALLJOY_VERSION"),crate::OS_NAME, u8::from(bound), u8::from(midi.active()), u8::from(sensor)).unwrap();
    let scope = match (sensor, bound, midi.active()) {
        (true, _, _) => "hero84_sensor_positions_and_enabled_bound_traces_no_text_no_serials_no_paths",
        (_, true, true) => "gamepad_and_midi_bound_only_no_text_no_serials_no_paths",
        (_, true, false) => "gamepad_bound_only_no_text_no_serials_no_paths",
        (_, false, true) => "midi_bound_only_no_text_no_serials_no_paths",
        _ => "no_keys_no_input_values_no_serials_no_paths",
    };
    writeln!(out,"uptime_ms={time} session.begin version={} schema=2 privacy={scope}",env!("HALLJOY_VERSION")).unwrap();
    midi.append(&mut out,time);
    overlay::append(&mut out, time);
    if let Some(r) = regular {
        r.pads.append(&mut out, time);
        r.hero.append(&mut out, time);
    }
    let (routes, incident, connected) = {
        let r = state();
        r.events.emit(|line| {
            out.extend_from_slice(line);
            true
        });
        for source in &r.sources {
            transport_lines(&source.activity, source.protocol, source.usb, source.generation, time,
                |line| out.extend_from_slice(line));
            let (updates, hz, peak, age) = source.stats(time as u64);
            let (vid, pid) = source.usb.unwrap_or_default();
            writeln!(out,"uptime_ms={time} input.publications protocol=\"{}\" vid={vid:04X} pid={pid:04X} updates={updates} hz={hz} peak_hz={peak} age_ms={age} generation={}",source.protocol, source.generation).unwrap();
        }
        (r.routes, r.incident, r.sources.len())
    };
    let valid = inventory.is_ok();
    let items = inventory.unwrap_or_default();
    #[cfg(target_os = "linux")]
    writeln!(out, "uptime_ms={time} output.permissions uinput={}", super::access::uinput().label()).unwrap();
    #[cfg(target_os = "macos")]
    {
        let (listen, post) = super::access::permissions();
        writeln!(out, "uptime_ms={time} output.permissions virtual_hid=unchecked input_monitoring={} post_events={}",
            listen as u8, post as u8).unwrap();
    }
    #[cfg(target_os = "android")]
    writeln!(out, "uptime_ms={time} output.permissions tester=in_app external_gamepad=unavailable").unwrap();
    #[cfg(windows)]
    writeln!(out, "uptime_ms={time} output.permissions vigem_present={}", super::uinput::present() as u8).unwrap();
    #[cfg(windows)]
    super::uinput::write_timing(&mut out, time);
    let transport = match std::env::consts::OS {
        "macos" => "iokit", "android" => "usb_host", "windows" => "hid", _ => "hidraw",
    };
    for d in items.iter().take(256) {
        writeln!(out,"uptime_ms={time} hid.candidate vid={:04X} pid={:04X} interface={:02X} metadata_only=1 {transport}={} descriptor={}",
            d.vid, d.pid, d.number, d.access.label(), u8::from(d.descriptor)).unwrap();
    }
    writeln!(
        out,
        "uptime_ms={time} inventory.complete limit=256 available={} total={}",
        valid as u8,
        items.len()
    )
    .unwrap();
    let source = if connected > 0 {
        "connected"
    } else {
        "none_reported"
    };
    let n = routes.len();
    let start = out.len();
    writeln!(out,"uptime_ms={time} snapshot.begin seq={seq} schema=2 source={source} native_sources={connected} paused={} warning={}",live.paused as u8,live.warning as u8).unwrap();
    writeln!(out,"uptime_ms={time} input.config seq={seq} pads={} midi_state={} send_errors={} queue_resets={} overlay={} mouse_denied={} midi_capacity_loss={} midi_invalid={}",live.pads,live.midi,live.send_errors,live.resets,live.overlay as u8,live.mouse_denied as u8,live.midi_capacity_loss,live.midi_invalid).unwrap();
    let scope = match std::env::consts::OS {
        "macos" => "macos_routes", "android" => "android_routes",
        "windows" => "windows_routes", _ => "linux_routes",
    };
    writeln!(out,"uptime_ms={time} diagnostics.coverage seq={seq} scope={scope} catalog={n} visited={n} rows={n} complete=1").unwrap();
    for (index, r) in routes.iter().enumerate() {
        let id = GROUPS[index];
        writeln!(out,"uptime_ms={time} native seq={seq} index={index} id={id} observation=route present={} connected={} active_sessions={} generation={} failures={}",(r.present!=0) as u8,(r.active!=0) as u8,r.active,r.starts,r.failures).unwrap();
    }
    writeln!(
        out,
        "uptime_ms={time} snapshot.end seq={seq} rows={n} complete=1"
    )
    .unwrap();
    (out, incident, start)
}

enum Command {
    Update(Status, bool),
    Open(Status),
}
pub(crate) struct Log {
    pub enabled: bool,
    /// Keep a failed publication visible until a later write really succeeds.
    pub write_error: Option<i32>,
    last: Option<(Status, bool)>,
    tx: Option<mpsc::SyncSender<Command>>,
    replies: mpsc::Receiver<io::Result<Option<PathBuf>>>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Log {
    pub fn new(root: &std::path::Path, enabled: bool, evidence: Arc<Evidence>) -> io::Result<Self> {
        let path = root.join("HallJoy.log");
        let (tx, rx) = mpsc::sync_channel(8);
        let (reply, replies) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("halljoy-log".into())
            .spawn(move || {
                let mut status = Status::default();
                let mut continuous = enabled;
                let mut midi = music::History::default();
                let mut standard = Regular::default();
                let mut midi_dirty = false;
                let mut last_attempt = Instant::now();
                let mut incident = 0;
                let mut seq = 0;
                let mut history = std::collections::VecDeque::<Vec<u8>>::new();
                let mut last = Instant::now();
                let mut reported_error = false;
                loop {
                    let mut open = false;
                    let mut force = false;
                    let mut shutdown = false;
                    match rx.recv_timeout(Duration::from_secs(1)) {
                        Ok(Command::Open(now)) => {
                            status = now;
                            open = true;
                        }
                        Ok(Command::Update(now, on)) => {
                            force = continuous != on
                                || (!status.warning && now.warning)
                                || status.send_errors < now.send_errors;
                            continuous = on;
                            status = now;
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => shutdown = true,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    let failed = state().incident != incident;
                    // The Windows MIDI trace requests a bounded snapshot even
                    // with continuous logging off. Coalesce bursts and flush
                    // once at shutdown, after the output worker released notes.
                    standard.pads.collect(&evidence);
                    if let Some(queue) = evidence.hero.get() {
                        standard.hero.collect(queue);
                    }
                    if evidence.midi.pending() {
                        midi.collect(&evidence.midi);
                        midi_dirty = true;
                    }
                    let regular = open || force || failed
                        || (continuous && (shutdown || last.elapsed() >= Duration::from_secs(1)));
                    let save = regular || (midi_dirty && (shutdown || last_attempt.elapsed() >= Duration::from_secs(1)));
                    if save || last.elapsed() >= Duration::from_secs(30) {
                        let inv = super::access::inventory();
                        seq += 1;
                        // MIDI alone must never save pad or sensor samples.
                        let (mut data, seen, start) = snapshot(seq, status, inv, &midi, regular.then_some(&standard));
                        incident = seen;
                        last = Instant::now();
                        let sweep = data.split_off(start);
                        history.push_back(sweep);
                        if history.len() > KEEP {
                            history.pop_front();
                        }
                        if save {
                            let mut report = data;
                            for previous in &history {
                                report.extend_from_slice(previous);
                            }
                            last_attempt = Instant::now();
                            match profile_files::publish(&path, &report, true) {
                                Ok(()) => {
                                    midi_dirty = false;
                                    if open || reported_error {
                                        let _ = reply.send(Ok(open.then(|| path.clone())));
                                    }
                                    reported_error = false;
                                }
                                Err(e) => {
                                    if !reported_error || open {
                                        let _ = reply.send(Err(e));
                                    }
                                    reported_error = true;
                                }
                            }
                        }
                    }
                    if shutdown {
                        break;
                    }
                }
            })?;
        Ok(Self {
            enabled,
            write_error: None,
            last: None,
            tx: Some(tx),
            replies,
            worker: Some(worker),
        })
    }
    pub fn update(&mut self, live: Status, open: bool) -> io::Result<Option<PathBuf>> {
        let tx = self.tx.as_ref().unwrap();
        if open {
            tx.try_send(Command::Open(live))
                .map_err(|_| io::Error::other("Support log is busy"))?;
        } else if self.last != Some((live, self.enabled))
            && tx.try_send(Command::Update(live, self.enabled)).is_ok()
        {
            self.last = Some((live, self.enabled));
        }
        match self.replies.try_recv() {
            Ok(Ok(path)) => {
                self.write_error = None;
                Ok(path)
            }
            Ok(Err(error)) => {
                self.write_error = Some(error.raw_os_error().unwrap_or_default());
                Err(error)
            }
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) if self.write_error.is_none() => {
                self.write_error = Some(0);
                Err(io::Error::other("Support log is unavailable"))
            }
            Err(mpsc::TryRecvError::Disconnected) => Ok(None),
        }
    }
}
impl Drop for Log {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn mixer_latency_is_separate_from_hid_and_output_latency() {
        let a = Observation::open(RouteId::Rm6x21 as usize, "test", std::path::Path::new("absent"));
        a.scheduling(3);
        a.timing(Duration::from_micros(100), Duration::from_micros(300));
        a.timing(Duration::from_millis(9), Duration::from_millis(10));
        let mut report = Vec::new();
        transport_lines(&a.activity, "test", None, 1, 0, |row| report.extend_from_slice(row));
        assert!(String::from_utf8(report).unwrap().contains(
            "input.mixer generation=1 priority=1 high_qos=1 max_lock_us=9000 max_work_us=1000 late_frames=1"));
    }

    #[test]
    fn publication_rate_is_per_session_and_goes_idle_without_new_reports() {
        let src = Source {
            generation: 1,
            protocol: "demo",
            usb: None,
            activity: Arc::default(),
        };
        let mut window = RateWindow::default();
        for now in (100..=1100).step_by(5) {
            window.sample(&src.activity, now);
        }
        assert_eq!(src.stats(1100), (201, 200, 200, 0));
        assert_eq!(src.stats(2400), (201, 0, 200, 1300));
        window.sample(&src.activity, 2500);
        assert_eq!(src.stats(2500), (202, 1, 200, 0));
    }
    #[test]
    fn disabled_log_is_written_on_explicit_open_only() {
        let root = std::env::temp_dir().join(format!("halljoy-report-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("HallJoy.log");
        drop(Log::new(&root, false, Arc::default()).unwrap());
        assert!(!path.exists());
        let mut log = Log::new(&root, false, Arc::default()).unwrap();
        let opened = log.update(Status::default(), true).unwrap().or_else(|| {
            log.replies
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap()
        });
        assert_eq!(opened.as_ref(), Some(&path));
        drop(log);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("complete=1"));
        assert!(!text.contains("/dev/") && !text.contains("/sys/"));
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn log_error_survives_idle_updates_and_clears_after_recovery() {
        let root = std::env::temp_dir().join(format!("log-retry-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("HallJoy.log");
        std::fs::create_dir(&path).unwrap();
        let mut log = Log::new(&root, false, Arc::default()).unwrap();
        let start = Instant::now();
        let mut result = log.update(Status::default(), true);
        while result.is_ok() && start.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(5));
            result = log.update(Status::default(), false);
        }
        assert!(result.is_err());
        let error = log.write_error.unwrap();
        assert!(log.update(Status::default(), false).unwrap().is_none());
        assert_eq!(log.write_error, Some(error));
        std::fs::remove_dir(&path).unwrap();
        // Continuous logging should recover in the background without opening a file.
        log.enabled = true;
        let start = Instant::now();
        while log.write_error.is_some() && start.elapsed() < Duration::from_secs(5) {
            assert!(log.update(Status::default(), false).unwrap().is_none());
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(log.write_error, None);
        drop(log);
        assert!(std::fs::read_to_string(&path).unwrap().contains("complete=1"));
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn two_sessions_on_one_route_survive_independent_stop_and_cleanup() {
        let path = std::path::Path::new("/sys/halljoy-absent-fixture");
        let group = RouteId::Rm6x21 as usize;
        let mut a = Observation::open(group, "RM test", path);
        let mut b = Observation::open(group, "RM test", path);
        a.usb = Some((0x1ca2, 0x1902));
        assert_ne!(a.generation, b.generation);
        a.sample(1, false);
        a.sample(1, false);
        {
            let _scope = a.monitor();
            for _ in 0..50 { halljoy_mapping::report_rates::received(Kind::HidInput); }
        }
        b.sample(2, false);
        let dump = || String::from_utf8(snapshot(72, Status::default(), Ok(vec![]), &Default::default(), None).0).unwrap();
        let both = dump();
        assert!(both.contains("native_sources=2 "));
        assert!(both.contains("id=Rm6x21 observation=route present=0 connected=1 active_sessions=2"));
        a.finish(true, Some(&io::Error::other("/dev/hidraw-private")));
        let single = dump();
        assert!(single.contains("native_sources=1 "));
        assert!(single.lines().any(|line| line.contains("hid.stop route=Rm6x21")
            && line.contains(&format!("vid=1CA2 pid=1902 generation={} updates=2 ", a.generation))));
        assert!(!single.contains("hidraw-private"));
        for report in [&both, &single] {
            assert!(report.lines().any(|line| line.contains("input.transport")
                && line.contains(&format!("vid=1CA2 pid=1902 generation={} kind=hid_input count=50 ", a.generation))));
        }
        b.finish(true, None);
        assert!(dump().contains("native_sources=0 "));
    }
    #[test]
    fn report_has_bounded_inventory_complete_adapter_rows_and_no_raw_data() {
        let (bytes, _, _) = snapshot(18, Status::default(), Ok(vec![crate::platform::access::Interface {
            vid: 0x3434, pid: 0x0e40, number: 2, access: crate::platform::access::Access::Read, descriptor: true,
        }; 300]), &Default::default(), None);
        let s = String::from_utf8(bytes).unwrap();
        assert_eq!(s.matches("hid.candidate ").count(), 256);
        assert!(s.starts_with(&format!("HallJoy {} {} support report ", env!("HALLJOY_VERSION"), crate::OS_NAME)));
        let (transport, permission, scope) = if cfg!(target_os = "macos") {
            ("iokit", "virtual_hid=unchecked", "macos_routes")
        } else if cfg!(windows) {
            ("hid", "vigem_present=", "windows_routes")
        } else {
            ("hidraw", "uinput=", "linux_routes")
        };
        assert!(s.contains(&format!("vid=3434 pid=0E40 interface=02 metadata_only=1 {transport}=read_only descriptor=1")));
        assert!(s.contains(&format!("output.permissions {permission}")));
        assert!(s.contains(&format!("diagnostics.coverage seq=18 scope={scope} ")));
        assert_eq!(s.matches("native seq=18 ").count(), GROUPS.len());
        assert!(s.contains(&format!("snapshot.end seq=18 rows={} complete=1", GROUPS.len())));
        assert_eq!(GROUPS.iter().collect::<std::collections::BTreeSet<_>>().len(), GROUPS.len());
        assert!(KEEP >= 1 && KEEP * (GROUPS.len() + 4) <= 512);
        for id in GROUPS {
            assert_eq!(s.matches(&format!(" id={id} observation=route ")).count(), 1);
        }
        assert!(!s.contains("/dev/"));
        assert!(!s.contains("/sys/"));
    }
}
