const WIN_MAX_HEAD: u8 = 0x5c;

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_win_max_checksum(length: u8, command: u8, last: u8) -> u8 {
    0x35u8
        .wrapping_add(WIN_MAX_HEAD)
        .wrapping_add(length)
        .wrapping_add(command)
        .wrapping_add(last)
}

fn win_max_payload(stream: &[u8], request: u8) -> Option<&[u8]> {
    let &[head, length, command, checksum, ref tail @ ..] = stream else {
        return None;
    };
    if head != WIN_MAX_HEAD || command != (request | 0x80) {
        return None;
    }
    let payload = tail.get(..length as usize)?;
    let last = payload.last().copied().unwrap_or_default();
    (checksum == halljoy_win_max_checksum(length, command, last)).then_some(payload)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_win_max_payload_size(
    bytes: *const u8,
    size: usize,
    request: u8,
) -> i32 {
    if bytes.is_null() || size < 4 {
        return -1;
    }
    // At most three 64-byte HID payload blocks make up one reply.
    let stream = unsafe { std::slice::from_raw_parts(bytes, size.min(192)) };
    win_max_payload(stream, request).map_or(-1, |payload| payload.len() as i32)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_win_max_depth(payload: &[u8; 128], output: &mut [[u16; 21]; 3]) -> bool {
    *output = [[0; 21]; 3];
    if payload[..2] != [0, 2] {
        return false;
    }
    for (bytes, sample) in payload[2..]
        .chunks_exact(2)
        .zip(output.iter_mut().flatten())
    {
        *sample = u16::from_le_bytes([bytes[0], bytes[1]]);
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_aula_depth_milli(travel: u16, maximum: u16) -> u16 {
    if maximum == 0 {
        return 0;
    }
    let maximum = u32::from(maximum);
    ((u32::from(travel) * 1000 + maximum / 2) / maximum).min(1000) as u16
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_matrix_21_event(
    report: &[u8; 64],
    wide_value: bool,
    output: &mut [u16; 3],
) -> bool {
    if report[..2] != [1, 0x21]
        || report[6] != 1
        || report[5] < 3
        || report[7] >= 6
        || report[8] >= 22
    {
        return false;
    }
    let travel = if wide_value {
        u16::from_le_bytes([report[9], report[10]])
    } else {
        report[9].into()
    };
    *output = [report[7].into(), report[8].into(), travel];
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_w669_travel_info(report: &[u8; 64], output: &mut [u16; 3]) -> bool {
    if report[..2] != [1, 0x21] || report[6] != 4 || report[5] < 6 {
        return false;
    }
    let maximum = u16::from_le_bytes([report[7], report[10]]);
    if !(32..=10000).contains(&maximum) {
        return false;
    }
    *output = [maximum, report[8].into(), report[11].into()];
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_w669_snapshot(report: &[u8; 64], output: &mut [u16; 22]) -> bool {
    if report[..2] != [1, 0x21] || report[6] != 0x0e || report[5] != 0x30 {
        return false;
    }
    for (bytes, sample) in report[7..51].chunks_exact(2).zip(output) {
        *sample = u16::from_be_bytes([bytes[0], bytes[1]]);
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mg75_depth(frame: &[u8; 132], output: &mut [u16; 63]) -> bool {
    if frame[2] != 0x92 || frame[5] != 2 {
        return false;
    }
    let mut next = [0; 63];
    for (bytes, sample) in frame[6..].chunks_exact(2).zip(&mut next) {
        *sample = u16::from_le_bytes([bytes[0], bytes[1]]);
        if *sample > 6000 {
            return false;
        }
    }
    *output = next;
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_hero84_depth(
    report: &[u8; 64],
    count: usize,
    output: &mut [[u16; 3]; 9],
) {
    for (record, sample) in report[7..61].chunks_exact(6).zip(output).take(count) {
        let current = u16::from_be_bytes([record[2], record[3]]);
        *sample = [
            current & 0x7fff,
            u16::from_be_bytes([record[4], record[5]]),
            current >> 15,
        ];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mg75_range_and_hero84_scanner_lock_are_preserved() {
        let mut frame = [0; 132];
        frame[2] = 0x92;
        frame[5] = 2;
        frame[6..8].copy_from_slice(&6000u16.to_le_bytes());
        let mut travel = [0; 63];
        assert!(halljoy_mg75_depth(&frame, &mut travel));
        frame[6] += 1;
        assert!(!halljoy_mg75_depth(&frame, &mut travel));
        assert_eq!(travel[0], 6000);
        assert_eq!(travel[1], 0);
        let mut hero = [0; 64];
        hero[7..13].copy_from_slice(&[0, 9, 0x81, 0x23, 0x02, 0x33]);
        let mut output = [[0; 3]; 9];
        halljoy_hero84_depth(&hero, 1, &mut output);
        assert_eq!(output[0], [0x123, 0x233, 1]);
        assert_eq!(output[1], [0; 3]);
    }

    #[test]
    fn win_max_frame_and_halves() {
        let mut frame = [0; 132];
        frame[..4].copy_from_slice(&[0x5c, 128, 0x92, 0]);
        frame[5] = 2;
        frame[6..8].copy_from_slice(&2000u16.to_le_bytes());
        frame[130..132].copy_from_slice(&30u16.to_le_bytes());
        frame[3] = halljoy_win_max_checksum(128, 0x92, frame[131]);
        let mut depth = [[0; 21]; 3];
        let payload = win_max_payload(&frame, 0x12).unwrap();
        assert!(halljoy_win_max_depth(
            payload.try_into().unwrap(),
            &mut depth
        ));
        assert_eq!((depth[0][0], depth[2][20]), (2000, 30));
        assert_eq!(halljoy_aula_depth_milli(depth[0][0], 4000), 500);
        assert_eq!(halljoy_aula_depth_milli(4100, 4000), 1000);
        assert_eq!(halljoy_aula_depth_milli(0, 4000), 0);
        assert_eq!(win_max_payload(&frame[..131], 0x12), None);
        frame[131] = 1;
        assert_eq!(win_max_payload(&frame, 0x12), None);
    }

    #[test]
    fn matrix_event_variants_and_w669_snapshot() {
        let mut report = [0; 64];
        report[..11].copy_from_slice(&[1, 0x21, 0, 0, 0, 3, 1, 5, 21, 25, 4]);
        let mut fields = [0; 3];
        assert!(halljoy_matrix_21_event(&report, false, &mut fields));
        assert_eq!(fields, [5, 21, 25]);
        assert!(halljoy_matrix_21_event(&report, true, &mut fields));
        assert_eq!(fields, [5, 21, 1049]);
        report[8] = 22;
        assert!(!halljoy_matrix_21_event(&report, true, &mut fields));
        report[5..9].copy_from_slice(&[0x30, 0x0e, 4, 25]);
        let mut row = [0; 22];
        assert!(halljoy_w669_snapshot(&report, &mut row));
        assert_eq!(row[0], 1049);
    }
}
