const PACKET_SIZE: usize = 65;
const SLOTS: usize = 70;
const PHYSICAL: usize = 68;
type Report = [u8; PACKET_SIZE];
type KeyMap = [u16; SLOTS];

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Range {
    low: u16,
    high: u16,
}

#[path = "apex_legacy.rs"]
pub(crate) mod legacy;
#[path = "apex_session.rs"]
pub(crate) mod session;

impl Range {
    pub(crate) fn calibrated(&self) -> bool {
        self.low < self.high
    }

    pub(crate) fn normalize(&self, raw: u16) -> f32 {
        crate::calibrated_depth(u32::from(raw), self.low, self.high)
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq, Eq)]
pub enum ResultCode {
    Ok,
    RequestBounds,
    Header,
    Namespace,
    Count,
    Hid,
    RawRange,
    Padding,
}
use ResultCode as Code;

fn word(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

fn bounds(start: u32, count: u32, maximum: u32) -> bool {
    (1..=maximum).contains(&count) && start < PHYSICAL as u32 && count <= PHYSICAL as u32 - start
}

fn nonzero(bytes: &[u8]) -> bool {
    bytes.iter().any(|&byte| byte != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_apex_ranges(
    report: &Report,
    start: u32,
    count: u32,
    gen3: bool,
    keys: &KeyMap,
    ranges: &mut [Range; SLOTS],
) -> ResultCode {
    if !bounds(start, count, if gen3 { 11 } else { 12 }) {
        return Code::RequestBounds;
    }
    if report[0] != 0 || (gen3 && report[1..3] != [0xf3, 0]) {
        return Code::Header;
    }
    if gen3 && report[3..5] != [0x51, 0] {
        return Code::Namespace;
    }
    if gen3 && u32::from(report[5]) != count {
        return Code::Count;
    }
    let start = start as usize;
    let count = count as usize;
    let base = if gen3 { 6 } else { 1 };
    let end = base + count * 5;
    let mut next = [Range::default(); 12];
    for (index, record) in report[base..end].chunks_exact(5).enumerate() {
        if u16::from(record[0]) != keys[start + index] {
            return Code::Hid;
        }
        let high = word(&record[1..]);
        let low = word(&record[3..]);
        if high > 4095 || low > 4095 {
            return Code::RawRange;
        }
        if high > low + 16 {
            next[index] = Range { low, high };
        }
    }
    if nonzero(&report[end..]) {
        return Code::Padding;
    }
    ranges[start..start + count].copy_from_slice(&next[..count]);
    Code::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_apex_legacy_depth(
    report: &Report,
    bank: u32,
    output: &mut [u16; SLOTS],
) -> bool {
    if report[0] != 0
        || !(1..=5).contains(&bank)
        || nonzero(&report[57..])
        || report[1..57]
            .chunks_exact(2)
            .any(|bytes| word(bytes) > 4095)
    {
        return false;
    }
    let start = (bank as usize - 1) * 14;
    for (bytes, sample) in report[29..57]
        .chunks_exact(2)
        .zip(&mut output[start..start + 14])
    {
        *sample = word(bytes);
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_apex_gen3_depth(
    report: &Report,
    start: u32,
    count: u32,
    keys: &KeyMap,
    output: &mut [u16; SLOTS],
) -> ResultCode {
    if !bounds(start, count, 20) {
        return Code::RequestBounds;
    }
    if report[..3] != [0, 0xf3, 0] {
        return Code::Header;
    }
    if report[3] != 0x50 {
        return Code::Namespace;
    }
    if u32::from(report[4]) != count {
        return Code::Count;
    }
    let start = start as usize;
    let count = count as usize;
    let end = 5 + count * 3;
    let mut next = [0; 20];
    for (index, record) in report[5..end].chunks_exact(3).enumerate() {
        if u16::from(record[0]) != keys[start + index] {
            return Code::Hid;
        }
        let raw = word(&record[1..]);
        if raw > 4095 {
            return Code::RawRange;
        }
        next[index] = raw;
    }
    if nonzero(&report[end..]) {
        return Code::Padding;
    }
    output[start..start + count].copy_from_slice(&next[..count]);
    Code::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_apex_mini_ranges(
    report: &Report,
    start: u32,
    count: u32,
    ranges: &mut [Range; SLOTS],
) -> u32 {
    if !bounds(start, count, 15) {
        return 16;
    }
    let mismatch = u32::from(report[0] != 0)
        | (u32::from(report[1] != 0xb1) << 1)
        | (u32::from(u32::from(report[2]) != count) << 2)
        | (u32::from(u32::from(report[3]) != start) << 3);
    if mismatch != 0 || report[4] != 0 {
        return mismatch;
    }
    let start = start as usize;
    let end = start + count as usize;
    for (record, range) in report[5..].chunks_exact(4).zip(&mut ranges[start..end]) {
        let low = word(record);
        let high = word(&record[2..]);
        if high > low && high <= 4095 {
            *range = Range { low, high };
        }
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_apex_mini_depth(
    report: &Report,
    start: u32,
    count: u32,
    physical: u32,
    output: &mut [u16; SLOTS],
) -> u32 {
    if !bounds(start, count, 32) || report[0] != 0 {
        return 1;
    }
    let start = start as usize;
    let count = count as usize;
    let mut next = [0; 32];
    for (index, (bytes, sample)) in report[1..]
        .chunks_exact(2)
        .zip(&mut next[..count])
        .enumerate()
    {
        let raw = word(bytes);
        if physical & (1 << index) != 0 && raw > 4095 {
            return 2;
        }
        *sample = raw;
    }
    output[start..start + count].copy_from_slice(&next[..count]);
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_apex_normalize(raw: u32, low: u16, high: u16) -> u16 {
    if high <= low || raw <= u32::from(low) {
        return 0;
    }
    if raw >= u32::from(high) {
        return 1000;
    }
    let span = u32::from(high - low);
    (((raw - u32::from(low)) * 1000 + span / 2) / span) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gen3_refusal_order_and_atomic_updates() {
        let mut packet = [0; PACKET_SIZE];
        let mut keys = [0; SLOTS];
        keys[..2].copy_from_slice(&[4, 5]);
        packet[..11].copy_from_slice(&[0, 0xf3, 0, 0x50, 2, 4, 0xff, 3, 5, 0, 0]);
        let mut output = [7; SLOTS];
        assert_eq!(
            halljoy_apex_gen3_depth(&packet, 0, 2, &keys, &mut output),
            Code::Ok
        );
        assert_eq!(output[..3], [1023, 0, 7]);
        packet[8] = 4;
        assert_eq!(
            halljoy_apex_gen3_depth(&packet, 0, 2, &keys, &mut output),
            Code::Hid
        );
        packet[8] = 5;
        packet[12] = 1;
        assert_eq!(
            halljoy_apex_gen3_depth(&packet, 0, 2, &keys, &mut output),
            Code::Padding
        );
        assert_eq!(output[..3], [1023, 0, 7]);
    }

    #[test]
    fn mini_uses_live_adc_only_for_applicable_physical_keys() {
        let mut packet = [0; PACKET_SIZE];
        let mut ranges = [Range::default(); SLOTS];
        packet[..9].copy_from_slice(&[0, 0xb1, 1, 15, 0, 0, 1, 0, 9]);
        assert_eq!(halljoy_apex_mini_ranges(&packet, 15, 1, &mut ranges), 0);
        assert_eq!((ranges[15].low, ranges[15].high), (256, 2304));
        assert_eq!(halljoy_apex_mini_ranges(&packet, 30, 1, &mut ranges), 8);
        let mut output = [0; SLOTS];
        packet[..5].copy_from_slice(&[0, 0, 5, 0xff, 0xff]);
        assert_eq!(halljoy_apex_mini_depth(&packet, 15, 2, 1, &mut output), 0);
        assert_eq!(
            halljoy_apex_normalize(output[15].into(), ranges[15].low, ranges[15].high),
            500
        );
        assert_eq!(halljoy_apex_mini_depth(&packet, 15, 2, 3, &mut output), 2);
    }
}
