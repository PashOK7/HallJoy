//! Print an optional, device-specific udev example. No device opens, subprocesses,
//! configuration writes or privilege changes. This is separate from HID admission.
use super::{
    Device, Source,
    access::Access,
    hidraw::{self, Candidate, UsbInterface, hex},
};
use std::{
    collections::BTreeMap,
    fmt,
    io::{self, Write},
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Key(u16, u16, u8);

impl Key {
    fn parse(value: &str) -> Option<Self> {
        let mut fields = value.split(':');
        let mut next = |length| {
            let item = fields.next()?;
            if item.len() != length || !item.bytes().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            u16::from_str_radix(item, 16).ok()
        };
        let key = Self(next(4)?, next(4)?, u8::try_from(next(2)?).ok()?);
        (fields.next().is_none() && key.0 != 0 && key.1 != 0).then_some(key)
    }

    fn from_usb(item: &UsbInterface) -> Option<Self> {
        let (vid, pid) = item.id;
        let number = u8::try_from(item.number()?).ok()?;
        (vid != 0 && pid != 0).then_some(Self(vid, pid, number))
    }

    fn format_rule(self, revision: u16) -> String {
        let Self(vid, pid, number) = self;
        // USB interface attributes and device ID live on different parents.
        // Match only the nearest USB device identified by the usb_id builtin.
        // Only fixed-width hex fields enter this output, never product text.
        format!(
            "# HallJoy {self} revision {revision:04X}. Review before installing as 60-halljoy-{vid:04x}-{pid:04x}-{number:02x}.rules\n\
             # Grants read/write access to the active local user for every matching interface.\n\
             ACTION==\"add|change\", SUBSYSTEM==\"hidraw\", SUBSYSTEMS==\"usb\", ATTRS{{bInterfaceNumber}}==\"{number:02x}\", ATTRS{{bInterfaceClass}}==\"03\", ATTRS{{bInterfaceSubClass}}==\"00\", ATTRS{{bInterfaceProtocol}}==\"00\", IMPORT{{builtin}}=\"usb_id\", ENV{{.HALLJOY_IF_{number:02X}}}=\"1\"\n\
             ACTION==\"add|change\", SUBSYSTEM==\"hidraw\", ENV{{.HALLJOY_IF_{number:02X}}}==\"1\", ENV{{ID_USB_VENDOR_ID}}==\"{vid:04x}\", ENV{{ID_USB_MODEL_ID}}==\"{pid:04x}\", ENV{{ID_USB_REVISION}}==\"{revision:04x}\", ENV{{ID_USB_INTERFACE_NUM}}==\"{number:02x}\", TAG+=\"uaccess\"\n"
        )
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04X}:{:04X}:{:02X}", self.0, self.1, self.2)
    }
}

// A read-only or optional channel should not gain write access. In
// particular never grant an entire device just because one sibling is used.
fn writes(device: &Device, node: &Candidate) -> bool {
    match device {
        Device::K4(d) => &d.node == node,
        Device::RawTravel(d) => &d.node == node,
        Device::W669(d) => &d.node == node,
        Device::Madlions(d) => &d.node == node,
        Device::RongYuan { stream, polled, .. } => {
            stream.as_ref().is_some_and(|s| &s.control == node)
                || polled.as_ref().is_some_and(|p| &p.node == node)
        }
        Device::Vendor(d) => d.required_writer() == Some(node),
        Device::Passive(_) => false,
    }
}

// The normal parser checks collection structure and lengths. For an
// access example also reject *any* standard usage page, including inside
// a vendor application, and short/extended usage ranges from other pages.
fn dedicated_vendor(mut bytes: &[u8]) -> bool {
    if !crate::descriptor::reports(bytes).is_some_and(|r| r.only_vendor_reports()) {
        return false;
    }
    while let Some((&header, rest)) = bytes.split_first() {
        let length = [0, 1, 2, 4][usize::from(header & 3)];
        let Some(data) = rest.get(..length) else {
            return false;
        };
        match header & 0xfc {
            0x04 if !matches!(data, [_, 0xff] | [_, 0xff, 0, 0]) => return false,
            0x08 | 0x18 | 0x28 if length == 4 && data[3] != 0xff => return false,
            _ => {}
        }
        bytes = &rest[length..];
    }
    true
}

fn proposed(item: &UsbInterface, devices: &[(std::path::PathBuf, Device)]) -> Option<u16> {
    if !devices
        .iter()
        .any(|(path, device)| path == &item.usb && writes(device, &item.node))
        || !matches!(
            item.node.access(),
            Access::Denied | Access::Read | Access::Write
        )
        || hex(&item.interface.join("bInterfaceClass")) != Some(3)
        || hex(&item.interface.join("bInterfaceSubClass")) != Some(0)
        || hex(&item.interface.join("bInterfaceProtocol")) != Some(0)
        || !dedicated_vendor(item.descriptor()?)
    {
        return None;
    }
    hex(&item.usb.join("bcdDevice"))
}

pub(super) fn suggestions(items: &[UsbInterface]) -> BTreeMap<Key, u16> {
    let devices = Device::from_inventory(Source::Auto, items, &mut BTreeMap::new());
    let mut hints = BTreeMap::new();
    for item in items {
        let Some(key) = Key::from_usb(item) else {
            continue;
        };
        hints
            .entry(key)
            .and_modify(|old| *old = None)
            .or_insert_with(|| proposed(item, &devices));
    }
    hints
        .into_iter()
        .filter_map(|(key, revision)| Some((key, revision?)))
        .collect()
}

pub fn print_rule(value: &str) -> io::Result<()> {
    let key = Key::parse(value).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected VVVV:PPPP:II from --diagnose.",
        )
    })?;
    let list = hidraw::inventory()?;
    let revision = suggestions(&list).get(&key).copied().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "No unique restricted vendor interface for this selector. Check --diagnose.",
        )
    })?;
    io::stdout()
        .lock()
        .write_all(key.format_rule(revision).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_usb_key_never_admits_patterns_or_untrusted_fields() {
        let o = Key::parse("3434:0E40:0a").unwrap();
        assert_eq!(o, Key(0x3434, 0xe40, 10));
        assert_eq!(o.to_string(), "3434:0E40:0A");
        for bad in [
            "3434:0e40",
            "3434:0e40:0",
            "03434:0e40:00",
            "3434:0e40:00:11",
            "0000:0E40:01",
            "3434:0000:01",
            "3434:0e40:**",
            "3434:0e40:+1",
            "3434:0e40:01\nRUN+=\"unknown\"",
            "3434:é40:03",
        ] {
            assert_eq!(Key::parse(bad), None, "{bad}");
        }
        let text = o.format_rule(0x12ab);
        let lines: Vec<_> = text.lines().filter(|line| !line.starts_with('#')).collect();
        assert_eq!(lines.len(), 2);
        for line in &lines {
            assert!(line.contains("SUBSYSTEM==\"hidraw\""));
            assert!(line.contains(".HALLJOY_IF_0A"));
            assert!(!line.contains("MODE=") && !line.contains("RUN") && !line.contains("GROUP="));
        }
        assert!(lines[0].contains("bInterfaceNumber}==\"0a\""));
        assert!(lines[1].contains("ID_USB_REVISION}==\"12ab\""));
        assert!(lines[1].contains("ID_USB_MODEL_ID}==\"0e40\""));
        assert!(lines[1].ends_with("TAG+=\"uaccess\""));
    }

    #[test]
    fn vendor_rule_declines_mixed_nested_and_malformed_hid() {
        let d = crate::descriptor::HATOR_CONTROL;
        assert!(dedicated_vendor(d));
        let keyboard = [5, 1, 9, 6, 0xa1, 1, 0x75, 8, 0x95, 1, 0x81, 2, 0xc0];
        assert!(!dedicated_vendor(&keyboard));
        assert!(!dedicated_vendor(&[d, &keyboard].concat()));
        assert!(!dedicated_vendor(&[d, &[5, 7]].concat()));
        for tag in [0x0b, 0x1b, 0x2b] {
            assert!(!dedicated_vendor(
                &[&d[..7], &[tag, 1, 0, 1, 0], &d[7..]].concat()
            ));
        }
        for end in 0..d.len() {
            assert!(!dedicated_vendor(&d[..end]));
        }
    }
}
