//! Read-only 5C multipart protocol used by JingTai V1 and Slice75.

use super::{Output, Publisher, Transport, depth_frame, error};
use crate::{Depths, aula};
use std::{io, time::Duration};

const SLOTS: usize = 126;

pub struct Profile {
    product: &'static str,
    pub name: &'static str,
    actions: &'static [u16; SLOTS],
    range: u16,
    factory_proof: bool,
    lenient: bool,
}

impl Profile {
    pub fn slice75(&self) -> bool { self.product == "SLICE75-1CA3-0701" }
}

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/jingtai_catalog.rs"));

static CLOUD98: Profile = Profile {
    product: "CLOUD98-1C4F-EE88",
    name: crate::cloud98::NAME,
    actions: &[0; SLOTS], // Live DEFKEY table only.
    range: crate::cloud98::RANGE,
    factory_proof: true,
    lenient: false,
};

const SPECIAL: &[(u16, u16, &Profile)] = &[
    (0x1ca5, 0x0807, &MG75),
    (0x1ca3, 0x0701, &SLICE75),
    (0x36a7, 0xf887, &YING75),
];

pub fn candidate(id: (u16, u16)) -> bool {
    SPECIAL.iter().any(|&(vid, pid, _)| id == (vid, pid))
        || IDENTITIES.iter().any(|&(vid, pid, _, _)| id == (vid, pid))
}

pub fn profile(id: (u16, u16), name: &str) -> Option<&'static Profile> {
    if crate::cloud98::matches(id, name) {
        return Some(&CLOUD98);
    }
    let name = name.trim_end();
    SPECIAL
        .iter()
        .find_map(|&(vid, pid, p)| {
            (id == (vid, pid) && p.name.eq_ignore_ascii_case(name)).then_some(p)
        })
        .or_else(|| {
            IDENTITIES.iter().find_map(|&(vid, pid, label, p)| {
                (id == (vid, pid) && label.eq_ignore_ascii_case(name)).then_some(p)
            })
        })
}

struct Frame {
    data: [u8; 256],
    size: usize,
}

fn checksum(frame: &[u8]) -> u8 {
    let length = usize::from(frame[1]);
    let last = if length == 0 { 0 } else { frame[length + 3] };
    aula::halljoy_win_max_checksum(frame[1], frame[2], last)
}

fn request(op: u8, payload: &[u8]) -> [u8; 64] {
    let mut report = [0; 64];
    report[..3].copy_from_slice(&[0x5c, payload.len() as u8, op]);
    report[4..4 + payload.len()].copy_from_slice(payload);
    report[3] = checksum(&report);
    report
}

fn exchange(io: &mut impl Transport, command: [u8; 64], lenient: bool) -> io::Result<Frame> {
    if io.cancelled() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    // The travel response does not echo the half. Independently received
    // reports must not be left queued before issuing the next request.
    io.require_idle()?;
    io.write(&command, Output::Interrupt)?;
    let mut frame = Frame {
        data: [0; 256],
        size: 0,
    };
    let mut filled = 0;
    let deadline = io.now() + Duration::from_millis(120);
    while frame.size == 0 || filled < frame.size {
        if io.cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let mut report = [0; 64];
        if io.read(&mut report, deadline)? != Some(64) {
            return Err(error(
                io::ErrorKind::TimedOut,
                "JingTai incomplete response",
            ));
        }
        if filled == 0 {
            if report[0] != 0x5c || report[2] != (command[2] | 0x80) || (!lenient && report[4] != 0)
            {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "JingTai response header does not match the outstanding read",
                ));
            }
            frame.size = if lenient && command[2] == 0x12 {
                132
            } else {
                usize::from(report[1]) + 4
            };
            if !(5..=frame.data.len()).contains(&frame.size) {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "JingTai response length is invalid",
                ));
            }
        }
        let end = (filled + report.len()).min(frame.size);
        frame.data[filled..end].copy_from_slice(&report[..end - filled]);
        filled = end;
    }
    if !lenient && frame.data[3] != checksum(&frame.data) {
        return Err(error(
            io::ErrorKind::InvalidData,
            "JingTai response checksum failed",
        ));
    }
    Ok(frame)
}

fn decode(action: u16) -> u16 {
    match action {
        0xf001 => 0x409,
        0..=255 => action,
        _ => 0,
    }
}

fn selector(action: u16) -> u8 {
    if action == 0xf001 { 1 } else { action as u8 }
}

fn read_depth(io: &mut impl Transport, half: u8, profile: &Profile) -> io::Result<[f32; 63]> {
    let frame = exchange(io, request(0x12, &[2, half, 255, 255]), profile.lenient)?;
    let mut raw = [0; 63];
    if frame.size != 132
        || !aula::halljoy_mg75_depth(frame.data[..132].try_into().unwrap(), &mut raw)
    {
        return Err(error(
            io::ErrorKind::InvalidData,
            "JingTai travel sample was malformed",
        ));
    }
    Ok(raw.map(|value| crate::halljoy_depth_ratio(value.into(), profile.range.into())))
}

fn factory_matches(frame: &Frame, row: usize, actions: &[u16; SLOTS]) -> bool {
    frame.size == 49
        && frame.data[5] == row as u8
        && frame.data[27] == row as u8 + 1
        && frame.data[6..27]
            .iter()
            .chain(&frame.data[28..49])
            .copied()
            .eq(actions[row * 21..(row + 2) * 21]
                .iter()
                .copied()
                .map(selector))
}

fn assignments(
    io: &mut impl Transport,
    profile: &Profile,
    keys: &mut [u16; SLOTS],
) -> io::Result<()> {
    let slots: Vec<_> = profile
        .actions
        .iter()
        .enumerate()
        .filter(|&(_, &action)| action != 0)
        .collect();
    for group in slots.chunks(14) {
        let mut payload = [0; 57];
        for (index, &(_, &action)) in group.iter().enumerate() {
            payload[1 + 4 * index] = selector(action);
        }
        let frame = exchange(io, request(0x23, &payload), profile.lenient)?;
        if frame.size != 61 {
            continue;
        }
        for (index, &(slot, &action)) in group.iter().enumerate() {
            let record = &frame.data[5 + 4 * index..9 + 4 * index];
            if record[..2] == [selector(action), 0] {
                keys[slot] = decode(u16::from_le_bytes([record[2], record[3]]));
            }
        }
    }
    Ok(())
}

pub fn drive(
    io: &mut impl Transport,
    profile: &Profile,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    if std::ptr::eq(profile, &CLOUD98) {
        return cloud98_drive(io, submit);
    }
    if profile.factory_proof {
        let mut mac = *profile.actions;
        mac.swap(106, 107);
        for row in [0, 2, 4] {
            let frame = exchange(io, request(0x2b, &[0, row, row + 1]), profile.lenient)?;
            if !factory_matches(&frame, usize::from(row), profile.actions)
                && !(profile.lenient && factory_matches(&frame, usize::from(row), &mac))
            {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "JingTai factory proof did not match the USB profile",
                ));
            }
        }
    }
    for half in [1, 2] {
        read_depth(io, half, profile)?;
    }
    let mut keys = profile.actions.map(decode);
    assignments(io, profile, &mut keys)?;
    let family = if profile.slice75() { "chilkey-slice75" } else { "irok-mg75-pro" };
    if let Some(preset) = crate::verified_layout::find(family, profile.product) {
        let factory = profile.actions.map(decode);
        let map: Vec<_> = factory.into_iter().zip(keys).filter(|&(key, _)| key != 0).collect();
        if io.stage_layout(preset, &map) {
            keys = factory;
        }
    }
    let mut publisher = Publisher::new(submit);
    let mut depths = [0.0; SLOTS];
    let active = (|| {
        while !io.cancelled() {
            let started = io.now();
            for half in [1, 2] {
                let values = read_depth(io, half, profile)?;
                if io.cancelled() {
                    return Ok(());
                }
                let start = usize::from(half - 1) * 63;
                depths[start..start + 63].copy_from_slice(&values);
            }
            crate::report_rates::received(crate::report_rates::Kind::MatrixScan);
            publisher.update(depth_frame(keys.into_iter().zip(depths)))?;
            io.wait(Duration::from_millis(1).saturating_sub(io.now().saturating_sub(started)));
        }
        Ok(())
    })();
    active.and(publisher.clear())
}

fn cloud98_drive(
    io: &mut impl Transport,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let mut map = crate::cloud98::Map::default();
    let mut transfer = |tx, rx: &mut [u8; 256]| match exchange(io, tx, false) {
        Ok(frame) => {
            *rx = frame.data;
            frame.size
        }
        Err(_) => 0,
    };
    crate::cloud98::setup(&mut transfer, &mut map)
        .map_err(|code| io::Error::other(format!("Cloud98 setup {code:#x}")))?;
    let mut publisher = Publisher::new(submit);
    let factory = map.factory.map(decode);
    let pairs: Vec<_> = factory.into_iter().zip(map.assigned).filter(|&(key, _)| key != 0).collect();
    let keys = if crate::verified_layout::find("irok-mg75-pro", CLOUD98.product)
        .is_some_and(|preset| io.stage_layout(preset, &pairs)) {
        factory
    } else {
        map.assigned
    };
    let mut raw = [0; SLOTS];
    let result = (|| {
        while !io.cancelled() {
            let mut failed = None;
            let sample = crate::cloud98::sample(
                &mut |tx, rx| match exchange(io, tx, false) {
                    Ok(frame) => {
                        *rx = frame.data;
                        frame.size
                    }
                    Err(err) => {
                        failed = Some(err);
                        0
                    }
                },
                &mut raw,
            );
            if let Some(err) = failed {
                return Err(err);
            }
            sample.map_err(|code| io::Error::other(format!("Cloud98 sample {code:#x}")))?;
            if io.cancelled() {
                break;
            }
            crate::report_rates::received(crate::report_rates::Kind::MatrixScan);
            publisher.update(depth_frame(keys.iter().copied().zip(raw.map(
                |v| crate::halljoy_depth_ratio(v.into(), crate::cloud98::RANGE.into()),
            ))))?;
        }
        Ok(())
    })();
    result.and(publisher.clear())
}
