//! Read-only HJO1 sessions in the K4 HE's keyboard mode.

use core::ffi::c_void;

#[path = "keychron_onboard.rs"]
pub mod onboard;

const STATUS: u8 = 0x70;
const DEPTH: u8 = 0x7e;
pub const PACKET_BYTES: usize = 32;
pub const SLOTS: usize = 6 * 19;
const RECORDS: usize = 5;
const MAX_PAGES: usize = SLOTS.div_ceil(RECORDS);
const CALIBRATED: u8 = 1;
const LAST: u8 = 2;
const FRAME_BUDGET_MS: u64 = 200;

pub type Packet = [u8; PACKET_BYTES];
pub type Travel = [u16; SLOTS];

pub(crate) const fn request(command: u8) -> Packet {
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

    #[cfg(test)]
    fn normalized(self) -> Travel {
        self.depth
            .map(|raw| ((u32::from(raw) * 1000 + 32767) / 65535) as u16)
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

/// A transport for one opened HID collection. Packets exclude the report ID.
/// The adapter owns I/O deadlines, framing, cancellation and the device handle.
pub trait Transport {
    fn now_ms(&self) -> u64;
    fn digital_keys(&mut self, _down: &mut [bool; crate::KEY_COUNT]) {}
    fn cancelled(&self) -> bool;
    fn flush_read_queue(&mut self) -> bool;
    fn exchange(&mut self, request: &Packet) -> Option<Packet>;
    fn read(&mut self) -> Option<Packet>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum SessionError {
    Unverified = 1,
    Cancelled = 2,
    Flush = 3,
    Exchange = 4,
    Status = 5,
    Read = 6,
    FrameDeadline = 7,
    InvalidFrame = 8,
}

/// Session state for one open handle. Use a fresh session after reopening.
#[derive(Default)]
#[repr(C)]
pub struct Session {
    verified: u8,
}

fn check_cancel(transport: &impl Transport) -> Result<(), SessionError> {
    if transport.cancelled() {
        Err(SessionError::Cancelled)
    } else {
        Ok(())
    }
}

fn exchange(transport: &mut impl Transport, command: u8) -> Result<Packet, SessionError> {
    check_cancel(transport)?;
    let flushed = transport.flush_read_queue();
    check_cancel(transport)?;
    if !flushed {
        return Err(SessionError::Flush);
    }
    let reply = transport.exchange(&request(command));
    check_cancel(transport)?;
    reply.ok_or(SessionError::Exchange)
}

fn check_deadline(transport: &impl Transport, start: u64) -> Result<(), SessionError> {
    if transport.now_ms().saturating_sub(start) > FRAME_BUDGET_MS {
        Err(SessionError::FrameDeadline)
    } else {
        Ok(())
    }
}

fn read_snapshot(transport: &mut impl Transport) -> Result<Travel, SessionError> {
    let start = transport.now_ms();
    let mut reply = exchange(transport, DEPTH)?;
    let mut snapshot = Sparse::new();
    loop {
        check_deadline(transport, start)?;
        if snapshot.append(&reply).ok_or(SessionError::InvalidFrame)? {
            check_cancel(transport)?;
            return Ok(snapshot.depth);
        }
        check_cancel(transport)?;
        let next = transport.read();
        check_cancel(transport)?;
        reply = next.ok_or(SessionError::Read)?;
    }
}

impl Session {
    pub fn prove_passive(&mut self, transport: &mut impl Transport) -> Result<(), SessionError> {
        self.prove_capabilities(transport).map(|_| ())
    }

    pub fn prove_capabilities(&mut self, transport: &mut impl Transport) -> Result<bool, SessionError> {
        self.prove_firmware(transport).map(|firmware| firmware.is_some())
    }

    pub fn prove_firmware(&mut self, transport: &mut impl Transport) -> Result<Option<onboard::Firmware>, SessionError> {
        self.verified = 0;
        let reply = exchange(transport, STATUS)?;
        if !is_passive(&reply) {
            return Err(SessionError::Status);
        }
        self.verified = 1;
        Ok(onboard::Firmware::from_status(&reply))
    }

    /// One proof per open transport. Never publish a partial snapshot or a
    /// reply that crossed cancellation. Every exit invalidates the proof.
    pub fn pump<E>(
        &mut self,
        transport: &mut impl Transport,
        mut deliver: impl FnMut(&[f32; SLOTS]) -> Result<(), E>,
    ) -> Result<SessionError, E> {
        loop {
            let frame = match self.read_depths(transport) {
                Ok(frame) => frame,
                Err(error) => return Ok(error),
            };
            if transport.cancelled() {
                self.verified = 0;
                return Ok(SessionError::Cancelled);
            }
            if let Err(failure) = deliver(&frame) {
                self.verified = 0;
                return Err(failure);
            }
        }
    }

    pub fn read_depths(&mut self, transport: &mut impl Transport) -> Result<[f32; SLOTS], SessionError> {
        self.read_raw(transport).map(|raw| raw.map(|value| f32::from(value) / 65535.0))
    }

    pub fn read_frame(&mut self, transport: &mut impl Transport) -> Result<Travel, SessionError> {
        self.read_raw(transport).map(|raw| raw.map(|value| ((u32::from(value) * 1000 + 32767) / 65535) as u16))
    }

    fn read_raw(&mut self, transport: &mut impl Transport) -> Result<Travel, SessionError> {
        if self.verified != 1 {
            return Err(SessionError::Unverified);
        }
        let frame = read_snapshot(transport);
        if frame.is_err() {
            self.verified = 0;
        }
        frame
    }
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

/// Synchronous bridge for the Windows host. The platform owns the context
/// and must provide valid callbacks which do not unwind across this ABI.
#[repr(C)]
pub struct SessionPort {
    context: *mut c_void,
    now: extern "C" fn(*mut c_void) -> u64,
    cancelled: extern "C" fn(*mut c_void) -> u32,
    flush: extern "C" fn(*mut c_void) -> u32,
    exchange: extern "C" fn(*mut c_void, &Packet, &mut Packet) -> u32,
    read: extern "C" fn(*mut c_void, &mut Packet) -> u32,
}

impl Transport for &SessionPort {
    fn now_ms(&self) -> u64 {
        (self.now)(self.context)
    }

    fn cancelled(&self) -> bool {
        (self.cancelled)(self.context) != 0
    }

    fn flush_read_queue(&mut self) -> bool {
        (self.flush)(self.context) != 0
    }

    fn exchange(&mut self, request: &Packet) -> Option<Packet> {
        let mut reply = [0; PACKET_BYTES];
        ((self.exchange)(self.context, request, &mut reply) != 0).then_some(reply)
    }

    fn read(&mut self) -> Option<Packet> {
        let mut reply = [0; PACKET_BYTES];
        ((self.read)(self.context, &mut reply) != 0).then_some(reply)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_k4_session_prove_v1(
    session: &mut Session,
    mut port: &SessionPort,
) -> u32 {
    session
        .prove_passive(&mut port)
        .err()
        .map_or(0, |error| error as u32)
}

/// Writes a complete normalized snapshot. An error leaves output untouched.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_k4_session_read_v1(
    session: &mut Session,
    mut port: &SessionPort,
    output: &mut Travel,
) -> u32 {
    match session.read_frame(&mut port) {
        Ok(travel) => {
            *output = travel;
            0
        }
        Err(error) => error as u32,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_k4_session_read_depth_v2(
    session: &mut Session,
    mut port: &SessionPort,
    output: &mut [f32; SLOTS],
) -> u32 {
    match session.read_depths(&mut port) {
        Ok(depths) => { *output = depths; 0 }
        Err(error) => error as u32,
    }
}

// Both callbacks and the frame borrow are synchronous. Nothing escapes this call.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_k4_pump_v1(
    session: &mut Session,
    mut port: &SessionPort,
    context: *mut c_void,
    publish: extern "C" fn(*mut c_void, &[f32; SLOTS]),
) -> u32 {
    let Ok(reason) = session.pump(&mut port, |depths| {
        publish(context, depths);
        Ok::<_, std::convert::Infallible>(())
    });
    reason as u32
}

#[cfg(any(test,feature="portable-hid-catalog"))]
mod synthetic {
    use super::*;

    pub(super) fn seal(packet: &mut Packet) {
        let crc = crc16(&packet[..30]);
        packet[30..].copy_from_slice(&crc.to_le_bytes());
    }

    pub(super) fn page(index: u8, last: bool, values: &[(u8, u16)]) -> Packet {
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

}

#[cfg(all(feature="portable-hid-catalog", not(target_arch="wasm32")))]
#[path="qualification/k4_depth.rs"]
pub(crate) mod fixture;

#[cfg(test)]
mod tests {
    use super::{*,synthetic::*};

    fn decode(reports: &[Packet]) -> Option<Travel> {
        let (last, pages) = reports.split_last()?;
        let mut snapshot = Sparse::new();
        for packet in pages {
            if snapshot.append(packet)? {
                return None;
            }
        }
        snapshot.append(last)?.then(|| snapshot.normalized())
    }

    #[test]
    fn shared_session_requires_fresh_proof_after_transport_loss() {
        struct Script {
            responses: std::collections::VecDeque<Packet>,
            requests: Vec<u8>,
            flushes: u32,
            stopped: bool,
        }

        impl Transport for Script {
            fn now_ms(&self) -> u64 {
                100
            }

            fn cancelled(&self) -> bool {
                self.stopped
            }

            fn flush_read_queue(&mut self) -> bool {
                self.flushes += 1;
                true
            }

            fn exchange(&mut self, packet: &Packet) -> Option<Packet> {
                self.requests.push(packet[1]);
                self.responses.pop_front()
            }

            fn read(&mut self) -> Option<Packet> {
                self.responses.pop_front()
            }
        }

        let mut status = request(STATUS);
        status[8..12].copy_from_slice(b"HJO1");
        let first = page(
            0,
            false,
            &[(0, 1000), (1, 2000), (2, 3000), (3, 4000), (4, 5000)],
        );
        let mut transport = Script {
            responses: [status, first].into(),
            requests: Vec::new(),
            flushes: 0,
            stopped: false,
        };
        let mut session = Session::default();
        assert_eq!(
            session.read_frame(&mut transport),
            Err(SessionError::Unverified)
        );
        assert_eq!(session.prove_passive(&mut transport), Ok(()));
        assert_eq!(session.read_frame(&mut transport), Err(SessionError::Read));
        assert_eq!(
            session.read_frame(&mut transport),
            Err(SessionError::Unverified)
        );
        assert_eq!(transport.requests, [STATUS, DEPTH]);
        assert_eq!(transport.flushes, 2);

        transport.responses.extend([status, page(0, true, &[])]);
        assert_eq!(session.prove_passive(&mut transport), Ok(()));
        assert_eq!(session.read_frame(&mut transport), Ok([0; SLOTS]));
        transport.stopped = true;
        assert_eq!(
            session.read_frame(&mut transport),
            Err(SessionError::Cancelled)
        );
        assert_eq!(transport.requests, [STATUS, DEPTH, STATUS, DEPTH]);
        assert_eq!(transport.flushes, 4);
    }

    #[test]
    fn recognizes_only_passive_hjo1() {
        let mut status = request(STATUS);
        status[8..12].copy_from_slice(b"HJO1");
        assert!(is_passive(&status));
        status[16] = 1;
        assert!(!is_passive(&status));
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
        assert!(decode(&[first, bad_crc]).is_none());
    }
}
