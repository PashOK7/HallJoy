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
