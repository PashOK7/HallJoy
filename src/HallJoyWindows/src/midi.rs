//! WinMM endpoints. Preserve the exact UTF-16 name used by HallJoy 1.7.
//! WinMM has no create-source API. Selecting monitor mode never opens a port.
use super::{Destination, Endpoint, Status};
use halljoy_mapping::winmm_midi::{Output, devices};

pub(crate) const PREFERENCE: &str = "PortUtf16";
pub(crate) const VIRTUAL: &str = "";

fn id(name: &str) -> String {
    use std::fmt::Write;
    let mut output = String::with_capacity(name.len() * 4);
    for unit in name.encode_utf16() {
        let _ = write!(output, "{unit:04X}");
    }
    output
}

pub(super) use halljoy_mapping::gamepad_profile::valid_winmm_id as valid_id;

#[derive(Default)]
pub(super) struct Port {
    device: Option<Output>,
    missing: bool,
    failure: bool,
}

impl Port {
    pub(super) fn open(_: &Destination) -> Option<Self> {
        Some(Self::default())
    }
    pub(super) fn refresh(&mut self, target: &Destination) -> Option<Vec<Endpoint>> {
        let list = devices()
            .into_iter()
            .map(|label| Endpoint {
                id: id(&label),
                label,
                ambiguous: false,
            })
            .collect::<Vec<_>>();
        if let Destination::Named(selected) = target {
            let mut matches = list.iter().filter(|p| p.id == *selected);
            if let Some(port) = matches.next()
                && matches.next().is_none()
            {
                self.missing = false;
                if self.device.is_none() {
                    self.device = Output::connect(&port.label).ok();
                    self.failure = self.device.is_none();
                }
            } else {
                // Keep the handle alive until the output ledger has made
                // its last release attempts on this exact device.
                self.missing = true;
                self.failure = false;
            }
        }
        Some(list)
    }
    pub(super) fn status(&mut self, target: &Destination) -> Status {
        if !matches!(target, Destination::Named(_)) {
            Status::Monitor
        } else if self.missing {
            Status::Missing
        } else if self.device.is_some() {
            Status::Connected
        } else if self.failure {
            Status::Unavailable
        } else {
            Status::Missing
        }
    }
    pub(super) fn send(&mut self, msg: u32) -> bool {
        let sent = self.device.as_mut().is_some_and(|device| device.send(msg));
        // The driver can reject one write yet accept subsequent Note Off.
        if !sent { self.failure = true; }
        sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use halljoy_mapping::gamepad_profile::ProfileDocument;
    #[test]
    fn windows_port_round_trip_and_safe_monitor_fallback() {
        let mut doc = ProfileDocument::default();
        assert_eq!(Destination::load(&doc), Destination::Monitor);
        let original = Destination::Named(id("HallJoy — Порт 🎵"));
        original.save(&mut doc);
        assert_eq!(
            doc.get("Midi", "PortUtf16"),
            Some("00480061006C006C004A006F0079002020140020041F043E044004420020D83CDFB5")
        );
        assert_eq!(
            Destination::load(&ProfileDocument::parse(&doc.serialize()).unwrap()),
            original
        );
        for corrupt in ["004", "0000", "000D", "D800", "00xx", "monitor", "virtual"] {
            doc.set("Midi", PREFERENCE, corrupt);
            assert_eq!(Destination::load(&doc), Destination::Monitor);
        }
        Destination::Monitor.save(&mut doc);
        assert_eq!(doc.get("Midi", PREFERENCE), Some(""));
    }
}
