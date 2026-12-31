//! Logitech G512 X 75. LATE and SHIFTED are reports from a keyboard with
//! firmware 81.05.B0020, the others are built from the same layout. The session
//! may query the feature and switch its travel events. Reject any other HID++
//! request in every scenario.
use super::{Receipt, Trace, ensure, replay::Replay};
use crate::vendor_hid::{Output, logitech_rapid::{self as rapid, g512x}};
use std::{collections::VecDeque, io};

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Rest, Absent, Late, Shifted, FineUnits, Iso,
    NoFeature, OldVersion, NewVersion, WrongUnit, NoTravel, NoAck, TooDeep, Foreign, Truncated, Cancelled,
}
use Case::*;

const INDEX: u8 = 12;
const W: u8 = 0x10;
const A: u8 = 0x19;
const D: u8 = 0x1b;
const UP: u8 = 0x3c;
const LEFT: u8 = 0x3d;
const DOWN: u8 = 0x3f;

fn report(more: bool, keys: &[(u8, u16)]) -> Vec<u8> {
    let mut data = vec![0; 20];
    data[..5].copy_from_slice(&[0x11, 0xff, INDEX, 0, more.into()]);
    for (i, slot) in data[5..].chunks_exact_mut(3).enumerate() {
        let (id, depth) = keys.get(i).copied().unwrap_or((0xff, 0));
        slot[0] = id;
        slot[1..].copy_from_slice(&depth.to_be_bytes());
    }
    data
}

fn stream(case: Case) -> Vec<Vec<u8>> {
    // An empty slot is marked by its index alone, wherever it stands.
    let mut gap = report(false, &[(W, 20), (0xff, 0xffff), (D, 0)]);
    gap[17] = 0xff;
    let six = [
        report(true, &[(W, 40), (A, 10), (D, 5), (UP, 4), (0x18, 3)]),
        report(false, &[(0x04, 40)]),
    ];
    let mut out = vec![report(false, &[]), gap];
    out.extend(six.clone());
    match case {
        Rest => out.push(report(false, &[(W, 0), (A, 0), (D, 0), (UP, 0), (0x18, 0)])),
        Late => {
            // The last travel of the arrow arrived 0.6 s before the second part.
            out.push(report(true, &[(D, 40), (A, 40), (DOWN, 40), (UP, 40), (LEFT, 34)]));
            out.push(report(false, &[(W, 40)]));
            out.push(report(true, &[(D, 40), (A, 40), (DOWN, 40), (UP, 40), (LEFT, 40)]));
            return out;
        }
        Shifted => {
            // The arrow is released between the parts, and W moves up unseen.
            out.push(report(true, &[(D, 40), (A, 40), (DOWN, 40), (UP, 40), (LEFT, 5)]));
            out.push(report(false, &[(W, 40)]));
            out.push(report(true, &[(D, 40), (A, 40), (DOWN, 40), (UP, 40), (LEFT, 3)]));
            out.push(report(false, &[]));
            out.push(report(true, &[(D, 40), (A, 40), (DOWN, 40), (UP, 40), (LEFT, 2)]));
            out.push(report(false, &[(W, 40)]));
        }
        TooDeep => return vec![report(false, &[(W, 45)]); 17],
        Foreign => {
            // Another feature, a reply to G HUB and a foreign device index.
            for (at, value) in [(2, INDEX + 1), (3, 0x35), (1, 1)] {
                let mut other = report(false, &[(W, 40)]);
                other[at] = value;
                out.push(other);
            }
            out.drain(..out.len() - 3);
            return out;
        }
        Truncated => {
            out = vec![report(false, &[(W, 40)])];
            out[0].truncate(19);
            return out;
        }
        FineUnits => {
            for data in &mut out {
                for slot in data[5..].chunks_exact_mut(3) {
                    let depth = if slot[0] == 0xff { 0 } else { u16::from_be_bytes([slot[1], slot[2]]) * 10 };
                    slot[1..].copy_from_slice(&depth.to_be_bytes());
                }
            }
            // Version 2 never lists a resting key and keeps empty slots last.
            out[1] = report(false, &[(W, 200)]);
        }
        Iso => out.extend([report(false, &[(0x27, 30), (W, 40)]), report(false, &[(0x27, 31), (W, 40)])]),
        _ => {}
    }
    out.extend([report(false, &[]), report(false, &[])]);
    out
}

fn session(case: Case) -> io::Result<(Trace, Replay)> {
    let mut wire = Replay::new(move |io, q, out| {
        ensure(out == Output::Interrupt && q.len() == 19 && q[0] == 0xff, "G512 X request")?;
        let mut reply = vec![0; 20];
        reply[..4].copy_from_slice(&[0x11, 0xff, q[1], q[2]]);
        match q[1..5] {
            [0, 0x0b, 0x1b, 8] => {
                let version = match case { OldVersion => 0, FineUnits => 2, NewVersion => 3, _ => 1 };
                reply[4..7].copy_from_slice(&[if case == NoFeature { 0 } else { INDEX }, 0, version]);
            }
            [INDEX, 0x0b, 0, 0] => {
                let travel: u16 = match case { FineUnits | WrongUnit => 400, NoTravel => 0, _ => 40 };
                reply[4..7].copy_from_slice(&[2, 5, 0x80]);
                reply[7..9].copy_from_slice(&travel.to_be_bytes());
            }
            [INDEX, 0x3b, 1, 0] => {
                if case == NoAck { return Ok(()); }
                io.replies.push_back(reply);
                let frames = stream(case);
                if case == Shifted {
                    // One silent poll before the last three reports, as recorded.
                    io.read_steps = VecDeque::from_iter((0..frames.len() - 3).map(|_| Ok(0)).chain([Ok(1)]));
                }
                io.replies.extend(frames);
                io.replies.push_back(vec![]);
                return Ok(());
            }
            [INDEX, 0x3b, 0, 0] => return Ok(()),
            _ => return Err(io::Error::other("unexpected HID++ request to the G512 X 75")),
        }
        io.replies.push_back(reply);
        Ok(())
    });
    wire.stop = case == Cancelled;
    let mut trace = Trace::default();
    let mut half = false;
    let mut chord = false;
    let mut six = 0;
    let mut arrow = 0.0;
    let mut dropped = false;
    let result = rapid::drive(&mut wire, rapid::G512_X_75, |depths| {
        trace.frame(depths)?;
        half |= depths[26] == 0.5 && depths[7] == 0.0;
        chord |= depths[26] == 1.0 && depths[4] == 0.25 && depths[7] == 0.125
            && depths[82] == 0.1 && depths[22] > 0.07 && depths[225] == 1.0;
        if [4, 7, 26, 81, 82].iter().all(|&key| depths[key] == 1.0) {
            six += 1;
            arrow = depths[80];
        } else if six != 0 {
            // Every key may only leave the chord together, at the end.
            dropped |= !trace.final_neutral;
        }
        Ok(())
    });
    let armed = wire.writes.iter().any(|(q, _)| q[1..4] == [INDEX, 0x3b, 1]);
    if matches!(case, Rest | Absent | Late | Shifted | FineUnits | Iso) {
        result?;
        ensure(half && chord && trace.first_neutral && trace.final_neutral && trace.full && trace.intermediate,
            "G512 X travel, chord or release")?;
        ensure(!dropped && match case {
            Late => arrow == 1.0,
            Shifted => six >= 4 && arrow == 0.05,
            _ => six == 0,
        }, "G512 X split list")?;
    } else {
        ensure(!trace.full && !trace.intermediate, "G512 X published an unproved depth")?;
        ensure(result.is_ok() == matches!(case, Cancelled | Foreign | Truncated), "G512 X refusal")?;
        ensure(armed == matches!(case, NoAck | TooDeep | Foreign | Truncated), "G512 X proof boundary")?;
    }
    ensure(!armed || wire.writes.last().is_some_and(|(q, _)| q[1..4] == [INDEX, 0x3b, 0]), "G512 X stream left on")?;
    Ok((trace, wire))
}

pub(super) fn qualify() -> io::Result<Receipt> {
    let find = |region| crate::verified_layout::find("logitech-rapid", region);
    ensure(rapid::exact(rapid::G512_X_75) && rapid::layout(rapid::G512_X_75) == Some(g512x::ANSI)
        && find("G512X75-046D-C35F-ANSI") == Some(g512x::ANSI)
        && find("G512X75-046D-C35F-ISO") == Some(g512x::ISO), "G512 X layout")?;
    // Both regional presets share C35F. A layout alone never confirms another device.
    let notice = |pid, preset| crate::support_advisory::flags(
        30, (rapid::VENDOR, pid), Some(preset), crate::support_advisory::Proof::Standard,
    );
    for preset in [g512x::ANSI, g512x::ISO] {
        ensure(notice(rapid::G512_X_75, preset) == 0 && notice(rapid::PRO_X2, preset) != 0,
            "G512 X support notice identity")?;
    }
    let mut r = Receipt::default();
    for case in [Rest, Absent, Late, Shifted, FineUnits, Iso] {
        let (trace, wire) = session(case)?;
        r.sample(&trace)?;
        ensure(wire.staged.map(|(name, _)| name) == (case == Iso).then_some(g512x::ISO), "G512 X region")?;
    }
    for case in [NoFeature, OldVersion, NewVersion, WrongUnit, NoTravel, NoAck, TooDeep, Foreign, Truncated, Cancelled] {
        r.refused(session(case)?.0.peak == 0, "G512 X invalid session")?;
    }
    // The feature reports one key at a time on the PRO X TKL RAPID.
    let mut excluded = Replay::new(|_, _, _| Err(io::Error::other("command to an excluded model")));
    r.refused(rapid::drive(&mut excluded, 0xc35b, |_| Ok(())).is_err() && excluded.writes.is_empty(),
        "PRO X TKL RAPID admitted")?;
    for field in ["proof_to_subscribe", "layout_auto", "volatile_only"] { r.record(field, 1); }
    Ok(r)
}

#[test]
fn g512x_qualification() { qualify().unwrap(); }

#[test]
fn g512x_table_covers_both_boards_once() {
    let mut slots = std::collections::BTreeSet::new();
    let mut usages = std::collections::BTreeSet::new();
    let ansi = g512x::KEYS.iter().map(|k| (k.0, k.1));
    for (slot, usage) in ansi.chain(g512x::ISO_ONLY) {
        assert!(slots.insert(slot) && usages.insert(usage), "{slot:#x} {usage:#x}");
        assert_eq!(g512x::MAP[usize::from(slot)], usage);
    }
    assert_eq!(slots.len(), 83);
    assert_eq!(g512x::MAP.iter().filter(|&&key| key != 0).count(), 83);
}
