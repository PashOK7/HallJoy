//! Passive A0 travel records and DrunkDeer's A1 profile reset.

const VENDOR: u16 = 0x19f5;
const MAX_REPORT_BYTES: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    NuPhy800,
    NuPhy1600,
    DrunkDeer,
    Winmix106,
}

impl Format {
    fn full_scale(self) -> u16 {
        match self {
            Self::NuPhy800 => 800,
            Self::NuPhy1600 => 1600,
            Self::DrunkDeer => 400,
            Self::Winmix106 => 341,
        }
    }

    fn key(self, record: &[u8]) -> u16 {
        let hi = record[2];
        let lo = record[3];
        if self == Self::Winmix106 && !matches!(record[1], 0x10 | 0xf0) {
            return 0;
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
        // Exactly the round-tripping byte-sized keys in Soup's HID Scancode table.
        matches!(code, 0x04..=0x64 | 0x68..=0x71 | 0x87 | 0x89 | 0x90..=0x91 | 0xe0..=0xe7 | 0x409)
            || (self == Self::DrunkDeer && code == 0x403)
    }
}

fn format(vid: u16, pid: u16) -> Option<Format> {
    match (vid, pid) {
        (VENDOR, 0x6120 | 0xfee0) => Some(Format::NuPhy1600),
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

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Disposition {
    Ignore = 0,
    Invalid = 1,
    Travel = 2,
    Reset = 3,
}

fn decode(format: Format, report: &[u8], delta: &mut Delta) -> Disposition {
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

    let scale = format.full_scale();
    // WINMIX 1.06 bytes 4/5 carry a separate raw sensor field.
    let raw = if matches!(format, Format::DrunkDeer | Format::Winmix106) {
        u16::from_be_bytes([report[6], report[7]]).min(scale)
    } else {
        let raw = u16::from_be_bytes([report[4], report[5]]);
        if raw > scale {
            return Disposition::Invalid;
        }
        raw
    };
    let code = format.key(report);
    if !format.maps(code) {
        return Disposition::Ignore;
    }
    let scale = u32::from(scale);
    *delta = Delta {
        code,
        milli: ((u32::from(raw) * 1000 + scale / 2) / scale) as u16,
    };
    Disposition::Travel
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
    let count = if format == Format::DrunkDeer {
        121
    } else {
        120
    };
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

#[cfg(test)]
mod tests {
    use super::*;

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
