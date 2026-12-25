#[cfg(feature = "portable-hid-catalog")]
#[path = "neo65_session.rs"]
pub mod session;

const SLOTS: usize = 80;
type Packet = [u8; 33];

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Range {
    pub(crate) low: u16,
    pub(crate) high: u16,
}

fn bounds(packet: &Packet, op: u8, start: u32, count: u32, maximum: u32) -> bool {
    (1..=maximum).contains(&count)
        && start < SLOTS as u32
        && count <= SLOTS as u32 - start
        && packet[..5] == [0, 0xd0, op, start as u8, count as u8]
}

fn word(bytes: &[u8]) -> u16 {
    u16::from_be_bytes([bytes[0], bytes[1]])
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_neo_depth(
    packet: &Packet,
    start: u32,
    count: u32,
    output: &mut [u16; SLOTS],
) -> bool {
    if !bounds(packet, 0xa6, start, count, 14) {
        return false;
    }
    let start = start as usize;
    let count = count as usize;
    let mut next = [0; 14];
    for (bytes, sample) in packet[5..5 + count * 2].chunks_exact(2).zip(&mut next) {
        *sample = word(bytes);
        if *sample > 40000 {
            return false;
        }
    }
    output[start..start + count].copy_from_slice(&next[..count]);
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_neo_ranges(
    packet: &Packet,
    start: u32,
    count: u32,
    stride: u32,
    output: &mut [Range; SLOTS],
) -> bool {
    if !(9..=28).contains(&stride) || !bounds(packet, 0xaa, start, count, 28 / stride) {
        return false;
    }
    let start = start as usize;
    let count = count as usize;
    let stride = stride as usize;
    let mut next = [Range::default(); 3];
    for (bytes, range) in packet[5..5 + count * stride]
        .chunks_exact(stride)
        .zip(&mut next)
    {
        let axis = word(&bytes[1..]) / 100 * 100;
        if axis == 0 {
            continue;
        }
        let (top, bottom) = if bytes[0] != 0 {
            (word(&bytes[5..]), word(&bytes[7..]))
        } else {
            (0, 0)
        };
        if !(1000..=40000).contains(&axis) || u32::from(top) + u32::from(bottom) >= u32::from(axis)
        {
            return false;
        }
        *range = Range {
            low: top,
            high: axis - bottom,
        };
    }
    output[start..start + count].copy_from_slice(&next[..count]);
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_neo_milli(raw: u32, low: u16, high: u16) -> u16 {
    crate::steelseries::halljoy_apex_normalize(raw, low, high)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neo_calibration_keeps_holes_and_rounds_the_full_axis() {
        let mut report = [0; 33];
        report[..5].copy_from_slice(&[0, 0xd0, 0xaa, 77, 3]);
        report[5..14].copy_from_slice(&[1, 0x0f, 0xcd, 0, 0, 0, 200, 1, 0x2c]);
        let mut ranges = [Range::default(); SLOTS];
        assert!(halljoy_neo_ranges(&report, 77, 3, 9, &mut ranges));
        assert_eq!(
            (ranges[77].low, ranges[77].high, ranges[78].high),
            (200, 3700, 0)
        );
        assert_eq!(
            halljoy_neo_milli(1950, ranges[77].low, ranges[77].high),
            500
        );
        report[..5].copy_from_slice(&[0, 0xd0, 0xa6, 79, 1]);
        report[5..7].copy_from_slice(&2000u16.to_be_bytes());
        let mut output = [0; SLOTS];
        assert!(halljoy_neo_depth(&report, 79, 1, &mut output));
        assert_eq!(output[79], 2000);
        report[5] = 255;
        assert!(!halljoy_neo_depth(&report, 79, 1, &mut output));
        assert_eq!(output[79], 2000);
    }
}
