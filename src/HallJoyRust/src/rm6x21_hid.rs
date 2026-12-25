use std::{io, time::Duration};

use super::{Output, Publisher, Transport, depth_frame, error};
use crate::{
    Depths,
    aula::{
        halljoy_win_max_checksum, win_max_payload,
        round::{self, Factory, Fault, SLOTS, published},
    },
};

pub const COLLECTION: u32 = 0xffa0_0001;
const PAYLOAD: usize = 64;
pub fn report(id:u8,size:usize)->bool{id==0&&size==PAYLOAD}
const WIDTH: usize = 21;
const WAIT: Duration = Duration::from_secs(1);
const REFRESH: Duration = Duration::from_secs(2);

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/win_max_boards.rs"));

pub fn board(id: (u16, u16)) -> Option<u32> {
    BOARDS
        .iter()
        .find_map(|&(key, board)| (key == id).then_some(board))
}

pub fn family_label(label: &str) -> bool {
    let label = label.to_ascii_lowercase();
    ["aula", "sparkplayjoy", "spark play joy"]
        .iter()
        .any(|token| label.contains(token))
}

fn command(op: u8, payload: &[u8]) -> [u8; PAYLOAD] {
    let mut report = [0; PAYLOAD];
    let length = payload.len() as u8;
    let last = payload.last().copied().unwrap_or_default();
    report[..4].copy_from_slice(&[0x5c, length, op, halljoy_win_max_checksum(length, op, last)]);
    report[4..4 + payload.len()].copy_from_slice(payload);
    report
}

fn transact<const N: usize>(
    io: &mut impl Transport,
    op: u8,
    tx: &[u8],
    matches_first: impl Fn(&[u8]) -> bool,
) -> io::Result<Option<[u8; N]>> {
    if io.cancelled() {
        return Ok(None);
    }
    io.discard_pending()?;
    let deadline = io.now() + WAIT;
    io.write(&command(op, tx), Output::Interrupt)?;
    let mut stream = [0; 192];
    for (index, block) in stream
        .chunks_exact_mut(PAYLOAD)
        .take((N + 4).div_ceil(PAYLOAD))
        .enumerate()
    {
        let bytes = io.read(block, deadline)?;
        if io.cancelled() {
            return Ok(None);
        }
        match bytes {
            None => {
                return Err(error(
                    io::ErrorKind::TimedOut,
                    "RM 6x21 response incomplete",
                ));
            }
            Some(PAYLOAD) => {}
            Some(_) => return Err(error(io::ErrorKind::InvalidData, "short RM 6x21 report")),
        }
        if index == 0 && (block[..3] != [0x5c, N as u8, op | 0x80] || !matches_first(&block[4..])) {
            return Err(error(
                io::ErrorKind::InvalidData,
                "unexpected RM 6x21 response header",
            ));
        }
    }
    let payload = win_max_payload(&stream, op)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| {
            error(
                io::ErrorKind::InvalidData,
                "invalid RM 6x21 response checksum",
            )
        })?;
    Ok(Some(payload))
}

fn identity(reply: &[u8; 60], expected: Option<u32>) -> bool {
    let product = u32::from_le_bytes(reply[1..5].try_into().unwrap());
    let printable = |bytes: &[u8]| {
        bytes.iter().all(|b| *b == 0 || (0x20..=0x7e).contains(b)) && bytes.iter().any(|&b| b != 0)
    };
    (match expected {
        Some(id) => product == id,
        None => product != 0 && reply[5..8] == [0xc0, 1, 0],
    }) && reply[0] == 0
        && [8, 25, 42].into_iter().all(|index| reply[index] == 16)
        && reply[59] == 255
        && (expected == Some(0x02040101)
            || (reply[26..31] == *b"App V"
                && printable(&reply[26..36])
                && printable(&reply[43..50])))
}

fn read_factory(io: &mut impl Transport) -> io::Result<Option<Factory>> {
    let mut keys = [0; SLOTS];
    for (pair, rows) in keys.chunks_exact_mut(WIDTH * 2).enumerate() {
        let row = (pair * 2) as u8;
        let reply = transact::<45>(io, 0x2b, &[0, row, row + 1], |p| {
            p[0] == 0 && p[1] == row && p[23] == row + 1
        })?;
        let Some(reply) = reply else {
            return Ok(None);
        };
        rows[..WIDTH].copy_from_slice(&reply[2..23]);
        rows[WIDTH..].copy_from_slice(&reply[24..45]);
    }
    let mut seen = [false; 256];
    let mut count = 0;
    for key in keys.into_iter().filter(|&key| key != 0) {
        if std::mem::replace(&mut seen[usize::from(key)], true) {
            return Err(error(
                io::ErrorKind::InvalidData,
                "duplicate RM 6x21 factory position",
            ));
        }
        count += 1;
    }
    if count < 2 || !keys.iter().any(|&key| (4..=0xe7).contains(&key)) {
        return Err(error(
            io::ErrorKind::InvalidData,
            "RM 6x21 factory matrix has no keyboard geometry",
        ));
    }
    Ok(Some(keys))
}

fn complete<T>(result: Result<T, Fault<io::Error>>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(Fault::Transport(e)) => Err(e),
        Err(Fault::Cancelled) => Ok(None),
        Err(fault) => Err(error(io::ErrorKind::InvalidData, match fault {
            Fault::Map(_) => "RM 6x21 invalid Fn0 map",
            Fault::Unstable => "RM 6x21 map changed while reading",
            Fault::Range(_) => "RM 6x21 travel out of range",
            _ => "invalid RM 6x21 travel half",
        })),
    }
}

fn active_map(io: &mut impl Transport, board: u32, factory: &Factory) -> io::Result<Option<round::Matrix>> {
    complete(round::active(board, factory, |_, query| {
        transact(io, 0x23, query, |p| p[0] == 0 && p[2] == 0)
    })).map(|result| result.map(|functions| functions.map(published)))
}

pub fn layout(board: u32) -> Option<&'static str> {
    Some(match board {
        0x02040101 => "Dark Project ALU87B Gamma ANSI",
        0x06021901 => "Aula WIN 68 HE PRO / MAX ANSI",
        0x06050409 => "Aula HERO 68 HE PRO ANSI",
        0x0a021902 => "Aula WIN 60 HE MAX ANSI",
        0x16052201 => "GravaStar Mercury V75 ANSI",
        0x16052202 => "GravaStar Mercury V75 Pro ANSI",
        0x2e022201 => "GravaStar Mercury V75 Lite ANSI",
        _ => return None,
    })
}

fn poll(
    io: &mut impl Transport,
    expected: Option<u32>,
    mut on_map: impl FnMut(&[(u16, u16)]) -> bool,
    publisher: &mut Publisher<impl FnMut(&Depths) -> io::Result<()>>,
) -> io::Result<()> {
    let Some(sync) = transact::<60>(io, 1, &[1, 2, 3, 4, 255, 255], |p| p[0] == 0)? else {
        return Ok(());
    };
    if !identity(&sync, expected) {
        return Err(error(
            io::ErrorKind::InvalidData,
            "RM 6x21 board or sync identity unverified",
        ));
    }
    let Some(scale) = transact::<7>(io, 0, &[0x25, 255, 255], |p| p[..2] == [0, 0x25])? else {
        return Ok(());
    };
    let precision = u16::from(scale[2]);
    let min = u16::from_le_bytes([scale[3], scale[4]]);
    let max = u16::from_le_bytes([scale[5], scale[6]]);
    if !(1..=100).contains(&precision) || min > max || !(500..=10000).contains(&max) {
        return Err(error(
            io::ErrorKind::InvalidData,
            "RM 6x21 precision or travel range unverified",
        ));
    }
    let Some(factory) = read_factory(io)? else {
        return Ok(());
    };
    let physical = factory.map(|key| if key == 1 { 0x409 } else { published(u16::from(key)) });
    // The desktop can apply Fn0 to physical depths and labels atomically.
    // Unknown models and consumers without a layout receive only active usages.
    let mut use_positions = |io: &mut dyn Transport, aliases: &round::Matrix| {
        let Some(preset) = expected.and_then(layout) else { return false };
        let mut pairs = [(0, 0); SLOTS];
        let mut count = 0;
        for (factory, &assigned) in physical.into_iter().zip(aliases) {
            if factory != 0 {
                pairs[count] = (factory, assigned);
                count += 1;
            }
        }
        on_map(&pairs[..count]) || io.stage_layout(preset, &pairs[..count])
    };
    let Some(mut aliases) = active_map(io, expected.unwrap_or_default(), &factory)? else { return Ok(()) };
    let mut positions = use_positions(io, &aliases);
    let direct = round::direct_poll(expected.unwrap_or_default(), &factory);
    let mut scan = round::AssignmentScan::default();
    let mut refresh = io.now() + REFRESH;
    while !io.cancelled() {
        let Some(raw) = complete(round::travel(&factory, precision, min, max, |_, query| {
            transact(io, 0x12, query, |p| p[..2] == [0, 2])
        }))? else {
            return Ok(());
        };
        let keys = if positions { &physical } else { &aliases };
        let values = raw.into_iter().map(|value| crate::halljoy_depth_ratio(value.into(), max.into()));
        crate::report_rates::received(crate::report_rates::Kind::MatrixScan);
        publisher.update(depth_frame(keys.iter().copied().zip(values)))?;
        if io.now() >= refresh {
            let next = if direct {
                let step = scan.refresh(|_, query| {
                    transact(io, 0x23, query, |p| p[0] == 0 && p[2] == 0)
                });
                match complete(step)? {
                    None => return Ok(()),
                    Some(round::Refresh::Pending) => continue,
                    Some(round::Refresh::Retain) => aliases,
                    Some(round::Refresh::Ready(map)) => map.map(published),
                }
            } else {
                let Some(next) = active_map(io, expected.unwrap_or_default(), &factory)? else {
                    return Ok(());
                };
                next
            };
            if next != aliases {
                aliases = next;
                positions = use_positions(io, &aliases);
                // Even a stationary key must be published under its new assignment.
                // Keep the last frame for neutral cleanup if the next read fails.
                if positions && let Some(previous) = publisher.previous {
                    (publisher.submit)(&previous)?;
                }
            }
            refresh = io.now() + REFRESH;
        }
        if !direct {
            io.wait(Duration::from_millis(1));
        }
    }
    Ok(())
}

pub fn drive(
    io: &mut impl Transport,
    expected: Option<u32>,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    drive_with_layout(io, expected, |_| false, submit)
}

pub fn drive_with_layout(
    io: &mut impl Transport,
    expected: Option<u32>,
    on_map: impl FnMut(&[(u16, u16)]) -> bool,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let mut publisher = Publisher::new(submit);
    poll(io, expected, on_map, &mut publisher).and(publisher.clear())
}
