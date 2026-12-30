use std::{fs, os::fd::AsRawFd, path::Path};

use evdev::{Device, EventSummary, KeyCode, RelativeAxisCode, SynchronizationCode};
use super::*;

const BUTTONS: [KeyCode; 5] = [
    KeyCode::BTN_LEFT,
    KeyCode::BTN_RIGHT,
    KeyCode::BTN_MIDDLE,
    KeyCode::BTN_SIDE,
    KeyCode::BTN_EXTRA,
];

include!("../../../HallJoyApp/src/platform/mouse_pipeline.rs");

struct Mouse {
    physical: Option<PathBuf>,
    keyboard: bool,
    relay: Option<filter::Relay>,
    retry: Option<Instant>,
    device: Device,
    buttons: [bool; 5],
    low: i32,
    high: Option<i32>,
}

impl Mouse {
    fn open(path: &Path) -> io::Result<Self> {
        use std::os::unix::fs::MetadataExt;
        // An event number may have been reused between sysfs enumeration
        // and open. Check the actual fd before considering exclusive access.
        let fd = fs::File::open(path)?;
        let id = fd.metadata()?.rdev();
        let sys = fs::canonicalize(format!("/sys/dev/char/{}:{}", libc::major(id), libc::minor(id)))?;
        if path.file_name() != sys.file_name() { return Err(io::ErrorKind::NotConnected.into()); }
        let device = Device::from_fd(fd.into())?;
        device.set_nonblocking(true)?;
        if filter::own_pointer(&device) || !filter::pointer_node(&device) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let keys = device.get_key_state()?;
        Ok(Self {
            keyboard: device.supported_keys().is_some_and(|keys| keys.contains(KeyCode::KEY_A)),
            device,
            physical: (!sys.starts_with("/sys/devices/virtual")).then_some(sys),
            relay: None,
            retry: None,
            buttons: BUTTONS.map(|key| keys.contains(key)),
            low: 0,
            high: None,
        })
    }

    fn paired(&self, roots: &[PathBuf]) -> bool {
        self.keyboard && self.physical.as_ref().is_some_and(|path|
            roots.iter().any(|root| path.starts_with(root)))
    }

    fn read(
        &mut self,
        policy: filter::Policy,
        paired: bool,
        focused: bool,
        mut motion: Option<&mut [i32; 2]>,
        mut report: impl FnMut([bool; 5], i32),
    ) -> io::Result<()> {
        let wanted = policy.mouse != 0 || (paired && policy.keyboard_enabled());
        if self.physical.is_none() || (self.keyboard && !paired) || !wanted {
            self.retry = None;
            if let Some(relay) = self.relay.take() { relay.remove(&mut self.device)?; }
        } else if self.relay.is_none() && self.retry.is_none_or(|next| Instant::now() >= next) {
            match filter::Relay::create(&self.device, true) {
                Ok(relay) => { self.relay = Some(relay); self.retry = None; }
                Err(_) => self.retry = Some(Instant::now() + Duration::from_secs(5)),
            }
        }
        if let Some(relay) = &mut self.relay
            && (if focused { relay.standby(&mut self.device) } else { relay.arm(&mut self.device) }).is_err() {
            self.relay.take().unwrap().remove(&mut self.device)?;
            self.retry = Some(Instant::now() + Duration::from_secs(5));
        }
        let events = match self.device.fetch_events() {
            Ok(events) => events,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            Err(error) => return Err(error),
        };
        let mut old = self.buttons;
        for event in events {
            if let Some(relay) = &mut self.relay { relay.feed(event, policy)?; }
            match event.destructure() {
                EventSummary::Key(_, code, value) => {
                    if let Some(index) = BUTTONS.iter().position(|&button| button == code) {
                        self.buttons[index] = value != 0;
                    }
                }
                EventSummary::RelativeAxis(
                    _,
                    code @ (RelativeAxisCode::REL_X | RelativeAxisCode::REL_Y),
                    value,
                ) => {
                    if let Some(counts) = motion.as_deref_mut() {
                        let index = usize::from(code == RelativeAxisCode::REL_Y);
                        counts[index] = counts[index].saturating_add(value);
                    }
                }
                EventSummary::RelativeAxis(_, RelativeAxisCode::REL_WHEEL, value) => {
                    self.low = self.low.saturating_add(value);
                }
                EventSummary::RelativeAxis(_, RelativeAxisCode::REL_WHEEL_HI_RES, value) => {
                    self.high = Some(self.high.unwrap_or(0).saturating_add(value));
                }
                EventSummary::Synchronization(_, SynchronizationCode::SYN_REPORT, _) => {
                    // High-resolution and legacy reports describe the same wheel motion.
                    let delta = self
                        .high
                        .take()
                        .unwrap_or_else(|| self.low.saturating_mul(120));
                    self.low = 0;
                    if delta != 0 || self.buttons != old {
                        report(self.buttons, delta);
                        old = self.buttons;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

use super::access_rules::capability;

#[path = "x11_motion.rs"]
mod x11_motion;

// A bounded capability indicator for the support report, never motion data.
static MOTION_PATH: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub(super) fn has_x11_motion() -> bool {
    matches!(MOTION_PATH.load(Relaxed), 3 | 4)
}
pub(super) fn motion_path() -> &'static str {
    match MOTION_PATH.load(Relaxed) {
        1 => "unavailable",
        2 => "evdev",
        3 => "xinput2",
        4 => "evdev+xinput2",
        _ => "inactive",
    }
}

fn scan(devices: &mut BTreeMap<PathBuf, Mouse>, pointer: bool, roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut denied = Vec::new();
    for entry in fs::read_dir("/sys/class/input")
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with("event") {
            continue;
        }
        if !pointer && !entry.path().canonicalize().is_ok_and(|p|
            roots.iter().any(|root| p.starts_with(root))) {
            continue;
        }
        let path = Path::new("/dev/input").join(name);
        let caps = entry.path().join("device/capabilities");
        if !devices.contains_key(&path)
            && capability(&caps.join("rel"), 0)
            && capability(&caps.join("rel"), 1)
            && capability(&caps.join("key"), KeyCode::BTN_LEFT.0.into())
            && (pointer || capability(&caps.join("key"), KeyCode::KEY_A.0.into()))
        {
            match Mouse::open(&path) {
                Ok(mouse) if pointer || mouse.paired(roots) => {
                    devices.insert(path, mouse);
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                    // A relay belongs to this process even when its new event
                    // node is readable only by the desktop server.
                    if !fs::read_to_string(entry.path().join("device/name"))
                        .is_ok_and(|name| name.trim_end() == filter::MOUSE)
                    {
                        denied.push(path);
                    }
                }
                Err(_) => {}
            }
        }
    }
    denied.sort_unstable();
    denied
}

// Device-local ownership and evdev relay. The application consumes one
// ordered mask for each edge regardless of the number of pointing devices.
struct Evdev {
    wake: input_wake::Wake,
    devices: BTreeMap<PathBuf, Mouse>,
    buttons: BTreeMap<PathBuf, u8>,
    descriptors: Vec<libc::pollfd>,
    roots: Vec<PathBuf>,
    revision: Option<u64>,
    scan_at: Instant,
    pointer: bool,
    combined: bool,
    focused: bool,
    denied: Vec<PathBuf>,
    motion: Option<u32>,
    motion_open: Option<u32>,
    need_buttons: bool,
    raw: Option<x11_motion::Motion>,
    policy: filter::Policy,
}

fn pack(buttons: [bool; 5]) -> u8 {
    buttons.into_iter().enumerate().fold(0, |bits, (i, down)| bits | u8::from(down) << i)
}

pub(super) fn run(output: Output, wake: input_wake::Wake) {
    run_source(output, Evdev {
        wake, devices: BTreeMap::new(), buttons: BTreeMap::new(), descriptors: Vec::new(),
        roots: Vec::new(), revision: None, scan_at: Instant::now(), pointer: false,
        combined: false, focused: false, denied: Vec::new(), motion: None, motion_open: None,
        need_buttons: false, raw: None, policy: filter::Policy::default(),
    });
    MOTION_PATH.store(0, Relaxed);
}

impl PointerSource for Evdev {
    fn synchronize(&mut self, mixer: &Mixer) {
        let state = mixer.desktop.as_ref().unwrap();
        let combined = state.combined_input && !PAUSE.load(Relaxed);
        if self.revision != Some(state.input_revision) || self.combined != combined {
            self.revision = Some(state.input_revision);
            self.roots.clear();
            if combined {
                self.roots.extend(mixer.inputs.iter().filter(|(_, s)| s.is_some()).map(|(root, _)| root.clone()));
            }
            self.scan_at = Instant::now();
        }
        self.combined = combined;
        self.motion = mixer.profile.mouse_stick().map(|_| state.mouse_generation.motion);
        self.need_buttons = state.mouse_settings.visible || mixer.profile.has_mouse_bindings();
        self.policy = filter::Policy::active(mixer);
        // Combined interfaces can filter keys while all pointer buttons
        // remain available to operate HallJoy.
        self.focused = self.policy.passthrough(state.filter_focus) || state.pending.is_some();
        if state.filter_focus { self.policy.mouse = 0; }
    }

    fn read(&mut self, request: PollRequest, reports: &mut Vec<(u8, i32)>) -> Reading {
        let pointer = request.active;
        let idle = !pointer && self.roots.is_empty();
        if self.pointer != pointer || request.reset || idle { self.scan_at = Instant::now(); }
        self.pointer = pointer;
        let motion = self.motion.filter(|_| pointer);
        if request.reset || motion != self.motion_open {
            self.motion_open = motion;
            self.raw = None;
            self.scan_at = Instant::now();
        }
        if request.reset || idle {
            self.devices.clear();
            self.buttons.clear();
            self.denied.clear();
        }
        if idle {
            MOTION_PATH.store(0, Relaxed);
            return Reading::default();
        }
        let roots = &self.roots;
        let buttons = &mut self.buttons;
        let mut replaced_raw = false;
        if Instant::now() >= self.scan_at {
            let denied = scan(&mut self.devices, pointer, roots);
            if self.denied != denied {
                replaced_raw = self.raw.take().is_some();
                self.denied = denied;
            }
            if motion.is_some() && self.raw.is_none() && !self.denied.is_empty() {
                self.raw = x11_motion::Motion::open(&self.denied);
            }
            for (path, device) in &self.devices {
                if !buttons.contains_key(path) { buttons.insert(path.clone(), pack(device.buttons)); }
            }
            self.scan_at = Instant::now() + Duration::from_millis(500);
        }
        let mut reading = Reading::default();
        let policy = self.policy;
        let before = self.devices.len();
        self.devices.retain(|path, mouse| {
            let paired = mouse.paired(roots);
            if !pointer && !paired {
                buttons.remove(path);
                return false;
            }
            if mouse.read(policy, paired, self.focused, pointer.then_some(&mut reading.counts), |pressed, delta| {
                *buttons.get_mut(path).expect("known mouse") = pack(pressed);
                if pointer { reports.push((buttons.values().fold(0, |a, b| a | b), delta)); }
            }).is_err() {
                buttons.remove(path);
                return false;
            }
            true
        });
        reading.failed = self.devices.values().any(|d| d.retry.is_some()
            || (d.keyboard && policy.mouse != 0 && !d.paired(roots)));
        // An evdev node and its XI2 source can never both contribute.
        // Closing the connection also drops queued events and fractions
        // before a pause, device change or switch to another stick.
        let lost_raw = self.raw.as_mut().is_some_and(|x| x.read(&mut reading.counts).is_err());
        if lost_raw {
            self.raw = None;
            self.scan_at = Instant::now() + Duration::from_millis(100);
        }
        let direct = !self.devices.is_empty();
        let fallback = self.raw.is_some();
        let path = match (motion.is_some(), direct, fallback) {
            (false, _, _) => 0,
            (true, false, false) => 1,
            (true, true, false) => 2,
            (true, false, true) => 3,
            (true, true, true) => 4,
        };
        if MOTION_PATH.load(Relaxed) != path { MOTION_PATH.store(path, Relaxed); }
        reading.denied = !self.denied.is_empty() && (self.need_buttons || !fallback);
        reading.connected = pointer && (direct || fallback);
        reading.reset = before != self.devices.len() || replaced_raw || lost_raw;
        if reading.reset {
            // Never replay the scroll of a removed device on a remaining one.
            reports.clear();
            reading.counts = [0; 2];
        }
        if reading.connected {
            let mask = buttons.values().fold(0, |a, b| a | b);
            let held = reports.last().map_or(request.held, |(m, _)| *m);
            if reading.reset || mask != held { reports.push((mask, 0)); }
        }
        reading
    }

    fn wait(&mut self, timer: Option<Duration>) {
        self.descriptors.clear();
        self.descriptors.extend(self.devices.values().map(|mouse| libc::pollfd {
            fd: mouse.device.as_raw_fd(), events: libc::POLLIN, revents: 0,
        }));
        if let Some(raw) = &self.raw { self.descriptors.push(raw.descriptor()); }
        let arming = !self.focused && self.devices.values()
            .any(|mouse| mouse.relay.as_ref().is_some_and(|r| !r.grabbed()));
        let mut timeout = timer.map_or(500, |d| d.as_millis() as i32);
        if arming { timeout = timeout.min(25); }
        if self.raw.as_ref().is_some_and(|raw| raw.pending()) { timeout = 0; }
        if !self.pointer && self.roots.is_empty() { timeout = -1; }
        self.wake.wait(&mut self.descriptors, timeout);
    }
}
