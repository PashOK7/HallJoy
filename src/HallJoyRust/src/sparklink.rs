/// The main settings use Max burst on a fresh install. A legacy named
/// profile missing this key uses Safe when the profile store loads it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Polling {
    pub mode: u8,
    pub rows: u8,
}

impl Default for Polling {
    fn default() -> Self { Self::new(2, 0) }
}

impl Polling {
    pub fn new(mode: u32, rows: u32) -> Self {
        Self { mode: mode.min(2) as u8, rows: rows.min(8) as u8 }
    }
    pub fn from_fields<'a>(read: impl Fn(&str) -> Option<&'a str>) -> Self {
        let value = |key| read(key).and_then(|v| v.parse::<u32>().ok());
        Self::new(value("SparkPollMode").unwrap_or(2), value("SparkRowLimit").unwrap_or(0))
    }
    pub fn packed(self) -> u16 { u16::from_le_bytes([self.mode, self.rows]) }
    pub fn unpack(value: u16) -> Self {
        let [mode, rows] = value.to_le_bytes();
        Self::new(mode.into(), rows.into())
    }
    pub fn limit(self) -> usize {
        if self.rows == 0 { 8 } else { usize::from(self.rows.min(8)) }
    }
}

/// 0 continues immediately, 1 yields, 2 uses the safe one-millisecond wait.
/// A yield is a scheduling opportunity, never a fixed millisecond delay.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_spark_pause_v1(mode: u32, sequence: u32) -> u32 {
    match mode {
        0 => 2,
        1 => 1,
        _ => u32::from(sequence & 15 == 0),
    }
}

#[test]
fn polling_round_trip_and_per_row_schedule() {
    assert_eq!(Polling::from_fields(|_| None), Polling::new(2, 0));
    assert_eq!(Polling::unpack(0xffff), Polling::new(2, 8));
    for raw in 0..=8 {
        for mode in 0..3 {
            let plan = Polling::new(mode, raw);
            assert_eq!(Polling::unpack(plan.packed()), plan);
            assert_eq!(plan.limit(), if raw == 0 { 8 } else { raw as usize });
        }
    }
    for i in 1..=64 {
        assert_eq!(halljoy_spark_pause_v1(0, i), 2);
        assert_eq!(halljoy_spark_pause_v1(1, i), 1);
        assert_eq!(halljoy_spark_pause_v1(2, i), u32::from(i % 16 == 0));
    }
}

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
