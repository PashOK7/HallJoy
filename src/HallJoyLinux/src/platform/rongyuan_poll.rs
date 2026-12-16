use std::{
    collections::BTreeMap,
    fs::{self, File},
    io,
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use halljoy_mapping::{
    Depths,
    rongyuan::Report,
    vendor_hid::{rongyuan_snapshot, shark},
};

use crate::descriptor::reports;

use super::hidraw::{Candidate, UsbInterface, feature_report};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Protocols {
    shark: bool,
    snapshot: bool,
}

impl Protocols {
    fn detect(bytes: &[u8], id: (u16, u16), wired: bool) -> Option<Self> {
        let descriptor = reports(bytes)?;
        let shark = wired && shark::candidate(id) && descriptor.rongyuan_control(true);
        let snapshot = rongyuan_snapshot::candidate(id) && descriptor.rongyuan_control(false);
        (shark || snapshot).then_some(Self { shark, snapshot })
    }
}

fn wired_product(usb: &Path) -> bool {
    fs::read_to_string(usb.join("product")).is_ok_and(|product| {
        let product = product.to_ascii_lowercase();
        !product.contains("receiver") && !product.contains("dongle")
    })
}

pub struct PolledDevice {
    node: Candidate,
    id: (u16, u16),
    protocols: Protocols,
}

impl PolledDevice {
    pub fn name(&self) -> &'static str {
        match (self.protocols.shark, self.protocols.snapshot) {
            (true, false) => "ATTACK SHARK",
            (false, true) => "RongYuan Snapshot",
            _ => "RongYuan Snapshot / ATTACK SHARK",
        }
    }

    pub fn discover(inventory: &[UsbInterface]) -> BTreeMap<PathBuf, Self> {
        let mut candidates = BTreeMap::new();
        for entry in inventory {
            if !(shark::candidate(entry.id) || rongyuan_snapshot::candidate(entry.id)) {
                continue;
            }
            let Some(protocols) = entry
                .descriptor()
                .and_then(|bytes| Protocols::detect(bytes, entry.id, wired_product(&entry.usb)))
            else {
                continue;
            };
            let found = Self {
                node: entry.node.clone(),
                id: entry.id,
                protocols,
            };
            candidates
                .entry(entry.usb.clone())
                .and_modify(|previous| *previous = None)
                .or_insert(Some(found));
        }
        candidates
            .into_iter()
            .filter_map(|(usb, device)| Some((usb, device?)))
            .collect()
    }

    pub fn drive(
        self,
        usb: &Path,
        cancelled: impl Fn() -> bool,
        mut update: impl FnMut(&Depths) -> io::Result<()>,
    ) -> io::Result<bool> {
        if cancelled() {
            return Ok(true);
        }
        let wired = wired_product(usb);
        let file = self.node.open(self.id, true, |bytes| {
            Protocols::detect(bytes, self.id, wired) == Some(self.protocols)
        })?;
        if self.protocols.shark && !wired_product(usb) {
            return Ok(false);
        }
        // SAFETY: this locks the open control descriptor against HallJoy writers.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == -1 {
            return Err(io::Error::last_os_error());
        }
        let mut keyboard = Keyboard {
            file,
            started: Instant::now(),
            cancelled,
        };
        if self.protocols.shark && shark::drive(&mut keyboard, self.id, &mut update)? {
            return Ok(true);
        }
        if self.protocols.snapshot && !keyboard.cancelled() {
            return rongyuan_snapshot::drive(&mut keyboard, self.id, update);
        }
        Ok(keyboard.cancelled())
    }
}

struct Keyboard<C> {
    file: File,
    started: Instant,
    cancelled: C,
}

impl<C: Fn() -> bool> Keyboard<C> {
    fn cancelled(&self) -> bool {
        (self.cancelled)()
    }

    fn set(&self, mut report: Report) -> io::Result<()> {
        feature_report(
            &self.file,
            libc::_IOWR::<Report>(b'H' as u32, 6) as u32,
            &mut report,
        )
    }

    fn get(&self) -> io::Result<Report> {
        let mut reply = [0; 65];
        feature_report(
            &self.file,
            libc::_IOWR::<Report>(b'H' as u32, 7) as u32,
            &mut reply,
        )?;
        Ok(reply)
    }
}

impl<C: Fn() -> bool> shark::FeatureTransport for Keyboard<C> {
    fn exchange(&mut self, request: Report, delay: Duration) -> io::Result<Report> {
        let check = || {
            if self.cancelled() {
                Err(io::Error::from(io::ErrorKind::Interrupted))
            } else {
                Ok(())
            }
        };
        // The Windows transport allows time before SET and again before GET.
        thread::sleep(delay);
        check()?;
        self.set(request)?;
        thread::sleep(delay);
        check()?;
        self.get()
    }

    fn now(&self) -> Duration {
        self.started.elapsed()
    }

    fn cancelled(&self) -> bool {
        self.cancelled()
    }
}

impl<C: Fn() -> bool> rongyuan_snapshot::FeatureTransport for Keyboard<C> {
    fn set(&mut self, report: Report) -> io::Result<()> {
        Keyboard::set(self, report)
    }

    fn get(&mut self) -> io::Result<Report> {
        Keyboard::get(self)
    }

    fn now(&self) -> Duration {
        self.started.elapsed()
    }

    fn cancelled(&self) -> bool {
        self.cancelled()
    }

    fn wait(&self, duration: Duration) {
        thread::sleep(duration);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::descriptor::HATOR_CONTROL;

    #[test]
    fn shared_shape_does_not_admit_shark_through_snapshot_policy() {
        let legacy = Protocols::detect(HATOR_CONTROL, (0x3151, 0x5009), false).unwrap();
        assert!(legacy.snapshot && !legacy.shark);
        let mut alternate = HATOR_CONTROL.to_vec();
        alternate[1] = 0;
        let legacy = Protocols::detect(&alternate, (0x3151, 0x5009), true).unwrap();
        assert!(legacy.snapshot && !legacy.shark);
        assert!(Protocols::detect(HATOR_CONTROL, (0x1234, 0x5009), true).is_none());
        let overlap = [HATOR_CONTROL, HATOR_CONTROL].concat();
        assert!(Protocols::detect(&overlap, (0x3151, 0x5009), true).is_none());
    }
}
