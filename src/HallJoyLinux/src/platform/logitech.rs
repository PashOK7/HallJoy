//! Verified evdev descriptors, usage-page scans and physical feedback.
//! HID++ learning and passive route policy are shared by all hosts.
use std::fs;
use halljoy_mapping::KEY_COUNT;
use evdev::{Device, EventSummary, MiscCode};
use std::{io, path::Path, time::Duration};

pub(super) fn event_devices(usb: &Path) -> io::Result<Vec<evdev::Device>> {
    event_devices_on(usb, |_| true)
}

// A USB port name and an event number can both be reused. Verify that
// the read-only fd still names this sysfs device after the open.
fn event_devices_on(
    usb: &Path,
    accepts: impl Fn(&Path) -> bool,
) -> io::Result<Vec<evdev::Device>> {
    use std::os::unix::fs::MetadataExt;
    let mut devices = Vec::new();
    for entry in fs::read_dir("/sys/class/input")?.filter_map(Result::ok) {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
        if !name.starts_with("event") { continue; }
        let Ok(path) = entry.path().canonicalize() else { continue };
        if !path.starts_with(usb) || !accepts(&path) { continue; }
        // Never require access to a consumer-control or gamepad sibling
        // just to open the keyboard. Recheck KEY_A on the verified fd below.
        if let Ok(mask) = fs::read_to_string(path.join("device/capabilities/key"))
            && let Some(bits) = mask.split_ascii_whitespace().last()
            && let Ok(low) = u64::from_str_radix(bits, 16)
            && low & (1 << evdev::KeyCode::KEY_A.0) == 0 { continue; }
        // An EV_KEY-only node cannot identify a physical HID usage. Do not
        // suppress the window fallback or grab it for bound-key filtering.
        if !fs::read_to_string(path.join("device/capabilities/msc")).ok()
            .and_then(|mask| u64::from_str_radix(mask.split_ascii_whitespace().last()?, 16).ok())
            .is_some_and(|mask| mask & (1 << MiscCode::MSC_SCAN.0) != 0) { continue; }
        let fd = fs::File::open(Path::new("/dev/input").join(name))?;
        let id = fd.metadata()?.rdev();
        let sys = format!("/sys/dev/char/{}:{}", libc::major(id), libc::minor(id));
        if fs::canonicalize(sys)? != path { return Err(io::ErrorKind::NotConnected.into()); }
        let device = evdev::Device::from_fd(fd.into())?;
        if device.supported_keys().is_some_and(|keys| keys.contains(evdev::KeyCode::KEY_A)) {
            devices.push(device);
        }
    }
    Ok(devices)
}

pub(super) struct DigitalScans {
    #[cfg(feature = "desktop")]
    physical: Option<std::sync::Arc<super::filter::Physical>>,
    device: evdev::Device,
    keys: std::collections::BTreeMap<evdev::KeyCode, (usize, bool)>,
    scan: Option<usize>,
}

impl DigitalScans {
    pub(super) fn open(usb: &Path) -> Vec<Self> {
        Self::checked(usb).unwrap_or_default()
    }

    fn checked(usb: &Path) -> io::Result<Vec<Self>> {
        event_devices(usb)?
            .into_iter()
            .map(|device| {
                device.set_nonblocking(true)?;
                Ok(Self {
                    #[cfg(feature = "desktop")]
                    physical: super::filter::Physical::for_device(&device).ok(),
                    device, keys: Default::default(), scan: None
                })
            })
            .collect()
    }

    pub(super) fn released(&self) -> io::Result<bool> {
        super::hid_host::has_keys_down(&self.device).map(|down| !down)
    }

    pub(super) fn collect(&mut self, down: &mut [bool; KEY_COUNT]) {
        let _ = self.collect_checked(down);
    }

    pub(super) fn collect_checked(&mut self, down: &mut [bool; KEY_COUNT]) -> io::Result<()> {
        use evdev::{EventSummary, MiscCode};
        match self.device.fetch_events() {
            Ok(events) => {
                for event in events {
                    match EventSummary::from(event) {
                        EventSummary::Misc(_, MiscCode::MSC_SCAN, scan) => {
                            self.scan = ((scan >> 16) == 7).then_some((scan & 0xff) as usize);
                        }
                        EventSummary::Key(_, code, value) => {
                            let scan = self.scan.take();
                            if let Some(hid) = scan {
                                self.keys.insert(code, (hid, value != 0));
                            } else if let Some((_, pressed)) = self.keys.get_mut(&code) {
                                *pressed = value != 0;
                            }
                        }
                        EventSummary::Synchronization(..) => self.scan = None,
                        _ => {}
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => {
                self.keys.clear();
                self.scan = None;
                return Err(error);
            }
        }
        #[cfg(feature = "desktop")]
        if self.physical.as_ref().is_some_and(|shared| shared.merge(down)) {
            self.keys.clear();
            self.scan = None;
            return Ok(());
        }
        for &(hid, pressed) in self.keys.values() {
            down[hid] |= pressed;
        }
        Ok(())
    }
}


pub(super) fn digital_keyboards(usb: &Path) -> io::Result<Vec<DigitalDevice>> {
    digital_keyboards_on(usb, |_| true)
}

pub(super) fn digital_keyboards_on(
    usb: &Path, accepts: impl Fn(Option<u16>) -> bool,
) -> io::Result<Vec<DigitalDevice>> {
    event_devices_on(usb, |path| {
        let Some(child) = path.strip_prefix(usb).ok().and_then(|p| p.iter().next()) else { return false; };
        accepts(super::hid_host::hex(&usb.join(child).join("bInterfaceNumber")))
    })?.into_iter().map(DigitalDevice::open).collect()
}

pub(super) struct DigitalDevice {
    device: Device,
    scan: Option<u16>,
    #[cfg(feature = "desktop")]
    filter: Option<std::sync::Arc<super::filter::Physical>>,
    #[cfg(feature = "desktop")]
    previous: [u64; 4],
}

impl DigitalDevice {
    fn open(device: Device) -> io::Result<Self> {
        device.set_nonblocking(true)?;
        #[cfg(feature = "desktop")]
        let filter = super::filter::Physical::for_device(&device).ok();
        Ok(Self {
            device, scan: None,
            #[cfg(feature = "desktop")]
            previous: filter.as_ref().and_then(|f| f.snapshot()).unwrap_or_default(),
            #[cfg(feature = "desktop")]
            filter,
        })
    }

    pub(super) fn press_seen(&mut self) -> bool {
        let input = &mut self.device;
        if let Ok(mut events) = input.fetch_events()
            && events.any(|e| matches!(e.destructure(), EventSummary::Key(_, _, 1)))
        {
            return true;
        }
        // A held key can predate our fd or be grabbed by the input filter.
        input.get_key_state().is_ok_and(|keys| keys.iter().next().is_some())
    }

    pub(super) fn drain(&mut self, now: Duration, emit: &mut dyn FnMut(u16, Duration)) -> io::Result<()> {
        // EVIOCGRAB suppresses events on the read-only fd. In that case the
        // physical filter is the only source, never the synthesized relay.
        #[cfg(feature = "desktop")]
        let shared = self.filter.as_ref().and_then(|f| f.snapshot());
        #[cfg(not(feature = "desktop"))]
        let shared: Option<[u64; 4]> = None;
        match self.device.fetch_events() {
            Ok(events) => for event in events {
                match event.destructure() {
                    EventSummary::Misc(_, MiscCode::MSC_SCAN, scan) => {
                        self.scan = (scan >> 16 == 7).then_some(scan as u16);
                    }
                    EventSummary::Key(_, _, value) => {
                        if let Some(hid) = self.scan.take()
                            && value == 1 && shared.is_none()
                            && let Ok(age) = event.timestamp().elapsed()
                            && let Some(tick) = now.checked_sub(age)
                        {
                            emit(hid, tick);
                        }
                    }
                    EventSummary::Synchronization(..) => self.scan = None,
                    _ => {}
                }
            },
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {}
            Err(err) => return Err(err),
        }
        #[cfg(feature = "desktop")]
        {
            let current = shared.unwrap_or_default();
            for (i, &word) in current.iter().enumerate() {
                let mut pressed = word & !self.previous[i];
                while pressed != 0 {
                    emit((i * 64 + pressed.trailing_zeros() as usize) as u16, now);
                    pressed &= pressed - 1;
                }
            }
            self.previous = current;
        }
        Ok(())
    }
}
