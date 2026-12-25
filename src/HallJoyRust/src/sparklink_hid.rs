use std::{io, time::Duration};
use crate::report_rates::{Kind, received};

use super::{Output, Publisher, Transport, depth_frame, error, reply};
use crate::{
    Depths, KEY_COUNT,
    sparklink::{Polling, halljoy_spark_depth, halljoy_spark_pause_v1, halljoy_spark_row},
};

#[path="qualification/spark.rs"]
pub(crate) mod fixture;
pub const COLLECTION: u32 = 0xffb0_0001;
const ROWS: usize = 8;
const COLS: usize = 21;
const WAIT: Duration = Duration::from_millis(250);
const LINK_LOST: Duration = Duration::from_millis(1800);
const MAX_ROW_AGE: Duration = Duration::from_millis(2160);

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/sparklink_catalog.rs"));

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
    drive_with_settings(io, id, Polling::default, submit)
}

pub fn drive_with_settings(
    io: &mut impl Transport,
    id: (u16, u16),
    settings: impl Fn() -> Polling,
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
    if let Some(factory) = physical {
        let product = match id.1 {
            0x3002 => "SU75PRO-3002-00300002-ANSI",
            0x3007 => "SU75ULTRA-3007-00300007-ANSI",
            0x1a10 => "FLASH75PRO-1A10-001A0010-ANSI",
            _ => "",
        };
        if let Some(preset) = crate::verified_layout::find("sparklink", product) {
            let map: Vec<_> = factory.iter().flatten().copied().map(key_code)
                .zip(remaps.iter().flatten().copied()).filter(|&(key, _)| key != 0).collect();
            if io.stage_layout(preset, &map) {
                for (row, keys) in remaps.iter_mut().zip(factory) {
                    *row = keys.map(key_code);
                }
            }
        }
    }
    let mut publisher = Publisher::new(submit);
    let result = (|| {
        let mut depths = [[0.0; COLS]; ROWS];
        let mut fresh = [None; ROWS];
        let mut range = [3500; KEY_COUNT];
        let mut last_packet = io.now();
        let mut next = 0usize;
        let mut sequence = 0u32;
        let mut progress = (0, 0usize);
        let mut misses = 0;
        let frame = |fresh: &[Option<Duration>; ROWS], depths: &[[f32; COLS]; ROWS]| {
            depth_frame(
                active.iter().copied().filter(|&row| fresh[row].is_some())
                    .flat_map(|row| remaps[row].into_iter().zip(depths[row])),
            )
        };
        while !io.cancelled() {
            let limit = settings().limit();
            let now = io.now();
            let mut dirty = false;
            for &row in &active {
                if fresh[row].is_some_and(|until| row >= limit || now >= until) {
                    fresh[row] = None;
                    depths[row].fill(0.0);
                    dirty = true;
                }
            }
            if dirty {
                // A smaller physical row limit takes effect before another USB
                // request. Expanding it cannot replay a previous held value.
                publisher.update(frame(&fresh, &depths))?;
            }
            let eligible = &active[..active.partition_point(|&row| row < limit)];
            let row = if eligible.is_empty() {
                // A sparse prefix can exclude every row. Prove the link on the
                // first populated row, but suppress its output. Retain the
                // settings handle and detect unplug without a busy loop.
                active[0]
            } else {
                eligible[eligible.partition_point(|&row| row < next) % eligible.len()]
            };
            next = row + 1;
            let response = query(io, &[4, 3, 1, row as u8], output)?;
            if io.cancelled() {
                break;
            }
            let now = io.now();
            let Some(packet) = response else {
                progress.1 = 0;
                misses += 1;
                if misses >= 6 || now >= last_packet + LINK_LOST {
                    return Err(error(
                        io::ErrorKind::TimedOut,
                        "SparkLink lost live row replies",
                    ));
                }
                io.wait(Duration::from_millis(15));
                continue;
            };
            misses = 0;
            last_packet = now;
            sequence = sequence.wrapping_add(1);
            let plan = settings();
            received(Kind::MatrixRow);
            if plan.limit() == limit && !eligible.is_empty() {
                if progress.0 != limit || eligible[0] == row {
                    progress = (limit, 0);
                }
                if eligible.get(progress.1) == Some(&row) {
                    progress.1 += 1;
                    if progress.1 == eligible.len() {
                        received(Kind::MatrixScan);
                        progress.1 = 0;
                    }
                }
            } else {
                progress.1 = 0;
            }
            if row < plan.limit() {
                let mut raw = [0; COLS];
                halljoy_spark_row(&packet, &mut raw);
                let mut changed = fresh[row].is_none();
                for (col, &key) in remaps[row].iter().enumerate() {
                    let source = physical.map_or(key, |map| key_code(map[row][col]));
                    if source != 0 {
                        let value = halljoy_spark_depth(raw[col], &mut range[usize::from(source)]);
                        changed |= depths[row][col] != value;
                        depths[row][col] = value;
                    }
                }
                fresh[row] = Some(now + MAX_ROW_AGE);
                if changed {
                    publisher.update(frame(&fresh, &depths))?;
                }
            }
            if eligible.is_empty() && row >= plan.limit() {
                publisher.update([0.0; KEY_COUNT])?;
                io.wait(Duration::from_millis(15));
                continue;
            }
            match halljoy_spark_pause_v1(plan.mode.into(), sequence) {
                2 => io.wait(Duration::from_millis(1)),
                1 => std::thread::yield_now(),
                _ => {}
            }
        }
        Ok(())
    })();
    result.and(publisher.clear())
}
