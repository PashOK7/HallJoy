//! Read-only Neo65 travel polling with calibration before the first frame.

use std::{
    io, thread,
    time::{Duration, Instant},
};

use super::{Packet, Range, SLOTS, halljoy_neo_depth, halljoy_neo_ranges};
use crate::{
    Depths, KEY_COUNT,
    keychron_depth::{Packet as HidPacket, Transport},
};

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/neo65_catalog.rs"));

pub fn factory(id: (u16, u16)) -> Option<&'static [u16; SLOTS]> {
    match id {
        (0xe560, 0xee65) => Some(&ANSI),
        (0xe560, 0xef65) => Some(&ISO),
        _ => None,
    }
}

fn exchange(transport: &mut impl Transport, command: u8, start: u32, count: u32) -> Option<Packet> {
    if transport.cancelled() {
        return None;
    }
    let mut request: HidPacket = [0; 32];
    request[..4].copy_from_slice(&[0xd0, command, start as u8, count as u8]);
    let start_ms = transport.now_ms();
    let mut next = transport.exchange(&request)?;
    let prefix = if command == 0xa9 { 2 } else { 4 };
    for _ in 0..16 {
        if transport.cancelled() || transport.now_ms().saturating_sub(start_ms) > 100 {
            break;
        }
        if next[..prefix] == request[..prefix] {
            let mut reply = [0; 33];
            reply[1..].copy_from_slice(&next);
            return Some(reply);
        }
        next = transport.read()?;
    }
    None
}

pub fn drive(
    transport: &mut impl Transport,
    keys: &'static [u16; SLOTS],
    mut publish: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    if transport.cancelled() {
        return Ok(());
    }
    if !transport.flush_read_queue() {
        return Err(io::Error::other("Neo65: cannot drain HID input"));
    }
    let version = exchange(transport, 0xa9, 0, 0);
    if transport.cancelled() {
        return Ok(());
    }
    let stride = u32::from(
        version.ok_or_else(|| {
            io::Error::new(io::ErrorKind::TimedOut, "Neo65: no capability response")
        })?[3],
    );
    if !(9..=28).contains(&stride) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Neo65: invalid range record width",
        ));
    }
    let mut ranges = [Range::default(); SLOTS];
    let chunk = 28 / stride;
    for start in (0..SLOTS as u32).step_by(chunk as usize) {
        let count = chunk.min(SLOTS as u32 - start);
        let reply = exchange(transport, 0xaa, start, count);
        if transport.cancelled() {
            return Ok(());
        }
        let reply = reply.ok_or_else(|| {
            io::Error::new(io::ErrorKind::TimedOut, "Neo65: missing calibration page")
        })?;
        if !halljoy_neo_ranges(&reply, start, count, stride, &mut ranges) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Neo65: malformed calibration page",
            ));
        }
    }
    if ranges
        .iter()
        .zip(keys)
        .any(|(range, &key)| key != 0 && range.high <= range.low)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Neo65: unusable calibration at a mapped position",
        ));
    }

    let mut published = false;
    let mut current = [0.0; KEY_COUNT];
    let result = (|| {
        while !transport.cancelled() {
            let started = Instant::now();
            let start_ms = transport.now_ms();
            let mut travel = [0; SLOTS];
            for start in (0..SLOTS as u32).step_by(14) {
                let count = 14.min(SLOTS as u32 - start);
                let reply = exchange(transport, 0xa6, start, count);
                if transport.cancelled() {
                    return Ok(());
                }
                if !reply.is_some_and(|reply| halljoy_neo_depth(&reply, start, count, &mut travel))
                    || transport.now_ms().saturating_sub(start_ms) > 100
                {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "Neo65: no complete depth frame",
                    ));
                }
            }
            let mut next = [0.0; KEY_COUNT];
            for ((&raw, range), &key) in travel.iter().zip(&ranges).zip(keys) {
                if key != 0 {
                    let value =
                        crate::calibrated_depth(raw.into(), range.low, range.high);
                    next[usize::from(key)] = f32::max(value, next[usize::from(key)]);
                }
            }
            if !published || current != next {
                published = true;
                publish(&next)?;
                current = next;
            }
            thread::sleep(Duration::from_millis(1).saturating_sub(started.elapsed()));
        }
        Ok(())
    })();
    let neutral = if published {
        publish(&[0.0; KEY_COUNT])
    } else {
        Ok(())
    };
    result.and(neutral)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Replay {
        frame: usize,
        bad_range: bool,
    }

    impl Transport for Replay {
        fn now_ms(&self) -> u64 {
            0
        }
        fn cancelled(&self) -> bool {
            false
        }
        fn flush_read_queue(&mut self) -> bool {
            true
        }
        fn read(&mut self) -> Option<HidPacket> {
            None
        }
        fn exchange(&mut self, request: &HidPacket) -> Option<HidPacket> {
            let mut reply = *request;
            match request[1] {
                0xa9 => reply[2] = 9,
                0xaa => {
                    for range in reply[4..].chunks_exact_mut(9).take(usize::from(request[3])) {
                        let maximum = if self.bad_range { 20u16 } else { 4000 };
                        range[1..3].copy_from_slice(&maximum.to_be_bytes());
                    }
                }
                0xa6 => {
                    if request[2] == 0 {
                        self.frame += 1;
                    }
                    if self.frame == 3 && request[2] >= 14 {
                        return None;
                    }
                    for (i, sample) in reply[4..]
                        .chunks_exact_mut(2)
                        .take(usize::from(request[3]))
                        .enumerate()
                    {
                        let slot = usize::from(request[2]) + i;
                        let raw = match (self.frame, slot) {
                            (1, 33) => 4000u16,
                            (1 | 2, 35) => 2000,
                            _ => 0,
                        };
                        sample.copy_from_slice(&raw.to_be_bytes());
                    }
                }
                _ => panic!("unexpected command"),
            }
            Some(reply)
        }
    }

    #[test]
    fn both_regional_matrices_publish_only_complete_calibrated_frames() {
        for id in [(0xe560, 0xee65), (0xe560, 0xef65)] {
            let mut replay = Replay {
                frame: 0,
                bad_range: false,
            };
            let mut frames = vec![];
            let error = drive(&mut replay, factory(id).unwrap(), |d| {
                frames.push((d[4], d[7]));
                Ok(())
            })
            .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::TimedOut);
            assert_eq!(frames, [(1.0, 0.5), (0.0, 0.5), (0.0, 0.0)]);
        }
        let mut replay = Replay {
            frame: 0,
            bad_range: true,
        };
        let error = drive(&mut replay, &ANSI, |_| {
            panic!("no depth before calibration")
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(replay.frame, 0);
    }
}
