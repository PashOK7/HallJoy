#[unsafe(no_mangle)]
pub extern "C" fn halljoy_corsair_depth(delta: u16, scale: u16, divisor: u16, curve: &[u16; 41]) -> f32 {
    if divisor == 0 || scale == 0 { return 0.0; }
    let raw = u32::from(delta);
    let at = |step: usize| u32::from(curve[step]) * u32::from(scale) / u32::from(divisor);
    // The first switch-travel threshold defines the existing rest suppression.
    if raw <= at(1) { return 0.0; }
    for step in (1..40).rev() {
        let low = at(step);
        if raw > low {
            let high = at(step + 1);
            let fraction = crate::halljoy_depth_ratio(raw - low, high.saturating_sub(low));
            return (step as f32 + fraction) / 40.0;
        }
    }
    1.0
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_corsair_curve(
    delta: u16,
    scale: u16,
    divisor: u16,
    curve: &[u16; 41],
) -> u16 {
    if divisor == 0 {
        return 0;
    }
    for (step, &threshold) in curve.iter().enumerate().skip(1).rev() {
        if u32::from(delta) > u32::from(threshold) * u32::from(scale) / u32::from(divisor) {
            return (step * 25) as u16;
        }
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_corsair_k70_words(
    report: &[u8; 257],
    count: usize,
    output: &mut [u16; 67],
) -> bool {
    if count > output.len() {
        return false;
    }
    let end = 4 + count * 2;
    if report[end..].iter().any(|&value| value != 0) {
        return false;
    }
    for (bytes, word) in report[4..end].chunks_exact(2).zip(output) {
        *word = u16::from_le_bytes([bytes[0], bytes[1]]);
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_corsair_vanguard_words(
    report: &[u8; 1024],
    count: usize,
    keys: &[u16; 100],
    output: &mut [u16; 100],
) -> u32 {
    if count > output.len() || report[5 + count * 2..].iter().any(|&value| value != 0) {
        return 1;
    }
    let mut raw = [0; 100];
    for (index, bytes) in report[5..5 + count * 2].chunks_exact(2).enumerate() {
        if keys[index] == 0 {
            continue;
        }
        let word = u16::from_le_bytes([bytes[0], bytes[1]]);
        if word == 0 {
            return 2;
        }
        if word >= 0x3fff {
            return 3;
        }
        raw[index] = word;
    }
    *output = raw;
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corsair_curves_use_exclusive_thresholds() {
        let curve = core::array::from_fn(|index| 5 * index as u16);
        assert_eq!(halljoy_corsair_curve(50, 5, 10, &curve), 475);
        assert_eq!(halljoy_corsair_curve(51, 5, 10, &curve), 500);
        assert_eq!(halljoy_corsair_curve(50, 1, 1, &curve), 225);
        assert_eq!(halljoy_corsair_curve(0, 5, 10, &curve), 0);
    }

    #[test]
    fn k70_rejects_nonzero_tail_before_changing_samples() {
        let mut report = [0; 257];
        report[4..8].copy_from_slice(&[1, 8, 2, 8]);
        let mut words = [3; 67];
        assert!(halljoy_corsair_k70_words(&report, 2, &mut words));
        assert_eq!(&words[..3], &[2049, 2050, 3]);
        report[8] = 1;
        assert!(!halljoy_corsair_k70_words(&report, 2, &mut words));
        assert_eq!(&words[..3], &[2049, 2050, 3]);
    }

    #[test]
    fn vanguard_distinguishes_unused_slots_from_invalid_sensor_data() {
        let mut report = [0; 1024];
        let mut keys = [0; 100];
        keys[1] = 4;
        let mut words = [7; 100];
        assert_eq!(
            halljoy_corsair_vanguard_words(&report, 2, &keys, &mut words),
            2
        );
        assert_eq!(words[1], 7);
        report[7..9].copy_from_slice(&0x3fffu16.to_le_bytes());
        assert_eq!(
            halljoy_corsair_vanguard_words(&report, 2, &keys, &mut words),
            3
        );
        report[7..9].copy_from_slice(&1000u16.to_le_bytes());
        assert_eq!(
            halljoy_corsair_vanguard_words(&report, 2, &keys, &mut words),
            0
        );
        assert_eq!(&words[..2], &[0, 1000]);
    }
}
