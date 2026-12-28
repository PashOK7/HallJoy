//! Lease and volatile profile upload for the HallJoy K4 HE firmware.
//! Transport adapters own USB re-enumeration and the identity check across it.
use super::{MAX_PAGES, Packet, Sparse, Transport, Travel, crc32, dense_frame, long};
use core::ffi::c_void;

#[path = "keychron_wire.rs"]
pub mod wire;
pub const CAP_KEEP_ALT_TAB: u8 = 32;
const DELTA: u8 = 64;
const PARK: u8 = 128;
pub const SIZES: [usize; 4] = [5044, 5100, 5328, 8400];
pub const MAX: usize = SIZES[3];

/// Byte 17 is the feature mask. The maximum volatile profile size in
/// bytes 18..19 independently identifies the HJP generation. Do not infer
/// profile support from the USB product or firmware build number.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Firmware {
    pub flags: u8,
    pub capacity: usize,
}

impl Firmware {
    pub fn from_status(packet: &Packet) -> Option<Self> {
        let flags = packet[17];
        let capacity = usize::from(u16::from_le_bytes([packet[18], packet[19]]));
        (flags & 2 != 0 && SIZES.contains(&capacity)).then_some(Self { flags, capacity })
    }

    pub fn thresholds(self) -> bool { self.capacity >= SIZES[2] }
    pub fn binding_curves(self) -> bool { self.capacity >= SIZES[3] }

    pub fn accepts(self, bytes: usize) -> Result<(), &'static str> {
        match SIZES.iter().position(|&n| n == bytes) {
            Some(_) if bytes <= self.capacity => Ok(()),
            Some(3) => Err("K4 HE: separate action curves require HJP4 firmware"),
            Some(2) => Err("K4 HE: button threshold requires HJP3 firmware"),
            Some(1) => Err("K4 HE: multiple keys per direction require HJP2 firmware"),
            _ => Err("K4 onboard profile rejected"),
        }
    }
}

#[test]
fn status_size_is_independent_of_optional_protocol_flags() {
    let mut reply = [0; 32];
    for flags in [2, 0x22, 0xff] {
        reply[17] = flags;
        for (generation, capacity) in SIZES.into_iter().enumerate() {
            reply[18..20].copy_from_slice(&(capacity as u16).to_le_bytes());
            let fw = Firmware::from_status(&reply).unwrap();
            assert_eq!(fw.thresholds(), generation >= 2);
            assert_eq!(fw.binding_curves(), generation >= 3);
            for (index, size) in SIZES.into_iter().enumerate() {
                assert_eq!(fw.accepts(size).is_ok(), index <= generation);
            }
            assert!(fw.accepts(1).is_err());
        }
    }
    reply[17] = 0x20;
    assert!(Firmware::from_status(&reply).is_none());
    reply[17] = 2;
    reply[18..20].copy_from_slice(&0xffffu16.to_le_bytes());
    assert!(Firmware::from_status(&reply).is_none());
}

pub trait Channel: Transport {
    fn reconnect(&mut self, revision: u16) -> bool;
}

#[repr(C)]
pub struct Committed {
    valid: bool,
    crc: u32,
    size: u32,
    wire: [u8; MAX],
}
impl Default for Committed {
    fn default() -> Self {
        Self {
            valid: false,
            crc: 0,
            size: 0,
            wire: [0; MAX],
        }
    }
}
#[repr(C)]
#[derive(Default)]
pub struct Session {
    heartbeat: u64,
    token: u32,
    sequence: u32,
    crc: u32,
    receiver: u32,
    scan: u32,
    stray: u32,
    size: u16,
    caps: u8,
    active: bool,
    seen: bool,
    status: u8,
    last: Packet,
}
fn put(packet: &mut Packet, offset: usize, value: u32) {
    packet[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}
fn packet(op: u8) -> Packet {
    let mut p = [0; 32];
    p[0] = 0xa9;
    p[1] = op;
    p
}
fn checked_wire(bytes: &[u8]) -> Option<u32> {
    let version = SIZES.iter().position(|&n| n == bytes.len())?;
    let end = bytes.len() - 4;
    let crc = long(&bytes[end..]);
    (bytes[..3] == *b"HJP"
        && bytes[3] == b'1' + version as u8
        && u16::from_le_bytes([bytes[4], bytes[5]]) as usize == bytes.len()
        && crc32(&bytes[..end]) == crc)
        .then_some(crc)
}
impl Session {
    pub fn active(&self) -> bool {
        self.active
    }
    pub fn capabilities(&self) -> u8 {
        self.caps
    }
    pub fn firmware(&self) -> Firmware {
        Firmware { flags: self.caps, capacity: usize::from(self.size) }
    }
    pub fn last_status(&self) -> u8 {
        self.status
    }
    pub fn owns_lease(&self) -> bool {
        self.token != 0
    }
    fn filter(
        &mut self,
        io: &mut impl Channel,
        mut reply: Packet,
        op: u8,
        budget: &mut usize,
    ) -> Option<Packet> {
        while reply[..2] != [0xa9, op] {
            if *budget == 0 || io.cancelled() {
                return None;
            }
            reply = io.read()?;
            *budget -= 1;
            self.stray = self.stray.saturating_add(1);
        }
        Some(reply)
    }
    fn query(&mut self, io: &mut impl Channel, mut tx: Packet, owned: bool) -> Option<Packet> {
        self.status = 255;
        if io.cancelled() {
            return None;
        }
        put(&mut tx, 4, self.token);
        let response = io.exchange(&tx)?;
        let reply = self.filter(io, response, tx[1], &mut 8)?;
        self.status = reply[2];
        self.last = reply;
        if reply[2] != 0
            || (owned && long(&reply[4..]) != self.token)
            || (!matches!(tx[1], 0x78 | 0x7b) && reply[8..12] != *b"HJO1")
        {
            return None;
        }
        Some(reply)
    }
    pub fn status(&mut self, io: &mut impl Channel) -> Option<Packet> {
        let mut tx = packet(0x70);
        tx[8] = 4;
        let p = self.query(io, tx, false)?;
        let size = u16::from_le_bytes([p[18], p[19]]);
        if !SIZES.contains(&(size as usize)) {
            return None;
        }
        self.size = size;
        self.caps = p[17];
        Some(p)
    }
    fn acquire(&mut self, io: &mut impl Channel) -> Option<()> {
        let mut tx = packet(0x71);
        tx[8..12].copy_from_slice(b"HJO1");
        let p = self.query(io, tx, false)?;
        if p[3] != 1 {
            return None;
        }
        self.token = long(&p[4..]);
        (self.token != 0).then_some(())
    }
    pub fn open(
        &mut self,
        io: &mut impl Channel,
        cache: &mut Committed,
        wire: &[u8],
    ) -> Option<()> {
        if self.owns_lease() {
            return None;
        }
        let crc = checked_wire(wire)?;
        let status = self.status(io)?;
        let parked = status[3] == 3 && status[16] != 0;
        if self.caps & 2 == 0
            || wire.len() > self.size as usize
            || (!parked && (status[3] != 0 || status[16] != 0))
        {
            return None;
        }
        self.acquire(io)?;
        if !parked && !io.reconnect(0x1213) {
            return None;
        }
        let p = self.status(io)?;
        if p[3] != 1
            || p[16] == 0
            || long(&p[4..]) != self.token
            || self.caps & 2 == 0
            || wire.len() > self.size as usize
        {
            return None;
        }
        self.upload(io, cache, wire, crc)?;
        let mut tx = packet(0x75);
        self.sequence = 1;
        put(&mut tx, 8, 1);
        if self.query(io, tx, true)?[3] != 2 {
            return None;
        }
        self.active = true;
        self.receiver = self.token;
        self.seen = false;
        self.heartbeat = io.now_ms();
        Some(())
    }
    pub fn keep_alive(&mut self, io: &mut impl Channel) -> Option<()> {
        if io.cancelled() {
            return None;
        }
        if !self.active || io.now_ms().saturating_sub(self.heartbeat) < 80 {
            return Some(());
        }
        self.sequence = self.sequence.checked_add(1)?;
        let mut tx = packet(0x76);
        put(&mut tx, 8, self.sequence);
        if self.query(io, tx, true)?[3] != 2 {
            return None;
        }
        self.heartbeat = io.now_ms();
        Some(())
    }
    pub fn update(
        &mut self,
        io: &mut impl Channel,
        cache: &mut Committed,
        wire: &[u8],
    ) -> Option<()> {
        self.update_committed(io, cache, wire).map(|_| ())
    }
    /// True only after a validated COMMIT. A cache hit services the
    /// heartbeat but does not invalidate the firmware's last XInput report.
    pub fn update_committed(
        &mut self,
        io: &mut impl Channel,
        cache: &mut Committed,
        wire: &[u8],
    ) -> Option<bool> {
        if !self.active || wire.len() > self.size as usize {
            return None;
        }
        let crc = checked_wire(wire)?;
        if crc == self.crc
            && cache.valid
            && cache.size as usize == wire.len()
            && cache.wire[..wire.len()] == *wire
        {
            return self.keep_alive(io).map(|_| false);
        }
        self.upload(io, cache, wire, crc).map(|_| true)
    }
    fn upload(
        &mut self,
        io: &mut impl Channel,
        cache: &mut Committed,
        wire: &[u8],
        crc: u32,
    ) -> Option<()> {
        let delta = self.caps & DELTA != 0 && cache.valid && cache.size as usize == wire.len();
        cache.valid = false;
        if !delta || self.send(io, Some(cache), wire, crc).is_none() {
            self.send(io, None, wire, crc)?;
        }
        cache.wire[..wire.len()].copy_from_slice(wire);
        cache.size = wire.len() as u32;
        cache.crc = crc;
        cache.valid = true;
        self.crc = crc;
        Some(())
    }
    fn send(
        &mut self,
        io: &mut impl Channel,
        base: Option<&Committed>,
        wire: &[u8],
        crc: u32,
    ) -> Option<()> {
        let mut tx = packet(0x72);
        if let Some(base) = base {
            tx[8] = 1;
            put(&mut tx, 12, base.crc);
        }
        self.keep_alive(io)?;
        self.query(io, tx, true)?;
        for (i, chunk) in wire.chunks(21).enumerate() {
            let offset = i * 21;
            if base.is_some_and(|b| b.wire[offset..offset + chunk.len()] == *chunk) {
                continue;
            }
            self.keep_alive(io)?;
            let mut tx = packet(0x73);
            tx[8..10].copy_from_slice(&(offset as u16).to_le_bytes());
            tx[10] = chunk.len() as u8;
            tx[11..11 + chunk.len()].copy_from_slice(chunk);
            self.query(io, tx, true)?;
        }
        self.keep_alive(io)?;
        let p = self.query(io, packet(0x74), true)?;
        (p[17] & 1 != 0 && long(&p[12..]) == crc).then_some(())
    }
    fn reset(&mut self) {
        self.token = 0;
        self.sequence = 0;
        self.crc = 0;
        self.active = false;
        self.receiver = 0;
        self.seen = false;
    }
    pub fn stop(&mut self, io: &mut impl Channel, park: bool) -> bool {
        if !self.owns_lease() {
            self.active = false;
            return true;
        }
        if park && self.caps & PARK != 0 {
            let mut tx = packet(0x77);
            tx[8] = 1;
            for _ in 0..2 {
                if self.query(io, tx, true).is_some_and(|p| p[3] == 3) {
                    self.reset();
                    return true;
                }
            }
        }
        let ack = self
            .query(io, packet(0x77), true)
            .is_some_and(|p| p[3] == 0);
        self.active = false;
        if !io.reconnect(0x1212) || !self.status(io).is_some_and(|p| p[3] == 0 && p[16] == 0) {
            return false;
        }
        self.reset();
        ack
    }
    pub fn release_parked(&mut self, io: &mut impl Channel) -> Option<()> {
        if self.owns_lease() {
            return None;
        }
        if self.status(io)?[3] != 3 {
            return Some(());
        }
        self.acquire(io)?;
        let stopped = self
            .query(io, packet(0x77), true)
            .is_some_and(|p| p[3] == 0);
        self.reset();
        stopped.then_some(())
    }
    pub fn pad(&mut self, io: &mut impl Channel) -> Option<[u8; 20]> {
        self.keep_alive(io)?;
        let p = self.query(io, packet(0x7a), self.active)?;
        p[12..].try_into().ok()
    }
    fn accept(&mut self, session: u32, seq: u32, values: Travel) -> Option<Travel> {
        if session == 0 || (self.active && session != self.token) {
            return None;
        }
        if self.seen
            && self.receiver == session
            && !matches!(seq.wrapping_sub(self.scan), 1..=0x7fff_ffff)
        {
            return None;
        }
        self.receiver = session;
        self.scan = seq;
        self.seen = true;
        Some(values)
    }
    pub fn depth(&mut self, io: &mut impl Channel) -> Option<Travel> {
        self.keep_alive(io)?;
        let started = io.now_ms();
        let mut budget = 8;
        if self.caps & 16 != 0 {
            let mut tx = packet(0x7e);
            put(&mut tx, 4, self.token);
            let mut frame = Sparse::new();
            for i in 0..MAX_PAGES {
                let p = if i == 0 {
                    io.exchange(&tx)?
                } else {
                    io.read()?
                };
                let p = self.filter(io, p, 0x7e, &mut budget)?;
                if io.cancelled() || io.now_ms().saturating_sub(started) > 200 {
                    return None;
                }
                if frame.append(&p)? {
                    return self.accept(frame.session, frame.sequence, frame.depth);
                }
            }
            return None;
        }
        let burst = self.caps & 4 != 0;
        let mut data = [0; 256];
        let bytes = if burst { 130 } else { 256 };
        let mut generation = 0;
        for (i, chunk) in data[..bytes].chunks_mut(22).enumerate() {
            let p = if burst && i != 0 {
                let p = io.read()?;
                self.filter(io, p, 0x7b, &mut budget)?
            } else {
                self.keep_alive(io)?;
                let mut tx = packet(if burst { 0x7b } else { 0x78 });
                tx[2] = i as u8;
                self.query(io, tx, self.active)?
            };
            if i == 0 {
                generation = long(&p[4..])
            }
            if io.cancelled()
                || io.now_ms().saturating_sub(started) > 200
                || p[2] != 0
                || long(&p[4..]) != generation
                || p[8] as usize != i
                || p[9] as usize != chunk.len()
            {
                return None;
            }
            chunk.copy_from_slice(&p[10..10 + chunk.len()]);
        }
        let session = long(&data[if burst { 4 } else { 8 }..]);
        let (seq, values, _) = dense_frame(&data[..bytes], session)?;
        self.accept(session, seq, values)
    }
}

// The C++ transport borrows its owner synchronously. All buffers have fixed
// lengths, including the zero-padded profile and the scratch output.
type Context = *mut c_void;
#[repr(C)]
struct Host {
    ctx: Context,
    now: extern "C" fn(Context) -> u64,
    cancelled: extern "C" fn(Context) -> bool,
    exchange: extern "C" fn(Context, *const u8, *mut u8) -> bool,
    read: extern "C" fn(Context, *mut u8) -> bool,
    reconnect: extern "C" fn(Context, u16) -> bool,
}
impl Transport for Host {
    fn now_ms(&self) -> u64 {
        (self.now)(self.ctx)
    }
    fn cancelled(&self) -> bool {
        (self.cancelled)(self.ctx)
    }
    fn flush_read_queue(&mut self) -> bool {
        false
    }
    fn exchange(&mut self, p: &Packet) -> Option<Packet> {
        let mut r = [0; 32];
        (self.exchange)(self.ctx, p.as_ptr(), r.as_mut_ptr()).then_some(r)
    }
    fn read(&mut self) -> Option<Packet> {
        let mut r = [0; 32];
        (self.read)(self.ctx, r.as_mut_ptr()).then_some(r)
    }
}
impl Channel for Host {
    fn reconnect(&mut self, revision: u16) -> bool {
        (self.reconnect)(self.ctx, revision)
    }
}
#[unsafe(no_mangle)]
extern "C" fn halljoy_k4_control_v1(
    s: &mut Session,
    io: &mut Host,
    op: u8,
    reply: &mut Packet,
) -> bool {
    match op {
        0x70 => s.status(io).map(|p| *reply = p).is_some(),
        0x76 => s.keep_alive(io).is_some(),
        0x77 => s.stop(io, false),
        0x7a => s.pad(io).map(|p| reply[..20].copy_from_slice(&p)).is_some(),
        1 => s.stop(io, true),
        2 => s.release_parked(io).is_some(),
        _ => false,
    }
}
#[unsafe(no_mangle)]
extern "C" fn halljoy_k4_upload_v1(
    s: &mut Session,
    io: &mut Host,
    cache: &mut Committed,
    wire: &[u8; MAX],
    size: usize,
    update: bool,
) -> bool {
    let Some(bytes) = wire.get(..size) else {
        return false;
    };
    if update {
        s.update(io, cache, bytes)
    } else {
        s.open(io, cache, bytes)
    }
    .is_some()
}
#[unsafe(no_mangle)]
extern "C" fn halljoy_k4_telemetry_v1(s: &mut Session, io: &mut Host, out: &mut Travel) -> bool {
    s.depth(io).map(|v| *out = v).is_some()
}
const _: () = {
    assert!(size_of::<Session>() == 72);
    assert!(size_of::<Committed>() == 8412);
};

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Replay {
        time: u64,
        requests: Vec<u8>,
        reply: Packet,
        queued: Vec<Packet>,
        cancelled: bool,
    }
    impl Transport for Replay {
        fn now_ms(&self) -> u64 {
            self.time
        }
        fn cancelled(&self) -> bool {
            self.cancelled
        }
        fn flush_read_queue(&mut self) -> bool {
            true
        }
        fn exchange(&mut self, p: &Packet) -> Option<Packet> {
            self.requests.push(p[1]);
            Some(self.reply)
        }
        fn read(&mut self) -> Option<Packet> {
            self.queued.pop()
        }
    }
    impl Channel for Replay {
        fn reconnect(&mut self, _: u16) -> bool {
            panic!("unexpected reconnect")
        }
    }
    fn running() -> Session {
        Session {
            active: true,
            token: 34,
            sequence: 1,
            ..Default::default()
        }
    }
    #[test]
    fn lease_heartbeat_deadline_cancellation_and_foreign_session() {
        let mut s = running();
        let mut io = Replay {
            time: 79,
            reply: packet(0x76),
            ..Default::default()
        };
        io.reply[3] = 2;
        put(&mut io.reply, 4, 34);
        io.reply[8..12].copy_from_slice(b"HJO1");
        assert!(s.keep_alive(&mut io).is_some());
        assert!(io.requests.is_empty());
        io.time = 80;
        assert!(s.keep_alive(&mut io).is_some());
        assert_eq!(s.sequence, 2);
        io.time = 160;
        io.cancelled = true;
        assert!(s.keep_alive(&mut io).is_none());
        assert_eq!(io.requests, [0x76]);
        io.cancelled = false;
        put(&mut io.reply, 4, 35);
        assert!(s.keep_alive(&mut io).is_none());
        assert_eq!(s.heartbeat, 80);
    }
    #[test]
    fn stale_reports_are_bounded_and_scan_wrap_is_forward() {
        let mut s = running();
        let mut io = Replay {
            reply: packet(0x78),
            ..Default::default()
        };
        let mut pad = packet(0x7a);
        put(&mut pad, 4, 34);
        pad[8..12].copy_from_slice(b"HJO1");
        pad[12..14].copy_from_slice(&[0, 20]);
        io.queued.push(pad);
        io.queued.extend([packet(0x78); 8]);
        assert!(s.pad(&mut io).is_none());
        assert_eq!(io.queued.len(), 1);
        assert_eq!(s.pad(&mut io).unwrap()[1], 20);
        for (id, seq, ok) in [
            (34, u32::MAX, true),
            (34, 0, true),
            (34, 0, false),
            (34, u32::MAX, false),
            (33, 1, false),
            (34, 1, true),
        ] {
            assert_eq!(s.accept(id, seq, [0; super::super::SLOTS]).is_some(), ok);
        }
    }
}
