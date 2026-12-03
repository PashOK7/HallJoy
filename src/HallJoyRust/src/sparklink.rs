const PAYLOAD: usize = 64;
const COLUMNS: usize = 21;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_spark_find(
    bytes: *const u8,
    size: usize,
    b0: i32,
    b1: i32,
    b2: i32,
    b3: i32,
) -> i32 {
    if bytes.is_null() || size < PAYLOAD {
        return -1;
    }
    // A native HID report has either no prefix or one report-ID byte.
    let report = unsafe { std::slice::from_raw_parts(bytes, size.min(PAYLOAD + 1)) };
    report
        .windows(PAYLOAD)
        .position(|packet| {
            [b0, b1, b2, b3]
                .into_iter()
                .zip(packet)
                .all(|(expected, &actual)| expected < 0 || expected as u8 == actual)
        })
        .map_or(-1, |offset| offset as i32)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_spark_row(packet: &[u8; PAYLOAD], values: &mut [u16; COLUMNS]) {
    for (bytes, value) in packet[4..].chunks_exact(2).zip(values) {
        *value = u16::from_le_bytes([bytes[0], bytes[1]]);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_spark_normalize(raw: u16, observed: &mut u16) -> u16 {
    if raw == 0 {
        return 0;
    }
    let maximum = (*observed).clamp(3000, 5000);
    let scale = if raw > maximum && raw <= 5000 {
        *observed = raw;
        raw
    } else {
        maximum
    };
    ((f32::from(raw) / f32::from(scale)).min(1.0) * 1000.0).round() as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_header_report_offset_and_row() {
        let mut report = [0; 65];
        report[1..5].copy_from_slice(&[4, 3, 1, 5]);
        report[5..7].copy_from_slice(&2000u16.to_le_bytes());
        report[45..47].copy_from_slice(&4000u16.to_le_bytes());
        let offset = unsafe { halljoy_spark_find(report.as_ptr(), report.len(), 4, 3, 1, 5) };
        assert_eq!(offset, 1);
        assert_eq!(
            unsafe { halljoy_spark_find(report.as_ptr(), 64, 4, 3, 1, 5) },
            -1
        );
        assert_eq!(
            unsafe { halljoy_spark_find(report.as_ptr(), 65, 4, 3, 1, 4) },
            -1
        );
        let mut values = [0; COLUMNS];
        halljoy_spark_row(report[1..].try_into().unwrap(), &mut values);
        assert_eq!((values[0], values[1], values[20]), (2000, 0, 4000));
        assert_eq!(
            unsafe { halljoy_spark_find(report[1..].as_ptr(), 64, 4, 3, 1, -1) },
            0
        );
    }

    #[test]
    fn matches_adaptive_scale_and_release() {
        let mut observed = 0;
        assert_eq!(halljoy_spark_normalize(1500, &mut observed), 500);
        assert_eq!(observed, 0);
        assert_eq!(halljoy_spark_normalize(4000, &mut observed), 1000);
        assert_eq!(observed, 4000);
        assert_eq!(halljoy_spark_normalize(5001, &mut observed), 1000);
        assert_eq!(observed, 4000);
        assert_eq!(halljoy_spark_normalize(2010, &mut observed), 503);
        assert_eq!(halljoy_spark_normalize(0, &mut observed), 0);
    }
}
