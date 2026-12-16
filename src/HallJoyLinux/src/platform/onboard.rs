//! Dedicated K4 onboard owner. The supervisor drains its passive worker before
//! changing the USB descriptor. Never hold the mixer while waiting for HID.
use super::*;
use halljoy_mapping::keychron_depth::{
    Packet, Transport,
    onboard::{Channel, Committed, Session as Lease},
};
use std::fs;
use std::path::Path;

#[derive(Default)]
pub(super) struct Mode {
    pub requested: bool,
    pub keep_alt_tab: bool,
    pub capable: Option<PathBuf>,
    pub reserved: bool,
    pub returning: Option<PathBuf>,
    pub dirty: bool,
    pub failed: Option<String>,
    pub pad: Frame,
}
impl Mode {
    #[cfg(feature = "desktop")]
    pub fn select(&mut self, requested: bool, keep: bool) {
        if requested != self.requested {
            self.failed = None
        }
        self.dirty |= keep != self.keep_alt_tab;
        self.requested = requested;
        self.keep_alt_tab = keep;
    }
    pub fn ready(&self, devices: &[(PathBuf, Device)]) -> bool {
        self.returning.is_none()
            && self.requested
            && self.failed.is_none()
            && matches!(devices,[(key,Device::K4(_))] if Some(key)==self.capable.as_ref())
    }
}

fn serial(path: &Path) -> Option<String> {
    let s = fs::read_to_string(path.join("serial")).ok()?;
    crate::descriptor::is_hjo_serial(&s).then(|| s.trim().to_owned())
}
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
struct Adapter {
    port: Option<Port>,
    root: PathBuf,
    serial: String,
    start: Instant,
    epoch: u32,
    closing: bool,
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
fn compile(m: &Mixer, caps: u8) -> io::Result<Vec<u8>> {
    m.profile
        .k4_profile(&route::K4_SLOTS, caps, m.onboard.keep_alt_tab)
        .map_err(io::Error::other)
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
    let wire = with_mixer(output, |m| {
        #[cfg(feature = "desktop")]
        tick(m)?;
        let wire = compile(m, status[17])?;
        m.clear()?;
        m.pads.clear();
        m.output_error = None;
        m.onboard.reserved = true;
        m.onboard.dirty = false;
        Ok(wire)
    })?;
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
            return Err(io::Error::other("Linux did not expose a K4 XInput gamepad"));
        }
        thread::sleep(Duration::from_millis(25));
    }
    with_mixer(output, |m| {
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
    let mut next_check = Instant::now() + Duration::from_secs(1);
    let mut sleep = sleep_offset_ms();
    let mut pad = Frame::default();
    let mut have_pad = false;
    while !port.cancelled() {
        let next = with_mixer(output, |m| {
            #[cfg(feature = "desktop")]
            tick(m)?;
            if m.onboard.dirty {
                m.onboard.dirty = false;
                return compile(m, lease.capabilities()).map(Some);
            }
            Ok(None)
        })?;
        if let Some(wire) = next {
            lease
                .update(port, &mut cache, &wire)
                .ok_or_else(|| io::Error::other("K4 profile update refused"))?;
        }
        if Instant::now() >= next_check {
            if resumed(&mut sleep, sleep_offset_ms()) {
                return Ok(());
            }
            if !pad_attached(&port.root) {
                return Err(io::Error::other("K4 native output disconnected"));
            }
            // Leave exclusive mode if another native source needs the shared mixer.
            if Device::discover(source, &mut BTreeMap::new())?
                .iter()
                .any(|(key, _)| key != &port.root)
            {
                return Ok(());
            }
            next_check = Instant::now() + Duration::from_secs(1);
        }
        let raw = lease
            .depth(port)
            .ok_or_else(|| io::Error::other("K4 incomplete onboard depth frame"))?;
        if Instant::now() >= next_pad {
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
        with_mixer(output, |m| {
            if !port.cancelled() {
                m.onboard.pad = pad.clone();
                m.update(&port.root, &depths)?;
            }
            Ok(())
        })?;
        #[cfg(feature = "desktop")]
        observation.sample();
    }
    Ok(())
}

pub(super) fn drive(
    source: Source,
    device: hidraw::K4Device,
    output: &Output,
    epoch: u32,
) -> io::Result<()> {
    let root = device.usb.clone();
    let identity = serial(&root).ok_or_else(|| io::Error::other("K4 identity changed"))?;
    let mut port = Adapter {
        root,
        serial: identity,
        port: Some(device.open(never_cancel_io as fn() -> bool)?),
        start: Instant::now(),
        epoch,
        closing: false,
    };
    if serial(&port.root).as_ref() != Some(&port.serial) || !port.flush_read_queue() {
        return Err(io::Error::other("K4 identity or transport changed"));
    }
    let mut lease = Lease::default();
    #[cfg(feature = "desktop")]
    let mut observation = diagnostics::Observation::onboard(&port.root);
    let result = stream(
        source,
        &mut port,
        &mut lease,
        output,
        #[cfg(feature = "desktop")]
        &mut observation,
    );
    let cancelled = port.cancelled();
    port.closing = true;
    // A cancelled re-enumeration can leave the descriptor open without a handle.
    if lease.owns_lease() && port.port.is_none() {
        port.reconnect(0x1213);
    }
    let restored = lease.stop(&mut port, false);
    with_mixer(output, |m| {
        let pending = !restored && hidraw::hex(&port.root.join("bcdDevice")) == Some(0x1213);
        m.onboard.returning = pending.then(|| port.root.clone());
        m.onboard.reserved = pending;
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
