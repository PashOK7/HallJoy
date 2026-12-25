//! Validate the HID collection and report framing before opening a session.

use crate::keychron_depth::PACKET_BYTES;

pub const VID: u16 = 0x3434;
pub const PID: u16 = 0x0e40;
pub const REVISION: u16 = 0x1212;

// Identical on all five pinned 379A:1809 stock images. HIDRAW exposes whole
// interfaces, so reject any extra collections or changes to report framing.
pub const HATOR_CONTROL: &[u8] = &[
    0x06, 0xff, 0xff, 0x09, 2, 0xa1, 1, 0x09, 2, 0x15, 0x80, 0x25, 0x7f, 0x95, 0x40, 0x75, 8, 0xb1,
    2, 0xc0,
];
pub const HATOR_TRAVEL: &[u8] = &[
    0x06, 0xff, 0xff, 0x09, 1, 0xa1, 1, 0x85, 5, 0x09, 1, 0x15, 0, 0x26, 0xff, 0, 0x75, 8, 0x95,
    31, 0x81, 2, 0xc0,
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Input,
    Output,
    Feature,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputReport {
    pub id: u8,
    pub bytes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Passive {
    Wooting(u16),
    A0,
    Razer,
    Tartarus,
}

#[derive(Clone, Copy)]
struct Shape {
    collection: usize,
    usage: u32,
    kind: Kind,
    id: u8,
    bits: usize,
    byte_values: usize,
    has_only_byte_values: bool,
}

impl Shape {
    fn report(self) -> InputReport {
        InputReport {
            id: self.id,
            bytes: self.bits.div_ceil(8) + usize::from(self.id != 0),
        }
    }
}

pub struct Reports(Vec<Shape>);

impl Reports {
    // A control-only M HUB pair is the only unnumbered 01:00 collection
    // for which HallJoy may request exclusive ownership. Reject unrelated
    // functions even when one report individually matches the vendor pair.
    pub fn dedicated_mhub_pair(&self) -> bool {
        let want=InputReport{id:0,bytes:64};
        self.bidirectional(0x0001_0000,want) && self.0.iter().all(|s|
            s.collection==self.0[0].collection && s.usage==0x0001_0000 &&
            (s.kind==Kind::Feature || s.id==0 && s.bits==512))
    }

    #[cfg(target_os = "linux")]
    pub fn only_vendor_reports(&self) -> bool {
        !self.0.is_empty() && self.0.iter().all(|s| s.usage >> 16 >= 0xff00 && s.bits > 0)
    }

    #[cfg(any(target_os = "android", test))]
    pub fn has_desktop_input(&self) -> bool {
        self.0.iter().any(|shape| matches!(shape.kind,Kind::Input)
            && matches!(shape.usage, 0x0001_0001 | 0x0001_0002 | 0x0001_0006 | 0x0001_0007))
    }

    // Metadata of a verified open, never a new admission rule. Wire sizes
    // include an ID byte only for a numbered report. An ID shared between
    // top-level collections has no single owner and is deliberately omitted.
    pub fn wire_reports(&self) -> impl Iterator<Item = (u32, usize, usize)> + '_ {
        self.0.iter().filter(|shape| self.unique(shape)).map(|shape| {
            let field = match shape.kind { Kind::Input => 0, Kind::Output => 1, Kind::Feature => 2 };
            (shape.usage, field, shape.report().bytes)
        })
    }

    pub fn has_input(&self, usage: u32, report: InputReport) -> bool {
        self.0.iter().any(|entry| entry.kind == Kind::Input && entry.usage == usage && entry.report() == report && self.unique(entry))
    }

    pub fn input_usage(&self, usage: u32) -> bool {
        self.0.iter().any(|entry| entry.kind == Kind::Input && entry.usage == usage)
    }

    pub fn bidirectional(&self, usage: u32, report: InputReport) -> bool {
        self.input_with_output(usage, report, |input| input == report)
            .is_some()
    }

    pub fn input_with_output(
        &self,
        usage: u32,
        report: InputReport,
        accepts: impl Fn(InputReport) -> bool,
    ) -> Option<InputReport> {
        self.match_io(usage, accepts, |output| output == report)
            .map(|(input, _)| input)
    }

    pub fn match_io(
        &self,
        usage: u32,
        accepts_input: impl Fn(InputReport) -> bool,
        accepts_output: impl Fn(InputReport) -> bool,
    ) -> Option<(InputReport, InputReport)> {
        self.match_io_collection(
            |collection| collection == usage,
            accepts_input,
            accepts_output,
        )
    }

    pub fn match_io_collection(
        &self,
        accepts_collection: impl Fn(u32) -> bool,
        accepts_input: impl Fn(InputReport) -> bool,
        accepts_output: impl Fn(InputReport) -> bool,
    ) -> Option<(InputReport, InputReport)> {
        self.match_io_reports(accepts_collection, accepts_input, accepts_output, None)
    }

    pub fn bidirectional_with_feature(
        &self,
        usage: u32,
        io: InputReport,
        feature: InputReport,
    ) -> bool {
        self.match_io_reports(
            |collection| collection == usage,
            |input| input == io,
            |output| output == io,
            Some(feature),
        )
        .is_some()
    }

    fn match_io_reports(
        &self,
        accepts_collection: impl Fn(u32) -> bool,
        accepts_input: impl Fn(InputReport) -> bool,
        accepts_output: impl Fn(InputReport) -> bool,
        required_feature: Option<InputReport>,
    ) -> Option<(InputReport, InputReport)> {
        let accepts_output = &accepts_output;
        let mut pairs = self
            .0
            .iter()
            .filter(|input| {
                accepts_collection(input.usage)
                    && input.kind == Kind::Input
                    && accepts_input(input.report())
                    && self.unique(input)
                    && required_feature.is_none_or(|feature| {
                        self.0.iter().any(|candidate| {
                            candidate.collection == input.collection
                                && candidate.kind == Kind::Feature
                                && candidate.report() == feature
                                && self.unique(candidate)
                        })
                    })
            })
            .flat_map(|input| {
                self.0
                    .iter()
                    .filter(move |output| {
                        output.collection == input.collection
                            && output.kind == Kind::Output
                            && accepts_output(output.report())
                            && self.unique(output)
                    })
                    .map(move |output| (input.report(), output.report()))
            });
        let pair = pairs.next()?;
        pairs.next().is_none().then_some(pair)
    }

    fn unique(&self, shape: &Shape) -> bool {
        !self.0.iter().any(|other| {
            other.kind == shape.kind && other.id == shape.id && other.collection != shape.collection
        })
    }

    pub fn rongyuan_control(&self, require_ffff: bool) -> bool {
        self.0.iter().any(|shape| {
            shape.kind == Kind::Feature
                && shape.id == 0
                && shape.bits == 512
                && (shape.usage == 0xffff_0002 || (!require_ffff && shape.usage == 0xff00_0002))
                && self.unique(shape)
        })
    }

    pub fn rongyuan_input(&self) -> Option<InputReport> {
        self.0
            .iter()
            .find(|shape| {
                shape.kind == Kind::Input
                    && shape.usage == 0xffff_0001
                    && shape.id == 5
                    && shape.report().bytes == 32
                    && self.unique(shape)
            })
            .map(|shape| shape.report())
    }

    pub fn jedel_input(&self) -> Option<InputReport> {
        self.0
            .iter()
            .filter(|shape| {
                shape.kind == Kind::Input
                    && shape.usage == 0xffff_0001
                    && (if shape.id == 0 { 4..=64 } else { 5..=65 }).contains(&shape.report().bytes)
                    && self.unique(shape)
            })
            .map(|shape| shape.report())
            .max_by_key(|report| report.bytes)
    }

    pub fn passive_input(
        &self,
        vendor: u16,
        product: u16,
        revision: u16,
    ) -> Vec<(Passive, InputReport)> {
        self.0
            .iter()
            .filter_map(|shape| {
                let page = (shape.usage >> 16) as u16;
                let report = shape.report();
                if shape.kind != Kind::Input || !self.unique(shape) {
                    return None;
                }
                if (2..=4096).contains(&shape.bits.div_ceil(8))
                    && crate::wooting::halljoy_wooting_protocol_v1(vendor, product, page)
                        != 0
                {
                    return Some((Passive::Wooting(page), report));
                }
                if (2..=4096).contains(&report.bytes)
                    && report.id != 0
                    && report.id == crate::razer::report_id(vendor, product)
                {
                    return Some((Passive::Razer, report));
                }
                if (vendor, product) == crate::razer::TARTARUS_USB
                    && report.id == crate::razer::TARTARUS_REPORT
                    && shape.byte_values >= 20
                    && shape.has_only_byte_values
                    && (21..=1024).contains(&report.bytes)
                {
                    return Some((Passive::Tartarus, report));
                }
                let paired=crate::nuphy::otiim_layout(vendor,product).is_none()||
                    self.bidirectional(0x0001_0000,report);
                crate::nuphy::passive_shape(vendor,product,revision,shape.usage,report.id,report.bytes,paired)
                .then_some((Passive::A0, report))
            })
            .collect()
    }
}

// Linux hidraw opens the entire HID interface. Track which top-level collection
// owns each report so a sibling application cannot widen the vendor admission.
pub fn reports(mut descriptor: &[u8]) -> Option<Reports> {
    let mut globals = Vec::new();
    let mut global = (0u32, 0usize, 0usize, 0u8);
    let mut depth = 0usize;
    let mut usage = None;
    let mut app = (0usize, 0u32);
    let mut shapes: Vec<Shape> = Vec::new();
    while let Some((&header, rest)) = descriptor.split_first() {
        if header == 0xfe {
            return None;
        }
        let length = [0, 1, 2, 4][usize::from(header & 3)];
        let mut data = [0; 4];
        data[..length].copy_from_slice(rest.get(..length)?);
        let value = u32::from_le_bytes(data);
        descriptor = &rest[length..];
        match header & 0xfc {
            0x04 => global.0 = value,
            0x74 => global.1 = value as usize,
            0x94 => global.2 = value as usize,
            0x84 => {
                global.3 = u8::try_from(value).ok()?;
                if global.3 == 0 {
                    return None;
                }
            }
            0xa4 => globals.push(global),
            0xb4 => global = globals.pop()?,
            0x08 => {
                let extended = if length == 4 {
                    value
                } else {
                    (global.0 << 16) | value
                };
                usage.get_or_insert(extended);
            }
            0xa0 => {
                if depth == 0 {
                    if value != 1 {
                        return None;
                    }
                    app = (app.0 + 1, usage.unwrap_or(global.0 << 16));
                }
                depth += 1;
            }
            0xc0 => depth = depth.checked_sub(1)?,
            tag @ (0x80 | 0x90 | 0xb0) if depth != 0 => {
                let kind = match tag {
                    0x80 => Kind::Input,
                    0x90 => Kind::Output,
                    _ => Kind::Feature,
                };
                let bits = global.1.checked_mul(global.2)?;
                let has_data = value & 1 == 0;
                let byte_values = if has_data && global.1 == 8 {
                    global.2
                } else {
                    0
                };
                let has_only_byte_values = !has_data || global.1 == 8;
                if let Some(shape) = shapes
                    .iter_mut()
                    .find(|s| s.collection == app.0 && s.kind == kind && s.id == global.3)
                {
                    shape.bits = shape.bits.checked_add(bits)?;
                    shape.byte_values = shape.byte_values.checked_add(byte_values)?;
                    shape.has_only_byte_values &= has_only_byte_values;
                } else {
                    shapes.push(Shape {
                        collection: app.0,
                        usage: app.1,
                        kind,
                        id: global.3,
                        bits,
                        byte_values,
                        has_only_byte_values,
                    });
                }
            }
            0x80 | 0x90 | 0xb0 => return None,
            _ => {}
        }
        if header & 0x0c == 0 {
            usage = None;
        }
    }
    if depth != 0 || !globals.is_empty() || shapes.iter().any(|s| s.report().bytes > 4096) {
        return None;
    }
    Some(Reports(shapes))
}

pub fn is_hjo_serial(serial: &str) -> bool {
    let serial = serial.trim_end_matches(['\r', '\n']);
    serial.len() > 4 && serial.ends_with("HJO1")
}

#[derive(Clone, Copy, Default)]
struct Global {
    page: u32,
    size: u32,
    count: u32,
}

// hidraw exposes an entire HID interface. Account for all report fields, and
// accept only a dedicated unnumbered 32-byte input/output vendor interface.
pub fn is_raw_collection(mut descriptor: &[u8]) -> bool {
    let mut global = Global::default();
    let mut globals = Vec::new();
    let mut usage = None;
    let mut depth = 0u32;
    let mut applications = 0;
    let mut bits = [0u32; 2];
    let packet_bits = PACKET_BYTES as u32 * 8;
    while let Some((&header, rest)) = descriptor.split_first() {
        if header == 0xfe {
            return false;
        }
        let length = [0, 1, 2, 4][usize::from(header & 3)];
        let Some(bytes) = rest.get(..length) else {
            return false;
        };
        let mut data = [0; 4];
        data[..length].copy_from_slice(bytes);
        let value = u32::from_le_bytes(data);
        descriptor = &rest[length..];
        match header & 0xfc {
            0x04 => global.page = value,
            0x74 => global.size = value,
            0x94 => global.count = value,
            0x84 => return false, // A report ID changes the wire framing.
            0xa4 => globals.push(global),
            0xb4 => match globals.pop() {
                Some(saved) => global = saved,
                None => return false,
            },
            0x08 => {
                usage = Some(if length == 4 {
                    value
                } else {
                    global.page << 16 | value
                });
            }
            0xa0 => {
                if depth == 0 {
                    if applications != 0 || value != 1 || usage != Some(0xff60_0061) {
                        return false;
                    }
                    applications += 1;
                }
                depth += 1;
            }
            0xc0 if depth > 0 => depth -= 1,
            0x80 | 0x90 if depth > 0 => {
                let index = usize::from(header & 0xfc == 0x90);
                let added = global.size.saturating_mul(global.count);
                bits[index] = bits[index].saturating_add(added);
                if bits[index] > packet_bits {
                    return false;
                }
            }
            0x80 | 0x90 | 0xc0 => return false,
            _ => {}
        }
        if header & 0x0c == 0 {
            usage = None;
        }
    }
    applications == 1 && depth == 0 && globals.is_empty() && bits == [packet_bits; 2]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusive_control_is_never_a_combined_input_device() {
        let ctrl=[5,1,9,0,0xa1,1,0x75,8,0x95,64,0x81,2,0x91,2,0xc0];
        assert!(reports(&ctrl).unwrap().dedicated_mhub_pair());
        for usage in [0,1,2,4,5,6,7]{
            let mut mixed=ctrl.to_vec();
            mixed.extend([5,1,9,usage,0xa1,1,0x85,2,0x75,8,0x95,8,0x81,2,0xc0]);
            assert!(!reports(&mixed).unwrap().dedicated_mhub_pair());
        }
        for n in [1,32,63,65,127] {
            let mut bad=ctrl;
            bad[9]=n;
            assert!(!reports(&bad).unwrap().dedicated_mhub_pair());
        }
    }

    #[test]
    fn usb_exclusive_lease_rejects_mixed_keyboard_and_pointer_input() {
        let vendor = [6, 0x60, 0xff, 9, 0x61, 0xa1, 1, 0x75, 8, 0x95, 32, 0x81, 2, 0xc0];
        assert!(!reports(&vendor).unwrap().has_desktop_input());
        for usage in [1, 2, 6, 7] {
            let input = [5, 1, 9, usage, 0xa1, 1, 0x85, 2, 0x75, 8, 0x95, 8, 0x81, 2, 0xc0];
            assert!(reports(&input).unwrap().has_desktop_input());
            let mut mixed = vendor.to_vec();
            mixed.extend(input);
            assert!(reports(&mixed).unwrap().has_desktop_input());
        }
    }

    #[test]
    fn generic_gamepad_declares_one_complete_input_report() {
        use crate::output_plan::hid::{DESCRIPTOR, REPORT_LEN};
        let shape = reports(DESCRIPTOR).unwrap();
        assert!(shape.has_input(0x0001_0005, InputReport { id: 0, bytes: REPORT_LEN }));
        assert!(!shape.input_usage(0x0001_0006));
    }

    #[test]
    fn crithit_input_only_uses_the_passive_a0_route() {
        let mut descriptor = [5, 1, 9, 0, 0xa1, 1, 0x15, 0, 0x26, 255, 0,
            0x19, 0, 0x29, 8, 0x95, 64, 0x75, 8, 0x81, 2, 0xc0];
        let parse = |d: &[u8]| reports(d).unwrap().passive_input(0x19f5, 0x9054, 0);
        assert_eq!(parse(&descriptor), [(Passive::A0, InputReport { id: 0, bytes: 64 })]);
        descriptor[16] = 15;
        assert!(parse(&descriptor).is_empty());
        descriptor[16] = 64;
        descriptor[3] = 6;
        assert!(parse(&descriptor).is_empty());
        assert_eq!(crate::nuphy::passive_layout(0x19f5, 0x9054),
                   Some("CritHit C-LAVA 81 PRO ANSI"));
    }

    #[test]
    fn otiim_requires_the_unnumbered_duplex_collection() {
        // ET-7452-UK 103, descriptor at 0xafb8.
        let descriptor = [
            5, 1, 9, 0, 0xa1, 1, 0x15, 0, 0x26, 255, 0, 0x19, 0, 0x29, 8, 0x95,
            64, 0x75, 8, 0x81, 2, 0x19, 1, 0x29, 8, 0x95, 64, 0x75, 8, 0x91, 2, 0xc0,
        ];
        for pid in [0xfb3a, 0xfb52] {
            let parse = |bytes: &[u8]| reports(bytes).unwrap().passive_input(0x19f5, pid, 0x103);
            assert_eq!(parse(&descriptor), [(Passive::A0, InputReport { id: 0, bytes: 64 })]);
            for offset in [3, 16, 26] {
                let mut wrong = descriptor;
                wrong[offset] = 63;
                assert!(parse(&wrong).is_empty());
            }
        }
        assert!(reports(&descriptor).unwrap().passive_input(0x19f5, 0xaf28, 0).is_empty());
    }

    #[test]
    fn steelseries_requires_its_feature_in_the_io_collection() {
        let io = InputReport { id: 0, bytes: 64 };
        let feature = InputReport { id: 0, bytes: 642 };
        let header = [0x06, 0xc0, 0xff, 0x09, 1, 0xa1, 1, 0x75, 8];
        let duplex = [0x95, 64, 0x81, 2, 0x91, 2];
        let extended = [0x96, 0x82, 2, 0xb1, 2, 0xc0];
        let joined = [header.as_slice(), &duplex, &extended].concat();
        assert!(
            reports(&joined)
                .unwrap()
                .bidirectional_with_feature(0xffc0_0001, io, feature)
        );
        let separate = [header.as_slice(), &duplex, &[0xc0], &header, &extended].concat();
        assert!(
            !reports(&separate)
                .unwrap()
                .bidirectional_with_feature(0xffc0_0001, io, feature)
        );
    }

    #[test]
    fn razer_admits_only_the_model_report_and_tartarus_has_twenty_byte_values() {
        let collection = |id, size, count, flags| {
            [
                0x06, 0x00, 0xff, 0x09, 1, 0xa1, 1, 0x85, id, 0x75, size, 0x95, count, 0x81, flags,
                0xc0,
            ]
        };
        let huntsman = collection(7, 8, 63, 2);
        let caps = reports(&huntsman).unwrap();
        assert_eq!(
            caps.passive_input(0x1532, 0x0282, 0),
            [(Passive::Razer, InputReport { id: 7, bytes: 64 })]
        );
        assert!(caps.passive_input(0x1532, 0x02a6, 0).is_empty());
        assert!(caps.passive_input(0x1531, 0x0282, 0).is_empty());
        let overlap = [huntsman, huntsman].concat();
        assert!(
            reports(&overlap)
                .unwrap()
                .passive_input(0x1532, 0x0282, 0)
                .is_empty()
        );

        let tartarus = collection(6, 8, 20, 2);
        let caps = reports(&tartarus).unwrap();
        assert_eq!(
            caps.passive_input(0x1532, 0x0244, 0),
            [(Passive::Tartarus, InputReport { id: 6, bytes: 21 })]
        );
        for malformed in [collection(6, 4, 40, 2), collection(6, 8, 20, 3)] {
            assert!(
                reports(&malformed)
                    .unwrap()
                    .passive_input(0x1532, 0x0244, 0)
                    .is_empty()
            );
        }
    }

    // Reconstructed from QMK's RawReport declaration, with no report ID.
    const RAW: &[u8] = &[
        0x06, 0x60, 0xff, 0x09, 0x61, 0xa1, 1, 0x09, 0x62, 0x15, 0, 0x26, 0xff, 0, 0x95, 32, 0x75,
        8, 0x81, 2, 0x09, 0x63, 0x15, 0, 0x26, 0xff, 0, 0x95, 32, 0x75, 8, 0x91, 2, 0xc0,
    ];

    #[test]
    fn recognizes_rongyuan_geometry_and_rejects_shared_report_ids() {
        assert!(reports(HATOR_CONTROL).unwrap().rongyuan_control(true));
        assert_eq!(
            reports(HATOR_TRAVEL).unwrap().rongyuan_input(),
            Some(InputReport { id: 5, bytes: 32 })
        );
        let mut other_page = HATOR_CONTROL.to_vec();
        other_page[1] = 0;
        assert!(reports(&other_page).unwrap().rongyuan_control(false));
        assert!(!reports(&other_page).unwrap().rongyuan_control(true));
        assert!(
            !reports(&[HATOR_CONTROL, HATOR_CONTROL].concat())
                .unwrap()
                .rongyuan_control(false)
        );
        assert_eq!(
            reports(&[HATOR_TRAVEL, HATOR_TRAVEL].concat())
                .unwrap()
                .rongyuan_input(),
            None
        );
        assert!(reports(&HATOR_TRAVEL[..HATOR_TRAVEL.len() - 1]).is_none());
    }

    #[test]
    fn wooting_uses_vendor_application_and_keeps_numbered_framing() {
        let payload: &[u8] = &[
            6, 0x53, 0xff, 9, 1, 0xa1, 1, 0x85, 7, 0x75, 8, 0x95, 32, 0x81, 2, 0xc0,
        ];
        let vendor = reports(payload).unwrap();
        assert_eq!(
            vendor.passive_input(0x31e3, 0x1340, 0),
            [(Passive::Wooting(0xff53), InputReport { id: 7, bytes: 33 })]
        );
        assert!(vendor.passive_input(0x03eb, 0xff01, 0).is_empty());
        assert!(
            reports(&[payload, payload].concat())
                .unwrap()
                .passive_input(0x31e3, 0x1340, 0)
                .is_empty()
        );
    }

    #[test]
    fn validates_collection_and_report_geometry() {
        assert!(is_raw_collection(RAW));
        assert!(is_hjo_serial("serialHJO1\n"));
        assert!(!is_hjo_serial("HJO1"));
        assert!(!is_hjo_serial("serialHJO1Z"));
        assert!(!is_raw_collection(&RAW[..RAW.len() - 1]));
        assert!(!is_raw_collection(&[RAW, RAW].concat()));
        assert!(!is_raw_collection(
            &[&RAW[..7], &[0x85, 1], &RAW[7..]].concat()
        ));
        for index in [1, 4, 15, 28] {
            let mut other = RAW.to_vec();
            other[index] ^= 1;
            assert!(!is_raw_collection(&other));
        }
        let mut equivalent = RAW.to_vec();
        equivalent[9] = 0x35; // A physical range is irrelevant to framing.
        assert!(is_raw_collection(&equivalent));
    }
}
