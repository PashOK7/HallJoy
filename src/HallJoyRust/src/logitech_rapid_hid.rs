use std::{cell::Cell, io, time::Duration};

use super::{Output, Publisher, Transport, depth_frame, error};
use crate::{Depths, logitech::{
    Live, Press, halljoy_logitech_event, halljoy_logitech_frame, halljoy_logitech_resolve_v1,
}};

#[path = "logitech_g512x.rs"]
pub mod g512x;

pub const VENDOR: u16 = 0x046d;
pub const PRO_X2: u16 = 0xc364;
pub const G512_X_75: u16 = 0xc35f;
const POLL: Duration = Duration::from_millis(50);
const REARM: Duration = Duration::from_secs(2);
const KEYS: [u16; 256] = include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/logitech_rapid_map.rs"));

type Packet = [u8; 20];

/// Factory positions of an exact model. Any other HID++ device has to prove
/// itself and learns its positions from the matching physical keyboard.
fn factory(product: u16) -> Option<&'static [u16; 256]> {
    match product {
        PRO_X2 => Some(&KEYS),
        G512_X_75 => Some(&g512x::MAP),
        _ => None,
    }
}

pub fn exact(product: u16) -> bool {
    factory(product).is_some()
}

pub fn layout(product: u16) -> Option<&'static str> {
    match product {
        PRO_X2 => Some("Logitech G PRO X2 RAPID ANSI"),
        G512_X_75 => Some(g512x::ANSI),
        _ => None,
    }
}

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
    mut stream: impl FnMut(&Packet, usize, Duration) -> io::Result<()>,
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
        stream(&packet, size, io.now())?;
    }
    Ok(None)
}

/// Supplies only HID key-downs from the matching physical USB keyboard.
/// Timestamps share the transport clock. Repeats and releases are excluded.
pub trait KeySource {
    fn read_downs(&mut self, now: Duration, emit: &mut dyn FnMut(u16, Duration)) -> io::Result<()>;
}

impl KeySource for () {
    fn read_downs(&mut self, _: Duration, _: &mut dyn FnMut(u16, Duration)) -> io::Result<()> {
        Ok(())
    }
}

struct Mapping {
    factory: &'static [u16; 256],
    learned: [u16; 256],
    started: [u64; 256],
    pending: [Press; 32],
    count: usize,
}

fn millis(time: Duration) -> u64 {
    // Zero denotes a position that has never moved.
    time.as_millis().min(u128::from(u64::MAX - 1)) as u64 + 1
}

impl Mapping {
    fn new(factory: Option<&'static [u16; 256]>) -> Self {
        Self {
            factory: factory.unwrap_or(&[0; 256]),
            learned: [0; 256], started: [0; 256], pending: [Press::default(); 32], count: 0,
        }
    }

    fn key(&self, id: usize) -> u16 {
        let known = self.factory[id];
        if known == 0 { self.learned[id] } else { known }
    }

    fn resolve(
        &mut self,
        source: &mut impl KeySource,
        depths: &[u16; 256],
        now: Duration,
        iso: &Cell<bool>,
    ) -> io::Result<bool> {
        source.read_downs(now, &mut |hid, time| {
            if hid == g512x::ISO_KEY { iso.set(true); }
            if (4..=0xe7).contains(&hid) && time <= now && self.count < self.pending.len() {
                self.pending[self.count] = Press { hid, time: millis(time) };
                self.count += 1;
            }
        })?;
        if self.count == 0 { return Ok(false); }
        let mut pairs = [0; 64];
        Ok(halljoy_logitech_resolve_v1(self.factory, &self.started, depths, millis(now),
            &mut self.learned, &mut self.pending, &mut self.count, &mut pairs) != 0)
    }
}

pub fn drive(
    io: &mut impl Transport,
    product: u16,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    drive_with_keys(io, product, || Err::<(), _>(io::ErrorKind::Unsupported.into()), submit)
}

pub fn drive_with_keys<K: KeySource>(
    io: &mut impl Transport,
    product: u16,
    open_keys: impl FnOnce() -> io::Result<K>,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    if product == 0xc35b {
        return Err(error(
            io::ErrorKind::Unsupported,
            "PRO X TKL RAPID v0 is disabled following a firmware release defect",
        ));
    }
    let ignore = |_: &Packet, _, _| Ok(());
    let factory = factory(product);
    let exact = factory.is_some();
    let absent = if exact { io::ErrorKind::InvalidData } else { io::ErrorKind::NotFound };
    let Some(feature) = transact(io, 0, 0, &[0x1b, 8], ignore)? else {
        return if io.cancelled() {
            Ok(())
        } else {
            Err(error(
                absent,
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
            absent,
            "HID++ device does not advertise analog key travel",
        ));
    }
    // Version 0 sends one key per event. Versions 1 and 2 list the pressed
    // keys with 16-bit depths, in 0.1 mm and 0.01 mm. The version alone sets
    // the unit and how a list longer than one report is delivered.
    let (wide, tenths) = match feature[2] {
        2 => (true, false),
        1 => (true, true),
        0 if !exact => (false, true),
        _ => return Err(error(io::ErrorKind::InvalidData, "Unknown HID++ 1B08 event version")),
    };
    let info = transact(io, index, 0, &[], ignore)?;
    if io.cancelled() { return Ok(()); }
    let travel = info.map_or(0, |answer| {
        if wide { u16::from_be_bytes([answer[3], answer[4]]) } else { u16::from(answer[3]) }
    });
    let span = if tenths { 10..=80 } else { 300..=600 };
    if !span.contains(&travel) {
        return Err(error(io::ErrorKind::InvalidData, "HID++ RAPID travel format mismatch"));
    }

    // Only an exact model has a complete factory table. For a generic
    // device, require a local keyboard before enabling the stream.
    let mut keys = match open_keys() {
        Ok(source) => Some(source),
        Err(_) if exact => None,
        Err(failure) => return Err(failure),
    };
    if io.cancelled() { return Ok(()); }
    let mut map = Mapping::new(factory);
    // The regional G512 X 75 boards share one USB identity. The extra ISO key
    // tells them apart, pressed on either an analog or a mechanical switch.
    let iso = Cell::new(false);
    let mut mapped = exact;
    let mut publisher = Publisher::new(submit);
    let mut count = 0;
    let mut ids = [0; 128];
    let mut depths = [0; 128];
    let mut state = [0; 256];
    let mut missing = [false; 256];
    let mut live = Live::new();
    let mut valid = 0usize;
    let mut invalid = 0usize;
    let mut on_report = |packet: &Packet, size, now| {
        let mut changed = false;
        if size != 0 && wide && tenths {
            if (packet[0], size) != (0x11, 20) || packet[1..4] != [0xff, index, 0] { return Ok(()); }
            match live.feed(packet, travel) {
                Some(moved) => { changed = moved; valid += 1; }
                None => {
                    invalid += 1;
                    return if invalid > 16 && invalid > valid {
                        Err(error(io::ErrorKind::InvalidData,
                            "HID++ analog stream repeatedly violated its list format"))
                    } else { Ok(()) };
                }
            }
            if changed {
                for (id, (old, &new)) in state.iter_mut().zip(&live.depth).enumerate() {
                    if *old == 0 && new != 0 {
                        map.started[id] = millis(now);
                        if map.key(id) == g512x::ISO_KEY { iso.set(true); }
                    }
                    *old = new;
                }
            }
        } else if size != 0 && wide {
            // SAFETY: packet is an owned 20-byte buffer. The decoder only
            // accepts a complete long report and bounds its output count.
            let result = unsafe {
                halljoy_logitech_frame(index, travel, packet.as_ptr(), size, &mut ids, &mut depths, &mut count)
            };
            match result {
                0 => return Ok(()),
                1 => valid += 1,
                _ => {
                    count = 0;
                    invalid += 1;
                    return if invalid > 16 && invalid > valid {
                        Err(error(io::ErrorKind::InvalidData,
                            "HID++ RAPID stream repeatedly violated its frame format"))
                    } else { Ok(()) };
                }
            }
            let mut seen = [false; 256];
            for (&id, &depth) in ids[..count].iter().zip(&depths) {
                let id = usize::from(id);
                seen[id] = true;
                missing[id] = false;
                if state[id] == 0 { map.started[id] = millis(now); }
                changed |= state[id] != depth;
                state[id] = depth;
            }
            count = 0;
            for (id, value) in state.iter_mut().enumerate() {
                if !seen[id] && *value != 0 {
                    if missing[id] {
                        *value = 0;
                        changed = true;
                    }
                    missing[id] = true;
                }
            }
        } else if size != 0 {
            let mut event = [0; 3];
            // SAFETY: both supported packet lengths fit the owned buffer.
            if !unsafe { halljoy_logitech_event(index, false, packet.as_ptr(), size, &mut event) } {
                return Ok(());
            }
            let [id, depth, _] = event;
            if u32::from(depth) * 10 > u32::from(travel) * 11 {
                return Err(error(io::ErrorKind::InvalidData, "HID++ depth exceeds total travel"));
            }
            let id = usize::from(id);
            if state[id] == 0 && depth != 0 { map.started[id] = millis(now); }
            changed = state[id] != depth;
            state[id] = depth;
            valid += 1;
        }
        // Digital actuation may arrive after the final depth change. It
        // selects an existing value, never changes the reported travel.
        if let Some(source) = &mut keys {
            match map.resolve(source, &state, now, &iso) {
                Ok(true) => { changed = true; mapped = true; }
                Ok(false) => {}
                Err(_) if exact => keys = None,
                Err(failure) => return Err(failure),
            }
        }
        if !mapped || valid == 0 || (!changed && publisher.previous.is_some()) {
            return Ok(());
        }
        publisher.update(depth_frame(state.iter().enumerate().filter_map(|(id, &raw)| {
            (raw != 0).then(|| (map.key(id), crate::halljoy_depth_ratio(raw.into(), travel.into())))
        })))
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
        let mut regional = product == G512_X_75;
        let mut next_rearm = io.now() + REARM;
        let mut packet = [0; 20];
        while !io.cancelled() {
            let size = io.read(&mut packet, io.now() + POLL)?;
            if io.cancelled() { break; }
            on_report(&packet, size.unwrap_or(0), io.now())?;
            if regional && iso.get() {
                regional = false;
                io.stage_layout(g512x::ISO, &[]);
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
