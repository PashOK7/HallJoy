//! Wooting full-depth HID snapshots and HallJoy's physical split channels.

use crate::KEY_COUNT;

const WOOTING: u16 = 0x31e3;
const ATMEL: u16 = 0x03eb;
const SIXTY_HE_V2: u16 = 0x1340;
const EIGHTY_HE_PLUS: u16 = 0x1410;
pub const LEFT_SPACE: u16 = 0x480;
pub const RIGHT_SPACE: u16 = 0x481;
const CENTER_FN: u16 = 0x482;
const RIGHT_FN: u16 = 0x483;
const MAX_HID_REPORT_BYTES: usize = 4096;

type Frame = [u16; KEY_COUNT];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Protocol {
    V1 = 1,
    V2 = 2,
}

fn protocol(vendor: u16, product: u16, usage_page: u16) -> Option<Protocol> {
    match (vendor, product, usage_page) {
        (WOOTING, _, 0xff54) | (ATMEL, 0xff01 | 0xff02, 0xff54) => Some(Protocol::V1),
        (WOOTING, _, 0xff53) => Some(Protocol::V2),
        _ => None,
    }
}

// UAP maps these codes to Soup keys and back to the same HID/extended codes.
// Keep the holes, which include unsupported or synthetic keyboard usages.
fn ordinary_code(code: u16) -> bool {
    matches!(
        code,
        0x04..=0x64 | 0x68..=0x71 | 0x87 | 0x89 | 0x90..=0x91 | 0xe0..=0xe7 |
            0x3b5..=0x3b7 | 0x3cd | 0x401..=0x405 | 0x408..=0x409
    )
}

fn has_split_channels(vendor: u16, product: u16, protocol: Protocol) -> bool {
    protocol == Protocol::V2 && vendor == WOOTING && matches!(product, SIXTY_HE_V2 | EIGHTY_HE_PLUS)
}

fn split_code(product: u16, matrix: u8) -> Option<u16> {
    match (product, matrix) {
        (_, 0xa4) => Some(LEFT_SPACE),
        (_, 0xa8) => Some(RIGHT_SPACE),
        (_, 0xa6) => Some(CENTER_FN),
        (SIXTY_HE_V2, 0xad) | (EIGHTY_HE_PLUS, 0xac) => Some(RIGHT_FN),
        _ => None,
    }
}

fn to_milli(depth: u16, full_scale: u32) -> u16 {
    ((u32::from(depth) * 1000 + full_scale / 2) / full_scale) as u16
}

fn decode_raw(vendor: u16, product: u16, protocol: Protocol, report: &[u8]) -> Option<Frame> {
    // Match UAP's Windows receiveReport: discard the report-ID byte when zero.
    let payload = report.strip_prefix(&[0]).unwrap_or(report);
    decode_payload(vendor, product, protocol, payload)
}

#[cfg(feature = "portable-hid-catalog")]
pub fn input_payload(vendor: u16, product: u16, usage_page: u16, payload: &[u8]) -> Option<crate::Depths> {
    let protocol = protocol(vendor, product, usage_page)?;
    Some(normalize(decode_payload(vendor, product, protocol, payload)?, protocol))
}

#[cfg(feature = "portable-hid-catalog")]
pub fn full_scale(vendor: u16, product: u16, usage_page: u16) -> Option<u32> {
    protocol(vendor, product, usage_page).map(scale)
}

fn scale(protocol: Protocol) -> u32 {
    match protocol { Protocol::V1 => 255, Protocol::V2 => 1023 }
}

fn normalize(raw: Frame, protocol: Protocol) -> crate::Depths {
    let full = scale(protocol) as f32;
    raw.map(|value| f32::from(value) / full)
}

fn decode(vendor: u16, product: u16, protocol: Protocol, report: &[u8]) -> Option<Frame> {
    decode_raw(vendor, product, protocol, report).map(|frame| frame.map(|value| to_milli(value, scale(protocol))))
}

fn decode_payload(vendor: u16, product: u16, protocol: Protocol, payload: &[u8]) -> Option<Frame> {
    if payload.len() < 2 {
        return None;
    }
    let mut frame = [0; KEY_COUNT];
    match protocol {
        Protocol::V1 => {
            for record in payload.chunks_exact(3) {
                let code = u16::from_be_bytes([record[0], record[1]]);
                if code == 0 {
                    break;
                }
                if ordinary_code(code) {
                    // Early firmware can report a key twice. Its last sample wins.
                    frame[usize::from(code)] = u16::from(record[2]);
                }
            }
        }
        Protocol::V2 => {
            let split = has_split_channels(vendor, product, protocol);
            for record in payload.chunks_exact(4) {
                if record[1] == 0 {
                    break;
                }
                let code = (u16::from((record[2] >> 2) & 0x0f) << 8) | u16::from(record[1]);
                let raw = (u16::from(record[3]) << 2) | u16::from(record[2] >> 6);
                let depth = raw;
                if split && let Some(alias) = split_code(product, record[0]) {
                    let value = &mut frame[usize::from(alias)];
                    *value = (*value).max(depth);
                }
                if ordinary_code(code) {
                    let value = &mut frame[usize::from(code)];
                    *value = (*value).max(depth);
                }
            }
        }
    }
    Some(frame)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_wooting_protocol_v1(vendor: u16, product: u16, usage_page: u16) -> u32 {
    protocol(vendor, product, usage_page).map_or(0, |value| value as u32)
}

/// Writes the code list used by snapshot publication. Capacity is in u16 codes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_wooting_codes_v1(
    vendor: u16,
    product: u16,
    usage_page: u16,
    output: *mut u16,
    capacity: u32,
) -> u32 {
    let Some(protocol) = protocol(vendor, product, usage_page) else {
        return 0;
    };
    if output.is_null() || capacity == 0 || capacity as usize > KEY_COUNT {
        return 0;
    }
    let split = has_split_channels(vendor, product, protocol);
    let supported = (1..KEY_COUNT as u16)
        .filter(|&code| ordinary_code(code) || (split && (LEFT_SPACE..=RIGHT_FN).contains(&code)));
    let count = supported.clone().count();
    if capacity < count as u32 {
        return 0;
    }
    for (index, code) in supported.enumerate() {
        unsafe { output.add(index).write(code) };
    }
    count as u32
}

/// Decodes a complete Windows read into a fresh frame, including owned zeroes.
/// The report and output buffers must be readable/writable and disjoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_wooting_decode_v1(
    vendor: u16,
    product: u16,
    usage_page: u16,
    report: *const u8,
    size: u32,
    output: *mut Frame,
) -> u32 {
    let Some(protocol) = protocol(vendor, product, usage_page) else {
        return 0;
    };
    if report.is_null() || size == 0 || size as usize > MAX_HID_REPORT_BYTES {
        return 0;
    }
    let Some(frame) = decode(vendor, product, protocol, unsafe {
        std::slice::from_raw_parts(report, size as usize)
    }) else {
        return 0;
    };
    let Some(output) = (unsafe { output.as_mut() }) else {
        return 0;
    };
    *output = frame;
    1
}

/// Decodes the same full report as v1 and preserves the native depth resolution.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_wooting_decode_depth_v2(
    vendor: u16, product: u16, usage_page: u16, report: *const u8, size: u32,
    output: *mut crate::Depths,
) -> u32 {
    let Some(protocol) = protocol(vendor, product, usage_page) else { return 0 };
    if report.is_null() || size == 0 || size as usize > MAX_HID_REPORT_BYTES { return 0; }
    let bytes = unsafe { std::slice::from_raw_parts(report, size as usize) };
    let Some(frame) = decode_raw(vendor, product, protocol, bytes) else { return 0 };
    let Some(output) = (unsafe { output.as_mut() }) else { return 0 };
    *output = normalize(frame, protocol);
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v2_record(matrix: u8, code: u16, depth: u16) -> [u8; 4] {
        [
            matrix,
            code as u8,
            (((code >> 8) as u8) << 2) | ((depth & 3) as u8) << 6,
            (depth >> 2) as u8,
        ]
    }

    #[test]
    fn adjacent_native_levels_survive_the_collapsed_permille_boundary() {
        let values = [22, 23].map(|raw| {
            let report = v2_record(1, 4, raw);
            let raw = decode_payload(WOOTING, SIXTY_HE_V2, Protocol::V2, &report).unwrap();
            normalize(raw, Protocol::V2)[4]
        });
        assert_eq!(to_milli(22, 1023), to_milli(23, 1023));
        assert_eq!(values, [22.0 / 1023.0, 23.0 / 1023.0]);
        let output = values.map(crate::stick);
        assert!(output[0] < output[1]);
    }

    #[test]
    fn first_generation_keeps_last_duplicate_and_legacy_identities() {
        assert!(protocol(ATMEL, 0xff01, 0xff54) == Some(Protocol::V1));
        assert!(protocol(ATMEL, 0xff02, 0xff54) == Some(Protocol::V1));
        assert!(protocol(ATMEL, 0xff01, 0xff53).is_none());
        assert!(protocol(ATMEL, 0xff03, 0xff54).is_none());
        let report = [0, 0, 4, 255, 0, 4, 51, 0x03, 0xcd, 102, 0, 0, 0, 0, 5, 255];
        let frame = decode(ATMEL, 0xff01, Protocol::V1, &report).unwrap();
        assert_eq!(
            [frame[4], frame[5], frame[0x3cd], frame[0x480]],
            [200, 0, 400, 0]
        );
    }

    #[test]
    fn packed_depth_and_split_snapshots_are_independent() {
        for (product, right_fn) in [(SIXTY_HE_V2, 0xad), (EIGHTY_HE_PLUS, 0xac)] {
            let mut report = vec![0];
            report.extend(v2_record(0xa4, 44, 256));
            report.extend(v2_record(0xa8, 44, 768));
            report.extend(v2_record(0xa6, 0x409, 410));
            report.extend(v2_record(right_fn, 0x409, 922));
            let frame = decode(WOOTING, product, Protocol::V2, &report).unwrap();
            assert_eq!(&frame[0x480..=0x483], &[250, 751, 401, 901]);
            assert_eq!([frame[44], frame[0x409]], [751, 901]);
            let mut report = vec![0];
            report.extend(v2_record(0xa8, 44, 768));
            report.extend(v2_record(right_fn, 0x409, 922));
            let frame = decode(WOOTING, product, Protocol::V2, &report).unwrap();
            assert_eq!(&frame[0x480..=0x483], &[0, 751, 0, 901]);
        }
    }

    #[test]
    fn unknown_positions_and_terminators_preserve_uap_semantics() {
        let mut report = vec![0];
        report.extend(v2_record(0xa4, 0x67, 1023));
        report.extend([0, 0, 0, 0]);
        report.extend(v2_record(0xa8, 44, 1023));
        let split = decode(WOOTING, SIXTY_HE_V2, Protocol::V2, &report).unwrap();
        assert_eq!([split[0x67], split[0x480], split[0x481]], [0, 1000, 0]);
        let ordinary = decode(WOOTING, 0x1320, Protocol::V2, &report).unwrap();
        assert_eq!(ordinary, [0; KEY_COUNT]);
        assert_eq!(
            decode(WOOTING, SIXTY_HE_V2, Protocol::V2, &[0, 0, 0, 0, 0]),
            Some([0; KEY_COUNT])
        );
        assert!(decode(WOOTING, SIXTY_HE_V2, Protocol::V2, &[0]).is_none());
    }
}
