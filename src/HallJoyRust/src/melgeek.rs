pub(crate) fn crc(payload: &[u8]) -> u16 {
    payload.iter().fold(0xffffu16, |mut value, &byte| {
        value ^= u16::from(byte) << 8;
        for _ in 0..8 {
            value = if value & 0x8000 != 0 {
                (value << 1) ^ 0x1021
            } else {
                value << 1
            };
        }
        value
    })
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Reading {
    pub(crate) id: u8,
    pub(crate) position: u8,
    adc: u16,
}

pub(crate) fn decode(frame: &[u8], output: &mut [Reading; 14]) -> Option<usize> {
    if frame.len() < 8 || frame[..2] != [8, 9] {
        return None;
    }
    let length = usize::from(frame[2]);
    if length == 0 || length % 4 != 0 || length > 56 {
        return None;
    }
    let payload = frame.get(8..8 + length)?;
    let expected = u16::from_le_bytes([frame[6], frame[7]]);
    if expected == 0
        || crc(payload) != expected
        || payload.chunks_exact(4).any(|record| record[0] >= 68)
    {
        return None;
    }
    for (record, sample) in payload.chunks_exact(4).zip(output) {
        *sample = Reading {
            id: record[0],
            position: record[1].min(46),
            adc: u16::from_le_bytes([record[2], record[3]]),
        };
    }
    Some(length / 4)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_melgeek_stream(
    bytes: *const u8,
    size: usize,
    output: &mut [Reading; 14],
) -> i32 {
    if bytes.is_null() || size < 8 {
        return -1;
    }
    // Inbound stream payload plus header fits within one HID packet.
    let frame = unsafe { std::slice::from_raw_parts(bytes, size.min(64)) };
    decode(frame, output).map_or(-1, |count| count as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn melgeek_crc_rejects_partial_and_malformed_streams() {
        assert_eq!(crc(b"123456789"), 0x29b1);
        let mut frame = [8, 9, 8, 0, 0, 0, 0, 0, 5, 48, 10, 0, 6, 0, 20, 0];
        let checksum = crc(&frame[8..]).to_le_bytes();
        frame[6..8].copy_from_slice(&checksum);
        let mut output = [Reading::default(); 14];
        assert_eq!(decode(&frame, &mut output), Some(2));
        assert_eq!(
            (output[0].id, output[0].position, output[1].position),
            (5, 46, 0)
        );
        assert_eq!(decode(&frame[..15], &mut output), None);
        frame[12] = 68;
        let checksum = crc(&frame[8..]).to_le_bytes();
        frame[6..8].copy_from_slice(&checksum);
        assert_eq!(decode(&frame, &mut output), None);
        assert_eq!(output[0].position, 46);
    }
}
