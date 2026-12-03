fn analog(report: &[u8], index: u8) -> Option<&[u8]> {
    let size = match report.first()? {
        0x10 => 7,
        0x11 => 20,
        _ => return None,
    };
    let report = report.get(..size)?;
    (index != 0 && report[1..4] == [0xff, index, 0]).then_some(report)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_logitech_event(
    index: u8,
    wide: bool,
    bytes: *const u8,
    size: usize,
    output: &mut [u16; 3],
) -> bool {
    if bytes.is_null() || size < 7 {
        return false;
    }
    // Neither HID++ report variant consumes more than twenty bytes.
    let data = unsafe { std::slice::from_raw_parts(bytes, size.min(20)) };
    let Some(report) = analog(data, index) else {
        return false;
    };
    let depth = if wide {
        u16::from_be_bytes([report[5], report[6]])
    } else {
        report[5].into()
    };
    let tail = if wide { 7 } else { 6 };
    *output = [
        report[4].into(),
        depth,
        u16::from(report[tail..].iter().any(|&byte| byte != 0)),
    ];
    true
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_logitech_frame(
    index: u8,
    travel: u16,
    bytes: *const u8,
    size: usize,
    ids: &mut [u8; 128],
    depths: &mut [u16; 128],
    count: &mut usize,
) -> u32 {
    if bytes.is_null() || size < 20 {
        return 0;
    }
    // V2 data is present only in complete long reports.
    let data = unsafe { std::slice::from_raw_parts(bytes, 20) };
    let Some(report) = analog(data, index).filter(|report| report[0] == 0x11) else {
        return 0;
    };
    if report[4] > 1 || *count > ids.len() {
        return 2;
    }
    let mut empty = false;
    for slot in report[5..].chunks_exact(3) {
        let id = slot[0];
        let depth = u16::from_be_bytes([slot[1], slot[2]]);
        if id == 0xff {
            if depth != 0 {
                return 2;
            }
            empty = true;
            continue;
        }
        if empty || depth == 0 || u32::from(depth) * 10 > u32::from(travel) * 11 {
            return 2;
        }
        if ids[..*count].contains(&id) {
            *count = 0;
        }
        if *count < ids.len() {
            ids[*count] = id;
            depths[*count] = depth;
            *count += 1;
        }
    }
    if report[4] != 0 { 0 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logitech_long_frames_handle_missing_terminal_and_empty_releases() {
        let mut report = [0; 20];
        report[..5].copy_from_slice(&[0x11, 0xff, 5, 0, 1]);
        for slot in report[5..].chunks_exact_mut(3) {
            slot[0] = 0xff;
        }
        report[5..11].copy_from_slice(&[7, 0, 100, 8, 0, 200]);
        let mut ids = [0; 128];
        let mut depths = [0; 128];
        let mut count = 0;
        let mut feed = |packet: &[u8; 20]| unsafe {
            let result = halljoy_logitech_frame(
                5,
                400,
                packet.as_ptr(),
                packet.len(),
                &mut ids,
                &mut depths,
                &mut count,
            );
            (result, count, ids[0], depths[0])
        };
        assert_eq!(feed(&report), (0, 2, 7, 100));
        report[4] = 0;
        report[5..11].copy_from_slice(&[8, 0, 150, 0xff, 0, 0]);
        assert_eq!(feed(&report), (1, 1, 8, 150));
        assert_eq!(feed(&report), (1, 1, 8, 150));
        report[5..8].copy_from_slice(&[0xff, 0, 10]);
        assert_eq!(feed(&report).0, 2);
        let short = [0x10, 0xff, 5, 0, 7, 200, 1];
        let mut sample = [0; 3];
        assert!(unsafe {
            halljoy_logitech_event(5, false, short.as_ptr(), short.len(), &mut sample)
        });
        assert_eq!(sample, [7, 200, 1]);
    }
}
