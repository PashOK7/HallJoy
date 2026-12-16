mod hidraw;
mod onboard;
#[cfg(feature = "desktop")]
pub(crate) mod diagnostics;
mod madlions;
#[cfg(feature = "desktop")]
mod mouse;
mod rongyuan_poll;
mod uinput;
mod usbfs;
mod vendor;
mod w669;

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use halljoy_mapping::{Depths, Frame, gamepad_profile::GamepadProfile, keychron_depth::SessionError};

use crate::{
    rongyuan,
    route::{self, End},
};

#[derive(Clone, Copy)]
pub enum Source {
    Auto,
    K4,
    K4Onboard,
    Hator,
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Self::Auto => "HallJoy",
            Self::K4 => "K4 HE",
            Self::K4Onboard => "K4 HE onboard",
            Self::Hator => "HATOR Skyfall 65",
        }
    }
}

static STOP: AtomicBool = AtomicBool::new(false);
static PAUSE: AtomicBool = AtomicBool::new(false);
static EPOCH: AtomicU32 = AtomicU32::new(0);

extern "C" fn control(signal: libc::c_int) {
    match signal {
        libc::SIGUSR1 => {
            PAUSE.store(true, Relaxed);
            EPOCH.fetch_add(1, Relaxed);
        }
        libc::SIGUSR2 => PAUSE.store(false, Relaxed),
        _ => STOP.store(true, Relaxed),
    }
}

fn register_control_signals() -> io::Result<()> {
    // SAFETY: sigaction is initialized before registration; the handler only
    // updates atomic state and the kernel retains no pointer to the struct.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = control as *const () as libc::sighandler_t;
        libc::sigemptyset(&mut action.sa_mask);
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGUSR1, libc::SIGUSR2] {
            if libc::sigaction(signal, &action, std::ptr::null_mut()) == -1 {
                return Err(io::Error::last_os_error());
            }
        }
    }
    Ok(())
}

fn report(last: &mut String, message: &str) {
    if *last != message {
        eprintln!("{message}");
        last.clear();
        last.push_str(message);
    }
}

enum Device {
    K4(hidraw::K4Device),
    RawTravel(hidraw::RawTravelDevice),
    RongYuan {
        usb: PathBuf,
        stream: Option<hidraw::RongYuanDevice>,
        polled: Option<rongyuan_poll::PolledDevice>,
    },
    Passive(hidraw::PassiveDevice),
    W669(w669::W669Device),
    Madlions(madlions::MadlionsDevice),
    Vendor(vendor::VendorDevice),
}

impl Device {
    #[cfg(feature = "desktop")]
    fn layout(&self) -> Option<&'static str> {
        match self {
            Self::K4(_) => Some("Keychron K4 HE ANSI - Imported"),
            Self::Passive(device) => device.layout(),
            Self::RawTravel(device) => device.layout(),
            Self::Vendor(device) => device.layout(),
            Self::Madlions(device) => device.layout(),
            _ => None,
        }
    }

    fn retry_delay(&self) -> Duration {
        match self {
            Self::Vendor(device) => device.retry_delay(),
            _ => Duration::from_secs(1),
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::K4(_) => "Keychron HJO1",
            Self::RawTravel(device) => device.name(),
            Self::RongYuan {
                polled: Some(_),
                stream: Some(_),
                ..
            } => "RongYuan polled / stream",
            Self::RongYuan { polled: Some(device), .. } => device.name(),
            Self::RongYuan { .. } => "RongYuan Stream",
            Self::Passive(device) => device.name(),
            Self::W669(_) => "AULA / Redragon W669",
            Self::Madlions(_) => "MADLIONS polled travel",
            Self::Vendor(device) => device.name(),
        }
    }

    fn discover(source: Source, gamepad_modes: &mut BTreeMap<PathBuf, &'static str>) -> io::Result<Vec<(PathBuf, Self)>> {
        let inventory = hidraw::inventory()?;
        let mut devices = Vec::new();
        if matches!(source, Source::Auto | Source::K4 | Source::K4Onboard) {
            devices.extend(
                hidraw::K4Device::discover(&inventory)
                    .into_iter()
                    .map(|device| (device.usb.clone(), Self::K4(device))),
            );
        }
        if matches!(source, Source::Auto | Source::Hator) {
            let hator_only = matches!(source, Source::Hator);
            let mut polled = if hator_only {
                BTreeMap::new()
            } else {
                rongyuan_poll::PolledDevice::discover(&inventory)
            };
            for stream in hidraw::RongYuanDevice::discover(&inventory, hator_only) {
                let usb = stream.usb.clone();
                let polled = polled.remove(&usb);
                devices.push((
                    usb.clone(),
                    Self::RongYuan {
                        usb,
                        stream: Some(stream),
                        polled,
                    },
                ));
            }
            devices.extend(polled.into_iter().map(|(usb, polled)| {
                (
                    usb.clone(),
                    Self::RongYuan {
                        usb,
                        stream: None,
                        polled: Some(polled),
                    },
                )
            }));
        }
        if matches!(source, Source::Auto) {
            *gamepad_modes = hidraw::nuphy_gamepad_modes(&inventory);
            devices.extend(
                hidraw::RawTravelDevice::discover(&inventory)
                    .into_iter()
                    .map(|device| (device.usb.clone(), Self::RawTravel(device))),
            );
            devices.extend(
                madlions::MadlionsDevice::discover(&inventory)
                    .into_iter()
                    .map(|device| (device.usb.clone(), Self::Madlions(device))),
            );
            devices.extend(
                w669::W669Device::discover(&inventory)
                    .into_iter()
                    .map(|device| (device.usb.clone(), Self::W669(device))),
            );
            devices.extend(
                vendor::VendorDevice::discover(&inventory)
                    .into_iter()
                    .map(|device| (device.usb.clone(), Self::Vendor(device))),
            );
            devices.extend(
                hidraw::PassiveDevice::discover(&inventory)
                    .into_iter()
                    .map(|device| (device.usb.clone(), Self::Passive(device))),
            );
        }
        #[cfg(feature = "desktop")]
        diagnostics::inventory(&devices);
        Ok(devices)
    }

    fn drive(
        self,
        cancelled: impl Fn() -> bool,
        on_k4: impl FnOnce(bool),
        select_layout: impl FnMut(&'static str),
        on_map: impl FnMut(&[(u16, u16)]) -> bool,
        priority: impl FnMut(&[u16], &mut [u8]),
        mut update: impl FnMut(&Depths) -> io::Result<()>,
    ) -> io::Result<()> {
        match self {
            Self::K4(device) => {
                let usb = device.usb.clone();
                let mut keyboard = device.open(&cancelled)?;
                let end = route::drive_depths(&mut keyboard, |_, depth| depth, on_k4, &mut update)?;
                match end {
                    End::Read(SessionError::Cancelled) | End::Proof(SessionError::Cancelled) => {
                        Ok(())
                    }
                    End::Proof(SessionError::Exchange) => keyboard.drive_k4_fallback(&usb, update),
                    End::Proof(SessionError::Unverified | SessionError::Status) => {
                        Err(io::Error::new(io::ErrorKind::InvalidData, end.to_string()))
                    }
                    _ => Err(io::Error::other(end.to_string())),
                }
            }
            Self::RongYuan { usb, stream, polled } => {
                if let Some(polled) = polled
                    && polled.drive(&usb, &cancelled, &mut update)?
                {
                    return Ok(());
                }
                if let Some(stream) = stream {
                    return rongyuan::drive_with_layout(&mut stream.open(cancelled)?, select_layout, on_map, update);
                }
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "RongYuan board identity is not in the polled catalog",
                ))
            }
            Self::W669(device) => device.drive(cancelled, update),
            Self::Madlions(device) => device.drive(cancelled, update),
            Self::RawTravel(device) => device.drive(cancelled, update),
            Self::Vendor(device) => device.drive(cancelled, on_map, priority, update),
            Self::Passive(device) => {
                let mut keyboard = device.open()?;
                while !cancelled() {
                    if let Some(frame) = keyboard.read()?
                        && !cancelled()
                    {
                        update(&frame)?;
                    }
                }
                Ok(())
            }
        }
    }
}

struct PadOutput {
    device: uinput::Pad,
    last: Frame,
}

struct Mixer {
    onboard: onboard::Mode,
    inputs: BTreeMap<PathBuf, Option<Depths>>,
    pads: Vec<PadOutput>,
    profile: GamepadProfile,
    output_error: Option<io::Error>,
    #[cfg(feature = "desktop")]
    desktop: Option<DesktopState>,
}

impl Mixer {
    fn update(&mut self, device: &PathBuf, depths: &Depths) -> io::Result<()> {
        if let Some(input) = self.inputs.get_mut(device) {
            *input = Some(*depths);
            self.refresh()?;
        }
        Ok(())
    }

    fn remove(&mut self, device: &PathBuf) -> io::Result<()> {
        self.inputs.remove(device);
        #[cfg(feature = "desktop")]
        if let Some(state) = &mut self.desktop {
            state.layouts.remove(device);
            state.assignments.remove(device);
        }
        self.refresh()
    }

    fn clear(&mut self) -> io::Result<()> {
        self.inputs.clear();
        #[cfg(feature = "desktop")]
        if let Some(state) = &mut self.desktop {
            state.layouts.clear();
            state.assignments.clear();
        }
        self.refresh()
    }

    fn refresh(&mut self) -> io::Result<()> {
        let paused = PAUSE.load(Relaxed);
        let combined = if paused {
            None
        } else {
            let raw = merge_depths(self.inputs.values().filter_map(Option::as_ref));
            #[cfg(feature = "desktop")]
            if let Some(raw) = raw.as_ref()
                && let Some(assignments) = self.active_assignments()
            {
                Some(desktop::remap_depths(raw, assignments))
            } else { raw }
            #[cfg(not(feature = "desktop"))]
            { raw }
        };
        #[cfg(not(feature = "desktop"))]
        let next = if self.onboard.reserved { Default::default() } else { self.profile.frames(combined.as_ref()) };
        #[cfg(feature = "desktop")]
        let next = if self.onboard.reserved {
            let mut reports: [Frame; 4] = Default::default();
            if !paused && combined.is_some() {
                reports[0] = self.onboard.pad.clone();
            }
            reports
        } else if let Some(state) = &self.desktop {
            let (mouse, motion) = if paused {
                (None, [0.0; 2])
            } else {
                (state.mouse.as_ref(), state.mouse_motion.axes)
            };
            self.profile
                .frames_with_mouse(combined.as_ref(), mouse, motion)
        } else {
            self.profile.frames(combined.as_ref())
        };
        #[cfg(feature = "desktop")]
        if let Some(state) = &mut self.desktop {
            if let Some(midi) = &mut state.midi
                && combined != state.depths
            {
                midi.sample(combined.as_ref());
            }
            state.depths = combined;
            state.frames = next.clone();
        }
        let mut failure = None;
        let changed = halljoy_mapping::output_plan::changed_mask(&next[..self.pads.len()],
            |index| Some(&self.pads[index].last));
        for (index, (pad, frame)) in self.pads.iter_mut().zip(next).enumerate() {
            if changed & (1 << index) != 0 {
                match pad.device.submit(&frame) {
                    Ok(()) => pad.last = frame,
                    Err(error) => {
                        failure.get_or_insert(error);
                    }
                }
            }
        }
        if let Some(error) = failure {
            self.output_error.get_or_insert_with(|| io::Error::new(error.kind(),
                format!("uinput gamepad write failed: {error}")));
            #[cfg(feature = "desktop")]
            if self.desktop.is_some() {
                self.pads.clear();
                return Ok(());
            }
            return Err(error);
        }
        Ok(())
    }
}

use halljoy_mapping::hid_registry::{merge_depths, recover};

// BOOTTIME includes suspend. A long scheduler stall advances both clocks and
// must not discard a live keyboard. Ignore measurements spanning a preemption.
fn sleep_offset_ms() -> Option<i64> {
    fn millis(clock: libc::clockid_t) -> Option<i64> {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        if unsafe { libc::clock_gettime(clock, &mut t) } != 0 {
            return None;
        }
        Some(t.tv_sec as i64 * 1000 + t.tv_nsec as i64 / 1_000_000)
    }
    let before = millis(libc::CLOCK_MONOTONIC)?;
    let boot = millis(libc::CLOCK_BOOTTIME)?;
    let after = millis(libc::CLOCK_MONOTONIC)?;
    (after - before <= 5).then_some(boot - after)
}

fn resumed(last: &mut Option<i64>, now: Option<i64>) -> bool {
    let Some(offset) = now else { return false };
    last.replace(offset).is_some_and(|old| offset - old > 20)
}

type Output = Arc<Mutex<Mixer>>;

fn with_mixer<T>(output: &Output, call: impl FnOnce(&mut Mixer) -> io::Result<T>) -> io::Result<T> {
    let mut mixer = output
        .lock()
        .map_err(|_| io::Error::other("keyboard mixer worker failed"))?;
    call(&mut mixer)
}

// A sysfs USB path names a port. A device can disappear and be replaced in
// the interval between discovery scans without that path ever looking absent.
// The kernel's device number and directory inode both belong to the attachment.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Attachment {
    inode: u64,
    address: u8,
}

impl Attachment {
    fn at(port: &std::path::Path) -> Option<Self> {
        use std::{fs, os::unix::fs::MetadataExt};
        let inode = fs::metadata(port).ok()?.ino();
        let address = fs::read_to_string(port.join("devnum")).ok()?.trim().parse().ok()?;
        Some(Self { inode, address })
    }
}

fn replaced_ports(
    previous: &mut BTreeMap<PathBuf, Attachment>,
    present: &BTreeSet<PathBuf>,
    mut read: impl FnMut(&std::path::Path) -> Option<Attachment>,
) -> BTreeSet<PathBuf> {
    previous.retain(|port, _| present.contains(port));
    let mut changed = BTreeSet::new();
    for port in present {
        // Do not infer identity or disconnection from a transient sysfs failure.
        if let Some(now) = read(port) {
            if let Some(old) = previous.get_mut(port) {
                if *old != now {
                    *old = now;
                    changed.insert(port.clone());
                }
            } else {
                previous.insert(port.clone(), now);
            }
        }
    }
    changed
}

struct Session {
    protocol: &'static str,
    exclusive_interface: bool,
    cancelled: Arc<AtomicBool>,
    proved: Arc<AtomicBool>,
    worker: JoinHandle<io::Result<()>>,
}

impl Session {
    fn start(key: PathBuf, device: Device, output: Output) -> io::Result<Self> {
        let protocol = device.name();
        #[cfg(feature = "desktop")]
        let mut observation = diagnostics::Observation::start(&device, &key);
        #[cfg(feature = "desktop")]
        let layout = std::cell::Cell::new(device.layout());
        let exclusive_interface = matches!(&device, Device::Vendor(vendor) if vendor.uses_usbfs());
        let cancelled = Arc::new(AtomicBool::new(false));
        let proved = Arc::new(AtomicBool::new(false));
        let progress = Arc::clone(&proved);
        let stopping = Arc::clone(&cancelled);
        let epoch = EPOCH.load(Relaxed);
        let worker = thread::Builder::new()
            .name("halljoy-hid".into())
            .spawn(move || {
                let stop = || {
                    STOP.load(Relaxed)
                        || PAUSE.load(Relaxed)
                        || stopping.load(Relaxed)
                        || EPOCH.load(Relaxed) != epoch
                };
                let mut active = false;
                let select_layout = |_preset| {
                    #[cfg(feature = "desktop")]
                    layout.set(Some(_preset));
                };
                let priority = |hids: &[u16], classes: &mut [u8]| {
                    // A concurrent profile transaction may hold the mixer. Keep the
                    // previous plan for one batch instead of blocking the HID reader.
                    if let Ok(mixer) = output.try_lock() {
                        #[cfg(feature = "desktop")]
                        if mixer.desktop.as_ref().is_some_and(|state| state.midi.is_some()) {
                            classes.fill(0);
                            return;
                        }
                        mixer.profile.polling_priorities(hids, classes);
                    }
                };
                let on_k4 = |capable: bool| {
                    let _ = with_mixer(&output, |mixer| {
                        if !stop() && mixer.inputs.contains_key(&key) {
                            mixer.onboard.capable = capable.then(|| key.clone());
                            #[cfg(feature = "desktop")]
                            let headless = mixer.desktop.is_none();
                            #[cfg(not(feature = "desktop"))]
                            let headless = true;
                            if headless && mixer.onboard.requested && !capable {
                                mixer.output_error = Some(io::Error::other("K4 firmware has no onboard mode"));
                            }
                        }
                        Ok(())
                    });
                };
                #[cfg(feature = "desktop")]
                let pending = std::cell::Cell::new(None);
                let on_map = |_pairs: &[(u16, u16)]| {
                    #[cfg(feature = "desktop")]
                    if with_mixer(&output, |m| Ok(m.desktop.is_some())).unwrap_or(false) {
                        pending.set(Some(Arc::<[(u16, u16)]>::from(_pairs)));
                        return true;
                    }
                    false
                };
                let run = device.drive(stop, on_k4, select_layout, on_map, priority, |depths| {
                    if !stop() {
                        let accepted = with_mixer(&output, |mixer| {
                            if stop() || !mixer.inputs.contains_key(&key) { return Ok(false); }
                            #[cfg(feature = "desktop")]
                            if !active && let Some(state) = &mut mixer.desktop
                                && let Some(layout) = layout.get()
                            {
                                state.layouts.insert(key.clone(), layout);
                            }
                            #[cfg(feature = "desktop")]
                            if let Some(map) = pending.take() && let Some(state) = &mut mixer.desktop {
                                state.assignments.insert(key.clone(), map);
                            }
                            mixer.update(&key, depths)?;
                            Ok(true)
                        })?;
                        if !accepted { return Ok(()); }
                        #[cfg(feature = "desktop")]
                        observation.sample();
                        if !active {
                            eprintln!("{protocol} analog active");
                            progress.store(true, Relaxed);
                            active = true;
                        }
                    }
                    Ok(())
                });
                let cleanup = with_mixer(&output, |mixer| mixer.remove(&key));
                #[cfg(feature = "desktop")]
                observation.finish(stop(),
                    run.as_ref().err().or_else(|| cleanup.as_ref().err()));
                if stop() {
                    if let Err(failure) = run
                        && !matches!(failure.kind(), io::ErrorKind::Interrupted | io::ErrorKind::NotConnected)
                    {
                        eprintln!("{protocol}: {failure}");
                    }
                    cleanup
                } else {
                    run.and(cleanup)
                }
            })?;
        Ok(Self {
            protocol,
            exclusive_interface,
            cancelled,
            proved,
            worker,
        })
    }
}

fn supervise(
    source: Source,
    output: &Output,
    sessions: &mut BTreeMap<PathBuf, Session>,
) -> io::Result<()> {
    let mut attachments = BTreeMap::new();
    let mut denied = BTreeSet::<PathBuf>::new();
    let mut errors = BTreeMap::<PathBuf, (Instant, String)>::new();
    let mut gamepad_warnings = BTreeSet::new();
    let mut sleep_offset = sleep_offset_ms();
    let mut epoch = EPOCH.load(Relaxed);
    let mut last = String::new();
    while !STOP.load(Relaxed) {
        with_mixer(output, |mixer| {
            #[cfg(feature = "desktop")]
            if mixer.desktop.is_some() {
                return mixer.apply_desktop_profile();
            }
            mixer.output_error.take().map_or(Ok(()), Err)
        })?;
        if resumed(&mut sleep_offset, sleep_offset_ms()) {
            EPOCH.fetch_add(1, Relaxed);
            errors.clear();
            denied.clear();
        }
        let latest = EPOCH.load(Relaxed);
        if latest != epoch {
            epoch = latest;
            for session in sessions.values() {
                session.cancelled.store(true, Relaxed);
            }
            with_mixer(output, Mixer::clear)?;
        }
        let paused = PAUSE.load(Relaxed);
        let mut gamepad_modes = BTreeMap::new();
        let mut devices = if paused { Vec::new() } else { Device::discover(source, &mut gamepad_modes)? };
        let mut present: BTreeSet<_> = devices.iter().map(|(key, _)| key.clone()).collect();
        present.extend(sessions.iter().filter(|(usb, session)| session.exclusive_interface && usb.is_dir())
            .map(|(usb, _)| usb.clone()));
        gamepad_warnings.retain(|key| gamepad_modes.contains_key(key) && !present.contains(key));
        for (usb, name) in gamepad_modes {
            if !paused && !present.contains(&usb) && gamepad_warnings.insert(usb) {
                eprintln!("{name} Virtual Gamepad mode is enabled. Turn it off in NuPhy IO to use HallJoy analog input.");
            }
        }
        denied.retain(|key| if paused { key.is_dir() } else { present.contains(key) });
        errors.retain(|key, _| present.contains(key));
        // Preserve the last identity of denied ports during a pause. A
        // different keyboard on the same connector gets its own admission.
        let replaced = if paused {
            attachments.retain(|port, _| denied.contains(port));
            BTreeSet::new()
        } else {
            replaced_ports(&mut attachments, &present, Attachment::at)
        };
        // A USB descriptor change invalidates every hidraw node on that
        // device. Stop and join the passive readers before handing it over.
        let takeover = with_mixer(output, |mixer| {
            let mode = &mut mixer.onboard;
            if mode.returning.as_ref().is_some_and(|root| hidraw::hex(&root.join("bcdDevice")) != Some(0x1213)) {
                mode.returning = None;
                mode.reserved = false;
            }
            if matches!(source, Source::K4Onboard) && devices.len() > 1 {
                return Err(io::Error::other("K4 onboard requires one keyboard"));
            }
            if !paused && mode.capable.as_ref().is_some_and(|p| !present.contains(p) || replaced.contains(p)) {
                mode.capable = None;
                mode.failed = None;
            }
            Ok(!paused && mode.ready(&devices))
        })?;
        if takeover {
            for session in sessions.values() { session.cancelled.store(true, Relaxed); }
            with_mixer(output, Mixer::clear)?;
            for (_, session) in std::mem::take(sessions) {
                session.worker.join().map_err(|_| io::Error::other("K4 reader panicked"))??;
            }
            let Some((key, Device::K4(device))) = devices.pop() else { unreachable!() };
            errors.remove(&key);
            denied.remove(&key);
            attachments.remove(&key);
            let result = onboard::drive(source, device, output, epoch);
            with_mixer(output, |mixer| {
                mixer.onboard.capable = None;
                if let Err(e) = &result {
                    mixer.onboard.failed = Some(e.to_string());
                    eprintln!("K4 onboard: {e}");
                }
                Ok(())
            })?;
            if matches!(source, Source::K4Onboard) { result?; }
            continue;
        }
        for port in &replaced {
            denied.remove(port);
            errors.remove(port);
        }
        for (key, session) in sessions.iter() {
            if paused || !present.contains(key) || replaced.contains(key) {
                session.cancelled.store(true, Relaxed);
                with_mixer(output, |mixer| mixer.remove(key))?;
            }
        }
        // A live report clears an earlier transient warning without waiting
        // for the next physical disconnect.
        errors.retain(|key, _| !sessions.get(key).is_some_and(|s| s.proved.load(Relaxed)));
        let finished: Vec<_> = sessions
            .iter()
            .filter(|(_, s)| s.worker.is_finished())
            .map(|(key, _)| key.clone())
            .collect();
        for key in finished {
            let session = sessions.remove(&key).unwrap();
            let result = session
                .worker
                .join()
                .map_err(|_| io::Error::other("keyboard worker panicked"))?;
            if let Err(error) = result {
                let proved = session.proved.load(Relaxed);
                let message = format!("{}: {error}", session.protocol);
                let action = recover(
                    session.cancelled.load(Relaxed) || paused || !present.contains(&key),
                    !proved && error.kind() == io::ErrorKind::InvalidData,
                    proved, errors.get(&key).is_none_or(|(_, previous)| previous != &message), 0,
                );
                if action.release != 0 {
                    denied.insert(key.clone());
                } else if action.retry == 0 {
                    continue;
                }
                if action.log != 0 { eprintln!("{message}"); }
                errors.insert(key, (Instant::now(), message));
            }
        }
        if paused {
            report(&mut last, &format!("{} paused", source.name()));
        } else {
            if devices.is_empty() {
                report(
                    &mut last,
                    &format!("{} discovery: no eligible HID collection", source.name()),
                );
            } else {
                last.clear();
            }
            for (key, device) in devices {
                if STOP.load(Relaxed)
                    || PAUSE.load(Relaxed)
                    || sessions.contains_key(&key)
                    || denied.contains(&key)
                    || errors
                        .get(&key)
                        .is_some_and(|(since, _)| since.elapsed() < device.retry_delay())
                {
                    continue;
                }
                with_mixer(output, |mixer| {
                    mixer.inputs.insert(key.clone(), None);
                    Ok(())
                })?;
                let session = Session::start(key.clone(), device, Arc::clone(output))?;
                sessions.insert(key, session);
            }
        }
        #[cfg(feature = "desktop")]
        with_mixer(output, |mixer| {
            if let Some(state) = &mut mixer.desktop {
                state.input_notice = errors.values().next().map(|(_, msg)| msg.clone())
                    .or_else(|| (!gamepad_warnings.is_empty()).then(|| "Turn off Virtual Gamepad in NuPhy IO to use HallJoy analog input.".into()));
            }
            Ok(())
        })?;
        thread::park_timeout(Duration::from_millis(250));
    }
    Ok(())
}

pub fn run(source: Source, profile: GamepadProfile) -> io::Result<()> {
    register_control_signals()?;
    let native = matches!(source, Source::K4Onboard);
    let count = if native { 0 } else { profile.pad_count() };
    let pads = (0..count).map(|index| {
        let device = uinput::Pad::new(index).map_err(|error| io::Error::new(error.kind(),
            format!("could not create uinput gamepad {}: {error}", index + 1)))?;
        Ok(PadOutput { device, last: Frame::default() })
    }).collect::<io::Result<Vec<_>>>()?;
    let output = Arc::new(Mutex::new(Mixer {
        onboard: onboard::Mode { requested: native, keep_alt_tab: true, ..Default::default() },
        inputs: BTreeMap::new(),
        pads,
        profile,
        output_error: None,
        #[cfg(feature = "desktop")]
        desktop: None,
    }));
    run_service(source, output)
}

fn run_service(source: Source, output: Output) -> io::Result<()> {
    let mut sessions = BTreeMap::new();
    let result = supervise(source, &output, &mut sessions);
    for session in sessions.values() {
        session.cancelled.store(true, Relaxed);
    }
    let cleanup = with_mixer(&output, Mixer::clear);
    for session in sessions.into_values() {
        let _ = session.worker.join();
    }
    // The desktop can still be waiting for its compositor to close the window.
    // Tear down the kernel output once the HID workers have stopped.
    let release = with_mixer(&output, |mixer| {
        mixer.pads.clear();
        Ok(())
    });
    result.and(cleanup).and(release)
}

#[cfg(feature = "desktop")]
mod desktop;
#[cfg(feature = "desktop")]
pub(crate) mod filter;
#[cfg(feature = "desktop")]
mod midi;
#[cfg(feature = "desktop")]
pub use desktop::{Engine, Snapshot};
#[cfg(feature = "desktop")]
pub use mouse::{MouseMotion, MouseSettings};
#[cfg(feature = "desktop")]
use desktop::DesktopState;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hot_swap_between_scans_only_invalidates_the_replaced_port() {
        let a = PathBuf::from("1-2");
        let b = PathBuf::from("1-3");
        let ports = BTreeSet::from([a.clone(), b.clone()]);
        let mut known = BTreeMap::new();
        let old = Attachment { inode: 77, address: 12 };
        assert!(replaced_ports(&mut known, &ports, |_| Some(old)).is_empty());
        assert!(replaced_ports(&mut known, &ports, |_| None).is_empty());
        for next in [Attachment { inode: 77, address: 13 }, Attachment { inode: 81, address: 13 }] {
            let read = |key: &std::path::Path| Some(if key == a { next } else { old });
            assert_eq!(replaced_ports(&mut known, &ports, read), BTreeSet::from([a.clone()]));
            assert!(replaced_ports(&mut known, &ports, read).is_empty());
        }
        replaced_ports(&mut known, &BTreeSet::new(), |_| None);
        assert!(known.is_empty());
    }

    #[test]
    fn suspend_discontinuity_only_restarts_once() {
        let mut last = None;
        for (now, reset) in [(Some(700),false), (None,false), (Some(702),false),
                             (Some(5700),true), (Some(5700),false)] {
            assert_eq!(resumed(&mut last, now), reset);
        }
        assert!(sleep_offset_ms().is_some());
    }
    use halljoy_mapping::KEY_COUNT;

    #[test]
    fn combines_simultaneous_sources_and_preserves_a_held_key_after_disconnect() {
        let mut a = [0.0; KEY_COUNT];
        let mut b = [0.0; KEY_COUNT];
        a[4] = 0.7;
        a[7] = 0.8;
        b[4] = 0.2;
        b[26] = 1.0;
        let first = merge_depths([&a, &b]).unwrap();
        assert_eq!((first[4], first[7], first[26]), (0.7, 0.8, 1.0));
        let remaining = merge_depths([&b]).unwrap();
        assert_eq!((remaining[4], remaining[7], remaining[26]), (0.2, 0.0, 1.0));
        assert!(merge_depths([]).is_none());
    }
}
