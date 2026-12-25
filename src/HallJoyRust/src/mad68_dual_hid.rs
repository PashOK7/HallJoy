use std::{io, time::Duration};

use super::{Output, Publisher, Transport, depth_frame, error};
use crate::{Depths, madlions::halljoy_mad68_dual_fragment};

pub const USB: (u16, u16) = (0x28e9, 0x3265);
const TIMEOUT: Duration = Duration::from_millis(750);
type Packet = [u8; 64];

fn payload(op: u8, order: [u8; 2], length: u8, mode: Option<bool>) -> [u8; 63] {
    let mut request = [0; 63];
    request[..4].copy_from_slice(&[op, order[0], order[1], length]);
    request[7] = u8::from(mode == Some(true));
    let checksum: u16 = request.iter().map(|&byte| u16::from(byte)).sum();
    request[4..6].copy_from_slice(&checksum.to_le_bytes());
    request
}

/// Complete numbered control report for exiting analog mode.
pub fn restore_report() -> Packet {
    let mut report = [0; 64];
    report[0] = 6;
    report[1..].copy_from_slice(&payload(0x36, [0, 0], 1, Some(false)));
    report
}

fn exchange(
    io: &mut impl Transport,
    op: u8,
    offset: u16,
    length: u8,
    mode: Option<bool>,
    cleanup: bool,
) -> io::Result<Packet> {
    let order = offset.to_le_bytes();
    let request = payload(op, order, length, mode);
    io.write(&request, Output::Interrupt)?;
    let deadline = io.now() + TIMEOUT;
    let mut packet = [0; 64];
    while io.now() < deadline {
        let size = if cleanup {
            io.read_cleanup(&mut packet, deadline)?
        } else {
            io.read(&mut packet, deadline)?
        };
        let Some(size) = size else { break };
        if size == 64 && packet[..5] == [6, op, order[0], order[1], length] {
            if packet[7] != 0x55 {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "MAD68 V2 Dual rejected a read or a mode request",
                ));
            }
            if mode.is_none_or(|value| packet[8] == u8::from(value)) {
                return Ok(packet);
            }
        }
    }
    Err(error(
        io::ErrorKind::TimedOut,
        "MAD68 V2 Dual control reply missing",
    ))
}

fn read_mapping(io: &mut impl Transport) -> io::Result<[u16; 128]> {
    let info = exchange(io, 0x12, 0, 56, None, false)?;
    let slots = usize::from(info[12]);
    if !(60..=128).contains(&slots) {
        return Err(error(
            io::ErrorKind::InvalidData,
            "MAD68 V2 Dual key count did not match",
        ));
    }
    let mut rect = vec![0; slots * 3];
    for (index, chunk) in rect.chunks_mut(56).enumerate() {
        let reply = exchange(
            io,
            0x16,
            (index * 56) as u16,
            chunk.len() as u8,
            None,
            false,
        )?;
        chunk.copy_from_slice(&reply[8..8 + chunk.len()]);
    }
    let mut keys = [0; 128];
    for (target, key) in keys.iter_mut().zip(rect.chunks_exact(3)) {
        if key[0] == 0x10 {
            *target = if key[2] != 0 {
                u16::from(key[2])
            } else if key[1].is_power_of_two() {
                224 + key[1].trailing_zeros() as u16
            } else {
                0
            };
        }
    }
    if keys.iter().filter(|&&key| key != 0).count() < 60
        || ![4, 7, 22, 26].iter().all(|key| keys.contains(key))
    {
        return Err(error(
            io::ErrorKind::InvalidData,
            "MAD68 V2 Dual keyboard map proof failed",
        ));
    }
    Ok(keys)
}

pub fn drive(
    io: &mut impl Transport,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let keys = read_mapping(io)?;
    if io.cancelled() {
        return Ok(());
    }
    let mut publisher = Publisher::new(submit);
    io.restore_pending(true)?;
    let active = (|| {
        exchange(io, 0x36, 0, 1, Some(true), false)?;
        let mut pending = 0;
        let mut key = 0;
        let mut low = 0;
        let mut timestamp = 0;
        let mut depth = [0.0; 128];
        let mut frame = [0; 65];
        while !io.cancelled() {
            let deadline = io.now() + Duration::from_millis(100);
            let Some(size) = io.read_stream(&mut frame, deadline)? else {
                continue;
            };
            if size != 3 || frame[0] != 7 {
                continue;
            }
            let mut slot = 0;
            let mut raw = 0;
            // The common decoder receives one complete, size-checked report.
            let paired = unsafe {
                halljoy_mad68_dual_fragment(
                    frame.as_ptr(),
                    size,
                    io.now().as_millis() as u64,
                    &mut pending,
                    &mut key,
                    &mut low,
                    &mut timestamp,
                    &mut slot,
                    &mut raw,
                )
            };
            if paired != 0
                && let Some(value) = depth.get_mut(usize::from(slot))
            {
                *value = crate::halljoy_depth_ratio(raw.into(), 3250);
                publisher.update(depth_frame(keys.into_iter().zip(depth)))?;
            }
        }
        Ok(())
    })();
    let neutral = publisher.clear();
    let restore = exchange(io, 0x36, 0, 1, Some(false), true)
        .and_then(|_| io.restore_pending(false));
    if io.cancelled() {
        neutral.and(restore)
    } else {
        active.and(neutral).and(restore)
    }
}
