//! Desktop service boundary. Only OS capabilities, calls and OS-specific error
//! descriptions belong here. Runtime decisions stay in the shared mixer.
use super::*;

impl Attachment {
    #[cfg(not(target_os = "linux"))]
    pub(super) fn at(port: &std::path::Path) -> Option<Self> {
        hid_host::attachment(port).map(|inode| Self { inode, address: 0 })
    }

    #[cfg(target_os = "linux")]
    pub(super) fn at(port: &std::path::Path) -> Option<Self> {
        use std::{fs, os::unix::fs::MetadataExt};
        let inode = fs::metadata(port).ok()?.ino();
        let address = fs::read_to_string(port.join("devnum")).ok()?.trim().parse().ok()?;
        Some(Self { inode, address })
    }
}

#[cfg(target_os = "linux")]
pub(super) const PAD_BACKEND: &str = "/dev/uinput";
#[cfg(target_os = "macos")]
pub(super) const PAD_BACKEND: &str = "macOS virtual HID";

#[cfg(windows)]
pub(super) const PAD_BACKEND: &str = "ViGEmBus";
#[cfg(windows)]
pub(super) use crate::os::sleep_offset_ms;
#[cfg(windows)]
pub(super) fn register_control_signals() -> io::Result<()> {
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
pub(super) fn register_control_signals() -> io::Result<()> {
    // Activity lifecycle events replace Unix process signals on Android.
    Ok(())
}

#[cfg(all(unix, not(target_os = "android")))]
pub(super) fn register_control_signals() -> io::Result<()> {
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

// BOOTTIME includes suspend. A long scheduler stall advances both clocks and
// must not discard a live keyboard. Ignore measurements spanning a preemption.
#[cfg(unix)]
pub(super) fn sleep_offset_ms() -> Option<i64> {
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


#[cfg(feature = "desktop")]
pub(super) mod input {
    use super::*;
    #[cfg(not(any(windows, target_os = "android")))]
    pub(crate) use eframe::egui;
    #[cfg(any(windows, target_os = "android"))]
    pub(crate) use ::egui;

    // evdev notifications share the filter poll set, including without a grab.
    // Raw Input supplies its own registration. Other hosts supply window events.
    pub(in crate::platform) const MIDI_HANDLE_STABLE: bool = cfg!(windows);

    pub(in crate::platform) fn midi_endpoint(id: &str) -> bool {
        #[cfg(windows)]
        { halljoy_mapping::gamepad_profile::valid_winmm_id(id) }
        #[cfg(not(windows))]
        { !id.is_empty() && id.len() <= 512 && id.bytes().all(|b| b.is_ascii_hexdigit()) }
    }

    pub(in crate::platform) const WATCH_INPUT: bool = cfg!(target_os = "linux");
    pub(in crate::platform) const COMMAND_HOOK: bool = cfg!(windows);
    pub(in crate::platform) const QUEUED_OUTPUT: bool = cfg!(windows);

    pub(in crate::platform) fn output_hint(_error: &io::Error) -> Option<&'static str> {
        #[cfg(target_os = "linux")]
        match _error.kind() {
            io::ErrorKind::PermissionDenied => return Some(super::access::UINPUT_DENIED),
            io::ErrorKind::NotFound => return Some(super::access::UINPUT_MISSING),
            _ => {}
        }
        #[cfg(target_os = "macos")]
        if _error.kind() == io::ErrorKind::PermissionDenied {
            return Some("macOS could not create the virtual gamepad. Check the app signature and virtual HID entitlement.");
        }
        None
    }

    pub(in crate::platform) fn filter_error() -> &'static str {
        if cfg!(target_os = "macos") {
            "Block Bound Keys unavailable. Check Accessibility and Input Monitoring in System Settings."
        } else if cfg!(target_os = "android") {
            "Android does not allow background input blocking."
        } else if cfg!(windows) {
            "Block Bound Keys is unavailable. Windows could not register the input filter."
        } else {
            "Block Bound Keys unavailable for a device. Check evdev and uinput access."
        }
    }

    // egui 0.33 asks for two frames on request_repaint(). A mixer
    // notification already represents committed data, so it only needs
    // one. A positive duration selects the single-frame path. egui then
    // subtracts predicted_dt, making the wake immediate even at high Hz.
    fn repaint_input(context: &egui::Context) {
        context.request_repaint_after(Duration::from_nanos(1));
    }

    #[test]
    fn input_wakes_once_immediately_and_can_wake_again_mid_frame() {
        let ctx = egui::Context::default();
        for _ in 0..4 { let _ = ctx.run(Default::default(), |_| {}); }
        let (send, wakes) = std::sync::mpsc::channel();
        ctx.set_request_repaint_callback(move |info| { send.send(info.delay).unwrap(); });
        repaint_input(&ctx);
        repaint_input(&ctx);
        assert_eq!(wakes.try_iter().collect::<Vec<_>>(), [Duration::ZERO]);
        let _ = ctx.run(Default::default(), |_| {});
        assert!(wakes.try_recv().is_err(), "duplicate frame for one input change");
        let _ = ctx.run(Default::default(), repaint_input);
        assert_eq!(wakes.try_iter().collect::<Vec<_>>(), [Duration::ZERO]);
        let _ = ctx.run(Default::default(), |_| {});
        assert!(wakes.try_recv().is_err());
    }

    pub(in crate::platform) fn repaint(
        context: egui::Context, updates: std::sync::mpsc::Receiver<()>,
        _preview: Option<(std::sync::Weak<Mutex<Mixer>>, std::sync::Weak<commands::Commands>)>,
    ) {
        #[cfg(windows)]
        {
            let preview = _preview;
            // Register outside the UI and mixer locks. Only weak links back
            // to the sender so that renderer shutdown still ends this task.
            if let Some((output, target)) = preview {
                use std::sync::mpsc::RecvTimeoutError;
                let mut reader: Option<hid_host::PreviewReader> = None;
                let mut retry = Instant::now();
                loop {
                    if reader.as_ref().is_some_and(|r| r.finished()) { reader = None; }
                    if reader.is_none() && Instant::now() >= retry {
                        if target.strong_count() == 0 { return; }
                        reader = hid_host::PreviewReader::start(target.clone()).ok();
                        retry = Instant::now() + Duration::from_secs(2);
                        let Some(shared) = output.upgrade() else { return };
                        let _ = with_mixer(&shared, |m| {
                            let state = m.desktop.as_mut().unwrap();
                            state.preview = reader.as_ref().map(|r| r.display());
                            state.invalidate();
                            Ok(())
                        });
                    }
                    match updates.recv_timeout(Duration::from_secs(2)) {
                        Ok(()) => repaint_input(&context),
                        Err(RecvTimeoutError::Disconnected) => return,
                        Err(RecvTimeoutError::Timeout) => continue,
                    }
                }
            }
        }
        while updates.recv().is_ok() { repaint_input(&context); }
    }
}

// Raw errors and driver handles have different lifetimes on each host.
pub(super) fn prioritize_input() -> u32 {
    #[cfg(windows)]
    { crate::os::prioritize_input() }
    #[cfg(not(windows))]
    { 0 }
}

#[cfg(not(target_os = "android"))]
pub(super) fn submit(pad: &mut uinput::Pad, _previous: &Frame, frame: &Frame,
    _sample: Option<Instant>) -> io::Result<()> {
    #[cfg(windows)]
    { pad.submit_at(frame, _sample) }
    #[cfg(target_os = "linux")]
    { pad.deliver(_previous, frame, _sample) }
    #[cfg(target_os = "macos")]
    { pad.submit(_previous, frame) }
}

#[cfg(all(feature = "desktop", not(target_os = "android")))]
pub(super) fn disconnected(_pad: &uinput::Pad) -> Option<io::Error> {
    #[cfg(windows)]
    if !_pad.healthy() { return Some(io::Error::other("Lost the ViGEmBus connection.")); }
    None
}

#[cfg(feature = "desktop")]
pub(super) use halljoy_mapping::io_status::conflict;

#[cfg(all(feature = "desktop", any(windows, target_os = "linux")))]
pub(super) fn setup_needed(error: Option<&io::Error>, _input: Option<&str>) -> bool {
    if error.is_some_and(|e| e.kind() == io::ErrorKind::NotFound) { return true; }
    #[cfg(target_os = "linux")]
    if error.is_some_and(|e| e.kind() == io::ErrorKind::PermissionDenied)
        || _input == Some(access::INPUT_DENIED) { return true; }
    false
}

#[cfg(feature = "desktop")]
pub(super) fn access_notice(_error: &io::Error) -> Option<&'static str> {
    #[cfg(target_os = "linux")]
    if _error.kind() == io::ErrorKind::PermissionDenied { return Some(access::INPUT_DENIED); }
    None
}

#[cfg(feature = "desktop")]
pub(super) fn mouse_access_hint() -> &'static str {
    #[cfg(target_os = "linux")]
    if super::mouse::has_x11_motion() {
        return "HallJoy can read mouse movement. Mouse buttons and scrolling require read access to the mouse device.";
    }
    if cfg!(target_os = "macos") {
        "Allow HallJoy in System Settings > Privacy & Security > Input Monitoring."
    } else {
        "HallJoy needs read access to the mouse input device (/dev/input/event*)."
    }
}

#[cfg(feature = "desktop")]
pub(super) fn describe(out: &mut Vec<u8>, time: u128) -> &'static str {
    use std::io::Write;
    #[cfg(target_os = "linux")]
    writeln!(out, "uptime_ms={time} output.permissions uinput={} mouse_motion={}",
        access::uinput().label(), super::mouse::motion_path()).unwrap();
    #[cfg(target_os = "macos")]
    {
        writeln!(out, "uptime_ms={time} macos.runtime macos_version={} process_arch={}",
            access::system_version(), std::env::consts::ARCH).unwrap();
        uinput::write_status(out, time);
        let (listen, post) = access::permissions();
        writeln!(out, "uptime_ms={time} output.permissions virtual_hid=unchecked input_monitoring={} post_events={}",
            listen as u8, post as u8).unwrap();
    }
    #[cfg(target_os = "android")]
    writeln!(out, "uptime_ms={time} output.permissions tester=in_app external_gamepad=unavailable").unwrap();
    #[cfg(windows)]
    writeln!(out, "uptime_ms={time} output.permissions vigem_present={}", uinput::present() as u8).unwrap();
    #[cfg(any(windows, target_os = "linux"))]
    uinput::write_timing(out, time);
    let transport = match std::env::consts::OS {
        "macos" => "iokit", "android" => "usb_host", "windows" => "hid", _ => "hidraw",
    };
    transport
}

use super::hid_host::{Candidate, File};

pub(super) const CAN_VERIFY_XINPUT: bool = cfg!(any(target_os = "linux", windows));

#[cfg(target_os = "linux")]
pub(super) use super::hid_host::{NativePad, pad_attached};
#[cfg(not(target_os = "linux"))]
pub(super) struct NativePad;
#[cfg(not(target_os = "linux"))]
impl NativePad {
    pub(super) fn open(path: &std::path::Path) -> io::Result<Self> {
        if pad_attached(path) { Ok(Self) } else { Err(io::ErrorKind::NotFound.into()) }
    }
    pub(super) fn service(&mut self) -> io::Result<()> { Ok(()) }
}
#[cfg(windows)]
pub(super) fn pad_attached(path: &std::path::Path) -> bool { super::hid_host::xinput(path) }
#[cfg(any(target_os = "macos", target_os = "android"))]
pub(super) fn pad_attached(_: &std::path::Path) -> bool { false }

/// A Windows HID collection supports shared control writes after identity
/// validation. Other drivers require a verified exclusive endpoint.
pub(super) const SHARED_CONTROL: bool = cfg!(windows);

pub(super) fn configuration(node: &Candidate, id: (u16, u16),
    valid: impl Fn(&[u8]) -> bool) -> io::Result<File> {
    #[cfg(windows)]
    { node.open_control(id, valid) }
    #[cfg(not(windows))]
    { node.open(id, true, valid) }
}

pub(super) fn control_mode(_node: &Candidate, _id: (u16, u16),
    _shape: impl Fn(&[u8]) -> bool, requested: bool) -> io::Result<(Option<File>, bool)> {
    if !requested { return Ok((None, false)); }
    #[cfg(any(windows, target_os = "macos"))]
    match _node.open_control(_id, _shape) {
        Ok(file) => return Ok((Some(file), true)),
        Err(e) if matches!(e.kind(), io::ErrorKind::PermissionDenied | io::ErrorKind::WouldBlock
            | io::ErrorKind::Unsupported) => {}
        Err(e) => return Err(e),
    }
    #[cfg(target_os = "android")]
    return Ok((None, _node.exclusive_pair()));
    #[cfg(not(target_os = "android"))]
    Ok((None, false))
}
