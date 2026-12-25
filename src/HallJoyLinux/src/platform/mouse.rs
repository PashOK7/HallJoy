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

fn capability(path: &Path, bit: usize) -> bool {
    let width = usize::BITS as usize;
    fs::read_to_string(path)
        .ok()
        .and_then(|bits| {
            bits.split_ascii_whitespace()
                .rev()
                .nth(bit / width)
                .and_then(|part| usize::from_str_radix(part, 16).ok())
        })
        .is_some_and(|word| word & (1 << (bit % width)) != 0)
}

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

pub(super) fn run(output: Output, wake: input_wake::Wake) {
    let origin = Instant::now();
    let time = || origin.elapsed().as_micros() as u64;
    let mut scan_at = Instant::now();
    let mut devices = BTreeMap::<PathBuf, Mouse>::new();
    let mut buttons = BTreeMap::<PathBuf, [bool; 5]>::new();
    let mut wheel = Wheel::default();
    let mut denied = false;
    let mut epoch = EPOCH.load(Relaxed);
    let mut descriptors = Vec::new();
    let mut generation = Generation::default();
    let mut movement = Motion::default();
    let mut last_sent = Sample::default();
    let mut reports = Vec::new();
    let mut roots = Vec::new();
    let mut revision = None;
    let mut pointer_enabled = false;
    let mut send = |sample| {
        if last_sent != sample {
            publish(&output, sample);
            last_sent = sample;
        }
    };

    while !STOP.load(Relaxed) {
        let Ok((settings, bound, stick, next_generation, policy, keyboard, focused, last_error)) = with_mixer(&output, |mixer| {
            let state = mixer.desktop.as_ref().unwrap();
            if revision != Some(state.input_revision) {
                revision = Some(state.input_revision);
                roots.clear();
                roots.extend(mixer.inputs.iter().filter(|(_, input)| input.is_some())
                    .map(|(root, _)| root.clone()));
                scan_at = Instant::now();
            }
            let needs_mouse = |profile: &GamepadProfile| {
                profile.has_mouse_bindings() || profile.mouse_stick().is_some()
            };
            let bound = needs_mouse(&mixer.profile)
                || state
                    .pending
                    .as_ref()
                    .is_some_and(|(profile, _)| needs_mouse(profile));
            Ok((
                state.mouse_settings,
                bound,
                mixer.profile.mouse_stick(),
                state.mouse_generation,
                filter::Policy::active(mixer),
                state.combined_input,
                state.filter_focus || state.pending.is_some(),
                state.mouse_filter_error,
            ))
        }) else {
            break;
        };
        let current_epoch = EPOCH.load(Relaxed);
        let paused = PAUSE.load(Relaxed);
        let pointer = settings.visible || bound || stick.is_some();
        let inactive = !pointer && (!keyboard || roots.is_empty());
        if pointer_enabled != pointer {
            pointer_enabled = pointer;
            scan_at = Instant::now();
            wheel = Wheel::default();
            if !pointer {
                devices.retain(|_, mouse| mouse.paired(&roots));
                buttons.retain(|path, _| devices.contains_key(path));
                send(Sample { epoch: current_epoch, generation: next_generation, ..Sample::default() });
            }
        }
        generation.synchronize(next_generation, &mut movement, &mut wheel);
        if paused || inactive || current_epoch != epoch {
            movement = Motion::default();
            if last_error {
                let _ = with_mixer(&output, |mixer| {
                    mixer.desktop.as_mut().unwrap().mouse_filter_error = false;
                    Ok(())
                });
            }
            devices.clear();
            buttons.clear();
            wheel = Wheel::default();
            send(Sample {
                epoch: current_epoch,
                generation,
                ..Sample::default()
            });
            scan_at = Instant::now();
            epoch = current_epoch;
            if inactive || paused {
                descriptors.clear();
                wake.wait(&mut descriptors, if inactive { -1 } else { 80 });
                continue;
            }
        }
        if Instant::now() >= scan_at {
            denied = scan(&mut devices, pointer, &roots);
            for (path, device) in &devices {
                buttons.entry(path.clone()).or_insert(device.buttons);
            }
            scan_at = Instant::now() + Duration::from_millis(500);
        }
        let sample = |buttons: &BTreeMap<PathBuf, [bool; 5]>, wheel: &mut Wheel| MouseValues {
            buttons: std::array::from_fn(|index| buttons.values().any(|buttons| buttons[index])),
            wheel: wheel.sample(time(), settings.decay),
        };
        let before = devices.len();
        devices.retain(|path, mouse| {
            let paired = mouse.paired(&roots);
            if !pointer && !paired {
                buttons.remove(path);
                return false;
            }
            reports.clear();
            if mouse
                .read(policy, paired, focused, stick.is_some().then_some(&mut movement.counts), |pressed, delta| {
                    if pointer { reports.push((pressed, delta)); }
                    else { *buttons.get_mut(path).expect("known mouse") = pressed; }
                })
                .is_err()
            {
                buttons.remove(path);
                return false;
            }
            for &(pressed, delta) in &reports {
                *buttons.get_mut(path).expect("known mouse") = pressed;
                wheel.scroll(
                    delta,
                    time(),
                    settings.press_ms,
                    settings.step,
                    settings.decay,
                );
                send(Sample {
                    bindings: Some(sample(&buttons, &mut wheel)),
                    motion: movement.motion,
                    denied,
                    epoch,
                    generation,
                });
            }
            true
        });
        if before != devices.len() {
            wheel = Wheel::default();
            movement = Motion::default();
        }
        let motion_active = movement.sample(stick,time);
        let failed = devices.values().any(|d| d.retry.is_some()
            || (d.keyboard && policy.mouse != 0 && !d.paired(&roots)));
        if failed != last_error {
            let _ = with_mixer(&output, |mixer| {
                let state = mixer.desktop.as_mut().unwrap();
                state.mouse_filter_error = failed;
                state.invalidate();
                Ok(())
            });
        }
        let values = sample(&buttons, &mut wheel);
        send(Sample {
            bindings: (pointer && !devices.is_empty()).then_some(values),
            motion: movement.motion,
            denied,
            epoch,
            generation,
        });
        let settling = values.wheel.digital.iter().any(|&value| value > 0.0)
            || (settings.decay != 0 && values.wheel.analog.iter().any(|&value| value > 0.0));
        descriptors.clear();
        descriptors.extend(devices.values().map(|mouse| libc::pollfd {
            fd: mouse.device.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        }));
        let timeout = if motion_active { 1 } else if settling { 5 } else { 80 };
        wake.wait(&mut descriptors, timeout);
    }
}
