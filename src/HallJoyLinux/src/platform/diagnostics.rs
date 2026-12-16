//! Linux protocol routes. Only fixed labels and numeric USB identity
//! reach the report. Never forward a driver error string or a sysfs path.
use super::{Device, Snapshot, hidraw};
use halljoy_mapping::{profile_files, support_report::History};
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

// Separate transport variants with distinct startup/cleanup behavior. A
// mixed RongYuan candidate has one owner before it proves a wire protocol.
macro_rules! routes {
    ($($name:ident),+ $(,)?) => {
        #[repr(usize)]
        pub(super) enum RouteId { $($name),+ }
        const GROUPS: &[&str] = &[$(stringify!($name)),+];
    };
}
routes! {
    KeychronDepth, KeychronOnboard, KeychronTravel, Neo65, RongYuanCombined, RongYuanPoll,
    RongYuanRadio, RongYuanStream, Wooting, A0, Razer, Tartarus, W669, Madlions,
    He80, BkX68, Magcore87, OpenAir75, Hero,
    Witmod, CorsairK70, CorsairVanguard, DrunkDeer, ApexLegacy,
    ApexTklGen3, ApexMiniUsb, ApexMiniRadio, Mini60, MelGeek,
    SparkLink, LogitechRapid, Addressed, MHub, Nano68,
    Gt75, Ace68Gt, Ace60, FuryM30, Mad68Dual,
    Mad68ProR, Rm6x21, Hex, Sayo, JingTai,
}
// Keep entire sweeps. Never report a partially evicted catalog as complete.
const KEEP: usize = 512 / (GROUPS.len() + 4);
impl Device {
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
pub(crate) fn append_sources(text: &mut String) {
    use std::fmt::Write;
    let now = START.elapsed().as_millis() as u64;
    let r = state();
    for source in &r.sources {
        let (updates, rate, peak, age) = source.stats(now);
        let _ = write!(text, "\n{}", source.protocol);
        if let Some((vid, pid)) = source.usb {
            let _ = write!(text, " | VID/PID {vid:04X}:{pid:04X}");
        }
        let _ = write!(text, " | Δ {age} ms");
        if peak > 0 {
            let _ = write!(text, " | {rate} Hz | max {peak} Hz");
        }
        let _ = write!(text, " | Σ {updates}");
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
    pub(super) fn sample(&mut self) {
        self.rate
            .sample(&self.activity, START.elapsed().as_millis() as u64);
        if !self.active {
            self.active = true;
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
            overlay,
        }
    }
}
fn snapshot(
    seq: u64,
    live: Status,
    inventory: io::Result<Vec<(u16, u16, u16)>>,
) -> (Vec<u8>, u64, usize) {
    use std::io::Write;
    let mut out = Vec::with_capacity(4096);
    let time = START.elapsed().as_millis();
    writeln!(out,"HallJoy Linux support report schema=2 bounded_history=512 bounded_state=512 no_keyboard_text=1 raw_hid_payload=0 bound_key_trace=0 midi_velocity_trace=0").unwrap();
    writeln!(out,"uptime_ms={time} session.begin schema=2 privacy=no_keys_no_input_values_no_serials_no_paths").unwrap();
    let (routes, incident, connected) = {
        let r = state();
        r.events.emit(|line| {
            out.extend_from_slice(line);
            true
        });
        for source in &r.sources {
            let (updates, hz, peak, age) = source.stats(time as u64);
            let (vid, pid) = source.usb.unwrap_or_default();
            writeln!(out,"uptime_ms={time} input.publications protocol=\"{}\" vid={vid:04X} pid={pid:04X} updates={updates} hz={hz} peak_hz={peak} age_ms={age} generation={}",source.protocol, source.generation).unwrap();
        }
        (r.routes, r.incident, r.sources.len())
    };
    let valid = inventory.is_ok();
    let items = inventory.unwrap_or_default();
    for (vid, pid, num) in items.iter().take(256) {
        writeln!(out,"uptime_ms={time} hid.candidate vid={vid:04X} pid={pid:04X} interface={num:02X} metadata_only=1").unwrap();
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
    writeln!(out,"uptime_ms={time} input.config seq={seq} pads={} midi_state={} send_errors={} queue_resets={} overlay={} mouse_denied={}",live.pads,live.midi,live.send_errors,live.resets,live.overlay as u8,live.mouse_denied as u8).unwrap();
    writeln!(out,"uptime_ms={time} diagnostics.coverage seq={seq} scope=linux_routes catalog={n} visited={n} rows={n} complete=1").unwrap();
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
    last: Option<(Status, bool)>,
    tx: Option<mpsc::SyncSender<Command>>,
    replies: mpsc::Receiver<io::Result<Option<PathBuf>>>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Log {
    pub fn new(root: &std::path::Path, enabled: bool) -> io::Result<Self> {
        let path = root.join("HallJoy.log");
        let (tx, rx) = mpsc::sync_channel(8);
        let (reply, replies) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("halljoy-log".into())
            .spawn(move || {
                let mut status = Status::default();
                let mut continuous = enabled;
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
                    let save = open
                        || force
                        || failed
                        || (continuous && (shutdown || last.elapsed() >= Duration::from_secs(1)));
                    if save || last.elapsed() >= Duration::from_secs(30) {
                        let inv = hidraw::inventory().map(|nodes| {
                            nodes
                                .iter()
                                .map(|d| (d.id.0, d.id.1, d.number().unwrap_or(255)))
                                .collect()
                        });
                        seq += 1;
                        let (mut data, seen, start) = snapshot(seq, status, inv);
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
                            match profile_files::publish(&path, &report, true) {
                                Ok(()) => {
                                    reported_error = false;
                                    if open {
                                        let _ = reply.send(Ok(Some(path.clone())));
                                    }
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
        self.replies.try_recv().unwrap_or(Ok(None))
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
        drop(Log::new(&root, false).unwrap());
        assert!(!path.exists());
        let mut log = Log::new(&root, false).unwrap();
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
    fn two_sessions_on_one_route_survive_independent_stop_and_cleanup() {
        let path = std::path::Path::new("/sys/halljoy-absent-fixture");
        let group = RouteId::Rm6x21 as usize;
        let mut a = Observation::open(group, "RM test", path);
        let mut b = Observation::open(group, "RM test", path);
        a.usb = Some((0x1ca2, 0x1902));
        assert_ne!(a.generation, b.generation);
        a.sample();
        a.sample();
        b.sample();
        let dump = || String::from_utf8(snapshot(72, Status::default(), Ok(vec![])).0).unwrap();
        let both = dump();
        assert!(both.contains("native_sources=2 "));
        assert!(both.contains("id=Rm6x21 observation=route present=0 connected=1 active_sessions=2"));
        a.finish(true, Some(&io::Error::other("/dev/hidraw-private")));
        let single = dump();
        assert!(single.contains("native_sources=1 "));
        assert!(single.lines().any(|line| line.contains("hid.stop route=Rm6x21")
            && line.contains(&format!("vid=1CA2 pid=1902 generation={} updates=2 ", a.generation))));
        assert!(!single.contains("hidraw-private"));
        b.finish(true, None);
        assert!(dump().contains("native_sources=0 "));
    }
    #[test]
    fn report_has_bounded_inventory_complete_adapter_rows_and_no_raw_data() {
        let (bytes, _, _) = snapshot(18, Status::default(), Ok(vec![(0x3434, 0x0e40, 2); 300]));
        let s = String::from_utf8(bytes).unwrap();
        assert_eq!(s.matches("hid.candidate ").count(), 256);
        assert!(s.contains("vid=3434 pid=0E40 interface=02"));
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
