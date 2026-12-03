const REPORT_SIZE: usize = 65;
type Report = [u8; REPORT_SIZE];

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_request(
    command: u8,
    a: u8,
    b: u8,
    page: u8,
    receiver: bool,
    snapshot_tail: bool,
    output: &mut Report,
) {
    *output = [0; REPORT_SIZE];
    output[1..5].copy_from_slice(&[command, a, b, page]);
    if !receiver {
        output[8] = 255u8.wrapping_sub(command.wrapping_add(a).wrapping_add(b).wrapping_add(page));
    }
    if snapshot_tail && matches!(command, 0xe5 | 0x8a) {
        output[9..].fill(255);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_board(report: &Report) -> u32 {
    if report[..2] == [0, 0x8f] {
        u32::from_le_bytes([report[2], report[3], report[4], report[5]])
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_units(
    version: u32,
    features: &Report,
    board: u32,
    vendor: u32,
    product: u32,
    required: bool,
    snapshot: bool,
) -> u32 {
    if features[1..3] == [0xe6, 0xaa] {
        return [100, 200, 1000]
            .get(features[3] as usize)
            .copied()
            .unwrap_or(0);
    }
    if !snapshot {
        match (vendor, product, board) {
            (0x39ab, 0x9016, 4175 | 4248 | 4325) => {
                return if (1..0x300).contains(&version) { 10 } else { 0 };
            }
            (0x38ee, 1, _) => return 100,
            (_, _, 3793) if version != 0 && version != 65535 => {
                return if version >= 0x300 { 100 } else { 10 };
            }
            _ if required || version == 0 || version == 65535 => return 0,
            _ => {}
        }
    }
    match version {
        0x500.. => 200,
        0x300..=0x4ff => 100,
        _ => 10,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_travel(report: &Report, units: u32, output: &mut [u16; 32]) -> bool {
    if report[0] != 0 || units == 0 {
        return false;
    }
    let mut values = [0; 32];
    for (bytes, value) in report[1..].chunks_exact(2).zip(&mut values) {
        *value = u16::from_le_bytes([bytes[0], bytes[1]]);
        if u32::from(*value) > units.saturating_mul(6) {
            return false;
        }
    }
    *output = values;
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_valid_assignments(report: &Report) -> bool {
    report[0] == 0
        && report[1..]
            .chunks_exact(4)
            .all(|value| value[0] <= 0x20 && value[3] != 255 && (value[0] != 0 || value[3] == 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_normalize(value: u32, units: u32, range_um: u32) -> u16 {
    let divisor = u64::from(units) * u64::from(range_um);
    if divisor == 0 {
        return 0;
    }
    ((u64::from(value) * 1_000_000 + divisor / 2) / divisor).min(1000) as u16
}

fn stream_sample(report: &[u8], alternate: bool) -> Option<(u8, u16)> {
    let valid_size = if alternate {
        (5..=REPORT_SIZE).contains(&report.len())
    } else {
        report.len() == 32
    };
    if !valid_size || report[..2] != [5, 0x1b] || report[4] >= 128 {
        return None;
    }
    Some((report[4], u16::from_le_bytes([report[2], report[3]])))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_ry_stream(
    bytes: *const u8,
    size: usize,
    alternate: bool,
    slot: &mut u32,
    raw: &mut u32,
) -> bool {
    if bytes.is_null() || size > REPORT_SIZE {
        return false;
    }
    // The adapter passes the bytes actually received from the validated HID collection.
    let report = unsafe { std::slice::from_raw_parts(bytes, size) };
    let Some((index, depth)) = stream_sample(report, alternate) else {
        return false;
    };
    *slot = index.into();
    *raw = depth.into();
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ry_receiver_status(report: &Report, output: &mut [u8; 6]) -> bool {
    if report[0] != 0
        || report[1] > 1
        || report[6] > 1
        || report[9] > 1
        || !(1..=3).contains(&report[7])
    {
        return false;
    }
    *output = [
        u8::from(report[7] & 1 != 0 && report[4] == 0),
        report[6],
        report[1],
        report[9],
        report[7],
        report[4],
    ];
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_shark_depth(report: &Report, output: &mut [u32; 32]) -> bool {
    if report[0] != 0 || report[1..4] == [0xe5, 0xfe, 1] {
        return false;
    }
    for (bytes, sample) in report[1..].chunks_exact(2).zip(output) {
        *sample = u16::from_le_bytes([bytes[0], bytes[1]]).into();
        if *sample > 4096 {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shark_drops_echo_and_keeps_its_own_adc_limit() {
        let mut frame = [0; 65];
        frame[1..3].copy_from_slice(&4096u16.to_le_bytes());
        let mut samples = [0; 32];
        assert!(halljoy_shark_depth(&frame, &mut samples));
        assert_eq!(samples[0], 4096);
        frame[1] = 1;
        assert!(!halljoy_shark_depth(&frame, &mut samples));
        frame[1..4].copy_from_slice(&[0xe5, 0xfe, 1]);
        assert!(!halljoy_shark_depth(&frame, &mut samples));
    }

    #[test]
    fn commands_distinguish_snapshot_hator_and_receiver() {
        let mut report = [0; REPORT_SIZE];
        halljoy_ry_request(0xe5, 0xfe, 1, 3, false, true, &mut report);
        assert_eq!(&report[..9], &[0, 0xe5, 0xfe, 1, 3, 0, 0, 0, 0x18]);
        assert!(report[9..].iter().all(|&b| b == 255));
        halljoy_ry_request(0xe5, 0xfe, 1, 3, false, false, &mut report);
        assert_eq!(report[8], 0x18);
        assert!(report[9..].iter().all(|&b| b == 0));
        halljoy_ry_request(0xf6, 1, 0, 0, true, false, &mut report);
        assert_eq!(&report[..3], &[0, 0xf6, 1]);
        assert!(report[3..].iter().all(|&b| b == 0));
        report[..6].copy_from_slice(&[0, 0x8f, 0xff, 0x10, 0, 0]);
        assert_eq!(halljoy_ry_board(&report), 4351);
        report[0] = 5;
        assert_eq!(halljoy_ry_board(&report), 0);
    }

    #[test]
    fn checks_pages_updates_and_releases() {
        let mut report = [0; REPORT_SIZE];
        let mut values = [0; 32];
        report[1..3].copy_from_slice(&120u16.to_le_bytes());
        report[63..65].copy_from_slice(&321u16.to_le_bytes());
        assert!(halljoy_ry_travel(&report, 100, &mut values));
        assert_eq!((values[0], values[31]), (120, 321));
        assert!(!halljoy_ry_travel(&report, 10, &mut values));
        assert_eq!((values[0], values[31]), (120, 321));
        assert!(halljoy_ry_travel(&[0; REPORT_SIZE], 100, &mut values));
        assert_eq!(values, [0; 32]);
        let mut event = [0xff; 32];
        event[..5].copy_from_slice(&[5, 0x1b, 0, 0, 127]);
        assert_eq!(stream_sample(&event, false), Some((127, 0)));
        assert_eq!(stream_sample(&event[..5], true), Some((127, 0)));
        assert_eq!(stream_sample(&event[..5], false), None);
        event[4] = 128;
        assert_eq!(stream_sample(&event, false), None);
    }

    #[test]
    fn board_units_and_radio_status_preserve_wire_variants() {
        let mut report = [0; REPORT_SIZE];
        assert_eq!(halljoy_ry_units(0x500, &report, 0, 0, 0, false, true), 200);
        assert_eq!(
            halljoy_ry_units(0x500, &report, 3793, 0, 0, false, false),
            100
        );
        assert_eq!(
            halljoy_ry_units(0x500, &report, 4175, 0x39ab, 0x9016, true, false),
            0
        );
        assert_eq!(
            halljoy_ry_units(0x100, &report, 4325, 0x39ab, 0x9016, true, false),
            10
        );
        assert_eq!(
            halljoy_ry_units(0, &report, 3951, 0x38ee, 1, true, false),
            100
        );
        report[1..4].copy_from_slice(&[0xe6, 0xaa, 2]);
        assert_eq!(halljoy_ry_units(0, &report, 0, 0, 0, true, false), 1000);
        report[3] = 3;
        assert_eq!(halljoy_ry_units(0x500, &report, 0, 0, 0, false, true), 0);
        assert_eq!(halljoy_ry_normalize(201, 100, 4000), 503);
        assert_eq!(halljoy_ry_normalize(401, 100, 4000), 1000);
        report = [0; REPORT_SIZE];
        assert!(halljoy_ry_valid_assignments(&report));
        report[4] = 0xff;
        assert!(!halljoy_ry_valid_assignments(&report));
        report[4] = 0;
        report[1] = 1;
        report[6] = 1;
        report[7] = 3;
        let mut status = [0; 6];
        assert!(halljoy_ry_receiver_status(&report, &mut status));
        assert_eq!(status, [1, 1, 1, 0, 3, 0]);
        report[7] = 0;
        assert!(!halljoy_ry_receiver_status(&report, &mut status));
    }
}
