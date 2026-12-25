use std::{io, time::Duration};

use super::{Output, Publisher, Transport, depth_frame, error};
use crate::{
    Depths,
    melgeek::{Reading, crc, decode},
};

pub const USB: (u16, u16) = (0x0416, 0x0114);
const KEYS: [u16; 68] = include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/melgeek_map.rs"));
const WATCHDOG: Duration = Duration::from_secs(3);
const FRESH: Duration = Duration::from_secs(1);
type Packet = [u8; 64];

fn frame(action: u8, mode: Option<u8>, checksum: bool) -> Packet {
    let mut packet = [0; 64];
    packet[0] = 0x0a;
    packet[1] = action;
    let length = usize::from(mode.is_some());
    packet[2] = length as u8;
    if let Some(value) = mode {
        packet[8] = value;
    }
    if checksum {
        let digest = crc(&packet[8..8 + length]);
        packet[6..8].copy_from_slice(&digest.to_le_bytes());
    }
    packet
}

fn mode_reply(packet: &Packet, size: usize) -> Option<u8> {
    let length = usize::from(packet[2]);
    if size != packet.len() || packet[..2] != [0x0a, 0x14] || !(1..=56).contains(&length) {
        return None;
    }
    let digest = u16::from_le_bytes([packet[6], packet[7]]);
    (digest == 0 || digest == crc(&packet[8..8 + length])).then_some(packet[8])
}

fn get_mode(io: &mut impl Transport, cleanup: bool) -> io::Result<Option<u8>> {
    for checksum in [true, false] {
        if !cleanup && io.cancelled() {
            return Ok(None);
        }
        io.write(&frame(0x94, None, checksum), Output::Interrupt)?;
        let deadline = io.now() + Duration::from_millis(600);
        let mut packet = [0; 64];
        while io.now() < deadline {
            let size = if cleanup {
                io.read_cleanup(&mut packet, deadline)?
            } else {
                io.read(&mut packet, deadline)?
            };
            let Some(size) = size else { break };
            if let Some(mode) = mode_reply(&packet, size) {
                return Ok(Some(mode));
            }
        }
    }
    Ok(None)
}

fn set_mode(io: &mut impl Transport, mode: u8, cleanup: bool) -> io::Result<bool> {
    for checksum in [true, false] {
        if !cleanup && io.cancelled() {
            return Ok(false);
        }
        let write = io.write(&frame(0x93, Some(mode), checksum), Output::Interrupt);
        if matches!(
            write.as_ref().err().map(io::Error::kind),
            Some(io::ErrorKind::NotConnected)
        ) {
            write?;
        }
        if get_mode(io, cleanup)? == Some(mode) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn drive(
    io: &mut impl Transport,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let initial = match get_mode(io, false)? {
        Some(mode @ 0..=2) => mode,
        _ if io.cancelled() => return Ok(()),
        _ => {
            return Err(error(
                io::ErrorKind::InvalidData,
                "MADE68 Air report mode was not verified",
            ));
        }
    };
    // Mode 2 sends full scans at the same sensor cadence as mode 1.
    // Keep an already running change-only stream in its original mode.
    let mode = if initial == 0 { 2 } else { initial };
    let mut owned = false;
    let mut publisher = Publisher::new(submit);
    let result = (|| {
        if initial == 0 && !io.cancelled() {
            owned = true;
            if !set_mode(io, mode, false)? && !io.cancelled() {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "MADE68 Air declined live reports",
                ));
            }
        }
        let mut positions = [(0u8, Duration::ZERO); KEYS.len()];
        let mut last_packet = io.now();
        let mut watchdog = last_packet + WATCHDOG;
        let mut packet = [0; 64];
        let mut samples = [Reading::default(); 14];
        let mut proved = false;
        while !io.cancelled() {
            let deadline = io.now() + Duration::from_millis(100);
            let received = io.read(&mut packet, deadline)?;
            let now = io.now();
            if received == Some(packet.len())
                && let Some(count) = decode(&packet, &mut samples)
            {
                last_packet = now;
                watchdog = now + WATCHDOG;
                for sample in &samples[..count] {
                    positions[usize::from(sample.id)] = (sample.position, now + FRESH);
                }
                proved = true;
            }
            if mode == 2 && now >= last_packet + FRESH {
                positions.fill((0, Duration::ZERO));
            }
            if proved {
                publisher.update(depth_frame(KEYS.iter().zip(&positions).map(
                    |(&key, &(position, until))| {
                        let milli = if mode == 1 || now < until {
                            crate::halljoy_depth_ratio(position.into(), 46)
                        } else {
                            0.0
                        };
                        (key, milli)
                    },
                )))?;
            }
            if now >= watchdog && !io.cancelled() {
                match get_mode(io, false)? {
                    Some(current) if current == mode => (),
                    Some(0) if initial == 0 => {
                        positions.fill((0, Duration::ZERO));
                        publisher.clear()?;
                        if !set_mode(io, mode, false)? && !io.cancelled() {
                            return Err(error(
                                io::ErrorKind::TimedOut,
                                "MADE68 Air live reports could not restart",
                            ));
                        }
                    }
                    _ if !io.cancelled() => {
                        return Err(error(
                            io::ErrorKind::TimedOut,
                            "MADE68 Air live mode changed or stopped responding",
                        ));
                    }
                    _ => (),
                }
                watchdog = io.now() + WATCHDOG;
            }
        }
        Ok(())
    })();
    let neutral = publisher.clear();
    let restore = if owned {
        set_mode(io, initial, true).and_then(|verified| {
            if verified {
                Ok(())
            } else {
                Err(error(
                    io::ErrorKind::TimedOut,
                    "could not verify restoration of MADE68 Air report mode",
                ))
            }
        })
    } else {
        Ok(())
    };
    result.and(neutral).and(restore)
}
