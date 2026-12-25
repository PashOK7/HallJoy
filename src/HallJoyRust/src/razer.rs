//! Huntsman analog input, with the scan-code mapping from the pinned Soup reader.
//! Soup Copyright (c) 2021-2026 Calamity, Inc. (MIT, see THIRD_PARTY_NOTICES.md).

use crate::KEY_COUNT;

const VENDOR: u16 = 0x1532;
const MAX_REPORT_BYTES: usize = 4096;
type Frame = [u16; KEY_COUNT];

pub fn report_id(vid: u16, pid: u16) -> u8 {
    match (vid, pid) {
        (VENDOR, 0x0266 | 0x0282) => 7,
        (VENDOR, 0x02a6 | 0x02a7 | 0x02b0) => 11,
        _ => 0,
    }
}

// 0x81 maps to KEY_CTX in Soup, which UAP does not expose as a HallJoy HID.
// In particular, do not alias it to 0x65 or to Fn.
#[rustfmt::skip]
const MAP: [(u8, u16); 104] = [
    (0x01, 0x35), (0x02, 0x1e), (0x03, 0x1f), (0x04, 0x20), (0x05, 0x21), (0x06, 0x22),
    (0x07, 0x23), (0x08, 0x24), (0x09, 0x25), (0x0a, 0x26), (0x0b, 0x27), (0x0c, 0x2d),
    (0x0d, 0x2e), (0x0f, 0x2a), (0x10, 0x2b), (0x11, 0x14), (0x12, 0x1a), (0x13, 0x08),
    (0x14, 0x15), (0x15, 0x17), (0x16, 0x1c), (0x17, 0x18), (0x18, 0x0c), (0x19, 0x12),
    (0x1a, 0x13), (0x1b, 0x2f), (0x1c, 0x30), (0x1e, 0x39), (0x1f, 0x04), (0x20, 0x16),
    (0x21, 0x07), (0x22, 0x09), (0x23, 0x0a), (0x24, 0x0b), (0x25, 0x0d), (0x26, 0x0e),
    (0x27, 0x0f), (0x28, 0x33), (0x29, 0x34), (0x2a, 0x31), (0x2b, 0x28), (0x2c, 0xe1),
    (0x2d, 0x64), (0x2e, 0x1d), (0x2f, 0x1b), (0x30, 0x06), (0x31, 0x19), (0x32, 0x05),
    (0x33, 0x11), (0x34, 0x10), (0x35, 0x36), (0x36, 0x37), (0x37, 0x38), (0x39, 0xe5),
    (0x3a, 0xe0), (0x3b, 0x409), (0x3c, 0xe2), (0x3d, 0x2c), (0x3e, 0xe6), (0x40, 0xe4),
    (0x4b, 0x49), (0x4c, 0x4c), (0x4f, 0x50), (0x50, 0x4a), (0x51, 0x4d), (0x53, 0x52),
    (0x54, 0x51), (0x55, 0x4b), (0x56, 0x4e), (0x59, 0x4f), (0x5a, 0x53), (0x5b, 0x5f),
    (0x5c, 0x5c), (0x5d, 0x59), (0x5f, 0x54), (0x60, 0x60), (0x61, 0x5d), (0x62, 0x5a),
    (0x63, 0x62), (0x64, 0x55), (0x65, 0x61), (0x66, 0x5e), (0x67, 0x5b), (0x68, 0x63),
    (0x69, 0x56), (0x6a, 0x57), (0x6c, 0x58), (0x6e, 0x29), (0x70, 0x3a), (0x71, 0x3b),
    (0x72, 0x3c), (0x73, 0x3d), (0x74, 0x3e), (0x75, 0x3f), (0x76, 0x40), (0x77, 0x41),
    (0x78, 0x42), (0x79, 0x43), (0x7a, 0x44), (0x7b, 0x45), (0x7c, 0x46), (0x7d, 0x48),
    (0x7e, 0x47), (0x7f, 0xe3),
];

const HID_BY_SCAN: [u16; 256] = {
    let mut keys = [0; 256];
    let mut i = 0;
    while i < MAP.len() {
        let (scan, hid) = MAP[i];
        keys[scan as usize] = hid;
        i += 1;
    }
    keys
};

fn decode_raw(vid: u16, pid: u16, report: &[u8]) -> Option<Frame> {
    if report.len() > MAX_REPORT_BYTES {
        return None;
    }
    let rid = report_id(vid, pid);
    let stride = match rid {
        7 => 2,
        11 => 3,
        _ => return None,
    };
    let (&id, records) = report.split_first()?;
    let &first_scan = records.first()?;
    if id != rid || (first_scan != 0 && records.len() < stride) {
        return None;
    }

    let mut frame = [0; KEY_COUNT];
    // Keep Soup's end marker and discard a trailing incomplete record.
    for record in records.chunks_exact(stride).take_while(|r| r[0] != 0) {
        let hid = usize::from(HID_BY_SCAN[usize::from(record[0])]);
        if hid != 0 {
            frame[hid] = frame[hid].max(u16::from(record[1]));
        }
    }
    Some(frame)
}

fn decode(vid: u16, pid: u16, report: &[u8]) -> Option<Frame> {
    Some(decode_raw(vid, pid, report)?.map(|value| ((u32::from(value) * 1000 + 127) / 255) as u16))
}

pub fn decode_depth(vid: u16, pid: u16, report: &[u8]) -> Option<crate::Depths> {
    Some(decode_raw(vid, pid, report)?.map(|value| f32::from(value) / 255.0))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_razer_decode_depth_v2(
    vid: u16, pid: u16, report: *const u8, size: u32, output: *mut crate::Depths,
) -> u32 {
    if report.is_null() || output.is_null() || size as usize > MAX_REPORT_BYTES { return 0; }
    let report = unsafe { core::slice::from_raw_parts(report, size as usize) };
    let Some(frame) = decode_depth(vid, pid, report) else { return 0; };
    unsafe { output.write(frame) };
    1
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_razer_report_id_v1(vid: u16, pid: u16) -> u8 {
    report_id(vid, pid)
}

/// # Safety
/// Output must be writable for at least capacity u16 values.
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_razer_codes_v1(output: *mut u16, capacity: u32) -> u32 {
    if output.is_null() || (capacity as usize) < MAP.len() {
        return 0;
    }
    for (i, &(_, hid)) in MAP.iter().enumerate() {
        // SAFETY: the caller supplies the non-null writable array.
        unsafe { output.add(i).write(hid) };
    }
    MAP.len() as u32
}

/// # Safety
/// Report must be readable for size bytes. Output must be writable for a
/// disjoint KEY_COUNT-element array and may be uninitialized.
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_razer_decode_v1(
    vid: u16,
    pid: u16,
    report: *const u8,
    size: u32,
    output: *mut Frame,
) -> u32 {
    if report.is_null() || output.is_null() || size as usize > MAX_REPORT_BYTES {
        return 0;
    }
    // SAFETY: the caller supplies the input and output buffers.
    let report = unsafe { core::slice::from_raw_parts(report, size as usize) };
    let Some(frame) = decode(vid, pid, report) else {
        return 0;
    };
    // SAFETY: output does not alias the report.
    unsafe { output.write(frame) };
    1
}

pub const TARTARUS_USB: (u16, u16) = (VENDOR, 0x0244);
pub const TARTARUS_REPORT: u8 = 6;

fn tartarus_values(report: &[u8; 21]) -> Option<[u16; 20]> {
    (report[0] == TARTARUS_REPORT)
        .then(|| core::array::from_fn(|i| ((u32::from(report[i + 1]) * 1000 + 127) / 255) as u16))
}

#[cfg(feature = "portable-hid-catalog")]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/tartarus_factory.rs"));

#[cfg(feature = "portable-hid-catalog")]
pub fn tartarus_snapshot(report: &[u8]) -> Option<crate::Depths> {
    if !(21..=1024).contains(&report.len()) {
        return None;
    }
    let depths = tartarus_depths(report[..21].try_into().unwrap())?;
    let mut frame = [0.0; KEY_COUNT];
    for (&key, depth) in TARTARUS_FACTORY.iter().zip(depths) {
        frame[usize::from(key)] = depth;
    }
    Some(frame)
}

fn tartarus_depths(report: &[u8; 21]) -> Option<[f32; 20]> {
    (report[0] == TARTARUS_REPORT)
        .then(|| core::array::from_fn(|i| f32::from(report[i + 1]) / 255.0))
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_tartarus_decode_depth(report: &[u8; 21], output: &mut [f32; 20]) -> u32 {
    let Some(depths) = tartarus_depths(report) else { return 0; };
    *output = depths;
    1
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_tartarus_decode(report: &[u8; 21], output: &mut [u16; 20]) -> u32 {
    let Some(depths) = tartarus_values(report) else {
        return 0;
    };
    *output = depths;
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "portable-hid-catalog")]
    #[test]
    fn tartarus_snapshot_preserves_physical_keys_and_releases() {
        let mut report = [0; 32];
        report[0] = TARTARUS_REPORT;
        report[12] = 255; // A
        report[14] = 127; // D
        let frame = tartarus_snapshot(&report).unwrap();
        assert_eq!((frame[4], frame[7]), (1.0, 127.0 / 255.0));
        report[12] = 0;
        let frame = tartarus_snapshot(&report).unwrap();
        assert_eq!((frame[4], frame[7]), (0.0, 127.0 / 255.0));
        assert!(tartarus_snapshot(&report[..20]).is_none());
    }

    #[test]
    fn tartarus_uses_twenty_channels() {
        let mut report = [0; 21];
        let mut depths = [0; 20];
        report[0] = 6;
        report[1] = 128;
        report[20] = 255;
        assert_eq!(halljoy_tartarus_decode(&report, &mut depths), 1);
        assert_eq!((depths[0], depths[1], depths[19]), (502, 0, 1000));
        report[1] = 0;
        assert_eq!(halljoy_tartarus_decode(&report, &mut depths), 1);
        assert_eq!((depths[0], depths[19]), (0, 1000));
    }

    #[test]
    fn all_admitted_products_decode_to_the_same_physical_keys() {
        for (pid, rid) in [
            (0x0266, 7),
            (0x0282, 7),
            (0x02a6, 11),
            (0x02a7, 11),
            (0x02b0, 11),
        ] {
            let stride = if rid == 7 { 2 } else { 3 };
            for scan in 1..=255 {
                let report = [rid, scan, 0xff, 0x1f];
                let frame = decode(VENDOR, pid, &report[..1 + stride]).unwrap();
                let hid = usize::from(HID_BY_SCAN[usize::from(scan)]);
                assert_eq!(
                    frame.iter().filter(|&&value| value != 0).count(),
                    usize::from(hid != 0)
                );
                if hid != 0 {
                    assert_eq!(frame[hid], 1000);
                }
            }
        }
        assert_eq!(report_id(VENDOR, 0x0244), 0);
        assert_eq!(report_id(VENDOR, 0x02cf), 0);
        assert_eq!(report_id(0x1533, 0x0266), 0);
    }

    #[test]
    fn snapshots_keep_maximum_and_omit_released_and_unknown_keys() {
        let v2 = decode(
            VENDOR,
            0x0266,
            &[7, 0x12, 127, 0x3b, 255, 0x12, 12, 0, 0, 0x21, 255],
        )
        .unwrap();
        let v3 = decode(
            VENDOR,
            0x02a6,
            &[11, 0x12, 127, 0, 0x3b, 255, 55, 0x81, 255, 0, 0x21],
        )
        .unwrap();
        assert_eq!(v2, v3);
        assert_eq!((v2[0x1a], v2[0x409]), (498, 1000));
        assert_eq!(decode(VENDOR, 0x02a6, &[11, 0]), Some([0; KEY_COUNT]));
        assert!(decode(VENDOR, 0x02a6, &[11, 0x12, 255]).is_none());
        assert!(decode(VENDOR, 0x02a6, &[7, 0x12, 255]).is_none());
    }
}
