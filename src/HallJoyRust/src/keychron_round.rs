//! One read-only Keychron/Lemokey transaction. Both hosts keep ownership
//! of the physical handle. Only a complete reply replaces a travel frame.
use crate::{
    keychron::{self, Matrix, Packet, StockTravel, TravelProtocol},
    keychron_depth::{SessionPort, Transport},
};

pub(crate) const MAX_SLOTS: usize = 6 * 22;
const MAX_PAGES: usize = MAX_SLOTS / 30 + 1;
const REPLY_MS: u64 = 200;

fn receive(
    transport: &mut impl Transport,
    start: u64,
    command: &Packet,
    mut first: Option<Packet>,
    accepts: impl Fn(&Packet) -> bool,
) -> Option<Packet> {
    for _ in 0..8 {
        if transport.cancelled() || transport.now_ms().saturating_sub(start) >= REPLY_MS {
            break;
        }
        let next = first.take().or_else(|| transport.read())?;
        if transport.now_ms().saturating_sub(start) < REPLY_MS
            && next[..2] == command[..2]
            && accepts(&next)
        {
            return Some(next);
        }
    }
    None
}

fn exchange_where(
    transport: &mut impl Transport,
    command: &Packet,
    accepts: impl Fn(&Packet) -> bool,
) -> Option<Packet> {
    if transport.cancelled() || !transport.flush_read_queue() {
        return None;
    }
    let start = transport.now_ms();
    let first = transport.exchange(command)?;
    receive(transport, start, command, Some(first), accepts)
}

fn exchange(transport: &mut impl Transport, command: &Packet) -> Option<Packet> {
    exchange_where(transport, command, |_| true)
}

pub(crate) fn far(transport: &mut impl Transport, matrix: Matrix, depths: &mut [f32]) -> bool {
    if transport.cancelled() || !transport.flush_read_queue() {
        return false;
    }
    let start = transport.now_ms();
    let command = keychron::far_request();
    let Some(first) = transport.exchange(&command) else {
        return false;
    };
    let mut next = Some(first);
    let mut packets = [[0; 32]; MAX_PAGES];
    let count = matrix.far_pages();
    for target in &mut packets[..count] {
        let Some(reply) = receive(transport, start, &command, next.take(), |_| true) else {
            return false;
        };
        *target = reply;
    }
    let mut pages: [&[u8]; MAX_PAGES] = [&[]; MAX_PAGES];
    for (page, packet) in pages.iter_mut().zip(packets.iter()) {
        *page = packet;
    }
    !transport.cancelled() && matrix.decode_far(&pages[..count], depths)
}

pub(crate) fn legacy(
    transport: &mut impl Transport,
    hids: &[u16],
    down: &[u8; MAX_SLOTS],
    matrix: Matrix,
    group: usize,
    stock: StockTravel,
    depths: &mut [f32],
    active: &mut [u8; MAX_SLOTS],
) -> bool {
    let mut next_active = *active;
    let mut next = [0.0; MAX_SLOTS];
    next[..depths.len()].copy_from_slice(depths);
    for (slot, &key) in hids.iter().enumerate() {
        if key == 0 || (down[slot] == 0 && active[slot] == 0 && slot / 4 != group) {
            continue;
        }
        let request = matrix.legacy_request(slot).expect("catalog slot in bounds");
        let Some((is_active, depth)) = exchange_where(transport, &request, |report| {
            stock.sample(&request, report).is_some()
        })
        .and_then(|report| stock.sample(&request, &report)) else {
            return false;
        };
        next_active[slot] = is_active;
        next[slot] = depth;
    }
    if transport.cancelled() {
        return false;
    }
    *active = next_active;
    depths.copy_from_slice(&next[..depths.len()]);
    true
}

pub(crate) fn open(
    transport: &mut impl Transport,
    id: (u16, u16),
    far_only: bool,
) -> Result<Option<StockTravel>, Option<u8>> {
    let version = exchange(transport, &keychron::version_request()).ok_or(None)?;
    match keychron::decode_version(&version) {
        Some(TravelProtocol::Far) => Ok(None),
        Some(TravelProtocol::Legacy { version: v }) if !far_only => {
            StockTravel::open(id, &version, |r| exchange(transport, r))
                .map(Some)
                .ok_or(Some(v))
        }
        _ => Err(Some(0)),
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_keychron_open_v2(
    mut port: &SessionPort,
    vid: u16,
    pid: u16,
    far_only: bool,
    stock: &mut StockTravel,
    version: &mut u8,
) -> u32 {
    match open(&mut port, (vid, pid), far_only) {
        Ok(None) => 1,
        Ok(Some(cfg)) => {
            *stock = cfg;
            2
        }
        Err(v) => {
            *version = v.unwrap_or(0);
            0
        }
    }
}

// The host supplies rows*columns entries in hids and full-size buffers for
// active, down and travel. No callback may retain them after the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_keychron_round_v2(
    mut port: &SessionPort,
    rows: u8,
    columns: u8,
    hids: *const u16,
    protocol: u32,
    stock: &StockTravel,
    group: &mut u32,
    down: &[u8; MAX_SLOTS],
    active: &mut [u8; MAX_SLOTS],
    depths: &mut [f32; MAX_SLOTS],
) -> bool {
    let Some(matrix) = Matrix::new(rows, columns) else {
        return false;
    };
    if hids.is_null() || matrix.slots() > MAX_SLOTS {
        return false;
    }
    let depths = &mut depths[..matrix.slots()];
    if protocol == 1 {
        return far(&mut port, matrix, depths);
    }
    if protocol != 2 {
        return false;
    }
    // SAFETY: the model table is immutable for this call and its length was
    // validated by the native catalog before the session opened.
    let hids = unsafe { std::slice::from_raw_parts(hids, matrix.slots()) };
    if !legacy(
        &mut port,
        hids,
        down,
        matrix,
        *group as usize,
        *stock,
        depths,
        active,
    ) {
        return false;
    }
    *group = group.wrapping_add(1) % matrix.slots().div_ceil(4) as u32;
    true
}
