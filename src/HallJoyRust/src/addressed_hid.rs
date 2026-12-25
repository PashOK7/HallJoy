use std::{io, time::Duration};

use super::{Output, Publisher, Transport, depth_frame, error, reply};
use crate::{
    Depths,
    addressed::{Sample, halljoy_addressed_header, halljoy_addressed_depth, halljoy_addressed_legacy_v1, samples},
    addressed_schedule::{self, Key},
};

const MAX_KEYS: usize = 9;
const MODELS: &[(u64, &[u8])] = include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/ipi_catalog.rs"));
const FACTORY: [u16; 256] = include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/ipi_factory.rs"));
const LEGACY: ([u8; 82], [u16; 256]) = include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/ipi_legacy.rs"));
const TAC75: (u16, u16) = (0x38ee, 0x0016);
const TAC75_IDS: [u8; 83] = {
    let mut ids = [0; 83];
    let mut i = 0;
    while i < 83 {
        ids[i] = if i < 77 {
            (i + 1) as u8
        } else {
            (i + 21) as u8
        };
        i += 1;
    }
    ids
};
type Packet = [u8; 64];
type Calibration = (u16, u16);

pub fn candidate(id: (u16, u16)) -> bool {
    id == TAC75 || (id.0 == 0x372e && id.1 != 0x103e)
}

fn make(command: u8, sub: u8, length: u8, ids: &[u8]) -> Packet {
    let mut packet = [0; 64];
    packet[..7].copy_from_slice(&[9, command, sub, 0, 1, 0, length]);
    for (&id, bytes) in ids.iter().zip(packet[8..].chunks_exact_mut(2)) {
        bytes[0] = id;
    }
    packet[63] = 255u8.wrapping_sub(packet[..63].iter().copied().fold(0, u8::wrapping_add));
    packet
}

struct Session<'a, T> {
    io: &'a mut T,
    numbered: bool,
    output: Output,
}

impl<T: Transport> Session<'_, T> {
    fn request<R>(
        &mut self,
        packet: Packet,
        wait: Duration,
        mut parse: impl FnMut(&Packet) -> Option<R>,
    ) -> io::Result<Option<R>> {
        if self.io.cancelled() {
            return Ok(None);
        }
        let payload = if self.numbered { &packet[1..] } else { &packet };
        let write = self.io.write(payload, self.output);
        if self.output == Output::Interrupt
            && write.as_ref().is_err_and(|failure| {
                matches!(
                    failure.kind(),
                    io::ErrorKind::Unsupported
                        | io::ErrorKind::InvalidInput
                        | io::ErrorKind::WriteZero
                )
            })
        {
            self.io.write(payload, Output::Control)?;
            self.output = Output::Control;
        } else {
            write?;
        }
        reply(self.io, wait, |response, size| {
            Ok(if size == 64 { parse(response) } else { None })
        })
    }

    fn records<R>(
        &mut self,
        command: u8,
        sub: u8,
        ids: &[u8],
        mut parse: impl FnMut(&Packet) -> Option<R>,
    ) -> io::Result<Option<R>> {
        for _ in 0..2 {
            let packet = make(command, sub, (ids.len() * 2) as u8, ids);
            if let Some(value) = self.request(packet, Duration::from_millis(40), &mut parse)? {
                return Ok(Some(value));
            }
        }
        Ok(None)
    }
}

fn word(bytes: &[u8]) -> u16 {
    u16::from_be_bytes([bytes[0], bytes[1]])
}

fn valid_calibration((released, bottom): Calibration) -> bool {
    bottom != 0 && released <= 0x7fff && released.saturating_sub(bottom) > 256
}

fn map_hid(code: u32) -> u16 {
    match code {
        0..=255 => code as u16,
        0x0d00_0000 => 0x409,
        _ if code & 0xffff == 0 && code <= 0x80_0000 && code.is_power_of_two() => {
            (224 + (code >> 16).trailing_zeros()) as u16
        }
        _ => 0,
    }
}

fn records<'a>(
    packet: &'a Packet,
    command: u8,
    sub: u8,
    ids: &[u8],
    partial: bool,
) -> Option<impl Iterator<Item = (u8, &'a [u8])> + use<'a>> {
    let length = usize::from(packet[6]);
    if length == 0
        || !length.is_multiple_of(6)
        || length > ids.len() * 6
        || (!partial && length != ids.len() * 6)
        || !halljoy_addressed_header(packet, command, sub, length)
    {
        return None;
    }
    let rows = packet[7..7 + length].chunks_exact(6);
    let mut seen = [false; 256];
    for row in rows.clone() {
        let id = row[1];
        if row[0] != 0 || !ids.contains(&id) || std::mem::replace(&mut seen[usize::from(id)], true)
        {
            return None;
        }
    }
    Some(rows.map(|row| (row[1], &row[2..])))
}

struct Profile {
    keys: Vec<u8>,
    mapping: [u16; 256],
    calibration: [Calibration; 256],
    strict: bool,
}

impl Profile {
    fn new(strict: bool) -> Self {
        Self {
            keys: Vec::new(),
            mapping: [0; 256],
            calibration: [(0, 0); 256],
            strict,
        }
    }
}

fn read_map(link:&mut Session<'_,impl Transport>,ids:&[u8],profile:&mut Profile)->io::Result<bool>{
    link.records(0x83, 0, ids, |packet| {
                let rows = records(packet, 0x83, 0, ids, false)?;
                for (id, payload) in rows {
                    profile.mapping[usize::from(id)] =
                        map_hid(u32::from_be_bytes(payload.try_into().unwrap()));
                }
                Some(())
    }).map(|r|r.is_some())
}
pub fn report_shape(id:u8,bytes:usize)->bool{bytes==64&&matches!(id,0|9)}

fn configure(
    link: &mut Session<'_, impl Transport>,
    uuid: u64,
    tac75: bool,
) -> io::Result<Option<Profile>> {
    let exact = if tac75 {
        matches!(uuid, 0x1100_0000_004d | 0x1100_0000_004e | 0x1100_0000_0059)
            .then_some(TAC75_IDS.as_slice())
    } else {
        MODELS
            .iter()
            .find(|&(key, _)| *key == uuid)
            .map(|&(_, ids)| ids)
    };
    let mut profile = Profile::new(true);
    if let Some(known) = exact {
        for ids in known.chunks(MAX_KEYS) {
            if !tac75 && !read_map(link,ids,&mut profile)?{return Ok(None);}
            let calibrated = link.records(0x94, 5, ids, |packet| {
                let rows: Vec<_> = records(packet, 0x94, 5, ids, tac75)?
                    .map(|(id, payload)| (id, (word(payload), word(&payload[2..]))))
                    .collect();
                if !tac75 && rows.iter().any(|&(_, range)| !valid_calibration(range)) {
                    return None;
                }
                for (id, range) in rows
                    .into_iter()
                    .filter(|&(_, range)| valid_calibration(range))
                {
                    profile.calibration[usize::from(id)] = range;
                    profile.keys.push(id);
                }
                Some(())
            })?;
            if !tac75 && calibrated.is_none(){return Ok(None);}
        }
        if tac75{
            // Calibration batches can arrive out of order and lack records.
            // Keep physical ordering and verify a real poll before any 0x83.
            profile.keys.sort_unstable();
            let proof=if profile.keys.is_empty(){
                &known[..1]
            }else{&profile.keys[..profile.keys.len().min(4)]};
            if sample(link,proof,true,Duration::from_millis(120))?.is_none()
                || profile.keys.is_empty() || link.io.cancelled(){return Ok(None);}
            for ids in known.chunks(MAX_KEYS){
                if !read_map(link,ids,&mut profile)?{
                    for &id in ids{profile.mapping[id as usize]=FACTORY[id as usize];}
                }
            }
        }
    } else if !tac75 {
        for id in 1..128 {
            if link.io.cancelled() {
                return Ok(None);
            }
            let ids = [id];
            let assigned = link.records(0x83, 0, &ids, |packet| {
                let (_, payload) = records(packet, 0x83, 0, &ids, false)?.next()?;
                Some(map_hid(u32::from_be_bytes(payload.try_into().unwrap())))
            })?;
            let Some(hid) = assigned else { continue };
            if link
                .records(0x94, 2, &ids, |packet| samples(packet, &ids, true))?
                .is_none()
            {
                continue;
            }
            if let Some(range) = link.records(0x94, 5, &ids, |packet| {
                let (_, payload) = records(packet, 0x94, 5, &ids, false)?.next()?;
                let range = (word(payload), word(&payload[2..]));
                valid_calibration(range).then_some(range)
            })? {
                profile.keys.push(id);
                profile.mapping[usize::from(id)] = hid;
                profile.calibration[usize::from(id)] = range;
            }
        }
    }
    let minimum = if tac75 { 1 } else { 8 };
    Ok((profile.keys.len() >= minimum).then_some(profile))
}

fn legacy(link: &mut Session<'_, impl Transport>) -> io::Result<Profile> {
    let mut profile = Profile::new(false);
    let packet = make(0x83, 0, 0, &[]);
    for _ in 0..2 {
        link.request(packet, Duration::from_millis(35), |packet| {
            let length = usize::from(packet[6]);
            if length == 0
                || !length.is_multiple_of(6)
                || !halljoy_addressed_header(packet, 0x83, 0, length)
            {
                return None;
            }
            for bytes in packet[8..8 + length].chunks_exact(6) {
                let id = u16::from_le_bytes([bytes[0], bytes[1]]);
                let hid = u16::from_le_bytes([bytes[4], bytes[5]]);
                if (1..=255).contains(&id) && (1..=255).contains(&hid) {
                    profile.mapping[usize::from(id)] = hid;
                }
            }
            None::<()>
        })?;
    }
    if profile.mapping.iter().filter(|&&key| key != 0).count() >= 20 {
        profile.keys = (1..=255)
            .filter(|&id| profile.mapping[usize::from(id)] != 0)
            .collect();
    } else {
        profile.keys = LEGACY.0.to_vec();
        for (key, fallback) in profile.mapping.iter_mut().zip(LEGACY.1) {
            if *key == 0 {
                *key = fallback;
            }
        }
    }
    Ok(profile)
}

fn sample(
    link: &mut Session<'_, impl Transport>,
    ids: &[u8],
    strict: bool,
    timeout: Duration,
) -> io::Result<Option<[Sample; MAX_KEYS]>> {
    let packet = make(0x94, 2, (ids.len() * 2) as u8, ids);
    link.request(packet, timeout, |response| {
        let checksum = response.iter().copied().fold(0, u8::wrapping_add);
        if checksum != 255 {
            return None;
        }
        samples(response, ids, strict)
            .filter(|samples| strict || samples[..ids.len()].iter().any(|s| s.raw > 0))
    })
}

pub fn drive(
    io: &mut impl Transport,
    id: (u16, u16),
    numbered: bool,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    drive_with_priorities(io, id, numbered, |_, classes| classes.fill(0), submit)
}

pub fn drive_with_priorities(
    io: &mut impl Transport,
    id: (u16, u16),
    numbered: bool,
    mut priority: impl FnMut(&[u16], &mut [u8]),
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    if !candidate(id) {
        return Err(error(
            io::ErrorKind::InvalidInput,
            "addressed USB identity does not match BY",
        ));
    }
    let mut link = Session {
        io,
        numbered,
        output: Output::Interrupt,
    };
    let mut uuid = None;
    for _ in 0..if id==TAC75 {1}else{2} {
        uuid = link.request(make(0x82, 1, 6, &[]), Duration::from_millis(40), |packet| {
            if !halljoy_addressed_header(packet, 0x82, 1, 6) {
                return None;
            }
            let uuid = packet[7..13]
                .iter()
                .fold(0u64, |uuid, &byte| uuid << 8 | u64::from(byte));
            (uuid != 0).then_some(uuid)
        })?;
        if uuid.is_some() {
            break;
        }
    }
    let profile = if let Some(uuid) = uuid {
        configure(&mut link, uuid, id == TAC75)?
    } else if id != TAC75 && !matches!(id.1, 0x105c | 0x106c | 0x10bf | 0x10c0) {
        Some(legacy(&mut link)?)
    } else {
        None
    };
    if link.io.cancelled() {
        return Ok(());
    }
    let mut profile = profile.ok_or_else(|| {
        error(
            io::ErrorKind::InvalidData,
            "BY addressed layout or calibration proof was incomplete",
        )
    })?;
    if let Some(uuid) = uuid
        && let Some(ids) = if id == TAC75 {
            Some(TAC75_IDS.as_slice())
        } else {
            MODELS.iter().find(|row| row.0 == uuid).map(|row| row.1)
        }
        && let Some(name) = crate::verified_layout::find("ipi-addressed", &format!("{uuid:012X}"))
    {
        let map: Vec<_> = ids.iter().map(|&id| {
            let i = usize::from(id);
            (FACTORY[i], profile.mapping[i])
        }).filter(|&(key, _)| key != 0).collect();
        if link.io.stage_layout(name, &map) {
            profile.mapping = FACTORY;
        }
    }
    let probe = &profile.keys[..profile.keys.len().min(4)];
    if id != TAC75 && sample(&mut link, probe, profile.strict, Duration::from_millis(120))?.is_none() {
        return if link.io.cancelled() {
            Ok(())
        } else {
            Err(error(
                io::ErrorKind::InvalidData,
                "BY addressed firmware did not prove live key samples",
            ))
        };
    }

    let mut publisher = Publisher::new(submit);
    let result = (|| {
        let mut depth = [(0.0, Duration::ZERO); 256];
        let mut failures = 0;
        let mut last_good = link.io.now();
        let mut refresh = Duration::ZERO;
        let mut classes = [0; 256];
        let mut misses = 0;
        let mut index = [0; 256];
        let mut keys: Vec<_> = profile.keys.iter().enumerate().map(|(i, &id)| {
            index[id as usize] = i;
            Key::new(id, profile.mapping[id as usize])
        }).collect();
        while !link.io.cancelled() {
            let start = link.io.now();
            if start >= refresh {
                priority(&profile.mapping, &mut classes);
                for key in &mut keys { key.bound = classes[key.id as usize] != 0; }
                refresh = start + Duration::from_millis(32);
            }
            let plan = addressed_schedule::build(&mut keys, start.as_micros() as u64, MAX_KEYS, &mut misses);
            if plan.count == 0 { return Err(io::ErrorKind::InvalidData.into()); }
            let ids = &plan.ids[..plan.count];
            let response = sample(&mut link, ids, profile.strict, Duration::from_millis(8))?;
            if link.io.cancelled() { return Ok(()); }
            let now = link.io.now();
            if let Some(response) = response {
                failures = 0;
                last_good = now;
                for item in &response[..ids.len()] {
                    let id = usize::from(item.key);
                    let raw = item.raw;
                    let (released, bottom) = &mut profile.calibration[id];
                    let value = if profile.strict {
                        halljoy_addressed_depth(raw, *released, *bottom, true)
                    } else {
                        halljoy_addressed_legacy_v1(raw, released, bottom)
                    };
                    // Only the activity classifier uses the historic thresholds.
                    // Publish the original floating-point depth to all consumers.
                    keys[index[id]].sample(now.as_micros() as u64, raw, (value * 1000.0).round() as u16);
                    depth[id] = (value, now + Duration::from_millis(500));
                }
            } else {
                failures += 1;
                if failures >= 8 || now.saturating_sub(last_good) >= Duration::from_secs(1) {
                    return Err(error(io::ErrorKind::TimedOut, "BY addressed response recovery exhausted"));
                }
                // Expire late replies before reusing a request with the same keys.
                link.io.wait(Duration::from_millis(20));
                link.io.discard_pending()?;
                if link.io.cancelled() { return Ok(()); }
            }
            publisher.update(depth_frame(profile.mapping.iter().zip(&depth).map(
                |(&key, &(value, until))| (key, if until > now { value } else { 0.0 }),
            )))?;
        }
        Ok(())
    })();
    result.and(publisher.clear())
}


#[path="qualification/tac75.rs"]
pub(crate) mod fixture;
