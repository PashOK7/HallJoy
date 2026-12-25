#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
#[path = "aula_stream.rs"]
pub(crate) mod stream;
#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
#[path = "aula_round.rs"]
pub(crate) mod round;

const WIN_MAX_HEAD: u8 = 0x5c;

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_win_max_checksum(length: u8, command: u8, last: u8) -> u8 {
    0x35u8
        .wrapping_add(WIN_MAX_HEAD)
        .wrapping_add(length)
        .wrapping_add(command)
        .wrapping_add(last)
}

pub(crate) fn win_max_payload(stream: &[u8], request: u8) -> Option<&[u8]> {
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
pub extern "C" fn halljoy_w669_analog_control(subcommand: u8, win68: bool, report: &mut [u8; 64]) {
    *report = [0; 64];
    report[..2].copy_from_slice(&[1, 0x21]);
    report[5] = if win68 { 0x18 } else { 0 };
    report[6] = subcommand;
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_w669_travel_info(
    report: &[u8; 64],
    win68: bool,
    output: &mut [u16; 3],
) -> bool {
    // On WIN68 the vendor reads fixed offsets from the full report. The
    // declared length is not needed to bound access to those bytes.
    if report[..2] != [1, 0x21] || report[6] != 4 || (!win68 && report[5] < 6) {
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

/// Shared diagnostic sampling policy. A new sensor session always records
/// its first value separately. Changes in publication, scanner or travel
/// state must survive the normal throttle for ADC noise.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_hero84_trace_due(
    elapsed_ms: u64,
    old_adc: u16,
    old_depth: f32,
    old_lock: bool,
    adc: u16,
    depth: f32,
    lock: bool,
) -> bool {
    (depth > 0.) != (old_depth > 0.)
        || (depth >= 1.) != (old_depth >= 1.)
        || (adc == 0) != (old_adc == 0)
        || lock != old_lock
        || (adc != old_adc && elapsed_ms >= if depth > 0. { 32 } else { 250 })
}

/// Calibrated travel for one physical HERO sensor.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HeroTravel {
    top: u16,
    bottom: u16,
    depth: f32,
}

impl HeroTravel {
    pub fn sample_depth(&mut self, current: u16, fixed: bool) -> f32 {
        if current == 0 { return self.depth; }
        if !fixed {
            self.top = self.top.max(current);
            if self.bottom == 0 || current < self.bottom {
                self.bottom = current;
            }
        }
        let span = u32::from(self.top - self.bottom);
        if self.bottom == 0 || span <= 32 { return 0.0; }
        let descent = u32::from(self.top.saturating_sub(current)).min(span);
        // Keep the measured rest-noise hysteresis. Compare raw ratios so it
        // does not change the resolution of accepted travel.
        self.depth = if descent * 2000 < span * 17
            || (self.depth == 0.0 && descent * 2000 < span * 23)
        {
            0.0
        } else {
            crate::halljoy_depth_ratio(descent, span)
        };
        self.depth
    }

    pub fn set_range(&mut self, released: u16, bottom: u16) -> bool {
        *self = Self::default();
        if bottom == 0 || released > 0x7fff || released.saturating_sub(bottom) <= 32 {
            return false;
        }
        self.top = released;
        self.bottom = bottom;
        true
    }

    #[cfg(feature = "portable-hid-catalog")]
    pub fn depth(&self) -> f32 { self.depth }

    #[cfg(feature = "portable-hid-catalog")]
    pub(crate) fn saved_range(&self) -> (u16, u16) { (self.top, self.bottom) }

    #[cfg(test)]
    fn sample_fixed(&mut self, current: u16) -> u16 {
        halljoy_hero84_travel(self, current, true)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_hero84_set_range(
    sample: &mut HeroTravel,
    released: u16,
    bottom: u16,
) -> bool {
    sample.set_range(released, bottom)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_hero84_travel(
    sample: &mut HeroTravel,
    current: u16,
    fixed: bool,
) -> u16 {
    (sample.sample_depth(current, fixed) * 1000.0).round() as u16
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_hero84_travel_depth(
    sample: &mut HeroTravel,
    current: u16,
    fixed: bool,
) -> f32 {
    sample.sample_depth(current, fixed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hero_fixed_calibration_keeps_adjacent_adc_counts() {
        let mut travel = HeroTravel::default();
        assert!(travel.set_range(10000, 5000));
        assert_eq!(travel.sample_depth(7500, true), 0.5);
        assert_eq!(travel.sample_depth(7499, true), 2501.0 / 5000.0);
        assert_eq!(travel.sample_depth(10000, true), 0.0);
    }

    #[test]
    fn hero_travel_returns_to_zero_and_does_not_reenter_on_idle_noise() {
        let mut travel = HeroTravel::default();
        for (adc, expected) in [
            (10000, 0), (5000, 1000), (10000, 0), (9960, 0),
            (9945, 0), (9940, 12), (9950, 10), (9960, 0),
            (9955, 0), (10000, 0), (8750, 250), (0, 250),
        ] {
            assert_eq!(halljoy_hero84_travel(&mut travel, adc, false), expected);
        }
    }

    #[test]
    fn hero84_trace_limits_noise_but_preserves_transitions() {
        let due = halljoy_hero84_trace_due;
        assert!(!due(700, 10000, 0., false, 10000, 0., false));
        assert!(!due(249, 10000, 0., false, 9998, 0., false));
        assert!(due(250, 10000, 0., false, 9998, 0., false));
        assert!(due(0, 10000, 0., false, 7500, 0.5, false));
        assert!(!due(31, 7500, 0.5, false, 7400, 0.52, false));
        assert!(due(32, 7500, 0.5, false, 7400, 0.52, false));
        assert!(due(0, 7500, 0.5, false, 5000, 1., false));
        assert!(due(0, 5000, 1., false, 10000, 0., false));
        assert!(due(0, 10000, 0., false, 0, 0., false));
        assert!(due(0, 0, 0., false, 0, 0., true));
    }

    #[test]
    fn hero84_saved_range_never_learns_from_idle_motion_or_first_press() {
        let mut travel = HeroTravel::default();
        assert_eq!(travel.sample_fixed(9967), 0);
        assert!(travel.set_range(10000, 5000));
        for (adc, expected) in [(9967, 0), (9970, 0), (9750, 50), (8750, 250),
                                (11000, 0), (5100, 980), (4700, 1000), (7500, 500),
                                (9960, 0), (9945, 0), (10000, 0)] {
            assert_eq!(travel.sample_fixed(adc), expected);
        }
        assert!(!travel.set_range(10000, 10000));
        assert_eq!(travel.sample_fixed(5000), 0);
    }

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
    fn win68_uses_vendor_control_framing_and_fixed_offset_travel_info() {
        let mut report = [0xff; 64];
        halljoy_w669_analog_control(4, true, &mut report);
        assert_eq!(report[..7], [1, 0x21, 0, 0, 0, 0x18, 4]);
        assert!(report[7..].iter().all(|&value| value == 0));
        halljoy_w669_analog_control(3, true, &mut report);
        assert_eq!(report[..7], [1, 0x21, 0, 0, 0, 0x18, 3]);
        halljoy_w669_analog_control(4, false, &mut report);
        assert_eq!(report[5], 0);

        report[5] = 5;
        report[7..12].copy_from_slice(&[0x68, 1, 0, 1, 8]);
        let mut info = [0; 3];
        assert!(!halljoy_w669_travel_info(&report, false, &mut info));
        assert!(halljoy_w669_travel_info(&report, true, &mut info));
        assert_eq!(info, [360, 1, 8]);
        report[7] = 0;
        assert!(halljoy_w669_travel_info(&report, true, &mut info));
        assert_eq!(info[0], 256);
        report[10] = 0;
        assert!(!halljoy_w669_travel_info(&report, true, &mut info));
        report[7] = 100;
        report[6] = 1;
        assert!(!halljoy_w669_travel_info(&report, true, &mut info));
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

// The physical position, not the current HID assignment, owns the sample.
// Keep at least four slots for rotation even with every key bound.
pub(crate) const HERO_BATCH: usize = 9;
const MOVEMENT: [u16; 5] = [30, 43, 44, 45, 70];

#[derive(Default)]
#[repr(C)]
pub struct HeroSchedule {
    bound: usize,
    preview: usize,
}

impl HeroSchedule {
    pub(crate) fn plan(
        &mut self,
        bound: &[u16],
        preview: &[u8; 256],
        batch: &mut [u16; HERO_BATCH],
    ) -> usize {
        let priority = if bound.is_empty() { &MOVEMENT[..] } else { bound };
        let mut count = 0;
        for _ in 0..priority.len().min(MOVEMENT.len()) {
            if self.bound >= priority.len() { self.bound = 0; }
            let position = priority[self.bound];
            self.bound = (self.bound + 1) % priority.len();
            if (1..=255).contains(&position) && !batch[..count].contains(&position) {
                batch[count] = position;
                count += 1;
            }
        }
        for _ in 0..255 {
            self.preview = self.preview % 255 + 1;
            let position = self.preview as u16;
            if preview[self.preview] != 0 && !batch[..count].contains(&position) {
                batch[count] = position;
                count += 1;
                if count == HERO_BATCH { break; }
            }
        }
        count
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_hero_poll_plan_v1(
    state: &mut HeroSchedule,
    bound: &[u16; 256],
    count: usize,
    preview: &[u8; 256],
    batch: &mut [u16; HERO_BATCH],
) -> usize {
    if count > bound.len() { return 0; }
    state.plan(&bound[..count], preview, batch)
}

#[test]
fn hero_priority_rotation_keeps_arrows_and_preview_without_duplicates() {
    let mut state = HeroSchedule::default();
    let mut batch = [0; HERO_BATCH];
    let mut requested = [0; 256];
    requested[1..=84].fill(1);
    let mut seen = [false; 256];
    for _ in 0..16 {
        let count = state.plan(&[74, 75, 76, 77], &requested, &mut batch);
        assert_eq!(count, 9);
        assert_eq!(&batch[..4], &[74, 75, 76, 77]);
        for (i, &slot) in batch.iter().enumerate() {
            assert!(!batch[..i].contains(&slot));
            seen[slot as usize] = true;
        }
    }
    assert!(seen[1..=84].iter().all(|&x| x));
    let crowded: Vec<_> = (1..=10).collect();
    for start in [1, 6] {
        assert_eq!(state.plan(&crowded, &[0; 256], &mut batch), 5);
        assert_eq!(batch[0], start);
    }
    assert_eq!(state.plan(&[], &[0; 256], &mut batch), 5);
    assert_eq!(&batch[..5], &MOVEMENT);
}
