#[cfg_attr(target_os = "macos", path = "../../../HallJoyMac/src/access.rs")]
#[cfg_attr(target_os = "android", path = "../../../HallJoyAndroid/src/access.rs")]
#[cfg_attr(target_os = "linux", path = "../../../HallJoyLinux/src/platform/access.rs")]
#[cfg_attr(windows, path = "../../../HallJoyWindows/src/access.rs")]
mod access;
#[cfg(target_os = "linux")]
#[cfg_attr(target_os = "linux", path = "../../../HallJoyLinux/src/platform/hid_rules.rs")]
mod hid_rules;
#[cfg(target_os = "linux")]
pub use hid_rules::print_rule;
#[cfg(all(test, feature = "desktop", target_os = "linux"))]
#[cfg_attr(target_os = "linux", path = "../../../HallJoyLinux/src/platform/usb_fixture_tests.rs")]
mod usb_fixture_tests;
#[cfg(all(test, feature = "desktop", target_os = "linux"))]
#[cfg_attr(target_os = "linux", path = "../../../HallJoyLinux/src/platform/usb_fixture_timing.rs")]
mod usb_fixture_timing;
#[cfg(not(target_os = "android"))]
pub use access::diagnose;
mod hidraw;
#[cfg_attr(target_os = "linux", path = "../../../HallJoyLinux/src/platform/hid_host_linux.rs")]
#[cfg_attr(target_os = "macos", path = "../../../HallJoyMac/src/hid.rs")]
#[cfg_attr(target_os = "android", path = "../../../HallJoyAndroid/src/hid.rs")]
#[cfg_attr(windows, path = "../../../HallJoyWindows/src/hid.rs")]
mod hid_host;
#[cfg(not(target_os="android"))]
mod typing;
#[cfg(not(target_os="android"))]
pub(crate) use typing::{typing_child, fixture_peer as typing_fixture_peer,qualify as qualify_typing_guard};
#[cfg_attr(target_os = "linux", path = "../../../HallJoyLinux/src/platform/logitech.rs")]
mod logitech;
mod onboard;
#[cfg(feature = "desktop")]
pub(crate) mod diagnostics;
mod madlions;
#[cfg(feature = "desktop")]
#[cfg_attr(target_os = "macos", path = "../../../HallJoyMac/src/mouse.rs")]
#[cfg_attr(target_os = "android", path = "../../../HallJoyAndroid/src/mouse.rs")]
#[cfg_attr(target_os = "linux", path = "../../../HallJoyLinux/src/platform/mouse.rs")]
#[cfg_attr(windows, path = "../../../HallJoyWindows/src/mouse.rs")]
mod mouse;
#[cfg(feature = "desktop")]
#[cfg_attr(target_os = "macos", path = "../../../HallJoyMac/src/input_wake.rs")]
#[cfg_attr(any(target_os = "linux", target_os = "android"), path = "../../../HallJoyLinux/src/platform/input_wake.rs")]
#[cfg_attr(windows, path = "../../../HallJoyWindows/src/input_wake.rs")]
mod input_wake;
#[cfg(all(feature = "desktop", target_os = "macos"))]
#[path = "../../../HallJoyMac/src/events.rs"]
mod events;
mod rongyuan_poll;
#[cfg_attr(target_os = "macos", path = "../../../HallJoyMac/src/pad.rs")]
#[cfg(not(target_os = "android"))]
#[cfg_attr(target_os = "linux", path = "../../../HallJoyLinux/src/platform/uinput.rs")]
#[cfg_attr(windows, path = "../../../HallJoyWindows/src/pad.rs")]
mod uinput;
#[cfg(windows)]
pub(crate) use uinput::pad_child;
#[cfg(target_os = "linux")]
#[cfg_attr(target_os = "linux", path = "../../../HallJoyLinux/src/platform/usbfs.rs")]
mod usbfs;
mod vendor;
#[cfg(feature = "desktop")]
pub(crate) mod release_catalog;
mod w669;
pub(crate) mod waiting;

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering::Relaxed},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use halljoy_mapping::support_advisory::Proof;
use halljoy_mapping::{Depths, Frame, gamepad_profile::GamepadProfile, keychron_depth::SessionError};

use crate::{
    rongyuan,
    route::{self, End},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Auto,
    K4,
    #[cfg(any(target_os = "linux", windows))]
    K4Onboard,
    Hator,
}

impl Source {
    pub(crate) fn onboard(self) -> bool {
        #[cfg(any(target_os = "linux", windows))]
        { matches!(self, Self::K4Onboard) }
        #[cfg(any(target_os = "macos", target_os = "android"))]
        { false }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Auto => "HallJoy",
            Self::K4 => "K4 HE",
            #[cfg(any(target_os = "linux", windows))]
            Self::K4Onboard => "K4 HE onboard",
            Self::Hator => "HATOR Skyfall 65",
        }
    }
}

#[cfg(target_os = "linux")]
const PAD_BACKEND: &str = "/dev/uinput";
#[cfg(target_os = "macos")]
const PAD_BACKEND: &str = "macOS virtual HID";

#[cfg(windows)]
const PAD_BACKEND: &str = "ViGEmBus";
#[cfg(windows)]
use crate::os::sleep_offset_ms;
#[cfg(windows)]
fn register_control_signals() -> io::Result<()> {
    // A GUI process may have no console at all. Console launches can still
    // unwind their device workers and release the driver session on Ctrl+C.
    unsafe extern "system" fn request_stop(signal: u32) -> i32 {
        use windows_sys::Win32::System::Console::*;
        if matches!(signal, CTRL_C_EVENT | CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT) {
            STOP.store(true, Relaxed);
            return 1;
        }
        0
    }
    if unsafe { windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(request_stop), 1) } == 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(6) { return Err(e); }
    }
    Ok(())
}

static STOP: AtomicBool = AtomicBool::new(false);
static PAUSE: AtomicBool = AtomicBool::new(false);
static EPOCH: AtomicU32 = AtomicU32::new(0);

#[cfg(all(unix, not(target_os = "android")))]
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

#[cfg(target_os = "android")]
fn register_control_signals() -> io::Result<()> {
    // Android owns the process and its signals. A fresh activity can start
    // after the previous engine and all its workers have been dropped.
    STOP.store(false, Relaxed);
    PAUSE.store(false, Relaxed);
    EPOCH.fetch_add(1, Relaxed);
    Ok(())
}

#[cfg(all(unix, not(target_os = "android")))]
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

type StageLayout<'a> = dyn FnMut(&'static str, &[(u16, u16)]) -> bool + 'a;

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

    fn discover(source: Source, gamepad_modes: &mut BTreeMap<PathBuf, &'static str>) -> io::Result<(Vec<(PathBuf, Self)>, u64)> {
        use halljoy_mapping::support_advisory;
        let mut inventory = hidraw::inventory()?;
        let mut pending=0;
        inventory.retain(|item| {
            let name = || hid_host::attribute(item.usb.join("product")).ok();
            let excluded=support_advisory::excluded(item.id,name);
            if excluded!=0 {
                if pending==0 { pending=excluded; }
                return false;
            }
            if item.id==(0x0c45,0x80a2) && name().is_some_and(|s| {
                let normalized=s.to_ascii_uppercase().replace([' ','-','_'],"");
                normalized.contains("ALUMIX68")||normalized.contains("RSQ20058")
            }) {return false;}
            true
        });
        let devices = Self::from_inventory(source, &inventory, gamepad_modes);
        #[cfg(feature = "desktop")]
        diagnostics::inventory(&devices);
        if devices.iter().any(|(_,d)|matches!(d,Self::Vendor(v) if v.observation_only())) {
            pending=support_advisory::YOTEI_SELECTED_ONLY;
        }
        Ok((devices,pending))
    }

    /// Metadata-only selection, shared by worker discovery and the
    /// read-only Linux access report. HID sessions start in drive().
    fn from_inventory(
        source: Source, inventory: &[hidraw::UsbInterface],
        gamepad_modes: &mut BTreeMap<PathBuf, &'static str>,
    ) -> Vec<(PathBuf, Self)> {
        let mut devices = Vec::new();
        if source == Source::Auto || source == Source::K4 || source.onboard() {
            devices.extend(
                hidraw::K4Device::discover(inventory)
                    .into_iter()
                    .map(|device| (device.usb.clone(), Self::K4(device))),
            );
        }
        if source == Source::Auto || source == Source::Hator {
            let hator_only = source == Source::Hator;
            let mut polled = if hator_only {
                BTreeMap::new()
            } else {
                rongyuan_poll::PolledDevice::discover(inventory)
            };
            for stream in hidraw::RongYuanDevice::discover(inventory, hator_only) {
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
            *gamepad_modes = hidraw::nuphy_gamepad_modes(inventory);
            devices.extend(
                hidraw::RawTravelDevice::discover(inventory)
                    .into_iter()
                    .map(|device| (device.usb.clone(), Self::RawTravel(device))),
            );
            devices.extend(
                madlions::MadlionsDevice::discover(inventory)
                    .into_iter()
                    .map(|device| (device.usb.clone(), Self::Madlions(device))),
            );
            devices.extend(
                w669::W669Device::discover(inventory)
                    .into_iter()
                    .map(|device| (device.usb.clone(), Self::W669(device))),
            );
            devices.extend(
                vendor::VendorDevice::discover(inventory)
                    .into_iter()
                    .map(|device| (device.usb.clone(), Self::Vendor(device))),
            );
            devices.extend(
                hidraw::PassiveDevice::discover(inventory)
                    .into_iter()
                    .map(|device| (device.usb.clone(), Self::Passive(device))),
            );
        }
        devices
    }

    fn drive(
        self,
        cancelled: impl Fn() -> bool,
        on_k4: impl FnOnce(Option<onboard::Firmware>),
        proof: &std::cell::Cell<Proof>,
        mut select_layout: impl FnMut(&'static str),
        mut on_map: impl FnMut(&[(u16, u16)]) -> bool,
        mut priority: impl FnMut(vendor::PollPolicy, &[u16], &mut [u8]),
        spark: Option<&AtomicU16>,
        observe_hero: impl FnMut(&[halljoy_mapping::vendor_hid::hero::Reading]),
        mut update: impl FnMut(&Depths) -> io::Result<()>,
    ) -> io::Result<()> {
        let on_stock = |stock| {
            if stock { proof.set(Proof::StockTravel); }
        };
        let mut stage = |preset: &'static str, pairs: &[(u16, u16)]| {
            select_layout(preset);
            !pairs.is_empty() && on_map(pairs)
        };
        match self {
            Self::K4(device) => {
                let usb = device.usb.clone();
                let mut keyboard = device.open(&cancelled)?;
                let end = route::drive_depths(&mut keyboard, |_, depth| depth, on_k4, &mut update)?;
                match end {
                    End::Read(SessionError::Cancelled) | End::Proof(SessionError::Cancelled) => {
                        Ok(())
                    }
                    End::Proof(SessionError::Exchange) => keyboard.drive_k4_fallback(&usb, on_stock, update),
                    End::Proof(SessionError::Unverified | SessionError::Status) => {
                        Err(io::Error::new(io::ErrorKind::InvalidData, end.to_string()))
                    }
                    _ => Err(io::Error::other(end.to_string())),
                }
            }
            Self::RongYuan { usb, stream, polled } => {
                if let Some(polled) = polled
                    && polled.drive(&usb, &cancelled, proof, &mut stage, &mut update)?
                {
                    return Ok(());
                }
                if let Some(stream) = stream {
                    return rongyuan::drive_with_diagnostics(&mut stream.open(cancelled)?, |preset, board| {
                        proof.set(Proof::Stream(board));
                        select_layout(preset);
                    }, on_map, |keys,classes|priority(vendor::PollPolicy::BoundKeys,keys,classes), update);
                }
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "RongYuan board identity is not in the polled catalog",
                ))
            }
            Self::W669(device) => device.drive(cancelled, select_layout, update),
            Self::Madlions(device) => device.drive(cancelled, update),
            Self::RawTravel(device) => device.drive(cancelled, on_stock, update),
            Self::Vendor(device) => device.drive(cancelled, proof, stage, priority, spark, observe_hero, update),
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

// An ordinary Android activity has no system virtual gamepad endpoint.
// A tester frame cannot be treated as a successful external submission.
#[cfg(target_os = "android")]
type PadOutput = std::convert::Infallible;
#[cfg(not(target_os = "android"))]
struct PadOutput {
    device: uinput::Pad,
    last: Frame,
}

// An opaque, process-local connection number keeps two keyboards independent
// even when their HID codes and product names are identical. No path is logged.
struct InputFrame {
    id: u64,
    depths: Depths,
}

impl InputFrame {
    fn new(depths: Depths) -> Self {
        use std::sync::atomic::AtomicU64;
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self { id: NEXT.fetch_add(1, Relaxed), depths }
    }
}

type Inputs = BTreeMap<PathBuf, Option<InputFrame>>;

struct Mixer {
    onboard: onboard::Mode,
    inputs: Inputs,
    pads: Vec<Option<PadOutput>>,
    profile: GamepadProfile,
    output_error: Option<io::Error>,
    #[cfg(feature = "desktop")]
    desktop: Option<DesktopState>,
}

impl Mixer {
    fn polling_priorities(&self, _policy: vendor::PollPolicy, hids: &[u16], classes: &mut [u8]) {
        #[cfg(feature = "desktop")]
        let midi = self.desktop.as_ref().and_then(|state| state.midi.as_ref());
        // RS6 scans the whole board evenly during MIDI. HERO and addressed
        // readers prefer bound slots, including MIDI notes and controls.
        #[cfg(feature = "desktop")]
        if _policy == vendor::PollPolicy::Rs6 && midi.is_some() {
            classes.fill(0);
            return;
        }
        self.profile.polling_priorities(hids, classes);
        #[cfg(feature = "desktop")]
        if let Some(session) = midi {
            for (&hid, class) in hids.iter().zip(classes) {
                if *class == 0 && session.bound(hid) {
                    *class = 1;
                }
            }
        }
    }

    #[cfg(test)]
    fn update(&mut self, device: &PathBuf, depths: &Depths) -> io::Result<()> {
        self.acquired(device, depths, Instant::now()).map(|_| ())
    }

    fn acquired(&mut self, device: &PathBuf, depths: &Depths, tick: Instant) -> io::Result<Option<u64>> {
        if let Some(input) = self.inputs.get_mut(device) {
            let id = match input {
                Some(frame) => {
                    frame.depths = *depths;
                    frame.id
                }
                None => {
                    #[cfg(feature = "desktop")]
                    if let Some(state) = &mut self.desktop { state.topology_changed(); }
                    input.insert(InputFrame::new(*depths)).id
                }
            };
            self.refresh_inputs(Some((id, tick)), false)?;
            return Ok(Some(id));
        }
        Ok(None)
    }

    fn remove(&mut self, device: &PathBuf) -> io::Result<()> {
        let lost = self.inputs.remove(device).flatten().is_some();
        #[cfg(feature = "desktop")]
        if let Some(state) = &mut self.desktop {
            if lost { state.topology_changed(); }
            state.advisories.remove(device);
            state.spark.remove(device);
            state.layouts.remove(device);
            state.assignments.remove(device);
        }
        self.refresh_inputs(None, lost)
    }

    fn clear(&mut self) -> io::Result<()> {
        self.inputs.clear();
        #[cfg(feature = "desktop")]
        if let Some(state) = &mut self.desktop {
            state.topology_changed();
            // The final frame is submitted before the controller is retired.
            // A held pointer or a wheel with zero decay must also be neutral
            // when the pointer worker has already stopped. Individual keyboard
            // removals use remove() and preserve independent mouse input.
            if state.mouse.take().is_some() || state.mouse_motion != MouseMotion::default() {
                state.invalidate();
            }
            state.mouse_motion = MouseMotion::default();
            state.mouse_generation.invalidate(true, true);
            state.advisories.clear();
            state.spark.clear();
            state.layouts.clear();
            state.assignments.clear();
        }
        self.refresh_inputs(None, true)
    }

    #[cfg(feature = "desktop")]
    fn refresh(&mut self) -> io::Result<()> {
        self.refresh_inputs(None, false)
    }

    fn refresh_inputs(&mut self, _sample: Option<(u64, Instant)>, _lost: bool) -> io::Result<()> {
        let paused = PAUSE.load(Relaxed);
        let combined = if paused {
            None
        } else {
            let raw = merge_depths(self.inputs.values().flatten().map(|frame| &frame.depths));
            #[cfg(feature = "desktop")]
            if let Some(raw) = raw.as_ref()
                && let Some(assignments) = self.active_assignments()
            {
                Some(halljoy_mapping::verified_layout::remap_depths(raw, assignments))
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
        let mut trace_changed = false;
        #[cfg(feature = "desktop")]
        let mut depths_changed = false;
        #[cfg(feature = "desktop")]
        if let Some(state) = &mut self.desktop {
            depths_changed = combined != state.depths;
            trace_changed = depths_changed || state.frames != next;
            if trace_changed {
                state.depths = combined;
                state.frames = next.clone();
            }
        }
        // Submit the pad before capture, player evaluation, history and UI.
        // On desktop an output failure still lets the other routes run.
        #[cfg(not(target_os = "android"))]
        self.submit_frames(next)?;
        #[cfg(feature = "desktop")]
        if let Some(state) = &mut self.desktop {
            if depths_changed {
                state.wake_overlay();
                state.commands.observe(state.depths.as_ref());
            }
            // The strongest depth can stay unchanged while another keyboard
            // attacks a different note (e.g. Shift layer on the same HID).
            if (depths_changed || _sample.is_some() || _lost) && let Some(midi) = &mut state.midi {
                midi.inputs(state.depths.as_ref(), &self.inputs, _sample);
            }
            if _lost {
                state.observe_binding(None);
            } else if depths_changed {
                state.observe_binding(combined.as_ref());
            }
            if trace_changed { state.invalidate(); }
            state.observe_pad(&self.profile, self.onboard.reserved, trace_changed, false);
        }
        Ok(())
    }

    #[cfg(not(target_os = "android"))]
    fn submit_frames(&mut self, next: [Frame; 4]) -> io::Result<()> {
        let mut failure = None;
        let changed = halljoy_mapping::output_plan::changed_mask(&next[..self.pads.len()],
            |index| self.pads[index].as_ref().map(|pad| &pad.last));
        for (index, (slot, frame)) in self.pads.iter_mut().zip(next).enumerate() {
            let Some(pad) = slot else { continue; };
            if changed & (1 << index) != 0 {
                match pad.device.submit(&pad.last, &frame) {
                    Ok(()) => pad.last = frame,
                    Err(error) => {
                        failure.get_or_insert(error);
                        #[cfg(feature = "desktop")]
                        if let Some(state) = &mut self.desktop {
                            // Leave the other player slots alive and in order.
                            state.retired.push(slot.take().unwrap());
                            state.refresh_filters();
                        }
                    }
                }
            }
        }
        if let Some(error) = failure {
            self.output_error.get_or_insert_with(|| io::Error::new(error.kind(),
                format!("{PAD_BACKEND} gamepad write failed: {error}")));
            #[cfg(feature = "desktop")]
            if self.desktop.is_some() {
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
#[cfg(unix)]
fn sleep_offset_ms() -> Option<i64> {
    fn millis(clock: libc::clockid_t) -> Option<i64> {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        if unsafe { libc::clock_gettime(clock, &mut t) } != 0 {
            return None;
        }
        Some(t.tv_sec as i64 * 1000 + t.tv_nsec as i64 / 1_000_000)
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let (active, continuous) = (libc::CLOCK_MONOTONIC, libc::CLOCK_BOOTTIME);
    #[cfg(target_os = "macos")]
    let (active, continuous) = (libc::CLOCK_UPTIME_RAW, libc::CLOCK_MONOTONIC_RAW);
    let before = millis(active)?;
    let boot = millis(continuous)?;
    let after = millis(active)?;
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
    #[cfg(not(target_os = "linux"))]
    fn at(port: &std::path::Path) -> Option<Self> {
        hid_host::attachment(port).map(|inode| Self { inode, address: 0 })
    }

    #[cfg(target_os = "linux")]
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
    optional_logitech: bool,
    protocol: &'static str,
    exclusive_interface: bool,
    cancelled: Arc<AtomicBool>,
    proved: Arc<AtomicBool>,
    watch: Option<waiting::Watch>,
    worker: JoinHandle<io::Result<()>>,
}

impl Session {
    fn start(key: PathBuf, device: Device, output: Output) -> io::Result<Self> {
        let protocol = device.name();
        // Only SparkLink sessions allocate a live settings slot. Update before
        // the first frame too, in case the profile changes during USB proof.
        let spark = if matches!(&device, Device::Vendor(v) if v.is_spark()) {
            Some(with_mixer(&output, |m| Ok(Arc::new(AtomicU16::new(m.profile.spark_polling.packed()))))?)
        } else {
            None
        };
        let optional_logitech = matches!(&device, Device::Vendor(d) if d.optional_logitech());
        let watch = match &device {
            Device::Passive(d) if d.alternate_gamepad() => Some(waiting::Watch::gamepad()),
            Device::Passive(d) if d.requires_driver_stream() => Some(waiting::Watch::Driver(Instant::now())),
            _ => None,
        };
        let mut observe_travel = watch.as_ref().and_then(waiting::Watch::observer);
        #[cfg(feature = "desktop")]
        let mut observation = diagnostics::Observation::start(&device, &key);
        #[cfg(feature = "desktop")]
        let observe_hero = observation.observe_hero(
            if matches!(&device, Device::Vendor(v) if matches!(v.report_route(), diagnostics::RouteId::Hero)) {
                with_mixer(&output, |m| Ok(m.desktop.as_ref().and_then(DesktopState::evidence)))?
            } else { None },
        );
        #[cfg(not(feature = "desktop"))]
        let observe_hero = |_: &[halljoy_mapping::vendor_hid::hero::Reading]| {};
        #[cfg(feature = "desktop")]
        let layout = std::cell::Cell::new(device.layout());
        #[cfg(feature = "desktop")]
        let protocol_id = device.advisory_protocol();
        let proof = std::cell::Cell::new(Proof::Standard);
        let exclusive_interface = matches!(&device, Device::Vendor(vendor) if vendor.uses_usbfs());
        let cancelled = Arc::new(AtomicBool::new(false));
        let proved = Arc::new(AtomicBool::new(false));
        let progress = Arc::clone(&proved);
        let stopping = Arc::clone(&cancelled);
        let epoch = EPOCH.load(Relaxed);
        let worker = thread::Builder::new()
            .name("halljoy-hid".into())
            .spawn(move || {
                #[cfg(windows)]
                let _scheduling = crate::os::prioritize_input();
                #[cfg(all(windows, feature = "desktop"))]
                observation.scheduling(_scheduling);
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
                let priority = |policy, hids: &[u16], classes: &mut [u8]| {
                    // A concurrent profile transaction may hold the mixer. Keep the
                    // previous plan for one batch instead of blocking the HID reader.
                    if let Ok(mixer) = output.try_lock() {
                        mixer.polling_priorities(policy, hids, classes);
                    }
                };
                #[cfg(feature = "desktop")]
                let hjo1 = std::cell::Cell::new(false);
                let on_k4 = |firmware: Option<onboard::Firmware>| {
                    #[cfg(feature = "desktop")]
                    hjo1.set(true);
                    let _ = with_mixer(&output, |mixer| {
                        if !stop() && mixer.inputs.contains_key(&key) {
                            mixer.onboard.proof(&key, firmware);
                            #[cfg(feature = "desktop")]
                            if let Some(state) = mixer.desktop.as_mut() { state.invalidate(); }
                            #[cfg(feature = "desktop")]
                            let headless = mixer.desktop.is_none();
                            #[cfg(not(feature = "desktop"))]
                            let headless = true;
                            if headless && mixer.onboard.requested && firmware.is_none() {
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
                        // Replace or retire a map with the frame that uses it. Never apply
                        // an old map to a stream that fell back to logical coordinates.
                        let valid = halljoy_mapping::verified_layout::representable(_pairs);
                        pending.set(Some(valid.then(|| Arc::<[(u16, u16)]>::from(_pairs))));
                        return valid;
                    }
                    false
                };
                #[cfg(feature = "desktop")]
                let _transport_scope = observation.monitor();
                let run = device.drive(stop, on_k4, &proof, select_layout, on_map, priority, spark.as_deref(), observe_hero, |depths| {
                    if !stop() {
                        let acquired = Instant::now();
                        #[cfg(all(windows, feature = "desktop"))]
                        let mut waited = Duration::ZERO;
                        let accepted = with_mixer(&output, |mixer| {
                            #[cfg(all(windows, feature = "desktop"))]
                            { waited = acquired.elapsed(); }
                            if stop() || !mixer.inputs.contains_key(&key) { return Ok(None); }
                            #[cfg(feature = "desktop")]
                            if let Some(state) = &mut mixer.desktop {
                                if !active && let Some(live) = &spark {
                                    live.store(mixer.profile.spark_polling.packed(), Relaxed);
                                    state.spark.insert(key.clone(), Arc::clone(live));
                                }
                                let selected = layout.take();
                                if !active || selected.is_some() {
                                    let flags = halljoy_mapping::support_advisory::flags(
                                        protocol_id, observation.usb(), selected, proof.get(),
                                    );
                                    if flags != 0 { state.advisories.insert(key.clone(), flags); }
                                    else { state.advisories.remove(&key); }
                                }
                                if let Some(layout) = selected {
                                    state.layouts.insert(key.clone(), layout);
                                }
                                match pending.take() {
                                    Some(Some(map)) => { state.assignments.insert(key.clone(), map); }
                                    Some(None) => { state.assignments.remove(&key); }
                                    None => {}
                                }
                            }
                            mixer.acquired(&key, depths, acquired)
                        })?;
                        let Some(_id) = accepted else { return Ok(()) };
                        #[cfg(all(windows, feature = "desktop"))]
                        observation.timing(waited, acquired.elapsed());
                        if let Some(flag) = &observe_travel
                            && depths.iter().any(|&v| v > 0.0)
                        {
                            flag.store(true, Relaxed);
                            observe_travel = None;
                        }
                        #[cfg(feature = "desktop")]
                        observation.sample(_id, hjo1.get());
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
                {
                    let absent = optional_logitech && run.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
                    observation.finish(stop() || absent,
                        run.as_ref().err().or_else(|| cleanup.as_ref().err()));
                }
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
            optional_logitech,
            protocol,
            exclusive_interface,
            cancelled,
            proved,
            watch,
            worker,
        })
    }
}

struct InputFailure {
    since: Instant,
    message: String,
    #[cfg(all(feature = "desktop", target_os = "linux"))]
    permission: bool,
}

impl InputFailure {
    #[cfg(feature = "desktop")]
    fn notice(&self) -> String {
        #[cfg(target_os = "linux")]
        if self.permission { return access::INPUT_DENIED.to_owned(); }
        self.message.clone()
    }
}

fn supervise(
    source: Source,
    output: &Output,
    sessions: &mut BTreeMap<PathBuf, Session>,
) -> io::Result<()> {
    #[cfg(feature = "desktop")]
    let strict = source.onboard() && with_mixer(output, |m| Ok(m.desktop.is_none()))?;
    #[cfg(not(feature = "desktop"))]
    let strict = source.onboard();
    let mut attachments = BTreeMap::new();
    let mut activations=vendor::ActivationHistory::default();
    let mut denied = BTreeSet::<PathBuf>::new();
    let mut errors = BTreeMap::<PathBuf, InputFailure>::new();
    #[cfg(feature = "desktop")]
    let mut links = communication::Connections::default();
    let mut last_hint = None;
    let mut sleep_offset = sleep_offset_ms();
    let mut epoch = EPOCH.load(Relaxed);
    let mut last = String::new();
    let mut next_scan = Instant::now();
    let mut scanned = None;
    while !STOP.load(Relaxed) {
        #[cfg(all(feature = "desktop", not(target_os = "android")))]
        let requested = desktop::service_profiles(output, uinput::Pad::new)?;
        #[cfg(all(feature = "desktop", target_os = "android"))]
        let requested = with_mixer(output, |m| {
            m.apply_desktop_profile()?;
            Ok(m.onboard.requested)
        })?;
        #[cfg(not(feature = "desktop"))]
        let requested = with_mixer(output, |m| {
            if let Some(error) = m.output_error.take() { return Err(error); }
            Ok(m.onboard.requested)
        })?;
        // A slider drag can unpark us every frame. Apply edits immediately,
        // but do not rescan sysfs until due unless the transport must change.
        let current = (EPOCH.load(Relaxed), PAUSE.load(Relaxed), requested);
        let wait = next_scan.saturating_duration_since(Instant::now());
        if !wait.is_zero() && scanned == Some(current) {
            thread::park_timeout(wait);
            continue;
        }
        scanned = Some(current);
        if resumed(&mut sleep_offset, sleep_offset_ms()) {
            EPOCH.fetch_add(1, Relaxed);
            errors.clear();
            denied.clear();
        }
        let latest = EPOCH.load(Relaxed);
        if latest != epoch {
            #[cfg(feature = "desktop")]
            links.clear();
            epoch = latest;
            for session in sessions.values() {
                session.cancelled.store(true, Relaxed);
            }
            with_mixer(output, Mixer::clear)?;
        }
        let paused = PAUSE.load(Relaxed);
        let mut gamepad_modes = BTreeMap::new();
        let (mut devices, _inventory_advisory) = if paused { (Vec::new(),0) } else { Device::discover(source, &mut gamepad_modes)? };
        let mut present: BTreeSet<_> = devices.iter().map(|(key, _)| key.clone()).collect();
        present.extend(sessions.iter().filter(|(usb, session)| session.exclusive_interface && Attachment::at(usb).is_some())
            .map(|(usb, _)| usb.clone()));
        denied.retain(|key| if paused { Attachment::at(key).is_some() } else { present.contains(key) });
        errors.retain(|key, _| present.contains(key));
        // Preserve the last identity of denied ports during a pause. A
        // different keyboard on the same connector gets its own admission.
        let replaced = if paused {
            attachments.retain(|port, _| denied.contains(port));
            BTreeSet::new()
        } else {
            replaced_ports(&mut attachments, &present, Attachment::at)
        };
        // A HID++ mouse/receiver with a confirmed negative analog lookup
        // does not need the mixer. Keep the exclusion bound to this exact
        // attachment, even across a native USB descriptor change.
        let mut excluded = BTreeMap::new();
        devices.retain(|(usb, device)| {
            if matches!(device, Device::Vendor(d) if d.optional_logitech())
                && denied.contains(usb) && !errors.contains_key(usb) && !replaced.contains(usb)
                && let Some(&identity) = attachments.get(usb)
            {
                excluded.insert(usb.clone(), identity);
                return false;
            }
            true
        });
        // A USB descriptor change invalidates every hidraw node on that
        // device. Stop and join the passive readers before handing it over.
        // The sysfs/registry probe can block behind USB discovery. Take
        // only the port identity under the same lock as gamepad output.
        let returning = with_mixer(output, |m| Ok(m.onboard.returning.clone()))?;
        let restored = returning.as_ref().is_some_and(|root|
            hidraw::hex(&root.join("bcdDevice")) != Some(0x1213));
        let takeover = with_mixer(output, |mixer| {
            let mode = &mut mixer.onboard;
            #[cfg(feature = "desktop")]
            let previous = mode.indicator();
            if restored && mode.returning == returning {
                mode.returning = None;
                mode.reserved = false;
            }
            if strict && devices.len() > 1 {
                return Err(io::Error::other("K4 onboard requires one keyboard"));
            }
            if !paused {
                mode.reconcile(&present, &replaced, devices.len() > 1);
            }
            let ready = if paused || !mode.ready(&devices) { false } else {
                match mode.preflight(&mixer.profile) {
                    Ok(()) => true,
                    Err(message) if strict => return Err(io::Error::other(message)),
                    Err(_) => false,
                }
            };
            #[cfg(feature = "desktop")]
            if mode.indicator() != previous && let Some(state) = mixer.desktop.as_mut() {
                state.invalidate();
            }
            Ok(ready)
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
            #[cfg(feature = "desktop")]
            links.remove(&key);
            #[cfg(feature = "desktop")]
            with_mixer(output, |m| {
                if let Some(state) = &mut m.desktop {
                    state.link_warning = false;
                    state.service_settled(epoch, false, false);
                }
                Ok(())
            })?;
            let result = onboard::drive(source, device, output, epoch, excluded);
            with_mixer(output, |mixer| {
                mixer.onboard.finished(&key, &result);
                #[cfg(feature = "desktop")]
                if let Some(state) = mixer.desktop.as_mut() { state.invalidate(); }
                Ok(())
            })?;
            if strict { result?; }
            continue;
        }
        for port in &replaced {
            #[cfg(feature = "desktop")]
            links.remove(port);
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
            #[cfg(feature = "desktop")]
            if !paused && !session.cancelled.load(Relaxed) && present.contains(&key)
                && (!session.optional_logitech || session.proved.load(Relaxed))
            {
                links.ended(&key, session.proved.load(Relaxed), &result, Instant::now());
            }
            if let Err(error) = result {
                let proved = session.proved.load(Relaxed);
                if session.optional_logitech && !proved && error.kind() == io::ErrorKind::NotFound {
                    // A mouse or receiver without 1B08 is an ordinary negative
                    // capability lookup, not an analog keyboard failure.
                    if !session.cancelled.load(Relaxed) { denied.insert(key); }
                    continue;
                }
                let message = format!("{}: {error}", session.protocol);
                let action = recover(
                    session.cancelled.load(Relaxed) || paused || !present.contains(&key),
                    !proved && error.kind() == io::ErrorKind::InvalidData,
                    proved, errors.get(&key).is_none_or(|previous| previous.message != message), 0,
                );
                if action.release != 0 {
                    denied.insert(key.clone());
                } else if action.retry == 0 {
                    continue;
                }
                if action.log != 0 { eprintln!("{message}"); }
                errors.insert(key, InputFailure {
                    since: Instant::now(),
                    message,
                    #[cfg(all(feature = "desktop", target_os = "linux"))]
                    permission: matches!(error.raw_os_error(), Some(libc::EACCES | libc::EPERM)),
                });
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
            activations.prune();
            for (key, mut device) in devices {
                if STOP.load(Relaxed)
                    || PAUSE.load(Relaxed)
                    || sessions.contains_key(&key)
                    || denied.contains(&key)
                    || errors
                        .get(&key)
                        .is_some_and(|prior| prior.since.elapsed() < device.retry_delay())
                {
                    continue;
                }
                with_mixer(output, |mixer| {
                    mixer.inputs.insert(key.clone(), None);
                    Ok(())
                })?;
                if let Device::Vendor(vendor)=&mut device {
                    activations.bind(vendor,attachments.get(&key).copied(),epoch);
                }
                let session = Session::start(key.clone(), device, Arc::clone(output))?;
                sessions.insert(key, session);
            }
        }
        let mut hint = gamepad_modes.keys().any(|usb| !present.contains(usb)).then_some(waiting::GAMEPAD);
        let now = Instant::now();
        for (usb, session) in sessions.iter_mut() {
            if paused || session.cancelled.load(Relaxed) { continue; }
            let Some(watch) = &mut session.watch else { continue };
            if let waiting::Watch::Gamepad { inputs, .. } = watch
                && !gamepad_modes.contains_key(usb)
            {
                inputs.clear();
                continue;
            }
            if let Some(message) = watch.warning(usb, session.proved.load(Relaxed), now)
                && (hint.is_none() || message == waiting::GAMEPAD)
            {
                hint = Some(message);
            }
        }
        if hint != last_hint {
            if let Some(message) = hint { eprintln!("{message}"); }
            last_hint = hint;
        }
        #[cfg(feature = "desktop")]
        let unstable = links.update(&present, sessions, now);
        let retiring = sessions.values().any(|session| session.cancelled.load(Relaxed));
        #[cfg(feature = "desktop")]
        with_mixer(output, |mixer| {
            if let Some(state) = &mut mixer.desktop {
                state.service_settled(epoch, paused, retiring && (paused || state.lifecycle.phase == Phase::Resuming));
                if state.inventory_advisory!=_inventory_advisory {
                    state.inventory_advisory=_inventory_advisory;
                    state.invalidate();
                }
                let notice = errors.values().next().map(InputFailure::notice)
                    .or_else(|| hint.map(str::to_owned));
                if unstable != state.link_warning || notice != state.input_notice {
                    state.link_warning = unstable;
                    state.input_notice = notice;
                    state.invalidate();
                }
            }
            Ok(())
        })?;
        // While releasing there is no device discovery. Acknowledge a
        // completed cancellation promptly without busy waiting.
        let interval = Duration::from_millis(if paused && retiring { 12 } else { 250 });
        next_scan = Instant::now() + interval;
        thread::park_timeout(interval);
    }
    Ok(())
}

#[cfg(not(target_os = "android"))]
pub fn run(source: Source, profile: GamepadProfile) -> io::Result<()> {
    register_control_signals()?;
    let native = source.onboard();
    let count = if native { 0 } else { profile.pad_count() };
    let pads = (0..count).map(|index| {
        let device = uinput::Pad::new(index).map_err(|error| io::Error::new(error.kind(),
            format!("could not create {PAD_BACKEND} gamepad {}: {error}", index + 1)))?;
        Ok(Some(PadOutput { device, last: Frame::default() }))
    }).collect::<io::Result<Vec<_>>>()?;
    let output = Arc::new(Mutex::new(Mixer {
        onboard: onboard::Mode::new(native),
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
        #[cfg(feature = "desktop")]
        let retired = mixer.desktop.as_mut().map(|s| std::mem::take(&mut s.retired));
        #[cfg(not(feature = "desktop"))]
        let retired = ();
        Ok((std::mem::take(&mut mixer.pads), retired))
    }).map(drop);
    result.and(cleanup).and(release)
}

#[cfg(feature = "desktop")]
mod lifecycle;
#[cfg(feature = "desktop")]
pub(crate) use lifecycle::Phase;
#[cfg(feature = "desktop")]
mod commands;
#[cfg(feature = "desktop")]
mod communication;
#[cfg(feature = "desktop")]
mod desktop;
#[cfg(feature = "desktop")]
#[cfg_attr(target_os = "macos", path = "../../../HallJoyMac/src/filter.rs")]
#[cfg(not(target_os = "android"))]
#[cfg_attr(target_os = "linux", path = "../../../HallJoyLinux/src/platform/filter.rs")]
#[cfg_attr(windows, path = "../../../HallJoyWindows/src/filter.rs")]
pub(crate) mod filter;
#[cfg(feature = "desktop")]
pub(crate) mod midi;
#[cfg(feature = "desktop")]
pub use desktop::{Engine, Snapshot};
#[cfg(feature = "desktop")]
mod overlay_updates;
#[cfg(feature = "desktop")]
pub(crate) use overlay_updates::{OverlayUpdates, OVERLAY_WINDOW};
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
