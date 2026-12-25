const CONFIG: u8 = 0x13;

fn word(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

pub(crate) fn payload_size(report: &[u8]) -> Option<usize> {
    if report.len() < 8 || report[0] != 0x22 {
        return None;
    }
    let length = usize::from(word(&report[4..]));
    let end = (length + 5) & !1;
    if !(4..=1020).contains(&length) || end > report.len() {
        return None;
    }
    let sum = report[..end]
        .chunks_exact(2)
        .enumerate()
        .fold(0u16, |sum, (index, pair)| {
            if index == 1 {
                sum
            } else {
                sum.wrapping_add(word(pair))
            }
        });
    (sum == word(&report[2..])).then_some(length - 4)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_sayo_payload_size(bytes: *const u8, size: usize) -> i32 {
    if bytes.is_null() || size < 8 {
        return -1;
    }
    // The parser cannot use more than the maximum complete report.
    let report = unsafe { std::slice::from_raw_parts(bytes, size.min(1024)) };
    payload_size(report).map_or(-1, |payload| payload as i32)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_sayo_read(command: u8, index: u8, output: &mut [u8; 1024]) {
    *output = [0; 1024];
    output[..8].copy_from_slice(&[0x22, CONFIG, 0, 0, 4, 0, command, index]);
    let sum = word(output)
        .wrapping_add(4)
        .wrapping_add(word(&output[6..]));
    output[2..4].copy_from_slice(&sum.to_le_bytes());
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_sayo_binding(report: &[u8; 56], index: u8, usage: &mut u16) -> bool {
    *usage = 0;
    if index >= 3
        || report[0] != 1
        || word(&report[4..]) != 1000 + u16::from(index) * 2000
        || word(&report[6..]) != 3000
        || word(&report[8..]) != 1800
        || word(&report[10..]) != 1800
        || report[16] != 0
        || report[22] != 0
        || report[23] != 0
    {
        return false;
    }
    let (modifier, key) = (report[20], report[21]);
    if modifier != 0 {
        if key != 0 || !modifier.is_power_of_two() {
            return false;
        }
        *usage = 0xe0 + modifier.trailing_zeros() as u16;
    } else {
        if key != 0 && !(4..=0xe7).contains(&key) {
            return false;
        }
        *usage = u16::from(key);
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_sayo_depth(payload: &[u8; 6], output: &mut [u16; 3]) -> bool {
    for (sample, bytes) in output.iter_mut().zip(payload.chunks_exact(2)) {
        *sample = word(bytes);
        if *sample > 8000 {
            return false;
        }
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_sayo_depth_ratio(raw: u16) -> f32 {
    if raw < 14 { 0.0 } else { crate::halljoy_depth_ratio(raw.into(), 4000) }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_sayo_normalize(raw: u16) -> u16 {
    let milli = (u32::from(raw) * 1000 + 2000) / 4000;
    if milli < 4 { 0 } else { milli.min(1000) as u16 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_and_depth_frames_validate_complete_checksum() {
        let mut frame = [0; 1024];
        halljoy_sayo_read(0x10, 2, &mut frame);
        assert_eq!(&frame[..8], &[0x22, 0x13, 0x36, 0x15, 4, 0, 0x10, 2]);
        assert_eq!(payload_size(&frame[..8]), Some(0));
        frame[5] = 0x80;
        assert_eq!(payload_size(&frame), None);
        let mut reply = [0x22, 0x12, 0, 0, 10, 0, 0x15, 1, 0xd0, 7, 0xa0, 0xf, 0, 0];
        let sum = reply
            .chunks_exact(2)
            .fold(0u16, |sum, bytes| sum.wrapping_add(word(bytes)));
        reply[2..4].copy_from_slice(&sum.to_le_bytes());
        assert_eq!(payload_size(&reply), Some(6));
        assert_eq!(payload_size(&reply[..13]), None);
        let mut raw = [0; 3];
        assert!(halljoy_sayo_depth(reply[8..].try_into().unwrap(), &mut raw));
        assert_eq!(
            raw.map(|sample| halljoy_sayo_normalize(sample)),
            [500, 1000, 0]
        );
        reply[13] = 255;
        assert_eq!(payload_size(&reply), None);
        assert!(!halljoy_sayo_depth(
            reply[8..].try_into().unwrap(),
            &mut raw
        ));
    }

    #[test]
    fn remapped_buttons_and_single_modifiers() {
        let mut key = [0; 56];
        key[0] = 1;
        for (offset, value) in [(4, 5000u16), (6, 3000), (8, 1800), (10, 1800)] {
            key[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }
        let mut hid = 0;
        key[21] = 26;
        assert!(halljoy_sayo_binding(&key, 2, &mut hid));
        assert_eq!(hid, 26);
        key[20] = 64;
        assert!(!halljoy_sayo_binding(&key, 2, &mut hid));
        key[21] = 0;
        assert!(halljoy_sayo_binding(&key, 2, &mut hid));
        assert_eq!(hid, 0xe6);
        assert!(!halljoy_sayo_binding(&key, 1, &mut hid));
        assert_eq!(halljoy_sayo_normalize(13), 0);
        assert_eq!(halljoy_sayo_normalize(14), 4);
    }
}
