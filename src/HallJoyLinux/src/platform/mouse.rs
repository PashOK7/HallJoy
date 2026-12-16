use std::{fs, os::fd::AsRawFd, path::Path};

use evdev::{Device, EventSummary, KeyCode, RelativeAxisCode, SynchronizationCode};
use halljoy_mapping::{
    gamepad_profile::MouseValues,
    mouse_speed::MouseSpeed,
    mouse_wheel::Wheel,
};

use super::*;

const BUTTONS: [KeyCode; 5] = [
    KeyCode::BTN_LEFT,
    KeyCode::BTN_RIGHT,
    KeyCode::BTN_MIDDLE,
    KeyCode::BTN_SIDE,
    KeyCode::BTN_EXTRA,
];

pub use halljoy_mapping::settings_pages::Wheel as MouseSettings;

#[derive(Clone, Copy, Default, PartialEq)]
pub struct MouseMotion {
    pub axes: [f32; 2],
    pub graph: [f32; 3],
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Sample {
    bindings: Option<MouseValues>,
    motion: MouseMotion,
    denied: bool,
    epoch: u32,
    generation: u64,
}

struct Mouse {
    physical: bool,
    relay: Option<filter::Relay>,
    retry: Option<Instant>,
    device: Device,
    buttons: [bool; 5],
    low: i32,
    high: Option<i32>,
}

impl Mouse {
    fn open(path: &Path) -> io::Result<Self> {
        let device = Device::from_fd(fs::File::open(path)?.into())?;
        device.set_nonblocking(true)?;
        if filter::own_pointer(&device) { return Err(io::ErrorKind::Unsupported.into()); }
        let keys = device.get_key_state()?;
        Ok(Self {
            device,
            physical: path.file_name().and_then(|name| Path::new("/sys/class/input").join(name)
                .canonicalize().ok()).is_some_and(|p| !p.starts_with("/sys/devices/virtual")),
            relay: None,
            retry: None,
            buttons: BUTTONS.map(|key| keys.contains(key)),
            low: 0,
            high: None,
        })
    }

    fn read(
        &mut self,
        policy: filter::Policy,
        focused: bool,
        mut motion: Option<&mut [i32; 2]>,
        mut report: impl FnMut([bool; 5], i32),
    ) -> io::Result<()> {
        if !self.physical || policy.mouse == 0 {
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

fn scan(devices: &mut BTreeMap<PathBuf, Mouse>) -> bool {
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
        let path = Path::new("/dev/input").join(name);
        let caps = entry.path().join("device/capabilities");
        if !devices.contains_key(&path)
            && capability(&caps.join("rel"), 0)
            && capability(&caps.join("rel"), 1)
            && capability(&caps.join("key"), 0x110)
        {
            match Mouse::open(&path) {
                Ok(mouse) => {
                    devices.insert(path, mouse);
                }
                Err(error) => denied |= error.kind() == io::ErrorKind::PermissionDenied,
            }
        }
    }
    denied
}

fn publish(output: &Output, sample: Sample) {
    let context = with_mixer(output, |mixer| {
        let state = mixer.desktop.as_mut().unwrap();
        if sample.epoch != EPOCH.load(Relaxed) || sample.generation != state.mouse_generation {
            return Ok(None);
        }
        let (bindings, motion) = if PAUSE.load(Relaxed) {
            (None, MouseMotion::default())
        } else {
            (sample.bindings, sample.motion)
        };
        let visual_change = state.mouse_denied != sample.denied
            || (state.mouse_motion_visible && state.mouse_motion != motion)
            || (state.mouse_settings.visible
                && state.mouse.map(|value| mixer.profile.mouse_preview(&value))
                    != bindings.map(|value| mixer.profile.mouse_preview(&value)));
        let context = if visual_change {
            state.mouse_repaint.clone()
        } else {
            None
        };
        state.mouse_denied = sample.denied;
        let output_changed = state.mouse != bindings || state.mouse_motion.axes != motion.axes;
        state.mouse = bindings;
        state.mouse_motion = motion;
        if output_changed {
            mixer.refresh()?;
        }
        Ok(context)
    });
    if let Ok(Some(context)) = context {
        context.request_repaint();
    }
}

pub(super) fn run(output: Output) {
    let origin = Instant::now();
    let time = || origin.elapsed().as_micros() as u64;
    let mut scan_at = Instant::now();
    let mut devices = BTreeMap::<PathBuf, Mouse>::new();
    let mut buttons = BTreeMap::<PathBuf, [bool; 5]>::new();
    let mut wheel = Wheel::default();
    let mut denied = false;
    let mut epoch = EPOCH.load(Relaxed);
    let mut descriptors = Vec::new();
    let mut generation = 0;
    let mut motion = MouseMotion::default();
    let mut speed: Option<MouseSpeed> = None;
    let mut last_motion_tick = 0;
    let mut counts = [0i32; 2];
    let mut last_sent = Sample::default();
    let mut send = |sample| {
        if last_sent != sample {
            publish(&output, sample);
            last_sent = sample;
        }
    };

    while !STOP.load(Relaxed) {
        let Ok((settings, bound, stick, next_generation, policy, focused, last_error)) = with_mixer(&output, |mixer| {
            let state = mixer.desktop.as_ref().unwrap();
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
                if state.failure.is_some() || mixer.output_error.is_some()
                    || state.pending.is_some() || mixer.pads.is_empty() {
                    filter::Policy::default()
                } else { state.filter },
                state.filter_focus,
                state.mouse_filter_error,
            ))
        }) else {
            break;
        };
        let current_epoch = EPOCH.load(Relaxed);
        let paused = PAUSE.load(Relaxed);
        let inactive = !settings.visible && !bound && stick.is_none();
        if paused || current_epoch != epoch || generation != next_generation || stick.is_none() {
            speed = None;
            motion = MouseMotion::default();
            counts = [0; 2];
            last_motion_tick = 0;
            generation = next_generation;
        }
        if paused || inactive || current_epoch != epoch {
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
            if inactive {
                thread::park();
                continue;
            }
            if paused {
                thread::park_timeout(Duration::from_millis(80));
                continue;
            }
        }
        if Instant::now() >= scan_at {
            denied = scan(&mut devices);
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
            let mut reports = Vec::new();
            if mouse
                .read(policy, focused, stick.is_some().then_some(&mut counts), |pressed, delta| {
                    reports.push((pressed, delta))
                })
                .is_err()
            {
                buttons.remove(path);
                return false;
            }
            for (pressed, delta) in reports {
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
                    motion,
                    denied,
                    epoch,
                    generation,
                });
            }
            true
        });
        if before != devices.len() {
            wheel = Wheel::default();
            motion = MouseMotion::default();
            speed = None;
            counts = [0; 2];
        }
        let mut motion_active = false;
        if let Some(settings) = stick {
            let now = time();
            if counts != [0; 2] || speed.as_ref().is_some_and(MouseSpeed::is_settling) {
                let speed = speed.get_or_insert_with(MouseSpeed::default);
                if !speed.is_settling() && now.saturating_sub(last_motion_tick) > 1000 {
                    // Establish the idle baseline before applying the first report of a burst.
                    speed.sample(now.saturating_sub(1000), [0; 2], settings.speed);
                }
                if now.saturating_sub(last_motion_tick) >= 1000 {
                    let stick = speed.sample(now, std::mem::take(&mut counts), settings.speed);
                    motion = MouseMotion {
                        axes: [stick.x, stick.y],
                        graph: speed.motion(),
                    };
                    last_motion_tick = now;
                }
                motion_active = counts != [0; 2] || speed.is_settling();
            }
        }
        let failed = devices.values().any(|d| d.retry.is_some());
        if failed != last_error {
            let _ = with_mixer(&output, |mixer| {
                mixer.desktop.as_mut().unwrap().mouse_filter_error = failed;
                Ok(())
            });
        }
        let values = sample(&buttons, &mut wheel);
        send(Sample {
            bindings: (!devices.is_empty()).then_some(values),
            motion,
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
        // SAFETY: the slice and all device descriptors stay valid for the duration of poll.
        unsafe {
            libc::poll(
                descriptors.as_mut_ptr(),
                descriptors.len() as libc::nfds_t,
                if motion_active {
                    1
                } else if settling {
                    5
                } else {
                    80
                },
            );
        }
    }
}
