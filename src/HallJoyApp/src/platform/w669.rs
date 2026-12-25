use super::hid_host::{File, attribute, lock};
use std::{
    collections::BTreeMap,
    io::{self, Write},
    path::PathBuf,
    time::Instant,
};

use halljoy_mapping::{
    Depths,
    w669::{self, Report, Transport},
};

use super::hidraw::{Candidate, UsbInterface, read_raw};
use crate::descriptor::{InputReport, reports};

// Never include USB paths, free-form firmware strings or key identities.
macro_rules! evidence {
    ($($arg:tt)*) => {
        #[cfg(feature = "desktop")]
        super::diagnostics::w669_event(format_args!($($arg)*));
    };
}

fn compatible(bytes: &[u8]) -> bool {
    reports(bytes).is_some_and(|reports| {
        reports.bidirectional(
            w669::COLLECTION,
            InputReport {
                id: w669::REPORT_ID,
                bytes: w669::REPORT_BYTES,
            },
        )
    })
}

pub struct W669Device {
    pub usb: PathBuf,
    pub(super) node: Candidate,
}

impl W669Device {
    pub fn discover(inventory: &[UsbInterface]) -> Vec<Self> {
        let mut devices = BTreeMap::new();
        for candidate in inventory {
            if candidate.id != w669::USB_ID || !candidate.descriptor().is_some_and(compatible) {
                continue;
            }
            halljoy_mapping::vendor_hid::unique_candidate(&mut devices,candidate.usb.clone(),candidate.node.clone());
        }
        devices
            .into_iter()
            .filter_map(|(usb, node)| {
                if node.is_none() { evidence!("stage=discover result=ambiguous_collection"); }
                Some(Self { usb, node: node? })
            })
            .collect()
    }

    pub fn drive(
        self,
        cancelled: impl Fn() -> bool,
        select_layout: impl FnMut(&'static str),
        update: impl FnMut(&Depths) -> io::Result<()>,
    ) -> io::Result<()> {
        if cancelled() {
            return Ok(());
        }
        let original=super::Attachment::at(&self.usb);
        let file = self.node.open(w669::USB_ID, true, compatible).inspect_err(|_e| {
            evidence!("stage=open result=failed kind={:?}", _e.kind());
        })?;
        lock(&file).inspect_err(|_e| {
            evidence!("stage=lock result=failed kind={:?}", _e.kind());
        })?;
        let name = attribute(self.usb.join("product")).unwrap_or_default();
        let mut transport = Keyboard {
            file,
            control: false,
            cancelled,
            stage: "identity",
        };
        let identity = |_source: &'static str, _id: Option<&str>| {
            evidence!("stage=identity source={_source} product={}", _id.unwrap_or("unknown"));
        };
        let verified = match w669::prove_observed(&mut transport, &name, identity) {
            Ok(verified) => verified,
            Err(error) if transport.cancelled() => return Err(error),
            Err(interrupt) => {
                evidence!("stage={} method=interrupt result=failed kind={:?}", transport.stage, interrupt.kind());
                // Match Windows' separate control-output attempt. Both proofs
                // are read-only and the selected mode is fixed after proof.
                transport.control = true;
                match w669::prove_observed(&mut transport, &name, identity) {
                    Ok(verified) => verified,
                    Err(control) => {
                        evidence!("stage={} method=control result=failed kind={:?}", transport.stage, control.kind());
                        let kind = if control.kind() == io::ErrorKind::Unsupported {
                            interrupt.kind()
                        } else if control.kind() == io::ErrorKind::InvalidData
                            || interrupt.kind() == io::ErrorKind::InvalidData
                        {
                            io::ErrorKind::InvalidData
                        } else {
                            control.kind()
                        };
                        return Err(io::Error::new(
                            kind,
                            format!("interrupt output: {interrupt}; control output: {control}"),
                        ));
                    }
                }
            }
        };
        let same=original.is_some() && super::Attachment::at(&self.usb)==original;
        let model = match verified.layout_product() {
            Some(w669::dharma::PRODUCT) => Some("K556RGB-M"),
            Some(id) if w669::fizz::preset(id).is_some() => Some("K617-HE"),
            _ => None,
        };
        if !same {
            evidence!("stage=attachment result=changed");
        } else if let Some(_model) = model {
            let (_floor, _max) = verified.travel_range();
            evidence!("stage=proof model={_model} map=physical channels={} floor={_floor} max={_max}", verified.physical_channels());
        }
        let mut first = true;
        let mut chord = false;
        let mut active = false;
        let mut released = false;
        let result = w669::activate_observed(&mut transport, verified, same, select_layout, update, |count| {
            if let Some(_model) = model.filter(|_| !chord || !released) {
                if first {
                    evidence!("stage=sample model={_model} result=first");
                    first = false;
                }
                if count >= 2 && !chord {
                    evidence!("stage=sample model={_model} result=multikey");
                    chord = true;
                }
                if count == 0 && active && !released {
                    evidence!("stage=sample model={_model} result=release");
                    released = true;
                }
                active = count > 0;
            }
        });
        if let Some(_model) = model {
            evidence!("stage=end model={_model} last={} sample={} result={:?}",
                transport.stage, !first, result.as_ref().err().map(io::Error::kind));
        }
        result
    }
}

struct Keyboard<C> {
    file: File,
    control: bool,
    cancelled: C,
    stage: &'static str,
}

impl<C: Fn() -> bool> Transport for Keyboard<C> {
    fn cancelled(&self) -> bool {
        (self.cancelled)()
    }

    fn send(&mut self, report: &Report) -> io::Result<()> {
        self.stage = match (report[1], report[6]) {
            (0x0d, _) => "identity",
            (0x18, _) => "assignments",
            (0x21, 4) => "range",
            (0x21, 2) => "subscribe",
            (0x21, 3) => "cleanup",
            _ => "other",
        };
        let result = self.write_report(report);
        if matches!(self.stage, "subscribe" | "cleanup") {
            evidence!("stage={} write_ok={} control={}", self.stage, result.is_ok(), self.control);
        }
        result
    }

    fn read_until(&mut self, deadline: Instant) -> io::Result<Option<Report>> {
        let mut report = [0; w669::REPORT_BYTES + 1];
        while let Some(size) = read_raw(&mut self.file, &mut report, deadline, &self.cancelled)? {
            if size == w669::REPORT_BYTES && report[0] == w669::REPORT_ID {
                return Ok(Some(report[..size].try_into().unwrap()));
            }
        }
        Ok(None)
    }
}

impl<C> Keyboard<C> {
    fn write_report(&mut self, report: &Report) -> io::Result<()> {
        let size = if self.control {
            let mut report = *report;
            super::hid_host::control_output(&self.file, &mut report)?
        } else {
            self.file.write(report)?
        };
        if size == report.len() {
            return Ok(());
        }
        Err(io::Error::new(
            io::ErrorKind::WriteZero,
            "short numbered HID report",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "linux")]
    use std::{
        os::{fd::OwnedFd, unix::net::UnixDatagram},
        time::Duration,
    };

    #[test]
    fn requires_a_single_bidirectional_numbered_collection() {
        let descriptor = [
            0x06, 0x1b, 0xff, 0x09, 0x91, 0xa1, 1, 0x85, 1, 0x75, 8, 0x95, 63, 0x81, 2, 0x91, 2,
            0xc0,
        ];
        assert!(compatible(&descriptor));
        assert!(!compatible(&[descriptor, descriptor].concat()));
        let mut wrong = descriptor;
        wrong[8] = 2;
        assert!(!compatible(&wrong));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn numbered_report_keeps_its_id_in_both_directions() -> io::Result<()> {
        let (host, peer) = UnixDatagram::pair()?;
        host.set_nonblocking(true)?;
        peer.set_read_timeout(Some(Duration::from_secs(2)))?;
        let mut keyboard = Keyboard {
            file: File::from(OwnedFd::from(host)),
            control: false,
            cancelled: || false,
            stage: "identity",
        };
        let mut command = [0; w669::REPORT_BYTES];
        command[..2].copy_from_slice(&[1, 0x0d]);
        keyboard.send(&command)?;
        let mut sent = [0; w669::REPORT_BYTES + 1];
        assert_eq!(peer.recv(&mut sent)?, command.len());
        assert_eq!(&sent[..command.len()], &command);
        peer.send(&[1; 63])?;
        peer.send(&[2; 64])?;
        peer.send(&[1; 65])?;
        peer.send(&command)?;
        assert_eq!(
            keyboard.read_until(Instant::now() + Duration::from_secs(1))?,
            Some(command)
        );
        Ok(())
    }
}
