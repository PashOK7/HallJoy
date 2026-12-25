use std::{io, time::Duration};

use crate::{
    Depths,
    addressed::halljoy_addressed_header,
    aula::{HeroSchedule, HeroTravel, HERO_BATCH as MAX_BATCH, halljoy_hero84_depth},
};

use super::{Output, Publisher, Transport, depth_frame, reply};

pub const USB: (u16, u16) = (0x372e, 0x103e);
pub const REPORT_ID: u8 = 9;
const HERO84_UUID: u64 = 0x110000000005;
const FRESH: Duration = Duration::from_millis(750);
type Packet = [u8; 64];

struct Model {
    uuid: u64,
    name: &'static str,
    keys: &'static [(u8, u16)],
}

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/hero_catalog.rs"));

fn command(opcode: u8, sub: u8, positions: &[u8]) -> Packet {
    let length = if opcode == 0x82 {
        6
    } else {
        positions.len() * 2
    };
    let mut request = [0; 64];
    request[..7].copy_from_slice(&[REPORT_ID, opcode, sub, 0, 1, 0, length as u8]);
    for (&position, slot) in positions.iter().zip(request[7..].chunks_exact_mut(2)) {
        slot[1] = position;
    }
    request[63] = 255u8.wrapping_sub(request[..63].iter().copied().fold(0, u8::wrapping_add));
    request
}

fn exchange(
    io: &mut impl Transport,
    opcode: u8,
    sub: u8,
    positions: &[u8],
) -> io::Result<Option<Packet>> {
    io.discard_pending()?;
    io.write(&command(opcode, sub, positions)[1..], Output::Interrupt)?;
    let records = positions.len().max(1);
    reply(io, Duration::from_millis(200), |packet, size| {
        let accepted = size == 64
            && halljoy_addressed_header(packet, opcode, sub, records * 6)
            && positions
                .iter()
                .zip(packet[7..].chunks_exact(6))
                .all(|(&position, record)| record[..2] == [0, position]);
        Ok(accepted.then_some(*packet))
    })
}

fn read_with_retry(
    io: &mut impl Transport,
    opcode: u8,
    sub: u8,
    positions: &[u8],
    detail: &'static str,
) -> io::Result<Option<Packet>> {
    for _ in 0..3 {
        if io.cancelled() {
            return Ok(None);
        }
        if let Some(packet) = exchange(io, opcode, sub, positions)? {
            return Ok(Some(packet));
        }
    }
    if io.cancelled() {
        Ok(None)
    } else {
        Err(io::Error::new(io::ErrorKind::TimedOut, detail))
    }
}

fn assignment(bytes: &[u8]) -> u16 {
    let value = u32::from_be_bytes(bytes.try_into().expect("HERO four-byte assignment"));
    match value {
        0x0d00_0000 => 0x409,
        0..=0xe7 => value as u16,
        value if value & 0x0000_ffff == 0 && value <= 0x0080_0000 && value.is_power_of_two() => {
            0xe0 + (value >> 16).trailing_zeros() as u16
        }
        _ => 0,
    }
}

#[derive(Clone, Copy, Default)]
struct Position {
    travel: HeroTravel,
    expiry: Duration,
}

impl Position {
    fn sample(&mut self, current: u16, now: Duration, fixed: bool) {
        if current == 0 {
            return;
        }
        self.travel.sample_depth(current, fixed);
        self.expiry = now + FRESH;
    }
}

/// One validated sample from the fixed-range HERO84 scanner. Position
/// identifies a sensor, independent of the current logical assignment.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Reading {
    pub position: u8,
    pub adc: u16,
    pub released: u16,
    pub bottom: u16,
    pub depth: f32,
    pub scanner_lock: bool,
}

impl Reading {
    pub fn changed_since(self, previous: Self, elapsed_ms: u64) -> bool {
        crate::aula::halljoy_hero84_trace_due(
            elapsed_ms, previous.adc, previous.depth, previous.scanner_lock,
            self.adc, self.depth, self.scanner_lock,
        )
    }

    fn from_record(position: u8, travel: HeroTravel, record: [u16; 3]) -> Self {
        let (released, bottom) = travel.saved_range();
        Self {
            position,
            adc: record[0],
            released,
            bottom,
            // A zero ADC is ignored. Do not attribute the previous valid
            // depth to this sample or clear the live key in the mapper.
            depth: if record[0] == 0 { 0. } else { travel.depth() },
            scanner_lock: record[2] != 0,
        }
    }
}

pub fn drive(
    io: &mut impl Transport,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    drive_with_priorities(io, |_, classes| classes.fill(0), submit)
}

pub fn drive_with_priorities(
    io: &mut impl Transport,
    priority: impl FnMut(&[u16], &mut [u8]),
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    drive_observed(io, priority, |_| {}, submit)
}

pub fn drive_observed(
    io: &mut impl Transport,
    priority: impl FnMut(&[u16], &mut [u8]),
    observe: impl FnMut(&[Reading]),
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let Some(packet) = read_with_retry(io, 0x82, 1, &[], "AULA HERO identity timed out")? else {
        return Ok(());
    };
    let mut uuid = [0; 8];
    uuid[2..].copy_from_slice(&packet[7..13]);
    let uuid = u64::from_be_bytes(uuid);
    let model = MODELS
        .iter()
        .find(|model| model.uuid == uuid)
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "Unknown AULA HERO board UUID")
        })?;
    let positions: Vec<_> = model.keys.iter().map(|&(slot, _)| slot).collect();
    let mut keys = [0; 256];
    for group in positions.chunks(MAX_BATCH) {
        let Some(packet) =
            read_with_retry(io, 0x83, 0, group, "AULA HERO assignment read timed out")?
        else {
            return Ok(());
        };
        for (&slot, record) in group.iter().zip(packet[7..].chunks_exact(6)) {
            keys[usize::from(slot)] = assignment(&record[2..]);
        }
    }

    let map: Vec<_> = model.keys.iter().map(|&(slot, key)| (key, keys[slot as usize])).collect();
    if io.stage_layout(model.name, &map) {
        for &(slot, key) in model.keys {
            keys[slot as usize] = key;
        }
    }
    let fixed = uuid == HERO84_UUID;
    let mut samples = [Position::default(); 256];
    if fixed {
        let mut calibrated = 0;
        for group in positions.chunks(MAX_BATCH) {
            if io.cancelled() { return Ok(()); }
            if let Some(packet) = exchange(io, 0x94, 5, group)? {
                for (&slot, record) in group.iter().zip(packet[7..].chunks_exact(6)) {
                    let released = u16::from_be_bytes([record[2], record[3]]);
                    let bottom = u16::from_be_bytes([record[4], record[5]]);
                    calibrated += usize::from(samples[usize::from(slot)].travel.set_range(released, bottom));
                }
            }
        }
        if calibrated != positions.len() {
            eprintln!("{}: saved sensor range available for {calibrated}/{} positions", model.name, positions.len());
        }
    }

    let mut publisher = Publisher::new(submit);
    let active = poll(io, model, &positions, &keys, samples, priority, observe, &mut publisher);
    let neutral = publisher.clear();
    active.and(neutral)
}

fn poll(
    io: &mut impl Transport,
    model: &Model,
    positions: &[u8],
    keys: &[u16; 256],
    mut samples: [Position; 256],
    mut priority: impl FnMut(&[u16], &mut [u8]),
    mut observe: impl FnMut(&[Reading]),
    publisher: &mut Publisher<impl FnMut(&Depths) -> io::Result<()>>,
) -> io::Result<()> {
    let fixed = model.uuid == HERO84_UUID;
    let mut schedule = HeroSchedule::default();
    let mut requested = [0; 256];
    for &slot in positions { requested[slot as usize] = 1; }
    let mut classes = [0; 256];
    let mut bound = Vec::with_capacity(positions.len());
    let mut refresh = Duration::ZERO;
    let mut failures = 0;
    while !io.cancelled() {
        let started = io.now();
        if started >= refresh {
            priority(keys, &mut classes);
            bound.clear();
            bound.extend(positions.iter().copied()
                .filter(|&p| classes[p as usize] != 0).map(u16::from));
            refresh = started + Duration::from_millis(32);
        }
        let mut plan = [0; MAX_BATCH];
        let count = schedule.plan(&bound, &requested, &mut plan);
        let batch = plan.map(|slot| slot as u8);
        let packet = exchange(io, 0x94, 2, &batch[..count])?;
        if io.cancelled() {
            break;
        }
        let now = io.now();
        let mut decoded = [[0; 3]; MAX_BATCH];
        if let Some(packet) = packet {
            failures = 0;
            halljoy_hero84_depth(&packet, count, &mut decoded);
            for (slot, report) in batch.into_iter().take(count).zip(decoded) {
                samples[usize::from(slot)].sample(report[0], now, fixed);
            }
        } else {
            failures += 1;
            if failures == 3 {
                return Err(io::Error::other(format!(
                    "{}: scanner stopped responding",
                    model.name
                )));
            }
        }
        publisher.update(depth_frame(positions.iter().map(|&position| {
            let slot = usize::from(position);
            let value = samples[slot];
            (
                keys[slot],
                if now < value.expiry {
                    value.travel.depth()
                } else {
                    0.0
                },
            )
        })))?;
        if fixed && packet.is_some() {
            let mut readings = [Reading::default(); MAX_BATCH];
            for i in 0..count {
                let position = batch[i];
                let travel = samples[usize::from(position)].travel;
                readings[i] = Reading::from_record(position, travel, decoded[i]);
            }
            observe(&readings[..count]);
        }
        io.wait(Duration::from_millis(1).saturating_sub(io.now().saturating_sub(started)));
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn hero84_invalid_scanner_sample_has_no_credited_depth_and_does_not_clear_a_held_key() {
    let mut position = Position::default();
    assert!(position.travel.set_range(10_000, 5_000));
    position.sample(7_500, Duration::ZERO, true);
    let expiry = position.expiry;
    position.sample(0, Duration::from_millis(1), true);
    let rejected = Reading::from_record(75, position.travel, [0, 0, 1]);
    assert!(rejected.scanner_lock);
    assert_eq!((rejected.adc, rejected.released, rejected.bottom), (0, 10_000, 5_000));
    assert_eq!(rejected.depth, 0.);
    assert_eq!(position.travel.depth(), 0.5);
    assert_eq!(position.expiry, expiry);
}
