//! Passive A0 travel records and DrunkDeer's A1 profile reset.

#[path = "bloody.rs"]
pub mod bloody;

const VENDOR: u16 = 0x19f5;

#[cfg(feature = "portable-hid-catalog")]
#[path = "otiim.rs"]
pub mod otiim;
const MAX_REPORT_BYTES: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    NuPhy800,
    NuPhy1600,
    Air75He,
    DrunkDeer,
    Winmix106,
    CritHit,
    Bloody,
    Otiim { abnt2: bool },
}

impl Format {
    fn full_scale(self) -> u16 {
        match self {
            Self::NuPhy800 => 800,
            Self::NuPhy1600 => 1600,
            Self::Air75He => 330,
            Self::DrunkDeer => 400,
            Self::Winmix106 => 341,
            Self::CritHit | Self::Bloody => 1, // dynamic range, presence only for the legacy scale query
            Self::Otiim { .. } => 351, // nominal only, each A0 supplies its own stroke
        }
    }

    fn key(self, record: &[u8]) -> u16 {
        let hi = record[2];
        let lo = record[3];
        if self == Self::Winmix106 && !matches!(record[1], 0x10 | 0xf0) {
            return 0;
        }
        if self == Self::Bloody {
            return bloody::code(record);
        }
        if self == Self::CritHit {
            // DriverCrithit 1.0.0.5 key translator (file offset 0x278F0).
            return match (record[1], hi, lo) {
                (0x10, mask, _) if mask.is_power_of_two() => 0xe0 + mask.trailing_zeros() as u16,
                (0x10, 0, hid) => u16::from(hid),
                (0xf0, 0xff, _) => 0x409,
                _ => 0,
            };
        }
        if matches!(self, Self::Otiim { .. }) {
            // ET-7452-UK factory records at 0xb9f4. Fn is not a modifier.
            return match (record[1], hi, lo) {
                (0x10, 0, hid) if hid < 0xe0 => u16::from(hid),
                (0x10, mask, 0) if mask.is_power_of_two() => 0xe0 + mask.trailing_zeros() as u16,
                (0xf0, 0xff, 1) => 0x409,
                _ => 0,
            };
        }
        if self == Self::DrunkDeer {
            return match (record[1], hi, lo) {
                (16, modifier, _) if modifier.is_power_of_two() => {
                    0xe0 + modifier.trailing_zeros() as u16
                }
                (16, _, hid) => u16::from(hid),
                (240, 255, 1) => 0x409,
                (240, 255, 2) | (224, 0, _) => 0x403,
                _ => 0,
            };
        }
        match (hi, lo) {
            (0, hid) => u16::from(hid),
            (0xff, 5) => 0x409,
            (modifier, 0) if modifier.is_power_of_two() => 0xe0 + modifier.trailing_zeros() as u16,
            _ => 0,
        }
    }

    fn maps(self, code: u16) -> bool {
        if self == Self::Bloody {
            return bloody::maps(code);
        }
        if self == Self::CritHit {
            return matches!(code, 4..=0x31 | 0x33..=0x45 | 0x4a..=0x4c | 0x4e..=0x52 | 0xe0..=0xe6 | 0x409);
        }
        if let Self::Otiim { abnt2 } = self {
            return matches!(code, 4..=0x31 | 0x33..=0x52 | 0x65 | 0xe0..=0xe6 | 0x409)
                || (abnt2 && matches!(code, 0x64 | 0x87));
        }
        // Exactly the round-tripping byte-sized keys in Soup's HID Scancode table.
        matches!(code, 0x04..=0x64 | 0x68..=0x71 | 0x87 | 0x89 | 0x90..=0x91 | 0xe0..=0xe7 | 0x409)
            || (self == Self::DrunkDeer && code == 0x403)
    }
}

/// Only advertise a raw range if every travel record uses that divisor.
/// The legacy scale query also returns nominal values and presence markers.
#[cfg(feature = "portable-hid-catalog")]
pub fn fixed_travel_scale(vid: u16, pid: u16) -> Option<u16> {
    let protocol = format(vid, pid)?;
    match protocol {
        Format::Bloody | Format::CritHit | Format::Otiim { .. } | Format::Air75He => None,
        Format::NuPhy800 | Format::NuPhy1600 | Format::DrunkDeer | Format::Winmix106 =>
            Some(protocol.full_scale()),
    }
}

fn format(vid: u16, pid: u16) -> Option<Format> {
    match (vid, pid) {
        (VENDOR, 0xfb3a | 0xfb52) => Some(Format::Otiim { abnt2: pid == 0xfb52 }),
        bloody::USB => Some(Format::Bloody),
        (VENDOR, 0x9054) => Some(Format::CritHit),
        (VENDOR, 0x6120) => Some(Format::Air75He),
        (VENDOR, 0xfee0) => Some(Format::NuPhy1600),
        (VENDOR, 0x6131) => Some(Format::Winmix106),
        // Keep the deployed A0 compatibility scale for the reviewed NuPhy
        // USB IDs. A valid travel packet is still required by the HID route.
        (
            VENDOR,
            0xfe70 | 0xfe71 | 0x6112 | 0x6113 | 0x6130 | 0x6132 | 0x6135 | 0xa011 | 0x6139,
        ) => Some(Format::NuPhy800),
        (VENDOR, 0xfb3e | 0xfb5e | 0xfb5c | 0xfb63 | 0xfb50 | 0xfb42 | 0xfb7b) => {
            Some(Format::DrunkDeer)
        }
        _ => None,
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Delta {
    code: u16,
    milli: u16,
}

#[derive(Default)]
struct RawDelta {
    code: u16,
    travel: u16,
    maximum: u16,
}

impl RawDelta {
    fn depth(&self) -> f32 {
        f32::from(self.travel) / f32::from(self.maximum)
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Disposition {
    Ignore = 0,
    Invalid = 1,
    Travel = 2,
    Reset = 3,
}

fn decode(format: Format, report: &[u8], delta: &mut Delta) -> Disposition {
    let mut raw = RawDelta::default();
    let result = decode_raw(format, report, &mut raw);
    if result == Disposition::Travel {
        let maximum = u32::from(raw.maximum);
        *delta = Delta {
            code: raw.code,
            milli: ((u32::from(raw.travel) * 1000 + maximum / 2) / maximum) as u16,
        };
    }
    result
}

fn decode_raw(format: Format, report: &[u8], delta: &mut RawDelta) -> Disposition {
    if matches!(format, Format::Bloody | Format::Otiim { .. })
        && !matches!((report.len(), report.first()), (64, Some(0xa0)) | (65, Some(0)))
    {
        return if matches!(report.first(), Some(0xa0 | 0)) {
            Disposition::Invalid
        } else {
            Disposition::Ignore
        };
    }
    // Windows prepends report ID 0 to a collection with unnumbered reports.
    let report = report.strip_prefix(&[0]).unwrap_or(report);
    let Some(&command) = report.first() else {
        return Disposition::Ignore;
    };
    if format == Format::DrunkDeer && command == 0xa1 {
        return Disposition::Reset;
    }
    if command != 0xa0 {
        return Disposition::Ignore;
    }
    if format == Format::Winmix106 && report.len() != 64 {
        return Disposition::Invalid;
    }
    if format == Format::DrunkDeer && report.get(1).is_some_and(|t| !matches!(t, 16 | 240 | 224)) {
        // The vendor's trigger-table reply also starts with A0.
        return Disposition::Ignore;
    }
    if report.len() < 8 {
        return Disposition::Invalid;
    }

    let nominal = format.full_scale();
    let (travel, maximum) = match format {
        Format::Otiim { .. } => {
            // K729RGB-M firmware 103, 0x479e..0x48a4. The board already
            // snaps both ends. Neither the old field nor ADC is travel.
            let stroke = u16::from_be_bytes([report[14], report[15]]);
            let position = u16::from_be_bytes([report[6], report[7]]);
            if !(1..=0x1ff).contains(&stroke) || position > stroke {
                return Disposition::Invalid;
            }
            (position, stroke)
        }
        Format::CritHit | Format::Bloody => {
            // CritHit 0x2E0CF and Bloody 1.0.1.2 RVA 0x3897F divide calibrated
            // travel by stroke minus five. Do not quantize to 40 UI steps.
            let Some(stroke) = report.get(14..16) else { return Disposition::Invalid };
            let stroke = u16::from_be_bytes([stroke[0], stroke[1]]);
            if stroke <= 5 || stroke == u16::MAX {
                return Disposition::Invalid;
            }
            let maximum = stroke - 5;
            let position = u16::from_be_bytes([report[6], report[7]]);
            if position == u16::MAX {
                return Disposition::Invalid;
            }
            (position.min(maximum), maximum)
        }
        Format::Air75He => {
            // The calibrated field reaches zero on release. The older field
            // can still contain a positive value. The packet supplies its
            // calibrated full travel in the same units as the new field.
            let maximum = report.get(14..16)
                .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                .filter(|&value| value != 0)
                .unwrap_or(nominal);
            (u16::from_be_bytes([report[6], report[7]]).min(maximum), maximum)
        }
        Format::DrunkDeer | Format::Winmix106 => {
            (u16::from_be_bytes([report[6], report[7]]).min(nominal), nominal)
        }
        Format::NuPhy800 | Format::NuPhy1600 => {
            let raw = u16::from_be_bytes([report[4], report[5]]);
            if raw > nominal {
                return Disposition::Invalid;
            }
            (raw, nominal)
        }
    };
    let code = format.key(report);
    if !format.maps(code) {
        return Disposition::Ignore;
    }
    *delta = RawDelta { code, travel, maximum };
    Disposition::Travel
}

#[cfg(feature = "portable-hid-catalog")]
pub fn otiim_layout(vid: u16, pid: u16) -> Option<&'static str> {
    match format(vid, pid)? {
        Format::Otiim { abnt2: true } => Some("Redragon Otiim Magnetic K729RGB-M ABNT2"),
        Format::Otiim { abnt2: false } => Some("Redragon Otiim Magnetic K729RGB-M ANSI"),
        _ => None,
    }
}

/// Only the alternate wired identities can have a conflicting controller
/// interface. Its presence alone does not prove analog travel is missing.
#[cfg(feature = "portable-hid-catalog")]
pub fn gamepad_model(vid: u16, pid: u16) -> Option<(&'static str, bool)> {
    match (vid, pid) {
        (VENDOR, 0x6113) => Some(("NuPhy Halo65 HE", false)),
        (VENDOR, 0x6135) => Some(("NuPhy BH65", false)),
        (VENDOR, 0xfe71) => Some(("NuPhy Field75 HE", false)),
        (VENDOR, 0x6139) => Some(("NuPhy WH80", true)),
        _ => None,
    }
}

#[cfg(feature = "portable-hid-catalog")]
pub fn missing_travel(has_source: bool, saw_travel: bool, pressed_while_waiting: bool) -> bool {
    !saw_travel && (!has_source || pressed_while_waiting)
}

#[test]
#[cfg(feature = "portable-hid-catalog")]
fn gamepad_warning_requires_alternate_identity_and_missing_travel() {
    for pid in [0x6113, 0x6135, 0xfe71, 0x6139] {
        assert_eq!(gamepad_model(VENDOR, pid).unwrap().1, pid == 0x6139);
        assert!(gamepad_model(0x0001, pid).is_none());
        assert!(format(VENDOR, pid).is_some());
    }
    for pid in [0x6120, 0x6112, 0xfe70, 0xfb3a, 0x9054] {
        assert!(gamepad_model(VENDOR, pid).is_none());
    }
    assert!(missing_travel(false, false, false));
    assert!(!missing_travel(true, false, false));
    assert!(missing_travel(true, false, true));
    assert!(!missing_travel(true, true, true));
}

#[cfg(feature = "portable-hid-catalog")]
pub fn passive_layout(vid: u16, pid: u16) -> Option<&'static str> {
    match format(vid, pid)? {
        _ if (vid, pid) == (0x19f5, 0xfb3e) => Some("DrunkDeer A75 ANSI"),
        Format::Bloody => Some(bloody::PRESET),
        Format::CritHit => Some("CritHit C-LAVA 81 PRO ANSI"),
        _ => otiim_layout(vid, pid),
    }
}

#[cfg(feature = "portable-hid-catalog")]
pub enum PassiveSample {
    Travel { code: u16, depth: f32 },
    Reset,
}

#[cfg(feature = "portable-hid-catalog")]
pub fn passive_collection(
    vid: u16,
    pid: u16,
    revision: u16,
    usage: u32,
    report_bytes: usize,
) -> bool {
    if (vid, pid) == bloody::USB {
        return report_bytes.checked_sub(1).is_some_and(|size| bloody::collection(usage, size));
    }
    usage == 0x0001_0000
        && format(vid, pid).is_some()
        && if otiim_layout(vid, pid).is_some() {
            report_bytes == 65
        } else if pid == 0x9054 {
            (17..=MAX_REPORT_BYTES).contains(&report_bytes)
        } else if pid == 0x6131 {
            revision == 0x0106 && report_bytes == 65
        } else {
            report_bytes >= 8
        }
}

#[cfg(feature = "portable-hid-catalog")]
pub fn passive_interface(vid:u16,pid:u16,number:Option<u16>)->bool{
    passive_layout(vid,pid).is_none()||number==Some(1)
}

#[cfg(feature = "portable-hid-catalog")]
pub fn passive_shape(vid:u16,pid:u16,revision:u16,usage:u32,report_id:u8,bytes:usize,paired:bool)->bool{
    if matches!((vid, pid), (VENDOR, 0x9054) | bloody::USB) && report_id != 0 { return false; }
    if otiim_layout(vid,pid).is_some() && (report_id!=0||!paired){return false;}
    passive_collection(vid,pid,revision,usage,bytes.saturating_add(usize::from(report_id==0)))
}

#[cfg(feature = "portable-hid-catalog")]
pub fn apply_passive(vid:u16,pid:u16,bytes:&[u8],current:&mut crate::Depths)->bool{
    match passive_input(vid,pid,bytes){
        Some(PassiveSample::Travel{code,depth})=>current[usize::from(code)]=depth,
        Some(PassiveSample::Reset)=>current.fill(0.0),
        None=>return false,
    }
    true
}

#[cfg(feature = "portable-hid-catalog")]
#[path="qualification/a0.rs"]
pub(crate) mod fixture;

#[cfg(feature = "portable-hid-catalog")]
pub fn passive_input(vid: u16, pid: u16, bytes: &[u8]) -> Option<PassiveSample> {
    let format = format(vid, pid)?;
    let mut delta = RawDelta::default();
    match decode_raw(format, bytes, &mut delta) {
        Disposition::Travel => Some(PassiveSample::Travel {
            code: delta.code,
            depth: delta.depth(),
        }),
        Disposition::Reset => Some(PassiveSample::Reset),
        _ => None,
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_nuphy_scale_v1(vid: u16, pid: u16) -> u16 {
    format(vid, pid).map_or(0, Format::full_scale)
}

/// # Safety
/// Output must be writable for at least capacity u16 values.
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_nuphy_codes_v1(
    vid: u16,
    pid: u16,
    output: *mut u16,
    capacity: u32,
) -> u32 {
    let Some(format) = format(vid, pid) else {
        return 0;
    };
    let count = (1..=0x409).filter(|&code| format.maps(code)).count() as u32;
    if output.is_null() || capacity < count {
        return 0;
    }
    for (i, code) in (1..=0x409).filter(|&code| format.maps(code)).enumerate() {
        // SAFETY: the caller provides sufficient storage for all mapped codes.
        unsafe { output.add(i).write(code) };
    }
    count
}

/// # Safety
/// Report must be readable for size bytes. Output must point to a writable
/// initialized Delta disjoint from the report bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_nuphy_decode_v1(
    vid: u16,
    pid: u16,
    report: *const u8,
    size: u32,
    output: *mut Delta,
) -> u8 {
    let Some(format) = format(vid, pid) else {
        return Disposition::Invalid as u8;
    };
    if report.is_null() || output.is_null() || size as usize > MAX_REPORT_BYTES {
        return Disposition::Invalid as u8;
    }
    // SAFETY: the caller supplies the input and output buffers.
    unsafe {
        decode(
            format,
            core::slice::from_raw_parts(report, size as usize),
            &mut *output,
        ) as u8
    }
}

#[repr(C)]
struct DepthDelta {
    code: u16,
    depth: f32,
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_nuphy_decode_depth_v2(
    vid: u16, pid: u16, report: *const u8, size: u32, output: *mut DepthDelta,
) -> u8 {
    let Some(format) = format(vid, pid) else { return Disposition::Ignore as u8; };
    if report.is_null() || output.is_null() || size as usize > MAX_REPORT_BYTES {
        return Disposition::Invalid as u8;
    }
    let bytes = unsafe { core::slice::from_raw_parts(report, size as usize) };
    let mut delta = RawDelta::default();
    let result = decode_raw(format, bytes, &mut delta);
    if result == Disposition::Travel {
        unsafe { output.write(DepthDelta { code: delta.code, depth: delta.depth() }) };
    }
    result as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crithit_uses_dynamic_stroke_without_legacy_disconnect() {
        let model = format(VENDOR, 0x9054).unwrap();
        assert!(format(0x1234, 0x9054).is_none());
        let mut keys = [0; 81];
        assert_eq!(unsafe { halljoy_nuphy_codes_v1(VENDOR, 0x9054, keys.as_mut_ptr(), 81) }, 81);
        let mut out = RawDelta::default();
        let mut r = [0u8; 65];
        r[1] = 0xa0;
        r[5..7].fill(0xff);
        r[15..17].copy_from_slice(&365u16.to_be_bytes());
        for key in keys {
            r[2..5].copy_from_slice(&match key {
                0x409 => [0xf0, 0xff, 1],
                0xe0..=0xe6 => [0x10, 1 << (key - 0xe0), 0],
                _ => [0x10, 0, key as u8],
            });
            for pos in [1u16, 179, 180, 359, 360, 365, 0] {
                r[7..9].copy_from_slice(&pos.to_be_bytes());
                for wire in [&r[..], &r[1..]] {
                    assert_eq!(decode_raw(model, wire, &mut out), Disposition::Travel);
                    assert_eq!((out.code, out.depth()), (key, f32::from(pos.min(360)) / 360.0));
                }
            }
        }
        assert_eq!(decode_raw(model, &r[..16], &mut out), Disposition::Invalid);
        for bad in [0u16, 5, 65535] {
            r[15..17].copy_from_slice(&bad.to_be_bytes());
            assert_eq!(decode_raw(model, &r, &mut out), Disposition::Invalid);
        }
    }

    #[test]
    fn otiim_wire_precision_and_factory_keys() {
        for (pid, count) in [(0xfb3a, 87), (0xfb52, 89)] {
            let model = format(VENDOR, pid).unwrap();
            let mut keys = [0u16; 89];
            unsafe {
                assert_eq!(halljoy_nuphy_codes_v1(VENDOR, pid, keys.as_mut_ptr(), count - 1), 0);
                assert_eq!(keys, [0; 89]);
                assert_eq!(halljoy_nuphy_codes_v1(VENDOR, pid, keys.as_mut_ptr(), count), count);
            }
            let mut delta = RawDelta::default();
            let mut packet = [0u8; 65];
            packet[1] = 0xa0;
            packet[5..7].fill(0xff);
            packet[15..17].copy_from_slice(&351u16.to_be_bytes());
            for &key in &keys[..count as usize] {
                packet[2..5].copy_from_slice(&match key {
                    0x409 => [0xf0, 0xff, 1],
                    0xe0..=0xe7 => [0x10, 1 << (key - 0xe0), 0],
                    _ => [0x10, 0, key as u8],
                });
                for raw in [0u16, 11, 157, 351, 0] {
                    packet[7..9].copy_from_slice(&raw.to_be_bytes());
                    for wire in [&packet[..], &packet[1..]] {
                        assert_eq!(decode_raw(model, wire, &mut delta), Disposition::Travel);
                        assert_eq!((delta.code, delta.depth()), (key, f32::from(raw) / 351.0));
                    }
                }
            }
            for bytes in [[0x10, 3, 0], [0x10, 1, 4], [0xf0, 0xff, 2], [0x10, 0, 0x32]] {
                packet[2..5].copy_from_slice(&bytes);
                assert_eq!(decode_raw(model, &packet, &mut delta), Disposition::Ignore);
            }
            assert_eq!(decode_raw(model, &packet[..64], &mut delta), Disposition::Invalid);
            assert_eq!(model.maps(0x87), pid == 0xfb52);
        }
        for pid in [0xaf08, 0xaf28, 0xfb3b] {
            assert!(format(VENDOR, pid).is_none());
        }
    }

    #[test]
    fn nuphy_uses_the_first_depth_field_and_preserves_wire_precision() {
        let mut delta = Delta::default();
        let report = [0, 0xa0, 0x10, 0x80, 0, 1, 0x90, 0xff, 0xff];
        assert_eq!(
            decode(Format::NuPhy800, &report, &mut delta),
            Disposition::Travel
        );
        assert_eq!(
            delta,
            Delta {
                code: 0xe7,
                milli: 500
            }
        );
        assert_eq!(
            decode(Format::NuPhy1600, &report[1..], &mut delta),
            Disposition::Travel
        );
        assert_eq!(delta.milli, 250);
        assert_eq!(
            decode(
                Format::NuPhy800,
                &[0xa0, 0, 0xff, 5, 3, 0x21, 0, 0],
                &mut delta
            ),
            Disposition::Invalid
        );
        assert_eq!(
            decode(Format::NuPhy800, &[0xa0, 0, 0, 4], &mut delta),
            Disposition::Invalid
        );
        assert_eq!(
            decode(Format::NuPhy800, &[0xa1], &mut delta),
            Disposition::Ignore
        );
        assert_eq!(delta.milli, 250);
    }

    #[test]
    fn air75_he_uses_calibrated_travel_and_releases_both_host_paths() {
        let mut report = [0; 65];
        // The Air75 HE public capture includes a Space release with legacy
        // travel 7, calibrated travel 0, and a calibrated full scale of 330.
        report[1..9].copy_from_slice(&[0xa0, 0x10, 0, 0x2c, 0, 7, 0, 0]);
        for (travel, maximum, depth) in [
            (0u16, 330u16, 0.0),
            (1, 330, 1.0 / 330.0),
            (165, 330, 0.5),
            (330, 330, 1.0),
            (200, 400, 0.5),
            (401, 400, 1.0),
            (165, 0, 0.5),
        ] {
            report[7..9].copy_from_slice(&travel.to_be_bytes());
            report[15..17].copy_from_slice(&maximum.to_be_bytes());
            let mut delta = DepthDelta { code: 0, depth: -1.0 };
            assert_eq!(unsafe {
                halljoy_nuphy_decode_depth_v2(VENDOR, 0x6120, report.as_ptr(),
                    report.len() as u32, &mut delta)
            }, Disposition::Travel as u8);
            assert_eq!((delta.code, delta.depth), (0x2c, depth));
            #[cfg(feature = "portable-hid-catalog")]
            assert!(matches!(passive_input(VENDOR, 0x6120, &report[1..]),
                Some(PassiveSample::Travel { code: 0x2c, depth: observed }) if observed == depth));
        }
        let mut decoded = Delta::default();
        assert_eq!(decode(Format::NuPhy1600, &report[1..], &mut decoded), Disposition::Travel);
        assert_eq!(decoded.milli, 4);
        assert_eq!(decode(Format::Air75He, &report[1..8], &mut decoded), Disposition::Invalid);
        assert_eq!(decoded.milli, 4);
    }

    #[test]
    fn drunkdeer_uses_the_second_depth_field_and_type_aware_keys() {
        let mut delta = Delta::default();
        let cases = [
            ([0xa0, 16, 0, 4, 0xff, 0xff, 0, 160], 4, 400),
            ([0xa0, 16, 4, 4, 0xff, 0xff, 0, 0], 0xe2, 0),
            ([0xa0, 240, 255, 1, 0xff, 0xff, 0, 1], 0x409, 3),
            ([0xa0, 240, 255, 2, 0xff, 0xff, 1, 240], 0x403, 1000),
            ([0xa0, 224, 0, 3, 0xff, 0xff, 0, 80], 0x403, 200),
        ];
        for (report, code, milli) in cases {
            assert_eq!(
                decode(Format::DrunkDeer, &report, &mut delta),
                Disposition::Travel
            );
            assert_eq!(delta, Delta { code, milli });
        }
        assert_eq!(
            decode(Format::DrunkDeer, &[0xa0, 2], &mut delta),
            Disposition::Ignore
        );
        assert_eq!(
            decode(Format::DrunkDeer, &[0xa0, 16], &mut delta),
            Disposition::Invalid
        );
        assert_eq!(
            decode(Format::DrunkDeer, &[0, 0xa1, 0, 2], &mut delta),
            Disposition::Reset
        );
    }
}
