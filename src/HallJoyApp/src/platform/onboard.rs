//! Dedicated K4 onboard owner. The supervisor drains its passive worker before
//! changing the USB descriptor. Never hold the mixer while waiting for HID.
use super::*;
use halljoy_mapping::keychron_depth::{
    Packet, Transport,
    onboard::{Channel, Committed, Session as Lease},
};
pub(super) use halljoy_mapping::keychron_depth::onboard::Firmware;
#[cfg(target_os = "linux")]
use std::fs;
use std::path::Path;

#[derive(Default)]
pub(super) struct Mode {
    pub requested: bool,
    pub keep_alt_tab: bool,
    proofs: BTreeMap<PathBuf, Firmware>,
    failed_port: Option<PathBuf>,
    conflict: bool,
    confirmed: bool,
    pub firmware: Option<Firmware>,
    pub incompatible: Option<&'static str>,
    pub reserved: bool,
    pub returning: Option<PathBuf>,
    pub dirty: bool,
    pub failed: Option<String>,
    pub pad: Frame,
}
#[cfg(feature = "desktop")]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Indicator {
    pub status: Option<&'static str>,
    pub warning: Option<&'static str>,
    pub firmware: Option<Firmware>,
}

// Enabling the firmware lease changes the USB descriptor. A saved choice
// from another OS must never request that change on a host which cannot
// verify the resulting controller. Keep the saved choice intact on disk.
const CAN_VERIFY_XINPUT: bool = cfg!(any(target_os = "linux", windows));

impl Mode {
    pub fn new(requested: bool) -> Self {
        let requested = requested && CAN_VERIFY_XINPUT;
        Self { requested, keep_alt_tab: true, ..Default::default() }
    }

    #[cfg(feature = "desktop")]
    pub fn select(&mut self, requested: bool, keep: bool) {
        let requested = requested && CAN_VERIFY_XINPUT;
        if requested != self.requested {
            self.failed = None;
            self.failed_port = None;
            self.incompatible = None;
            self.dirty = true;
        }
        self.dirty |= keep != self.keep_alt_tab;
        self.requested = requested;
        self.keep_alt_tab = keep;
    }
    pub fn proof(&mut self, port: &Path, firmware: Option<Firmware>) {
        let changed = match firmware {
            Some(fw) => self.proofs.insert(port.to_owned(), fw) != Some(fw),
            None => self.proofs.remove(port).is_some(),
        };
        if changed { self.refresh_proof(); }
    }

    fn refresh_proof(&mut self) {
        self.firmware = if self.proofs.len() == 1 { self.proofs.values().next().copied() } else { None };
        self.dirty = true;
        self.incompatible = None;
    }

    pub fn reconcile(&mut self, present: &BTreeSet<PathBuf>, replaced: &BTreeSet<PathBuf>, conflict: bool) {
        let missing = |port: &PathBuf| !present.contains(port) || replaced.contains(port);
        if self.failed_port.as_ref().is_some_and(missing) && self.returning.is_none() {
            self.failed = None;
            self.failed_port = None;
        }
        let count = self.proofs.len();
        self.proofs.retain(|p, _| !missing(p));
        if self.proofs.len() != count { self.refresh_proof(); }
        self.conflict = conflict;
    }

    pub fn finished(&mut self, port: &Path, result: &io::Result<()>) {
        // A descriptor switch invalidates the proof. Only a new passive
        // status reply can authorize another native session on this port.
        self.proofs.remove(port);
        self.firmware = None;
        self.confirmed = false;
        if let Err(e) = result {
            if self.incompatible.is_none() || self.returning.is_some() {
                self.failed = Some(e.to_string());
                self.failed_port = Some(port.to_owned());
            }
            eprintln!("K4 onboard: {e}");
        }
    }

    #[cfg(feature = "desktop")]
    pub fn indicator(&self) -> Option<Indicator> {
        if !CAN_VERIFY_XINPUT { return None; }
        if self.proofs.is_empty() && !self.reserved && self.failed.is_none()
            && self.incompatible.is_none() { return None; }
        let warning = if !self.requested || self.failed.is_some() || self.reserved { None }
            else if self.conflict { Some("K4 onboard mode requires a single connected analog keyboard.") }
            else { self.incompatible.map(|message| match message {
                "K4 onboard mode cannot average compound groups" =>
                    "K4 onboard mode cannot combine stick keys. Use software gamepad mode.",
                "K4 binding curve capacity exceeded" => "K4 HE: distinct action curves exceed firmware profile memory",
                "K4 onboard mode supports one key per trigger" |
                "K4 HE: multiple keys per direction require HJP2 firmware" |
                "K4 HE: button threshold requires HJP3 firmware" |
                "K4 HE: separate action curves require HJP4 firmware" => message,
                "K4 onboard mode requires one enabled gamepad" |
                "K4 onboard mode cannot map the mouse" |
                "K4 profile contains a key outside the physical layout" =>
                    "K4 HE onboard: profile requires one pad and K4 keys, no mouse",
                _ => "K4 HE onboard: controller off",
            }) };
        let status = if self.returning.is_some() { Some("K4 HE onboard: reconnecting") }
            else if !self.requested || self.failed.is_some() { None }
            else if warning.is_some() { warning }
            else if self.confirmed { Some("K4 HE onboard: active") }
            else { Some("K4 HE onboard: loading profile") };
        Some(Indicator { status, warning, firmware: self.firmware.filter(|_| self.requested) })
    }

    // Reject incompatible profiles before stopping the passive reader,
    // withdrawing uinput or requesting a USB descriptor change. Recheck
    // when the user edits the profile or a different device is attached.
    pub fn preflight(&mut self, profile: &GamepadProfile) -> Result<(), &'static str> {
        if !self.dirty && let Some(message) = self.incompatible { return Err(message); }
        let fw = self.firmware.ok_or("K4 status unavailable")?;
        self.dirty = false;
        self.incompatible = prepare(profile, fw, self.keep_alt_tab).err();
        self.incompatible.map_or(Ok(()), Err)
    }

    pub fn ready(&self, devices: &[(PathBuf, Device)]) -> bool {
        CAN_VERIFY_XINPUT
            && self.returning.is_none()
            && self.requested
            && self.failed.is_none()
            && !self.conflict
            && self.proofs.len() == 1
            && matches!(devices,[(key,Device::K4(_))] if self.proofs.contains_key(key))
    }
}

fn serial(path: &Path) -> Option<String> {
    let s = super::hid_host::attribute(path.join("serial")).ok()?;
    crate::descriptor::is_hjo_serial(&s).then(|| s.trim().to_owned())
}
// Do not hand over the lease without a proven native game-controller endpoint.
#[cfg(any(target_os = "macos", target_os = "android"))]
fn pad_attached(_: &Path) -> bool { false }

#[cfg(windows)]
fn pad_attached(path: &Path) -> bool { super::hid_host::xinput(path) }

#[cfg(target_os = "linux")]
fn pad_attached(path: &Path) -> bool {
    // An exposed vendor collection does not prove that the kernel accepted XInput.
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .any(|iface| {
            hidraw::hex(&iface.join("bInterfaceClass")) == Some(0xff)
                && hidraw::hex(&iface.join("bInterfaceSubClass")) == Some(0x5d)
                && hidraw::hex(&iface.join("bInterfaceProtocol")) == Some(1)
                && fs::read_dir(iface.join("input"))
                    .into_iter()
                    .flatten()
                    .flatten()
                    .any(|dev| {
                        fs::read_dir(dev.path())
                            .into_iter()
                            .flatten()
                            .flatten()
                            .any(|e| e.file_name().as_encoded_bytes().starts_with(b"event"))
                    })
        })
}
type Port = hidraw::KeychronTransport<fn() -> bool>;
fn never_cancel_io() -> bool {
    false
}
// Once XInput is confirmed, CM/sysfs enumeration must never occupy the
// lease/read loop. The slow worker reads only inventory and reports one
// terminal result. Dropping its sender wakes an idle worker immediately.
#[derive(Default)]
struct InventoryWatch {
    stop: Option<std::sync::mpsc::Sender<()>>,
    job: Option<JoinHandle<io::Result<()>>>,
}

impl InventoryWatch {
    fn start(
        &mut self,
        interval: Duration,
        mut check: impl FnMut() -> io::Result<bool> + Send + 'static,
    ) -> io::Result<()> {
        let (stop, signal) = std::sync::mpsc::channel();
        let job = thread::Builder::new().name("halljoy-k4-monitor".into()).spawn(move || {
            while matches!(signal.recv_timeout(interval), Err(std::sync::mpsc::RecvTimeoutError::Timeout)) {
                if !check()? { break; }
            }
            Ok(())
        })?;
        self.stop = Some(stop);
        self.job = Some(job);
        Ok(())
    }

    fn result(&mut self) -> Option<io::Result<()>> {
        if !self.job.as_ref()?.is_finished() { return None; }
        Some(self.job.take()?.join().unwrap_or_else(|_| Err(io::Error::other("K4 device monitor stopped"))))
    }

    fn cancel(&mut self) { self.stop.take(); }
}

impl Drop for InventoryWatch {
    fn drop(&mut self) {
        self.cancel();
        if let Some(job) = self.job.take() { let _ = job.join(); }
    }
}

struct Adapter {
    watch: InventoryWatch,
    port: Option<Port>,
    root: PathBuf,
    serial: String,
    start: Instant,
    epoch: u32,
    closing: bool,
    excluded: BTreeMap<PathBuf, Attachment>,
}
impl Transport for Adapter {
    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
    fn cancelled(&self) -> bool {
        !self.closing
            && (STOP.load(Relaxed) || PAUSE.load(Relaxed) || self.epoch != EPOCH.load(Relaxed))
    }
    fn flush_read_queue(&mut self) -> bool {
        self.port.as_mut().is_some_and(Transport::flush_read_queue)
    }
    fn exchange(&mut self, tx: &Packet) -> Option<Packet> {
        if self.cancelled() {
            return None;
        }
        self.port.as_mut()?.exchange(tx)
    }
    fn read(&mut self) -> Option<Packet> {
        if self.cancelled() {
            return None;
        }
        self.port.as_mut()?.read()
    }
}
impl Channel for Adapter {
    fn reconnect(&mut self, revision: u16) -> bool {
        self.port = None;
        let until = Instant::now() + Duration::from_millis(3500);
        while Instant::now() < until && !self.cancelled() {
            if let Ok(inventory) = hidraw::inventory() {
                let mut candidates = hidraw::K4Device::at_revision(&inventory, revision);
                if candidates.len() == 1 {
                    let d = candidates.remove(0);
                    if d.usb == self.root
                        && serial(&self.root).as_ref() == Some(&self.serial)
                        && let Ok(port) = d.open(never_cancel_io as fn() -> bool)
                        && serial(&self.root).as_ref() == Some(&self.serial)
                        && hidraw::hex(&self.root.join("bcdDevice")) == Some(revision)
                    {
                        self.port = Some(port);
                        return self.flush_read_queue();
                    }
                }
            }
            thread::sleep(Duration::from_millis(50));
        }
        false
    }
}
fn pad_frame(report: [u8; 20]) -> Option<Frame> {
    if report[..2] != [0, 20] {
        return None;
    }
    let bits = u16::from_le_bytes([report[2], report[3]]);
    let mut buttons = 0;
    for (i, bit) in [12, 13, 14, 15, 8, 9, 5, 4, 10, 6, 7, 0, 1, 2, 3]
        .into_iter()
        .enumerate()
    {
        if bits & (1u16 << bit) != 0 {
            buttons |= 1u64 << i
        }
    }
    Some(Frame {
        buttons,
        triggers: [report[4], report[5]],
        axes: std::array::from_fn(|i| i16::from_le_bytes([report[6 + i * 2], report[7 + i * 2]])),
    })
}
fn prepare(profile: &GamepadProfile, fw: Firmware, keep_alt_tab: bool) -> Result<Vec<u8>, &'static str> {
    let wire = profile.k4_profile(&route::K4_SLOTS, fw.flags, keep_alt_tab)?;
    fw.accepts(wire.len())?;
    Ok(wire)
}
fn compile(m: &mut Mixer, fw: Firmware) -> io::Result<Vec<u8>> {
    m.onboard.firmware = Some(fw);
    let result = prepare(&m.profile, fw, m.onboard.keep_alt_tab);
    m.onboard.incompatible = result.as_ref().err().copied();
    result.map_err(io::Error::other)
}
#[cfg(feature = "desktop")]
fn tick(m: &mut Mixer) -> io::Result<()> {
    if m.desktop.is_some() {
        m.apply_desktop_profile()?;
    }
    Ok(())
}

fn stream(
    source: Source,
    port: &mut Adapter,
    lease: &mut Lease,
    output: &Output,
    #[cfg(feature = "desktop")] observation: &mut diagnostics::Observation,
) -> io::Result<()> {
    if port.cancelled() {
        return Ok(());
    }
    let status = lease
        .status(port)
        .ok_or_else(|| io::Error::other("K4 status unavailable"))?;
    if status[3] != 0 || status[16] != 0 || status[17] & 2 == 0 {
        return Err(io::Error::other("K4 not in passive onboard-capable mode"));
    }
    let mut cache = Committed::default();
    let Some((wire, pads)) = with_mixer(output, |m| {
        // A toggle, pause or close can land while passive readers drain.
        // Check before withdrawing the software pad or changing the descriptor.
        if !m.onboard.requested || port.cancelled() { return Ok(None); }
        #[cfg(feature = "desktop")]
        tick(m)?;
        let wire = compile(m, lease.firmware())?;
        m.clear()?;
        let pads = std::mem::take(&mut m.pads);
        m.output_error = None;
        m.onboard.reserved = true;
        #[cfg(feature = "desktop")]
        if let Some(state) = &mut m.desktop { state.invalidate(); }
        m.onboard.dirty = false;
        Ok(Some((wire, pads)))
    })? else { return Ok(()) };
    drop(pads);
    lease.open(port, &mut cache, &wire).ok_or_else(|| {
        io::Error::other(format!(
            "K4 profile activation failed (status {})",
            lease.last_status()
        ))
    })?;
    let until = Instant::now() + Duration::from_millis(1500);
    while !pad_attached(&port.root) {
        if port.cancelled() {
            return Ok(());
        }
        if Instant::now() >= until || lease.keep_alive(port).is_none() {
            return Err(io::Error::other("The K4 XInput gamepad was not detected"));
        }
        thread::sleep(Duration::from_millis(25));
    }
    with_mixer(output, |m| {
        m.onboard.firmware = Some(lease.firmware());
        m.inputs.insert(port.root.clone(), None);
        #[cfg(feature = "desktop")]
        if let Some(state) = &mut m.desktop {
            state
                .layouts
                .insert(port.root.clone(), "Keychron K4 HE ANSI - Imported");
            state.input_notice = None;
        }
        Ok(())
    })?;
    let mut next_pad = Instant::now();
    let first_report_deadline = next_pad + Duration::from_secs(2);
    let root = port.root.clone();
    let excluded = std::mem::take(&mut port.excluded);
    let mut sleep = sleep_offset_ms();
    port.watch.start(Duration::from_secs(1), move || {
        if resumed(&mut sleep, sleep_offset_ms()) {
            return Ok(false);
        }
        if !pad_attached(&root) {
            return Err(io::Error::other("K4 native output disconnected"));
        }
        // A second analog keyboard needs the shared software mixer.
        let other = Device::discover(source, &mut BTreeMap::new())?.0
            .iter().any(|(key, device)| key != &root
                && !(matches!(device, Device::Vendor(d) if d.optional_logitech())
                    && excluded.get(key).is_some_and(|id| Attachment::at(key) == Some(*id))));
        Ok(!other)
    })?;
    let mut pad = Frame::default();
    let mut have_pad = false;
    while !port.cancelled() {
        let next = with_mixer(output, |m| {
            #[cfg(feature = "desktop")]
            tick(m)?;
            if m.onboard.dirty {
                m.onboard.dirty = false;
                return compile(m, lease.firmware()).map(Some);
            }
            Ok(None)
        })?;
        if let Some(wire) = next {
            lease
                .update(port, &mut cache, &wire)
                .ok_or_else(|| io::Error::other("K4 profile update refused"))?;
        }
        if let Some(result) = port.watch.result() { return result; }
        let raw = lease
            .depth(port)
            .ok_or_else(|| io::Error::other("K4 incomplete onboard depth frame"))?;
        let acquired = Instant::now();
        if acquired >= next_pad {
            let report = lease
                .pad(port)
                .ok_or_else(|| io::Error::other("K4 native report unavailable"))?;
            if let Some(frame) = pad_frame(report) {
                pad = frame;
                have_pad = true
            } else if have_pad || report != [0; 20] || Instant::now() >= first_report_deadline {
                return Err(io::Error::other("K4 native report not confirmed"));
            }
            next_pad = Instant::now() + Duration::from_millis(8);
        }
        let depths = route::map(&raw.map(|v| f32::from(v) / 65535.), &|_, v| v);
        if port.cancelled() {
            break;
        }
        let _accepted = with_mixer(output, |m| {
            if !port.cancelled() {
                #[cfg(feature = "desktop")]
                if !m.onboard.confirmed && have_pad && let Some(state) = &mut m.desktop { state.invalidate(); }
                m.onboard.confirmed = have_pad;
                m.onboard.pad = pad.clone();
                return m.acquired(&port.root, &depths, acquired);
            }
            Ok(None)
        })?;
        #[cfg(feature = "desktop")]
        if let Some(id) = _accepted { observation.sample(id, true); }
    }
    Ok(())
}

pub(super) fn drive(
    source: Source,
    device: hidraw::K4Device,
    output: &Output,
    epoch: u32,
    excluded: BTreeMap<PathBuf, Attachment>,
) -> io::Result<()> {
    if !CAN_VERIFY_XINPUT {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let root = device.usb.clone();
    let identity = serial(&root).ok_or_else(|| io::Error::other("K4 identity changed"))?;
    let mut port = Adapter {
        watch: InventoryWatch::default(),
        root,
        serial: identity,
        port: Some(device.open(never_cancel_io as fn() -> bool)?),
        start: Instant::now(),
        epoch,
        closing: false,
        excluded,
    };
    if serial(&port.root).as_ref() != Some(&port.serial) || !port.flush_read_queue() {
        return Err(io::Error::other("K4 identity or transport changed"));
    }
    let mut lease = Lease::default();
    #[cfg(feature = "desktop")]
    let mut observation = diagnostics::Observation::onboard(&port.root);
    #[cfg(feature = "desktop")]
    let _transport_scope = observation.monitor();
    let result = stream(
        source,
        &mut port,
        &mut lease,
        output,
        #[cfg(feature = "desktop")]
        &mut observation,
    );
    // Signal cancellation before restoring the USB descriptor. The guard
    // joins the monitor only after the lease has been released.
    port.watch.cancel();
    let cancelled = port.cancelled();
    port.closing = true;
    // A cancelled re-enumeration can leave the descriptor open without a handle.
    if lease.owns_lease() && port.port.is_none() {
        port.reconnect(0x1213);
    }
    let restored = lease.stop(&mut port, false);
    let pending = !restored && hidraw::hex(&port.root.join("bcdDevice")) == Some(0x1213);
    with_mixer(output, |m| {
        m.onboard.returning = pending.then(|| port.root.clone());
        m.onboard.reserved = pending;
        m.onboard.confirmed = false;
        m.onboard.pad = Frame::default();
        m.clear()
    })?;
    #[cfg(feature = "desktop")]
    observation.finish(cancelled, result.as_ref().err());
    if !restored {
        return Err(io::Error::other("K4 return to keyboard mode unconfirmed"));
    }
    if cancelled { Ok(()) } else { result }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(feature = "desktop")]
    fn imported_preference_does_not_authorize_an_unverifiable_usb_switch() {
        let mut mode = Mode::new(true);
        assert_eq!(mode.requested, cfg!(any(target_os = "linux", windows)));
        mode.select(false, true);
        mode.proof(Path::new("one"), Some(Firmware { flags: 2, capacity: 5044 }));
        mode.select(true, false);
        assert_eq!(mode.requested, cfg!(any(target_os = "linux", windows)));
        assert_eq!(mode.indicator().is_some(), cfg!(any(target_os = "linux", windows)));
        assert!(!mode.reserved);
    }

    #[test]
    fn passive_proof_prevents_usb_takeover_until_the_profile_fits() {
        let v1 = Firmware { flags: 2, capacity: 5044 };
        let v3 = Firmware { flags: 2, capacity: 5328 };
        let a = Path::new("one");
        let b = Path::new("two");
        let mut mode = Mode { requested: true, ..Default::default() };
        mode.proof(a, Some(v1));
        mode.proof(b, None);
        assert_eq!(mode.proofs.get(a), Some(&v1));
        let button = GamepadProfile::from_ini(b"[Input]\nButtonPressThreshold=900\n[Pad1_Buttons]\nA=4", None).unwrap();
        let plain = GamepadProfile::from_ini(b"[Pad1_Buttons]\nA=4", None).unwrap();
        assert_eq!(mode.preflight(&button), Err("K4 HE: button threshold requires HJP3 firmware"));
        assert!(!mode.reserved && mode.failed.is_none() && !mode.dirty);
        // No repeated encoding and no transport retry on an idle scan.
        assert!(mode.preflight(&plain).is_err());
        mode.dirty = true;
        assert!(mode.preflight(&plain).is_ok());
        assert!(mode.incompatible.is_none());
        mode.proof(a, Some(v3));
        assert!(mode.preflight(&button).is_ok());
        let multi = GamepadProfile::from_ini(b"[Main]\nVirtualGamepads=2", None).unwrap();
        mode.dirty = true;
        assert!(mode.preflight(&multi).is_err());
        assert_eq!(mode.firmware, Some(v3));
        mode.proof(a, None);
        assert!(mode.proofs.is_empty() && mode.incompatible.is_none());
    }

    #[test]
    fn inventory_never_holds_up_the_native_report_loop_and_exits_on_request() {
        use std::sync::mpsc::channel;
        let mut watch = InventoryWatch::default();
        let (ready, busy) = channel();
        let (resume, next) = channel();
        watch.start(Duration::ZERO, move || {
            ready.send(()).unwrap();
            next.recv_timeout(Duration::from_secs(5)).unwrap();
            Err(io::ErrorKind::NotConnected.into())
        }).unwrap();
        busy.recv_timeout(Duration::from_secs(5)).unwrap();
        // This would deadlock or time out if the poll joined a busy scan.
        for _ in 0..1000 { assert!(watch.result().is_none()); }
        resume.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        let result = loop {
            if let Some(result) = watch.result() { break result; }
            assert!(Instant::now() < until);
            thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotConnected);
        assert!(watch.result().is_none());
        watch.start(Duration::from_secs(10), || panic!("scan after close")).unwrap();
        watch.cancel();
        assert!(watch.job.take().unwrap().join().unwrap().is_ok());
    }

    #[test]
    fn only_a_fresh_single_port_can_own_the_native_gamepad() {
        let a = PathBuf::from("a");
        let b = PathBuf::from("b");
        let fw = Firmware { flags: 2, capacity: 5100 };
        let other = Firmware { flags: 2, capacity: 8400 };
        let mut mode = Mode { requested: true, ..Default::default() };
        mode.proof(&a, Some(fw));
        mode.proof(&b, Some(other));
        mode.reconcile(&[a.clone(), b.clone()].into(), &BTreeSet::new(), true);
        assert_eq!(mode.firmware, None);
        #[cfg(feature = "desktop")]
        if cfg!(any(target_os = "linux", windows)) {
            assert!(mode.indicator().unwrap().warning.is_some());
        } else {
            assert!(mode.indicator().is_none());
        }
        let present = [a.clone()].into();
        mode.reconcile(&present, &BTreeSet::new(), false);
        assert_eq!(mode.firmware, Some(fw));
        mode.finished(&a, &Err(io::Error::other("transport failed")));
        mode.proof(&a, Some(fw));
        mode.reconcile(&present, &BTreeSet::new(), false);
        assert!(mode.failed.is_some());
        mode.reconcile(&present, &[a.clone()].into(), false);
        assert!(mode.failed.is_none() && mode.proofs.is_empty());
        mode.proof(&a, Some(other));
        assert_eq!(mode.firmware, Some(other));
        mode.finished(&a, &Ok(()));
        assert!(mode.proofs.is_empty() && mode.firmware.is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn require_xinput_interface_and_event_on_that_interface() {
        let path = std::env::temp_dir().join(format!(
            "halljoy-pad-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        let iface = path.join("1-4:1.2");
        fs::create_dir(&iface).unwrap();
        let a = iface.join("bInterfaceClass");
        let b = iface.join("bInterfaceSubClass");
        let c = iface.join("bInterfaceProtocol");
        for (attr, v) in [(&a, "ff"), (&b, "5d"), (&c, "01")] {
            fs::File::create_new(attr)
                .and_then(|mut f| std::io::Write::write_all(&mut f, v.as_bytes()))
                .unwrap();
        }
        let wrong = path.join("1-4:1.3/input/input2/event1");
        fs::create_dir_all(&wrong).unwrap();
        assert!(!pad_attached(&path));
        fs::create_dir_all(iface.join("input/input3/event5")).unwrap();
        assert!(pad_attached(&path));
        fs::remove_file(b).unwrap();
        assert!(!pad_attached(&path));
        fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn native_report_preserves_signed_axes_and_all_buttons() {
        let mut p = [0; 20];
        assert!(pad_frame(p).is_none());
        p[..6].copy_from_slice(&[0, 20, 255, 255, 32, 211]);
        p[6..10].copy_from_slice(&[0, 128, 255, 127]);
        let f = pad_frame(p).unwrap();
        assert_eq!(f.buttons, 0x7fff);
        assert_eq!(f.axes, [i16::MIN, i16::MAX, 0, 0]);
        assert_eq!(f.triggers, [32, 211]);
        for (i, mask) in [
            4096u16, 8192, 16384, 32768, 256, 512, 32, 16, 1024, 64, 128, 1, 2, 4, 8,
        ]
        .into_iter()
        .enumerate()
        {
            p[2..4].copy_from_slice(&mask.to_le_bytes());
            assert_eq!(pad_frame(p).unwrap().buttons, 1 << i);
        }
    }
}
