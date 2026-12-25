//! Android exposes a device-wide file descriptor. Recover the exact active
//! configuration before selecting individual, non-boot HID interfaces.
//! All offsets and lengths below come from untrusted USB descriptors.
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Interface {
    pub number: u8,
    pub report_len: usize,
    pub input: Option<(u8, usize)>,
    pub output: Option<(u8, usize)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Device {
    pub id: (u16, u16),
    pub revision: u16,
    pub interfaces: Vec<Interface>,
    pub xinput: bool,
}

fn word(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn take<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let len = *rest.first()? as usize;
    if len < 2 {
        return None;
    }
    let (front, tail) = rest.split_at_checked(len)?;
    *rest = tail;
    Some(front)
}

fn parse_interface(header: &[u8], mut extra: &[u8]) -> Option<Interface> {
    if header.len() < 9 || header[3] != 0 || header[5..8] != [3, 0, 0] {
        return None;
    }
    let mut interface = Interface {
        number: header[2],
        ..Interface::default()
    };
    let mut declared = None;
    let mut count = 0usize;
    while !extra.is_empty() {
        let item = take(&mut extra)?;
        match item[1] {
            0x21 => {
                let descriptors = *item.get(5)? as usize;
                if descriptors == 0 || 6 + descriptors * 3 > item.len() {
                    return None;
                }
                for desc in item[6..6 + descriptors * 3].chunks_exact(3) {
                    if desc[0] == 0x22 {
                        let len = usize::from(word(desc, 1)?);
                        if !(1..=16_384).contains(&len) || declared.replace(len).is_some() {
                            return None;
                        }
                    }
                }
            }
            5 => {
                if item.len() < 7 || item[3] & 3 != 3 {
                    return None;
                }
                let ep = item[2];
                let size = usize::from(word(item, 4)? & 0x07ff);
                if ep & 0x70 != 0 || ep & 15 == 0 || !(1..=1024).contains(&size) {
                    return None;
                }
                let slot = if ep & 0x80 != 0 {
                    &mut interface.input
                } else {
                    &mut interface.output
                };
                if slot.replace((ep, size)).is_some() {
                    return None;
                }
                count += 1;
            }
            _ => {}
        }
    }
    if count != header[4] as usize {
        return None;
    }
    interface.report_len = declared?;
    Some(interface)
}

impl Device {
    pub fn from_raw(mut bytes: &[u8], configuration: u8, expected: (u16, u16)) -> Option<Self> {
        let header = take(&mut bytes)?;
        if header.len() < 18
            || header[1] != 1
            || configuration == 0
            || (word(header, 8)?, word(header, 10)?) != expected
        {
            return None;
        }
        let mut device = Self {
            id: expected,
            revision: word(header, 12)?,
            interfaces: vec![],
            xinput: false,
        };
        let mut found = false;
        for _ in 0..header[17] {
            if bytes.get(1) != Some(&2) {
                return None;
            }
            let size = word(bytes, 2)? as usize;
            let (mut this, tail) = bytes.split_at_checked(size)?;
            bytes = tail;
            let cfg = take(&mut this)?;
            if cfg.len() < 9 {
                return None;
            }
            if cfg[5] != configuration {
                continue;
            }
            if found {
                return None;
            }
            found = true;
            let mut numbers = BTreeSet::new();
            while !this.is_empty() {
                let field = take(&mut this)?;
                if field[1] != 4 {
                    continue;
                }
                let extra = this;
                while !this.is_empty() && this.get(1) != Some(&4) {
                    take(&mut this)?;
                }
                if field.len() < 9 || field[3] != 0 {
                    continue;
                }
                if !numbers.insert(field[2]) {
                    return None;
                }
                device.xinput |= field[2] == 0 && field[5..8] == [0xff, 0x5d, 1];
                if let Some(iface) = parse_interface(field, &extra[..extra.len() - this.len()]) {
                    device.interfaces.push(iface);
                }
            }
        }
        // Never take a direction that could address a different interface.
        let mut endpoints = BTreeSet::new();
        for iface in &device.interfaces {
            for (ep, _) in [iface.input, iface.output].into_iter().flatten() {
                if !endpoints.insert(ep) {
                    return None;
                }
            }
        }
        found.then_some(device)
    }
}

/// Hidraw-compatible reports reserve byte 0 for the report ID. Only
/// numbered reports carry that byte in the actual USB data stage.
pub fn wire(report: &[u8]) -> Option<(u8, usize)> {
    let id = *report.first()?;
    let skip = usize::from(id == 0);
    (report.len() > skip && report.len() - skip <= 16384).then_some((id, skip))
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: (u16, u16) = (0x3434, 0x0e40);
    fn raw(extra: &[u8]) -> Vec<u8> {
        let mut bytes = vec![
            18, 1, 0, 2, 0, 0, 0, 64, 0x34, 0x34, 0x40, 0x0e, 0x12, 0x12, 1, 2, 3, 1,
        ];
        bytes.extend([9, 2, 0, 0, 2, 2, 0, 0x80, 50]);
        bytes.extend(extra);
        bytes[20..22].copy_from_slice(&((9 + extra.len()) as u16).to_le_bytes());
        bytes
    }
    const HID: &[u8] = &[
        9, 4, 2, 0, 2, 3, 0, 0, 0, 9, 0x21, 0x11, 1, 0, 1, 0x22, 37, 0, 7, 5, 0x82, 3, 64, 0, 1, 7,
        5, 3, 3, 64, 0, 2,
    ];
    #[test]
    fn only_active_non_boot_interfaces() {
        let mut bytes = raw(&[
            &[9, 4, 0, 0, 1, 3, 1, 1, 0, 7, 5, 0x81, 3, 8, 0, 10][..],
            HID,
        ]
        .concat());
        let d = Device::from_raw(&bytes, 2, ID).unwrap();
        assert_eq!(d.id, ID);
        assert_eq!(d.revision, 0x1212);
        assert!(!d.xinput);
        assert_eq!(
            d.interfaces,
            [Interface {
                number: 2,
                report_len: 37,
                input: Some((0x82, 64)),
                output: Some((3, 64))
            }]
        );
        assert!(Device::from_raw(&bytes, 1, ID).is_none());
        assert!(Device::from_raw(&bytes, 2, (0, 0)).is_none());
        for len in 0..bytes.len() {
            assert!(Device::from_raw(&bytes[..len], 2, ID).is_none());
        }
        bytes[30] = 1;
        assert!(Device::from_raw(&bytes, 2, ID).is_some());
    }
    #[test]
    fn no_endpoint_or_report_length_guessing() {
        for (pos, b) in [
            (3, 1),
            (4, 1),
            (5, 0xff),
            (6, 1),
            (7, 1),
            (14, 2),
            (15, 0x23),
            (16, 0),
            (20, 0),
            (20, 0xf2),
            (21, 2),
            (22, 0),
            (27, 0x83),
        ] {
            let mut data = HID.to_vec();
            data[pos] = b;
            assert!(
                Device::from_raw(&raw(&data), 2, ID)
                    .unwrap()
                    .interfaces
                    .is_empty(),
                "{pos}"
            );
        }
        let mut extra = HID.to_vec();
        extra[2] = 3;
        assert!(Device::from_raw(&raw(&[HID, &extra].concat()), 2, ID).is_none());
        extra[20] = 0x84;
        extra[27] = 4;
        assert_eq!(
            Device::from_raw(&raw(&[HID, &extra].concat()), 2, ID)
                .unwrap()
                .interfaces
                .len(),
            2
        );
    }
    #[test]
    fn xinput_is_only_metadata_and_feature_only_interface_can_be_used() {
        let mut feature = HID[..18].to_vec();
        feature[4] = 0;
        let d = Device::from_raw(
            &raw(&[&[9, 4, 0, 0, 0, 255, 0x5d, 1, 0][..], &feature].concat()),
            2,
            ID,
        )
        .unwrap();
        assert!(d.xinput);
        assert_eq!(d.interfaces.len(), 1);
        assert_eq!(d.interfaces[0].input, None);
    }
    #[test]
    fn unknown_descriptor_or_malformed_entry_cannot_shift_offsets() {
        let mut bytes = raw(&[&[3, 0x99, 0][..], HID].concat());
        assert_eq!(Device::from_raw(&bytes, 2, ID).unwrap().interfaces.len(), 1);
        for bad in [0, 1, 250] {
            bytes[27] = bad;
            assert!(Device::from_raw(&bytes, 2, ID).is_none());
        }
    }
    #[test]
    fn payload_number_present_exactly_once() {
        assert_eq!(wire(&[]), None);
        assert_eq!(wire(&[0]), None);
        assert_eq!(wire(&[0, 4]), Some((0, 1)));
        assert_eq!(wire(&[5, 4]), Some((5, 0)));
    }
}
