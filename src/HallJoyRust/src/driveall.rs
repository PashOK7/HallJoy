fn word(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_driveall_event(
    bytes: *const u8,
    size: usize,
    vendor: bool,
    output: &mut [u32; 7],
) -> bool {
    if bytes.is_null() || !matches!(size, 64 | 65) {
        return false;
    }
    // Both published HID forms carry the same 64-byte vendor payload.
    let report = unsafe { std::slice::from_raw_parts(bytes, size) };
    let report = if size == 65 {
        if report[0] != 0 {
            return false;
        }
        &report[1..]
    } else {
        report
    };
    let key_count = if vendor { 128 } else { 126 };
    if report[..2] != [0x55, 0xfb] || report[2] >= key_count || (!vendor && report[3] > 1) {
        return false;
    }
    *output = [
        report[2].into(),
        report[3].into(),
        word(&report[4..]).into(),
        (word(&report[6..]) & 0x7fff).into(),
        word(&report[8..]).into(),
        word(&report[10..]).into(),
        word(&report[12..]).into(),
    ];
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_alumix104_travel(report: &[u8; 65], output: &mut [u16; 4]) -> bool {
    if report[..3] != [0, 0x55, 0xfb] || report[3] >= 121 {
        return false;
    }
    let stroke = word(&report[11..]);
    let maximum = word(&report[13..]);
    let milli = halljoy_driveall_milli(stroke, u32::from(maximum) * 10);
    *output = [report[3].into(), stroke, maximum, milli];
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_alumix104_batch(
    report: &[u8; 65],
    request: &[u8; 65],
    count: usize,
    output: &mut [[u16; 3]; 7],
) -> u32 {
    if report[..3] != [0, 0x55, 0x68] {
        return 0;
    }
    if !(1..=7).contains(&count) || report[4..6] != request[4..6] {
        return 3;
    }
    let end = 9 + count * 8;
    if report[9..end] == request[9..end] {
        return 1;
    }
    halljoy_driveall_status_words(report, count, output);
    2
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_driveall_status_words(
    report: &[u8; 65],
    count: usize,
    output: &mut [[u16; 3]; 7],
) -> bool {
    if count > output.len() {
        return false;
    }
    for (record, sample) in report[9..9 + count * 8].chunks_exact(8).zip(output) {
        *sample = [record[0].into(), word(&record[1..]), word(&record[3..])];
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_boom68_page(
    report: &[u8; 65],
    count: usize,
    output: &mut [u16; 28],
) -> bool {
    if count > output.len() {
        return false;
    }
    for (bytes, sample) in report[9..9 + 2 * count].chunks_exact(2).zip(output) {
        *sample = word(bytes);
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_driveall_milli(stroke: u16, maximum: u32) -> u16 {
    if maximum == 0 {
        return 0;
    }
    (u32::from(stroke) * 1000 / maximum).min(1000) as u16
}

// Physical slot -> factory HID from the official EPOMAKER HE80 layout.
const HE80_FACTORY: [u16; 126] = [
    41, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 0,
    0, 0, 53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45,
    46, 0, 0, 0, 43, 20, 26, 8, 21, 23, 28, 24, 12, 18,
    19, 47, 48, 0, 0, 0, 57, 4, 22, 7, 9, 10, 11, 13,
    14, 15, 51, 52, 49, 0, 0, 0, 225, 29, 27, 6, 25, 5,
    17, 16, 54, 55, 56, 229, 40, 0, 0, 0, 224, 227, 226, 44,
    230, 1033, 0, 228, 80, 81, 82, 79, 42, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 73, 74, 75, 76, 0, 78, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

// Fire Phoenix Setup 1.0.4, USB keyList. Firmware remaps do not move sensors.
pub const BK_X68_PID: u16 = 0x80cc;
const BK_X68_FACTORY: [u16; 126] = [
    41, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45,
    46, 0, 0, 0, 43, 20, 26, 8, 21, 23, 28, 24, 12, 18,
    19, 47, 48, 0, 0, 0, 57, 4, 22, 7, 9, 10, 11, 13,
    14, 15, 51, 52, 49, 0, 0, 0, 225, 29, 27, 6, 25, 5,
    17, 16, 54, 55, 56, 229, 40, 0, 0, 0, 224, 227, 226, 44,
    230, 1033, 0, 228, 80, 81, 82, 79, 42, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 73, 0, 75, 76, 0, 78, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_sonix_hid_v1(product: u16, slot: u8) -> u16 {
    let keys = match product {
        0x8092 => &HE80_FACTORY,
        BK_X68_PID => &BK_X68_FACTORY,
        _ => return 0,
    };
    keys.get(usize::from(slot)).copied().unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_he80_hid_v1(slot: u8) -> u16 {
    halljoy_sonix_hid_v1(0x8092, slot)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_he80_request_v1(command: u8, report: &mut [u8; 65]) -> bool {
    halljoy_sonix_request_v1(0x8092, command, report)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_sonix_request_v1(product: u16, command: u8, report: &mut [u8; 65]) -> bool {
    if !matches!(product, 0x8092 | BK_X68_PID) { return false; }
    let length = match command {
        0x10 => 48, // Read-only device info.
        0x66 | 0x67 => 0, // Start/stop the temporary live analog stream.
        _ => return false,
    };
    report.fill(0);
    report[1..4].copy_from_slice(&[0xaa, command, length]);
    // BK-X68 sets the last-chunk flag for the info read only. The two
    // simulation controls use the SDK's unflagged, zero-length frame.
    report[7] = u8::from(product == 0x8092 || command == 0x10);
    true
}

fn sonix_payload(report: &[u8; 65], size: usize) -> Option<&[u8]> {
    match size {
        64 => Some(&report[..64]),
        65 if report[0] == 0 => Some(&report[1..]),
        _ => None,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_he80_identity_v1(report: &[u8; 65], size: usize) -> u32 {
    halljoy_sonix_identity_v1(0x8092, report, size)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_sonix_identity_v1(product: u16, report: &[u8; 65], size: usize) -> u32 {
    let Some(payload) = sonix_payload(report, size) else { return 0 };
    if payload[..2] != [0x55, 0x10] {
        return 0;
    }
    if payload[2..5] != [48, 0, 0] {
        return 3;
    }
    if matches!(product, 0x8092 | BK_X68_PID)
        && word(&payload[12..]) == 0x0c45 && word(&payload[14..]) == product {
        1
    } else {
        2
    }
}

// BK-X68 emits one physical position per packet. Only a valid travel
// event for that position can change it within a live session. Callers
// start with an empty array and clear their outputs on session teardown.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BkX68Event {
    BadFrame,
    Other,
    UnknownPosition,
    InvalidTravel,
    Acknowledged,
    Unchanged,
    Press,
    Move,
    Release,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_bkx68_apply_v1(
    report: &[u8; 65],
    size: usize,
    positions: &mut [f32; 126],
    slot: &mut u8,
) -> BkX68Event {
    use BkX68Event::*;
    let Some(payload) = sonix_payload(report, size) else { return BadFrame };
    match payload[..2] {
        [0x55, 0x66] => return Acknowledged,
        [0x55, 0xfb] => {}
        _ => return Other,
    }
    let position = payload[2];
    if halljoy_sonix_hid_v1(BK_X68_PID, position) == 0 {
        return UnknownPosition;
    }
    let Some((travel, stroke)) = sonix_travel(payload) else { return InvalidTravel };
    let depth = crate::halljoy_depth_ratio(travel.into(), u32::from(stroke) * 10);
    *slot = position;
    let previous = std::mem::replace(&mut positions[usize::from(position)], depth);
    if previous == depth {
        Unchanged
    } else if depth == 0.0 {
        Release
    } else if previous == 0.0 {
        Press
    } else {
        Move
    }
}

fn sonix_sample(
    product: u16,
    report: &[u8; 65],
    size: usize,
) -> Option<(u8, u16, u16)> {
    let payload = sonix_payload(report, size)?;
    if payload[..2] != [0x55, 0xfb] || halljoy_sonix_hid_v1(product, payload[2]) == 0 {
        return None;
    }
    let (travel, stroke) = sonix_travel(payload)?;
    Some((payload[2], travel, stroke))
}

fn sonix_travel(payload: &[u8]) -> Option<(u16, u16)> {
    // Status is sensor/calibration metadata. Depth and release come from travel.
    let travel = word(&payload[10..]);
    let stroke = word(&payload[12..]);
    if travel > 1000 || (travel != 0 && !(10..=50).contains(&stroke)) {
        return None;
    }
    Some((travel, stroke))
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_he80_sample_v1(
    report: &[u8; 65], size: usize, output: &mut [u16; 2],
) -> bool {
    let Some((slot, travel, stroke)) = sonix_sample(0x8092, report, size) else { return false; };
    *output = [u16::from(slot), halljoy_driveall_milli(travel, u32::from(stroke) * 10)];
    true
}

pub fn sonix_depth_sample(product: u16, report: &[u8; 65], size: usize) -> Option<(u8, f32)> {
    let (slot, travel, stroke) = sonix_sample(product, report, size)?;
    Some((slot, crate::halljoy_depth_ratio(travel.into(), u32::from(stroke) * 10)))
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_he80_sample_depth_v2(
    report: &[u8; 65], size: usize, slot: &mut u8, depth: &mut f32,
) -> bool {
    halljoy_sonix_sample_v1(0x8092, report, size, slot, depth)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_sonix_sample_v1(
    product: u16, report: &[u8; 65], size: usize, slot: &mut u8, depth: &mut f32,
) -> bool {
    let Some((position, value)) = sonix_depth_sample(product, report, size) else { return false; };
    *slot = position;
    *depth = value;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mini60_and_alumix_preserve_report_variants() {
        let mut report = [0; 65];
        report[1..5].copy_from_slice(&[0x55, 0xfb, 22, 1]);
        report[11..15].copy_from_slice(&[165, 0, 33, 0]);
        let mut event = [0; 7];
        assert!(unsafe {
            halljoy_driveall_event(report.as_ptr(), report.len(), false, &mut event)
        });
        assert_eq!((event[0], event[5], event[6]), (22, 165, 33));
        report[4] = 2;
        assert!(!unsafe {
            halljoy_driveall_event(report.as_ptr(), report.len(), false, &mut event)
        });
        assert!(unsafe { halljoy_driveall_event(report.as_ptr(), report.len(), true, &mut event) });
        let mut travel = [0; 4];
        assert!(halljoy_alumix104_travel(&report, &mut travel));
        assert_eq!(travel, [22, 165, 33, 500]);
        let mut request = [0; 65];
        report[2] = 0x68;
        request[4] = report[4];
        report[9..14].copy_from_slice(&[1, 0x34, 0x12, 0, 0]);
        let mut batch = [[0; 3]; 7];
        assert_eq!(halljoy_alumix104_batch(&report, &request, 1, &mut batch), 2);
        assert_eq!(batch[0], [1, 0x1234, 0]);
        request[9..17].copy_from_slice(&report[9..17]);
        assert_eq!(halljoy_alumix104_batch(&report, &request, 1, &mut batch), 1);
        assert!(halljoy_driveall_status_words(&report, 1, &mut batch));
        assert_eq!(batch[0], [1, 0x1234, 0]);
    }

    #[test]
    fn boom_page_keeps_depth_units_and_unmapped_words() {
        let mut report = [0; 65];
        report[9..15].copy_from_slice(&[0x01, 0xff, 0, 0, 0x4a, 1]);
        let mut depths = [0; 28];
        assert!(halljoy_boom68_page(&report, 3, &mut depths));
        assert_eq!(&depths[..3], &[0xff01, 0, 330]);
        assert!(!halljoy_boom68_page(&report, 29, &mut depths));
    }
}

#[cfg(test)]
#[test]
fn bk_x68_uses_simulation_only_and_preserves_every_slot_and_native_step() {
    let mut packet = [0xff; 65];
    for cmd in 0..=255 {
        let ok = halljoy_sonix_request_v1(BK_X68_PID, cmd, &mut packet);
        assert_eq!(ok, matches!(cmd, 0x10 | 0x66 | 0x67));
        if ok {
            assert_eq!(&packet[..8], &[0, 0xaa, cmd, if cmd == 16 {48} else {0}, 0, 0, 0, u8::from(cmd == 16)]);
            assert_eq!(packet[8..], [0; 57]);
        }
    }
    assert!(!halljoy_sonix_request_v1(0x80d8, 0x66, &mut packet));
    packet[1..3].copy_from_slice(&[0x55, 0xfb]);
    packet[11] = 123;
    packet[13] = 34;
    let mut count = 0;
    for slot in 0..=255 {
        packet[3] = slot;
        let v = sonix_depth_sample(BK_X68_PID, &packet, 65);
        if halljoy_sonix_hid_v1(BK_X68_PID, slot) == 0 { assert!(v.is_none()); }
        else { count += 1; assert_eq!(v, Some((slot, 123.0 / 340.0))); }
    }
    assert_eq!(count, 68);
    assert_eq!(halljoy_sonix_hid_v1(BK_X68_PID, 106), 76);
    assert_eq!(halljoy_sonix_hid_v1(BK_X68_PID, 16), 0);
    assert_eq!(halljoy_sonix_hid_v1(BK_X68_PID, 85), 1033);
}

#[test]
fn bk_x68_only_real_position_changes_alter_held_depths() {
    use BkX68Event::*;
    let mut held = [0.0; 126];
    let mut slot = 0;
    let mut p = [0u8; 65];
    p[1..4].copy_from_slice(&[0x55, 0xfb, 34]);
    p[11] = 127;
    p[13] = 34;
    let mut apply = |p: &[u8; 65], size| {
        let event = halljoy_bkx68_apply_v1(p, size, &mut held, &mut slot);
        (event, held[34], held[49])
    };
    let a = 127.0 / 340.0;
    assert_eq!(apply(&p, 65), (Press, a, 0.0));
    assert_eq!(apply(&p, 65), (Unchanged, a, 0.0));
    p[3] = 49;
    p[11] = 170;
    assert_eq!(apply(&p, 65), (Press, a, 0.5));
    p[3] = 34;
    p[11] = 0;
    assert_eq!(apply(&p, 12), (BadFrame, a, 0.5));
    p[2] = 0x66;
    assert_eq!(apply(&p, 65), (Acknowledged, a, 0.5));
    p[2] = 0x10;
    assert_eq!(apply(&p, 65), (Other, a, 0.5));
    p[2] = 0xfb;
    p[3] = 16;
    assert_eq!(apply(&p, 65), (UnknownPosition, a, 0.5));
    p[3] = 34;
    p[11] = 1;
    p[13] = 0;
    assert_eq!(apply(&p, 65), (InvalidTravel, a, 0.5));
    p[13] = 34;
    assert_eq!(apply(&p, 65), (Move, 1.0 / 340.0, 0.5));
    p[11] = 0;
    p[13] = 0;
    assert_eq!(apply(&p, 65), (Release, 0.0, 0.5));
    assert_eq!(apply(&p, 65), (Unchanged, 0.0, 0.5));
}
