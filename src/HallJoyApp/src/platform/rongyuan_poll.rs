use super::hid_host::{File, attribute, lock};
use std::{
    collections::BTreeMap,
    io,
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

use super::hidraw::{Candidate, UsbInterface, Feature, feature_report};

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
    attribute(usb.join("product")).is_ok_and(|product| {
        let product = product.to_ascii_lowercase();
        !product.contains("receiver") && !product.contains("dongle")
    })
}

pub struct PolledDevice {
    pub(super) node: Candidate,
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
            halljoy_mapping::vendor_hid::unique_candidate(&mut candidates,entry.usb.clone(),found);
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
        proof: &std::cell::Cell<halljoy_mapping::support_advisory::Proof>,
        stage: &mut impl FnMut(&'static str, &[(u16, u16)]) -> bool,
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
        lock(&file)?;
        let mut keyboard = Keyboard {
            proof,
            stage,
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

struct Keyboard<'a, C> {
    proof: &'a std::cell::Cell<halljoy_mapping::support_advisory::Proof>,
    stage: &'a mut super::StageLayout<'a>,
    file: File,
    started: Instant,
    cancelled: C,
}

impl<C: Fn() -> bool> Keyboard<'_, C> {
    fn cancelled(&self) -> bool {
        (self.cancelled)()
    }

    fn set(&self, mut report: Report) -> io::Result<()> {
        feature_report(
            &self.file,
            Feature::Set,
            &mut report,
        )
    }

    fn get(&self) -> io::Result<Report> {
        let mut reply = [0; 65];
        feature_report(
            &self.file,
            Feature::Get,
            &mut reply,
        )?;
        Ok(reply)
    }
}

impl<C: Fn() -> bool> shark::FeatureTransport for Keyboard<'_, C> {
    fn verified_board(&mut self, board: u32) {
        self.proof.set(halljoy_mapping::support_advisory::Proof::Shark(board));
    }

    fn stage_layout(&mut self, preset: &'static str, map: &[(u16, u16)]) -> bool {
        (self.stage)(preset, map)
    }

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

impl<C: Fn() -> bool> rongyuan_snapshot::FeatureTransport for Keyboard<'_, C> {
    fn verified_board(&mut self, board: u32) {
        self.proof.set(halljoy_mapping::support_advisory::Proof::Snapshot(board));
    }

    fn stage_layout(&mut self, preset: &'static str, map: &[(u16, u16)]) -> bool {
        (self.stage)(preset, map)
    }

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
