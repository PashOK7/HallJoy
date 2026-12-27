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

fn scan(devices: &mut BTreeMap<PathBuf, Mouse>, pointer: bool, roots: &[PathBuf]) -> bool {
    let mut denied = false;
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
                Err(error) => denied |= error.kind() == io::ErrorKind::PermissionDenied,
            }
        }
    }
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
    denied: bool,
    policy: filter::Policy,
}

fn pack(buttons: [bool; 5]) -> u8 {
    buttons.into_iter().enumerate().fold(0, |bits, (i, down)| bits | u8::from(down) << i)
}

pub(super) fn run(output: Output, wake: input_wake::Wake) {
    run_source(output, Evdev {
        wake, devices: BTreeMap::new(), buttons: BTreeMap::new(), descriptors: Vec::new(),
        roots: Vec::new(), revision: None, scan_at: Instant::now(), pointer: false,
        combined: false, focused: false, denied: false, policy: filter::Policy::default(),
    });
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
        self.focused = state.filter_focus || state.pending.is_some();
        self.policy = filter::Policy::active(mixer);
    }

    fn read(&mut self, request: PollRequest, reports: &mut Vec<(u8, i32)>) -> Reading {
        let pointer = request.active;
        let idle = !pointer && self.roots.is_empty();
        if self.pointer != pointer || request.reset || idle { self.scan_at = Instant::now(); }
        self.pointer = pointer;
        if request.reset || idle {
            self.devices.clear();
            self.buttons.clear();
            self.denied = false;
        }
        if idle { return Reading::default(); }
        let roots = &self.roots;
        let buttons = &mut self.buttons;
        if Instant::now() >= self.scan_at {
            self.denied = scan(&mut self.devices, pointer, roots);
            for (path, device) in &self.devices {
                if !buttons.contains_key(path) { buttons.insert(path.clone(), pack(device.buttons)); }
            }
            self.scan_at = Instant::now() + Duration::from_millis(500);
        }
        let mut reading = Reading { denied: self.denied, ..Default::default() };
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
        reading.connected = pointer && !self.devices.is_empty();
        reading.reset = before != self.devices.len();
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
        let arming = !self.focused && self.devices.values()
            .any(|mouse| mouse.relay.as_ref().is_some_and(|r| !r.grabbed()));
        let mut timeout = timer.map_or(500, |d| d.as_millis() as i32);
        if arming { timeout = timeout.min(25); }
        if !self.pointer && self.roots.is_empty() { timeout = -1; }
        self.wake.wait(&mut self.descriptors, timeout);
    }
}
