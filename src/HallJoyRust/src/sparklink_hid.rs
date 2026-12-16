use std::{io, time::Duration};

use super::{Output, Publisher, Transport, depth_frame, error, reply};
use crate::{
    Depths, KEY_COUNT,
    sparklink::{halljoy_spark_depth, halljoy_spark_row},
};

pub const COLLECTION: u32 = 0xffb0_0001;
const ROWS: usize = 8;
const COLS: usize = 21;
const WAIT: Duration = Duration::from_millis(250);
const LINK_LOST: Duration = Duration::from_millis(1800);
const MAX_ROW_AGE: Duration = Duration::from_millis(2160);

include!(concat!(env!("OUT_DIR"), "/sparklink_catalog.rs"));

pub fn candidate(id: (u16, u16)) -> bool {
    IDS.binary_search(&(u32::from(id.0) << 16 | u32::from(id.1)))
        .is_ok()
}

fn factory(id: (u16, u16), board: u32) -> Option<&'static [[u16; COLS]; 6]> {
    match (id, board) {
        ((0x1ca6, 0x3002), 0x0030_0002) | ((0x1ca6, 0x3007), 0x0030_0007) => Some(&SU75),
        ((0x1ca6, 0x1a10), 0x001a_0010) => Some(&FLASH75),
        _ => None,
    }
}

fn key_code(code: u16) -> u16 {
    match code {
        0xf101 => 0x409,
        0..=0xff => code,
        _ => 0,
    }
}

fn query(io: &mut impl Transport, header: &[u8], output: Output) -> io::Result<Option<[u8; 64]>> {
    io.discard_pending()?;
    let mut request = [0; 64];
    request[..header.len()].copy_from_slice(header);
    io.write(&request, output)?;
    reply(io, WAIT, |packet: &[u8; 64], size| {
        Ok((size == 64 && packet.starts_with(header)).then_some(*packet))
    })
}

fn proof(io: &mut impl Transport) -> io::Result<Option<(u32, Output)>> {
    for output in [Output::Interrupt, Output::Control] {
        if io.cancelled() {
            return Ok(None);
        }
        let info = match query(io, &[1, 2], output) {
            Ok(Some(packet)) => packet,
            Ok(None) => continue,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput
                ) =>
            {
                continue;
            }
            Err(error) => return Err(error),
        };
        if info[2] != 1 {
            return Err(error(
                io::ErrorKind::InvalidData,
                "SparkLink device is not a keyboard",
            ));
        }
        return Ok(Some((
            u32::from_be_bytes(info[4..8].try_into().unwrap()),
            output,
        )));
    }
    if io.cancelled() {
        Ok(None)
    } else {
        Err(error(
            io::ErrorKind::TimedOut,
            "SparkLink device info timed out",
        ))
    }
}

pub fn drive(
    io: &mut impl Transport,
    id: (u16, u16),
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    if !candidate(id) {
        return Err(error(
            io::ErrorKind::InvalidInput,
            "SparkLink USB identity is outside its catalog",
        ));
    }
    let Some((board, output)) = proof(io)? else {
        return Ok(());
    };
    let physical = factory(id, board);
    let mut remaps = [[0u16; COLS]; ROWS];
    let mut active = Vec::with_capacity(ROWS);
    let mut empty_rows = 0;
    for (row, keys) in remaps
        .iter_mut()
        .enumerate()
        .take(if physical.is_some() { 6 } else { ROWS })
    {
        let mut read = false;
        for _ in 0..3 {
            if io.cancelled() {
                return Ok(());
            }
            if let Some(packet) = query(io, &[3, 1, 0, row as u8], output)? {
                halljoy_spark_row(&packet, keys);
                read = true;
                break;
            }
        }
        let factory_row = physical.map(|map| &map[row]);
        if !read {
            let Some(factory) = factory_row else { break };
            *keys = *factory;
        }
        empty_rows = if keys.iter().all(|&key| key == 0) {
            empty_rows + 1
        } else {
            0
        };
        for (col, key) in keys.iter_mut().enumerate() {
            *key = if factory_row.is_some_and(|factory| factory[col] == 0) {
                0
            } else {
                key_code(*key)
            };
        }
        if factory_row.is_some() || keys.iter().any(|&key| key != 0) {
            active.push(row);
        }
        if physical.is_none() && !active.is_empty() && empty_rows >= 2 {
            break;
        }
    }
    if active.is_empty() {
        return Err(error(
            io::ErrorKind::InvalidData,
            "SparkLink layout does not contain any mapped row",
        ));
    }
    let mut publisher = Publisher::new(submit);
    let result = (|| {
        let mut depths = [[0.0; COLS]; ROWS];
        let mut fresh = [None; ROWS];
        let mut range = [3500; KEY_COUNT];
        let mut last_packet = io.now();
        while !io.cancelled() {
            let start = io.now();
            for &row in &active {
                if io.cancelled() {
                    return Ok(());
                }
                let response = query(io, &[4, 3, 1, row as u8], output)?;
                let now = io.now();
                if let Some(packet) = response {
                    let mut raw = [0; COLS];
                    halljoy_spark_row(&packet, &mut raw);
                    for (col, &key) in remaps[row].iter().enumerate() {
                        let physical_key = physical.map_or(key, |map| key_code(map[row][col]));
                        if physical_key != 0 {
                            depths[row][col] = halljoy_spark_depth(
                                raw[col],
                                &mut range[usize::from(physical_key)],
                            );
                        }
                    }
                    fresh[row] = Some(now + MAX_ROW_AGE);
                    last_packet = now;
                }
                if now >= last_packet + LINK_LOST {
                    return Err(error(
                        io::ErrorKind::TimedOut,
                        "SparkLink lost live row replies",
                    ));
                }
                if fresh.iter().any(Option::is_some) {
                    publisher.update(depth_frame(
                        active
                            .iter()
                            .copied()
                            .filter(|&row| fresh[row].is_some_and(|until| now < until))
                            .flat_map(|row| remaps[row].into_iter().zip(depths[row])),
                    ))?;
                }
            }
            io.wait(Duration::from_millis(1).saturating_sub(io.now().saturating_sub(start)));
        }
        Ok(())
    })();
    result.and(publisher.clear())
}
