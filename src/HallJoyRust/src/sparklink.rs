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
pub extern "C" fn halljoy_spark_su75_performance(
    packet: &[u8; PAYLOAD],
    row: u8,
    column: u8,
    fields: &mut [u16; 8],
) -> bool {
    if row >= 6 || usize::from(column) >= COLUMNS
        || packet[..4] != [4, 1, row, column]
        || packet[4] > 2
    {
        return false;
    }
    fields[0] = u16::from(packet[4]);
    for (bytes, field) in packet[5..19].chunks_exact(2).zip(&mut fields[1..]) {
        *field = u16::from_le_bytes([bytes[0], bytes[1]]);
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_spark_normalize(raw: u16, observed: &mut u16) -> u16 {
    (halljoy_spark_depth(raw, observed) * 1000.0).round() as u16
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_spark_depth(raw: u16, observed: &mut u16) -> f32 {
    if raw == 0 {
        return 0.0;
    }
    let maximum = (*observed).clamp(3000, 5000);
    let scale = if raw > maximum && raw <= 5000 {
        *observed = raw;
        raw
    } else {
        maximum
    };
    crate::halljoy_depth_ratio(raw.into(), scale.into())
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
    fn reads_su75_per_key_performance() {
        let mut packet = [0; PAYLOAD];
        let expected = [2000u16, 2000, 1500, 170, 210, 120, 130];
        for (field, bytes) in expected.iter().zip(packet[5..19].chunks_exact_mut(2)) {
            bytes.copy_from_slice(&field.to_le_bytes());
        }
        let mut fields = [0; 8];
        for mode in 0..=2 {
            packet[..5].copy_from_slice(&[4, 1, 2, 2, mode]);
            assert!(halljoy_spark_su75_performance(&packet, 2, 2, &mut fields));
            assert_eq!(fields[0], u16::from(mode));
            assert_eq!(fields[1..], expected);
        }
        let last = fields;
        assert!(!halljoy_spark_su75_performance(&packet, 2, 3, &mut fields));
        assert!(!halljoy_spark_su75_performance(&packet, 6, 2, &mut fields));
        packet[4] = 3;
        assert!(!halljoy_spark_su75_performance(&packet, 2, 2, &mut fields));
        packet[..5].copy_from_slice(&[4, 2, 2, 2, 0]);
        assert!(!halljoy_spark_su75_performance(&packet, 2, 2, &mut fields));
        assert_eq!(fields, last);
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
