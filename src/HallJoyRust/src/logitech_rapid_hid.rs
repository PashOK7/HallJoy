use std::{io, time::Duration};

use super::{Output, Publisher, Transport, depth_frame, error};
use crate::{Depths, logitech::halljoy_logitech_frame};

pub const VENDOR: u16 = 0x046d;
const PRO_X2: u16 = 0xc364;
const POLL: Duration = Duration::from_millis(50);
const REARM: Duration = Duration::from_secs(2);
const KEYS: [u16; 256] = include!(concat!(env!("OUT_DIR"), "/logitech_rapid_map.rs"));

type Packet = [u8; 20];

fn send(io: &mut impl Transport, index: u8, function: u8, params: &[u8]) -> io::Result<()> {
    let mut packet = [0; 19];
    packet[..3].copy_from_slice(&[0xff, index, function << 4 | 0x0b]);
    packet[3..3 + params.len()].copy_from_slice(params);
    io.write(&packet, Output::Interrupt)
}

fn transact(
    io: &mut impl Transport,
    index: u8,
    function: u8,
    params: &[u8],
    mut stream: impl FnMut(&Packet, usize) -> io::Result<()>,
) -> io::Result<Option<[u8; 16]>> {
    send(io, index, function, params)?;
    let address = function << 4 | 0x0b;
    let deadline = io.now() + Duration::from_millis(500);
    let mut packet = [0; 20];
    while let Some(size) = io.read(&mut packet, deadline)? {
        if !matches!((packet[0], size), (0x10, 7) | (0x11, 20)) || packet[1] != 0xff {
            continue;
        }
        if packet[2..5] == [0xff, index, address] {
            return Ok(None);
        }
        if packet[2..4] == [index, address] {
            let mut answer = [0; 16];
            answer[..size - 4].copy_from_slice(&packet[4..size]);
            return Ok(Some(answer));
        }
        stream(&packet, size)?;
    }
    Ok(None)
}

pub fn drive(
    io: &mut impl Transport,
    product: u16,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    if product == 0xc35b {
        return Err(error(
            io::ErrorKind::Unsupported,
            "PRO X TKL RAPID v0 is disabled following a firmware release defect",
        ));
    }
    let ignore = |_: &Packet, _| Ok(());
    let Some(feature) = transact(io, 0, 0, &[0x1b, 8], ignore)? else {
        return if io.cancelled() {
            Ok(())
        } else {
            Err(error(
                io::ErrorKind::InvalidData,
                "HID++ analog feature 1B08 was unavailable",
            ))
        };
    };
    let index = feature[0];
    if io.cancelled() {
        return Ok(());
    }
    if index == 0 {
        return Err(error(
            io::ErrorKind::InvalidData,
            "HID++ device does not advertise analog key travel",
        ));
    }
    // A generic HID++ responder has no verified key map. The root probe
    // remains read-only until per-device digital correlation is available.
    if product != PRO_X2 || feature[2] != 2 {
        return Err(error(
            io::ErrorKind::InvalidData,
            "HID++ analog feature has no verified key map for this model or version",
        ));
    }
    let info = transact(io, index, 0, &[], ignore)?;
    let travel = info.map_or(0, |answer| u16::from_be_bytes([answer[3], answer[4]]));
    if !(300..=600).contains(&travel) {
        return if io.cancelled() {
            Ok(())
        } else {
            Err(error(
                io::ErrorKind::InvalidData,
                "HID++ RAPID travel format did not match version 2",
            ))
        };
    }
    if io.cancelled() {
        return Ok(());
    }
    let mut publisher = Publisher::new(submit);
    let mut count = 0;
    let mut ids = [0; 128];
    let mut depths = [0; 128];
    let mut state = [0; 256];
    let mut missing = [false; 256];
    let mut valid = 0usize;
    let mut invalid = 0usize;
    let mut on_report = |packet: &Packet, size| {
        // The FFI decoder only consumes packet bytes that fit the input buffer.
        let result = unsafe {
            halljoy_logitech_frame(
                index,
                travel,
                packet.as_ptr(),
                size,
                &mut ids,
                &mut depths,
                &mut count,
            )
        };
        match result {
            0 => return Ok(()),
            1 => valid += 1,
            _ => {
                count = 0;
                invalid += 1;
                return if invalid > 16 && invalid > valid {
                    Err(error(
                        io::ErrorKind::InvalidData,
                        "HID++ RAPID stream repeatedly violated its frame format",
                    ))
                } else {
                    Ok(())
                };
            }
        }
        let mut seen = [false; 256];
        for (&id, &depth) in ids[..count].iter().zip(&depths) {
            let id = usize::from(id);
            seen[id] = true;
            missing[id] = false;
            state[id] = depth;
        }
        count = 0;
        for (id, value) in state.iter_mut().enumerate() {
            if !seen[id] && *value != 0 {
                if missing[id] {
                    *value = 0;
                }
                missing[id] = true;
            }
        }
        publisher.update(depth_frame(KEYS.into_iter().zip(state.iter().map(
            |&raw| {
                crate::halljoy_depth_ratio(raw.into(), travel.into())
            },
        ))))
    };
    let result = (|| {
        if transact(io, index, 3, &[1], &mut on_report)?.is_none() {
            return if io.cancelled() {
                Ok(())
            } else {
                Err(error(
                    io::ErrorKind::TimedOut,
                    "HID++ RAPID stream activation was not acknowledged",
                ))
            };
        }
        let mut next_rearm = io.now() + REARM;
        let mut packet = [0; 20];
        while !io.cancelled() {
            if let Some(size) = io.read(&mut packet, io.now() + POLL)? {
                on_report(&packet, size)?;
            }
            if io.now() >= next_rearm && !io.cancelled() {
                send(io, index, 3, &[1])?;
                next_rearm = io.now() + REARM;
            }
        }
        Ok(())
    })();
    let neutral = publisher.clear();
    let stop = send(io, index, 3, &[0]);
    result.and(neutral).and(stop)
}
