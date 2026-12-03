//! Read-only HJO1 sparse depth snapshots in the K4 HE's keyboard mode.

const STATUS: u8 = 0x70;
const DEPTH: u8 = 0x7e;
const PACKET_BYTES: usize = 32;
const SLOTS: usize = 6 * 19;
const RECORDS: usize = 5;
const MAX_PAGES: usize = SLOTS.div_ceil(RECORDS);
const CALIBRATED: u8 = 1;
const LAST: u8 = 2;

type Packet = [u8; PACKET_BYTES];
type Travel = [u16; SLOTS];

const fn request(command: u8) -> Packet {
    let mut packet = [0; PACKET_BYTES];
    packet[0] = 0xa9;
    packet[1] = command;
    packet
}

fn is_passive(status: &Packet) -> bool {
    status[..4] == [0xa9, STATUS, 0, 0] && status[8..12] == *b"HJO1" && status[16] == 0
}

fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0xffff;
    for &byte in data {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 };
        }
    }
    crc
}

fn page_is_last(reply: &Packet, index: usize) -> Option<bool> {
    let flags = reply[3];
    if index >= MAX_PAGES
        || reply[..3] != [0xa9, DEPTH, 1]
        || flags & CALIBRATED == 0
        || flags & !(CALIBRATED | LAST) != 0
        || usize::from(reply[12]) != index
    {
        return None;
    }
    Some(flags & LAST != 0)
}

#[repr(C)]
pub struct Sparse {
    depth: Travel,
    session: u32,
    sequence: u32,
    next_page: u32,
    next_slot: u32,
    complete: u8,
}

impl Sparse {
    fn new() -> Self {
        Self {
            depth: [0; SLOTS],
            session: 0,
            sequence: 0,
            next_page: 0,
            next_slot: 0,
            complete: 0,
        }
    }

    fn append(&mut self, packet: &Packet) -> Option<bool> {
        if self.complete != 0 {
            return None;
        }
        let index = self.next_page as usize;
        let last = page_is_last(packet, index)?;
        let records = usize::from(packet[13]);
        let session = long(&packet[4..]);
        let sequence = long(&packet[8..]);
        if session == 0
            || (index != 0 && (session != self.session || sequence != self.sequence))
            || records > RECORDS
            || (!last && records != RECORDS)
            || (index != 0 && records == 0)
            || u16::from_le_bytes([packet[30], packet[31]]) != crc16(&packet[..30])
        {
            return None;
        }
        let end = 14 + records * 3;
        if packet[end..30].iter().any(|&byte| byte != 0) {
            return None;
        }
        let mut next_slot = self.next_slot as usize;
        let mut staged = [(0, 0); RECORDS];
        for (record, sample) in packet[14..end].chunks_exact(3).zip(&mut staged) {
            let slot = usize::from(record[0]);
            let raw = u16::from_le_bytes([record[1], record[2]]);
            if slot < next_slot || slot >= SLOTS || raw == 0 {
                return None;
            }
            *sample = (slot, raw);
            next_slot = slot + 1;
        }
        for &(slot, raw) in &staged[..records] {
            self.depth[slot] = raw;
        }
        self.session = session;
        self.sequence = sequence;
        self.next_page += 1;
        self.next_slot = next_slot as u32;
        self.complete = u8::from(last);
        Some(last)
    }
}

fn decode(reports: &[Packet]) -> Option<Travel> {
    if reports.is_empty() || reports.len() > MAX_PAGES {
        return None;
    }
    let mut state = Sparse::new();
    for (index, packet) in reports.iter().enumerate() {
        if state.append(packet)? != (index + 1 == reports.len()) {
            return None;
        }
    }
    Some(
        state
            .depth
            .map(|raw| ((u32::from(raw) * 1000 + 32767) / 65535) as u16),
    )
}

fn long(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ if crc & 1 != 0 { 0xedb8_8320 } else { 0 };
        }
    }
    !crc
}

fn dense_frame(input: &[u8], session: u32) -> Option<(u32, Travel, bool)> {
    if session == 0 {
        return None;
    }
    match input.len() {
        130 => {
            if input[0] != 1
                || input[1] & 1 == 0
                || input[1] & !3 != 0
                || input[2..4] == [0, 0]
                || long(&input[4..]) != session
                || long(&input[126..]) != crc32(&input[..126])
                || input[12..126].iter().any(|&value| value > 240)
            {
                return None;
            }
            let depth =
                core::array::from_fn(|slot| (u32::from(input[12 + slot]) * 65535 / 240) as u16);
            Some((long(&input[8..]), depth, false))
        }
        256 => {
            if input[..8] != [b'H', b'J', b'K', b'4', 1, 1, 0, 1]
                || long(&input[8..]) != session
                || input[20..22] == [0, 0]
                || input[22] != SLOTS as u8
                || input[23] & 1 == 0
                || input[23] & !3 != 0
                || long(&input[252..]) != crc32(&input[..252])
            {
                return None;
            }
            let depth = core::array::from_fn(|slot| {
                u16::from_le_bytes([input[24 + slot * 2], input[25 + slot * 2]])
            });
            Some((long(&input[12..]), depth, true))
        }
        _ => None,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_k4_sparse_append_v1(state: &mut Sparse, packet: &Packet) -> i32 {
    state.append(packet).map_or(-1, i32::from)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_k4_onboard_frame_v1(
    bytes: *const u8,
    size: usize,
    session: u32,
    sequence: &mut u32,
    missing: &mut u32,
    have_sequence: &mut u8,
    output: &mut Travel,
) -> u32 {
    if bytes.is_null() || !matches!(size, 130 | 256) {
        return 0;
    }
    // The Windows assembler supplies one fully assembled compact or dense frame.
    let input = unsafe { std::slice::from_raw_parts(bytes, size) };
    let Some((next_sequence, depth, track_missing)) = dense_frame(input, session) else {
        return 0;
    };
    if *have_sequence != 0 {
        let delta = next_sequence.wrapping_sub(*sequence);
        if delta == 0 || delta >= 0x8000_0000 {
            return 0;
        }
        if track_missing {
            *missing = missing.saturating_add(delta - 1);
        }
    }
    *sequence = next_sequence;
    *have_sequence = 1;
    *output = depth;
    1
}

/// Writes one checked read-only command into a writable 32-byte packet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_k4_depth_request_v1(travel: u32, output: *mut Packet) -> u32 {
    let Some(output) = (unsafe { output.as_mut() }) else {
        return 0;
    };
    let command = match travel {
        0 => STATUS,
        1 => DEPTH,
        _ => return 0,
    };
    *output = request(command);
    1
}

/// Checks a complete status reply for HJO1 in passive keyboard mode.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_k4_depth_status_v1(reply: *const Packet) -> u32 {
    u32::from(unsafe { reply.as_ref() }.is_some_and(is_passive))
}

/// Returns 0 for an invalid header, 1 for another page, or 2 for the last page.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_k4_depth_page_v1(reply: *const Packet, index: u32) -> u32 {
    match (unsafe { reply.as_ref() }).and_then(|packet| page_is_last(packet, index as usize)) {
        None => 0,
        Some(false) => 1,
        Some(true) => 2,
    }
}

/// Reads count complete packets and writes 114 normalized depths on success.
/// The readable reports and writable output must not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_k4_depth_decode_v1(
    reports: *const Packet,
    count: u32,
    output: *mut Travel,
) -> u32 {
    if reports.is_null() || count == 0 || count as usize > MAX_PAGES {
        return 0;
    }
    let Some(travel) = decode(unsafe { std::slice::from_raw_parts(reports, count as usize) })
    else {
        return 0;
    };
    let Some(output) = (unsafe { output.as_mut() }) else {
        return 0;
    };
    *output = travel;
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seal(packet: &mut Packet) {
        let crc = crc16(&packet[..30]);
        packet[30..].copy_from_slice(&crc.to_le_bytes());
    }

    fn page(index: u8, last: bool, values: &[(u8, u16)]) -> Packet {
        let mut packet = request(DEPTH);
        packet[2] = 1;
        packet[3] = CALIBRATED | if last { LAST } else { 0 };
        packet[4..8].copy_from_slice(&1u32.to_le_bytes());
        packet[8..12].copy_from_slice(&42123u32.to_le_bytes());
        packet[12] = index;
        packet[13] = values.len() as u8;
        for (record, &(slot, depth)) in packet[14..].chunks_exact_mut(3).zip(values) {
            record[0] = slot;
            record[1..3].copy_from_slice(&depth.to_le_bytes());
        }
        seal(&mut packet);
        packet
    }

    #[test]
    fn only_status_and_travel_requests_and_passive_status() {
        let mut status = [0; PACKET_BYTES];
        assert_eq!(unsafe { halljoy_k4_depth_request_v1(0, &mut status) }, 1);
        assert_eq!(&status[..2], &[0xa9, 0x70]);
        assert_eq!(unsafe { halljoy_k4_depth_request_v1(2, &mut status) }, 0);
        status[8..12].copy_from_slice(b"HJO1");
        assert!(is_passive(&status));
        status[16] = 1;
        assert!(!is_passive(&status));
        assert_eq!(unsafe { halljoy_k4_depth_request_v1(1, &mut status) }, 1);
        assert_eq!(status, request(0x7e));
    }

    #[test]
    fn sparse_frames_preserve_depth_and_clear_independent_releases() {
        assert_eq!(crc16(b"123456789"), 0x29b1);
        let first = page(
            0,
            false,
            &[
                (0, 65_535),
                (1, 16_384),
                (6, 32_768),
                (25, 50_000),
                (40, 1000),
            ],
        );
        let second = page(1, true, &[(80, 65_535), (113, 32_768)]);
        let travel = decode(&[first, second]).unwrap();
        assert_eq!(
            [travel[0], travel[1], travel[6], travel[25], travel[40]],
            [1000, 250, 500, 763, 15]
        );
        assert_eq!([travel[80], travel[113]], [1000, 500]);
        assert_eq!(travel.iter().filter(|&&value| value != 0).count(), 7);
        let release = decode(&[page(0, true, &[(6, 32_768)])]).unwrap();
        assert_eq!([release[0], release[6], release[113]], [0, 500, 0]);
        assert_eq!(decode(&[page(0, true, &[])]), Some([0; SLOTS]));
    }

    #[test]
    fn rejects_torn_invalid_and_incomplete_snapshots() {
        let first = page(
            0,
            false,
            &[(0, 1000), (1, 1000), (2, 1000), (3, 1000), (4, 1000)],
        );
        let last = page(1, true, &[(5, 65_535)]);
        assert!(decode(&[first]).is_none());
        let mut wrong_scan = last;
        wrong_scan[8] ^= 1;
        seal(&mut wrong_scan);
        assert!(decode(&[first, wrong_scan]).is_none());
        assert!(decode(&[first, page(1, true, &[(4, 1000)])]).is_none());
        assert!(decode(&[first, page(1, true, &[(114, 1000)])]).is_none());
        let mut bad_crc = last;
        bad_crc[15] ^= 1;
        let mut output = [17; SLOTS];
        let reports = [first, bad_crc];
        assert_eq!(
            unsafe { halljoy_k4_depth_decode_v1(reports.as_ptr(), 2, &mut output) },
            0
        );
        assert_eq!(output, [17; SLOTS]);
    }
}
