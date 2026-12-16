const BATCH: usize = 9;
type Packet = [u8; 64];

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Sample {
    pub(crate) key: u8,
    pressed: u8,
    pub(crate) raw: u16,
    secondary: u16,
}

fn header(packet: &Packet, command: u8, subcommand: u8, length: usize) -> bool {
    length <= 54
        && packet[..7] == [9, command, subcommand, 0, 1, 0, length as u8]
        && packet
            .iter()
            .copied()
            .fold(0u8, |sum, byte| sum.wrapping_add(byte))
            == 255
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_addressed_header(
    packet: &Packet,
    command: u8,
    subcommand: u8,
    length: usize,
) -> bool {
    header(packet, command, subcommand, length)
}

pub(crate) fn samples(packet: &Packet, keys: &[u8], strict: bool) -> Option<[Sample; BATCH]> {
    let length = keys.len() * 6;
    if strict {
        if !header(packet, 0x94, 2, length) {
            return None;
        }
    } else if packet[..3] != [9, 0x94, 2]
        || usize::from(u16::from_le_bytes([packet[6], packet[7]])) != length
    {
        return None;
    }

    let mut expected = [false; 256];
    for &key in keys {
        if strict && (key == 0 || expected[key as usize]) {
            return None;
        }
        expected[key as usize] = true;
    }
    let mut output = [Sample::default(); BATCH];
    for (record, sample) in packet[7..7 + length].chunks_exact(6).zip(&mut output) {
        let key = record[1];
        let value = u16::from_be_bytes([record[2], record[3]]);
        let raw = value & 0x7fff;
        if !expected[key as usize] || (strict && (record[0] != 0 || key == 0 || raw == 0)) {
            return None;
        }
        expected[key as usize] = false;
        *sample = Sample {
            key,
            raw,
            pressed: u8::from(value & 0x8000 != 0),
            secondary: u16::from_be_bytes([record[4], record[5]]),
        };
    }
    Some(output)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_addressed_samples(
    packet: &Packet,
    keys: *const u8,
    count: usize,
    strict: bool,
    output: &mut [Sample; BATCH],
) -> bool {
    if keys.is_null() || !(1..=BATCH).contains(&count) {
        return false;
    }
    // The pending request provides exactly count keys.
    let keys = unsafe { std::slice::from_raw_parts(keys, count) };
    let Some(decoded) = samples(packet, keys, strict) else {
        return false;
    };
    *output = decoded;
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_addressed_milli(
    raw: u16,
    released: u16,
    bottom: u16,
    strict: bool,
) -> u16 {
    if released.saturating_sub(bottom) <= 256
        || raw >= released
        || (strict && (raw == 0 || bottom == 0 || released > 0x7fff))
    {
        return 0;
    }
    let span = u32::from(released - bottom);
    let milli = (u32::from(released - raw) * 1000 + span / 2) / span;
    if milli < 8 { 0 } else { milli.min(1000) as u16 }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_addressed_depth(raw: u16, released: u16, bottom: u16, strict: bool) -> f32 {
    let span = released.saturating_sub(bottom);
    if span <= 256 || raw >= released || (strict && (raw == 0 || bottom == 0 || released > 0x7fff)) {
        return 0.0;
    }
    let descent = u32::from(released - raw);
    if descent * 2000 < u32::from(span) * 15 { return 0.0; }
    crate::halljoy_depth_ratio(descent, span.into())
}

// Legacy BY boards have no saved ranges. Keep their Windows boundary
// behavior separate from the fixed calibration of strict models.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_addressed_legacy_v1(
    raw: u16,
    released: &mut u16,
    bottom: &mut u16,
) -> f32 {
    if !(500..=20000).contains(&raw) { return 0.0; }
    if *released == 0 { *released = raw; }
    if *bottom == 0 { *bottom = released.checked_sub(8400).filter(|&v| v != 0).unwrap_or(500); }
    if raw < 20000 { *released = (*released).max(raw); }
    if raw > 500 { *bottom = (*bottom).min(raw); }
    halljoy_addressed_depth(raw, *released, *bottom, false)
}

#[test]
fn addressed_legacy_outliers_do_not_change_limits() {
    let (mut top, mut end) = (0, 0);
    for raw in [12000, 0, 400, 500, 20000, u16::MAX] {
        halljoy_addressed_legacy_v1(raw, &mut top, &mut end);
        assert_eq!((top, end), (12000, 3600));
    }
    let depth = halljoy_addressed_legacy_v1(9101, &mut top, &mut end);
    assert!((depth - 2899.0 / 8400.0).abs() < 1e-6);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addressed_frames_keep_strict_and_legacy_envelopes() {
        let mut packet = [0; 64];
        packet[..7].copy_from_slice(&[9, 0x94, 2, 0, 1, 0, 12]);
        packet[7..19].copy_from_slice(&[0, 3, 0x90, 0, 0x55, 2, 0, 4, 0x08, 0, 0, 0]);
        packet[63] = 255u8.wrapping_sub(packet[..63].iter().copied().fold(0u8, u8::wrapping_add));
        let decoded = samples(&packet, &[4, 3], true).unwrap();
        assert_eq!(
            (
                decoded[0].key,
                decoded[0].raw,
                decoded[0].pressed,
                decoded[0].secondary
            ),
            (3, 4096, 1, 0x5502)
        );
        assert_eq!(
            (decoded[1].key, decoded[1].raw, decoded[1].pressed),
            (4, 2048, 0)
        );
        packet[63] ^= 1;
        assert!(samples(&packet, &[4, 3], true).is_none());
        assert!(samples(&packet, &[4, 3], false).is_some());
        packet[14] = 3;
        assert!(samples(&packet, &[4, 3], false).is_none());
        assert_eq!(halljoy_addressed_milli(3000, 3000, 1000, true), 0);
        assert_eq!(halljoy_addressed_milli(2000, 3000, 1000, true), 500);
        assert_eq!(halljoy_addressed_milli(1000, 3000, 1000, true), 1000);
    }
}
