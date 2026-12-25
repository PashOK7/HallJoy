//! Live-reader contracts for the original Windows report checks.
//! Each fixture exercises the same entry points that receive USB reports.
use super::{Trace, ensure, replay::Replay};
use std::io;

pub(super) fn wooting() -> io::Result<()> {
    use crate::wooting::input_payload;
    let v1 = [0, 4, 255, 0, 4, 51, 3, 0xcd, 102, 0, 0, 0, 0, 5, 255];
    for pid in [0xff01, 0xff02] {
        ensure(
            input_payload(0x03eb, pid, 0xff54, &v1)
                .is_some_and(|d| d[4] == 0.2 && d[0x3cd] == 0.4 && d[5] == 0.),
            "Wooting V1 duplicate or terminator",
        )?;
        ensure(
            input_payload(0x03eb, pid, 0xff53, &v1).is_none(),
            "Wooting V1 page",
        )?;
    }
    for (pid, right) in [(0x1340, 0xad), (0x1410, 0xac)] {
        let v2 = [
            0xa4, 44, 0, 64, 0xa8, 44, 0, 192, 0xa6, 9, 0x90, 102, right, 9, 0x90, 230,
        ];
        let pressed = input_payload(0x31e3, pid, 0xff53, &v2);
        ensure(
            pressed.is_some_and(|d| {
                d[0x480..=0x483] == [256., 768., 410., 922.].map(|n| n / 1023.)
                    && d[44] == d[0x481]
                    && d[0x409] == d[0x483]
            }),
            "Wooting V2 split space or Fn",
        )?;
        let released = input_payload(0x31e3, pid, 0xff53, &v2[12..]);
        ensure(
            released.is_some_and(|d| d[44] == 0. && d[0x482] == 0. && d[0x483] == 922. / 1023.),
            "Wooting split release",
        )?;
        let levels = [22u8, 23].map(|n| {
            input_payload(0x31e3, pid, 0xff53, &[1, 4, (n & 3) << 6, n >> 2]).map(|d| d[4])
        });
        ensure(
            levels == [Some(22. / 1023.), Some(23. / 1023.)],
            "Wooting V2 lost native levels",
        )?;
    }
    Ok(())
}

pub(super) fn razer() -> io::Result<()> {
    use crate::razer::{decode_depth, report_id};
    let v2 = [7, 0x12, 127, 0x3b, 255, 0x12, 12, 0, 0, 0x21, 255];
    let v3 = [11, 0x12, 127, 0, 0x3b, 255, 55, 0x81, 255, 0, 0x21];
    for pid in [0x0266, 0x0282, 0x02a6] {
        let rid = report_id(0x1532, pid);
        let report = if rid == 7 { v2 } else { v3 };
        let frame = decode_depth(0x1532, pid, &report);
        ensure(
            frame.is_some_and(|d| {
                d[0x1a] == 127. / 255.
                    && d[0x409] == 1.
                    && d.iter().filter(|&&v| v > 0.).count() == 2
            }),
            "Huntsman duplicate or scan code",
        )?;
        ensure(
            decode_depth(0x1532, pid, &[rid, 0]).is_some_and(|d| d.iter().all(|&v| v == 0.)),
            "Huntsman release",
        )?;
        ensure(
            decode_depth(0x1533, pid, &report).is_none(),
            "Huntsman wrong vendor",
        )?;
    }
    ensure(
        decode_depth(0x1532, 0x02a6, &[11, 0x12, 255]).is_none()
            && decode_depth(0x1532, 0x02a6, &[7, 0x12, 255]).is_none(),
        "Huntsman V3 partial or wrong report",
    )
}

pub(super) fn nuphy() -> io::Result<()> {
    use crate::nuphy::{PassiveSample, passive_input};
    let depth = |pid, d: &[u8]| match passive_input(0x19f5, pid, d) {
        Some(PassiveSample::Travel { code, depth }) => Some((code, depth)),
        _ => None,
    };
    let mut r = [0; 64];
    r[..8].copy_from_slice(&[0xa0, 0x10, 0, 0x2c, 0, 7, 0, 0]);
    // CritHit reports a stroke five units longer than calibrated travel.
    for (pid, stroke, scale) in [(0x6120, 330u16, 330u16), (0x9054, 365, 360)] {
        r[14..16].copy_from_slice(&stroke.to_be_bytes());
        for v in [1, scale / 2, scale, stroke, 0] {
            r[6..8].copy_from_slice(&v.to_be_bytes());
            ensure(
                depth(pid, &r) == Some((44, v.min(scale) as f32 / scale as f32)),
                "A0 calibrated travel or release",
            )?;
        }
        ensure(depth(pid, &r[..7]).is_none(), "A0 truncated travel")?;
    }
    r[..8].copy_from_slice(&[0xa0, 0x10, 0x80, 0, 1, 0x90, 0xff, 0xff]);
    ensure(
        depth(0xfe70, &r) == Some((0xe7, 0.5))
            && depth(0xfee0, &r) == Some((0xe7, 0.25))
            && depth(0xffff, &r).is_none(),
        "A0 modifier, travel scale or identity",
    )?;
    super::usb::air75()?.format("OPEN_AIR75")?;
    Ok(())
}

pub(super) fn madlions() -> io::Result<()> {
    use crate::madlions::session::{fixture, supported};
    for product in [
        0x1053, 0x1054, 0x1055, 0x1056, 0x105d, 0x1057, 0x1058, 0x1059, 0x105a, 0x105c, 0x10a7,
    ] {
        let id = (0x373b, product);
        ensure(supported(id), "MADLIONS identity")?;
        fixture::poll(id)?;
    }
    fixture::qualify()?.format("MADLIONS")?;
    Ok(())
}

pub(super) fn drunkdeer() -> io::Result<()> {
    use crate::vendor_hid::{
        Output,
        drunkdeer::{REPORT_SIZE, drive},
    };
    // The A/D chord spans both legacy and wide layouts. Exercise all three
    // native scales, out-of-order matrix chunks and a lost final chunk.
    for (pid, signature, firmware, scale) in [
        (0x2383, [11, 1, 1], (4, 3), 40u16),
        (0x2383, [11, 1, 1], (5, 3), 200),
        (0x2390, [11, 2, 3], (0, 0), 200),
        (0x2387, [11, 4, 4], (0, 0), 660),
    ] {
        let wide = scale == 660;
        for partial in [false, true] {
            let mut dev = Replay::new(move |w, q, mode| {
                ensure(
                    mode == Output::Interrupt && q.len() + 1 == REPORT_SIZE,
                    "DrunkDeer output report",
                )?;
                let cycle = w.writes.len() - 1;
                if cycle == 0 {
                    ensure(q[..2] == [0xa0, 2], "DrunkDeer identity request")?;
                    let mut r = vec![0; REPORT_SIZE];
                    r[..4].copy_from_slice(&[4, 0xa0, 2, 0]);
                    r[5..8].copy_from_slice(&signature);
                    (r[8], r[9]) = firmware;
                    w.replies.push_back(r);
                    return Ok(());
                }
                ensure(
                    q[..3] == [if wide { 0xfd } else { 0xb6 }, 3, 1],
                    "DrunkDeer tracking command",
                )?;
                if cycle > 3 {
                    w.replies.push_back(vec![]);
                    return Ok(());
                }
                let chunks = if wide { 5 } else { 3 };
                for page in (usize::from(partial)..chunks).rev() {
                    let mut r = vec![0; REPORT_SIZE];
                    if wide {
                        r[..4].copy_from_slice(&[4, 0xfd, 6, page as u8]);
                    } else {
                        r[..5].copy_from_slice(&[4, 0xb7, 0, 0, page as u8]);
                    }
                    for (slot, value) in [
                        (64, if cycle == 1 { scale / 2 } else { 0 }),
                        (66, if cycle <= 2 { scale } else { 0 }),
                    ] {
                        if wide && slot / 30 == page {
                            let at = 4 + 2 * (slot % 30);
                            r[at..at + 2].copy_from_slice(&value.to_le_bytes());
                        } else if !wide && slot / 59 == page {
                            r[5 + slot % 59] = value as u8;
                        }
                    }
                    w.replies.push_back(r);
                }
                Ok(())
            });
            let mut tr = Trace::default();
            let result = drive(&mut dev, pid, |d| {
                ensure(
                    [d[4], d[7]]
                        == match tr.frames {
                            0 => [0.5, 1.],
                            1 => [0., 1.],
                            _ => [0., 0.],
                        },
                    "DrunkDeer matrix positions or scale",
                )?;
                tr.frame(d)
            });
            if partial {
                ensure(result.is_err() && tr.frames == 0, "DrunkDeer torn matrix")?;
            } else {
                result?;
                tr.chord()?;
                ensure(
                    tr.frames >= 3 && tr.intermediate && tr.full,
                    "DrunkDeer missing partial release",
                )?;
            }
        }
    }
    Ok(())
}

pub(super) fn mini60() -> io::Result<()> {
    use crate::vendor_hid::{Output, mini60};
    for (product, named, signature, control, admit) in [
        (0x8032u16, false, 0u16, false, true),
        (0x80a1, false, 0, true, true),
        (0x80a2, true, 0, false, true),
        (0x80a2, false, 0x110c, true, true),
        (0x80a2, false, 0, false, false),
    ] {
        let mut wire = Replay::new(move |wire, request, output| {
            ensure(
                request.len() == 64 && request[0] == 0xaa,
                "MINI60 command length or marker",
            )?;
            if control && output == Output::Interrupt {
                ensure(request[1] == 0x10, "MINI60 fallback probe")?;
                return Err(io::ErrorKind::Unsupported.into());
            }
            ensure(
                control == (output == Output::Control),
                "MINI60 mixed transports",
            )?;
            let mut answer = vec![0; 64];
            answer[0] = 0x55;
            answer[1..5].copy_from_slice(&request[1..5]);
            match request[1] {
                0x10 => {
                    answer[12..14].copy_from_slice(&0x0c45u16.to_le_bytes());
                    answer[14..16].copy_from_slice(&product.to_le_bytes());
                    answer[20..22].copy_from_slice(&0x0166u16.to_le_bytes());
                    answer[22..24].copy_from_slice(&signature.to_le_bytes());
                    wire.replies.push_back(answer);
                }
                0x12 if admit => {
                    let offset = usize::from(u16::from_le_bytes([request[3], request[4]]));
                    let length = usize::from(request[2]);
                    let prior = wire.writes.iter().filter(|(r, _)| r[1] == 0x12).count() - 1;
                    ensure(
                        offset == prior * 56
                            && offset < 512
                            && length == (512 - offset).min(56)
                            && (request[6] != 0) == (offset + length == 512),
                        "MINI60 incomplete assignment read",
                    )?;
                    if offset == 168 {
                        answer[36..40].copy_from_slice(&[2, 0, 26, 0]);
                    }
                    wire.replies.push_back(answer);
                }
                0x66 if admit => {
                    ensure(
                        wire.writes.iter().filter(|(r, _)| r[1] == 0x12).count() == 10,
                        "MINI60 map before streaming",
                    )?;
                    for (slot, travel) in [(49, 170u16), (51, 340), (49, 0)] {
                        let mut report = vec![0; 64];
                        report[..3].copy_from_slice(&[0x55, 0xfb, slot]);
                        report[10..12].copy_from_slice(&travel.to_le_bytes());
                        report[12] = 34;
                        wire.replies.push_back(report);
                    }
                    wire.replies.push_back(vec![]);
                }
                0x67 if admit => {}
                _ => return Err(io::Error::other("unexpected MINI60 command")),
            }
            Ok(())
        });
        let mut frames = vec![];
        let result = mini60::drive(&mut wire, product, named, |d| {
            frames.push([d[4], d[26], d[7]]);
            Ok(())
        });
        if admit {
            result?;
            ensure(
                frames == [[0., 0.5, 0.], [0., 0.5, 1.], [0., 0., 1.], [0.; 3]]
                    && wire.writes.last().is_some_and(|(r, _)| r[1] == 0x67),
                "MINI60 chord, remap or teardown",
            )?;
        } else {
            ensure(
                result.is_err_and(|e| e.kind() == io::ErrorKind::InvalidData)
                    && wire.writes.len() == 1
                    && frames.is_empty(),
                "MINI60 admitted a shared PID without proof",
            )?;
        }
    }
    ensure(
        mini60::name(0x80b1).is_none() && mini60::pro_name("Aula MINI60 HE Pro"),
        "MINI60 alias",
    )
}

pub fn hero() -> io::Result<()> {
    use crate::vendor_hid::{Output, hero};
    let mut wire = Replay::new(|wire, request, output| {
        ensure(
            // This transport adds the report ID to its 63-byte payload.
            output == Output::Interrupt
                && request.len() == 63
                && request[5] <= 18
                && request
                    .iter()
                    .copied()
                    .fold(hero::REPORT_ID, u8::wrapping_add)
                    == 255,
            "HERO transfer",
        )?;
        let mut answer = vec![0; 64];
        answer[..6].copy_from_slice(&[9, request[0], request[1], 0, 1, 0]);
        let count = usize::from(request[5]) / 2;
        let checksum = |packet: &mut [u8]| {
            packet[63] = 255u8.wrapping_sub(packet[..63].iter().copied().fold(0, u8::wrapping_add));
        };
        match request[0] {
            0x82 => {
                answer[6] = 6;
                answer[7..13].copy_from_slice(&[0x11, 0, 0, 0, 0, 5]);
            }
            0x83 | 0x94 => {
                answer[6] = (count * 6) as u8;
                let polls = wire
                    .writes
                    .iter()
                    .filter(|(r, _)| r[..2] == [0x94, 2])
                    .count();
                for i in 0..count {
                    let record = 7 + 6 * i;
                    let pos = request[7 + 2 * i];
                    answer[record + 1] = pos;
                    match (request[0], request[1]) {
                        (0x83, 0) => {
                            answer[record + 5] = match pos {
                                43 => 4,
                                30 => 26,
                                _ => 0,
                            };
                        }
                        (0x94, 5) if pos == 30 => {
                            // A missing range on one key must not affect its neighbour.
                        }
                        (0x94, 5) => {
                            answer[record + 2..record + 4].copy_from_slice(&10000u16.to_be_bytes());
                            answer[record + 4..record + 6].copy_from_slice(&5000u16.to_be_bytes());
                        }
                        (0x94, 2) => {
                            let depth = match (pos, polls) {
                                (43, 1) => 9967u16,
                                (43, 2) => 0x8000 | 8750,
                                (43, 3) => 5000,
                                (30, _) => 5100,
                                _ => 10000,
                            };
                            answer[record + 2..record + 4].copy_from_slice(&depth.to_be_bytes());
                        }
                        _ => return Err(io::Error::other("unexpected HERO subcommand")),
                    }
                }
                if request[1] == 2 && polls == 1 {
                    let mut stale = answer.clone();
                    stale[8] = 99;
                    checksum(&mut stale);
                    wire.replies.push_back(stale);
                }
                if request[1] == 2 && polls == 4 {
                    wire.replies.push_back(vec![]);
                    return Ok(());
                }
            }
            _ => return Err(io::Error::other("unexpected HERO command")),
        }
        checksum(&mut answer);
        wire.replies.push_back(answer);
        Ok(())
    });
    let mut states = vec![];
    let mut proof = Vec::new();
    hero::drive_observed(
        &mut wire,
        |_, classes| classes.fill(0),
        |batch| proof.extend_from_slice(batch),
        |d| {
            states.push((d[4], d[26]));
            Ok(())
        },
    )?;
    ensure(
        states == [(0.0, 0.0), (0.25, 0.0), (1.0, 0.0), (0.0, 0.0)],
        "HERO84 invalid or stale update",
    )?;
    let key: Vec<_> = proof.iter().filter(|p| p.position == 43).collect();
    ensure(
        key.len() == 3
            && (key[1].adc, key[1].released, key[1].bottom) == (8750, 10000, 5000)
            && key[1].depth == 0.25
            && key[1].scanner_lock
            && proof.iter().all(|p| p.position != 99),
        "HERO84 fixed calibration",
    )?;
    ensure(
        wire.writes
            .iter()
            .filter(|(r, _)| r[..2] == [0x94, 5])
            .count()
            == 10
            && wire
                .writes
                .iter()
                .skip(21)
                .all(|(r, _)| r[..2] == [0x94, 2])
            && wire
                .writes
                .iter()
                .filter(|(r, _)| r[..2] == [0x94, 2])
                .count()
                == 4,
        "HERO84 poll sequence",
    )
}
