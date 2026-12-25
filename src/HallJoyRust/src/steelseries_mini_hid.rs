use super::*;

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/apex_mini_factory.rs"));

fn command(opcode: u8, radio: bool) -> Report {
    let mut packet = [0; 65];
    packet[1] = if radio { opcode | 0x40 } else { opcode };
    packet
}

fn stm(opcode: u8, radio: bool, start: usize, count: usize) -> Report {
    let mut packet = command(5, radio);
    packet[2..5].copy_from_slice(&[opcode, count as u8, start as u8]);
    packet
}

// Keep the native support report stage / error numbers stable.
#[derive(Clone, Copy)]
#[repr(u64)]
enum Stage {
    Nordic,
    Stm,
    Layout,
    Calibration,
    FirstFrame,
    Live,
    Receiver,
}

fn refused(io: &impl Port, stage: Stage, code: u64, page: usize, envelope: u32) {
    io.event(
        c"apex.mini_refused",
        stage as u64,
        (code << 32) | page as u64,
    );
    if envelope != 0 {
        io.event(c"apex.mini_reply_shape", envelope.into(), page as u64);
    }
}
fn exchange(
    io: &mut impl Port,
    radio: bool,
    request: Report,
    stage: Stage,
    filter: Filter,
) -> io::Result<Option<Report>> {
    let timeout = if radio {
        Duration::from_millis(250)
    } else {
        FRAME_TIMEOUT
    };
    let page = request[4] as usize;
    let reply = match io.exchange(request, timeout, filter) {
        Ok(reply) => reply,
        Err(e) => {
            let timeout = e.kind() == io::ErrorKind::TimedOut;
            if matches!(stage, Stage::Layout) {
                io.event(
                    c"apex.mini_layout_unavailable",
                    if timeout {
                        1
                    } else if e.kind() == io::ErrorKind::InvalidData {
                        2
                    } else {
                        3
                    },
                    0,
                );
                if !radio && (timeout || e.kind() == io::ErrorKind::InvalidData) {
                    return Err(e);
                }
            }
            refused(io, stage, if radio && timeout { 7 } else { 1 }, page, 0);
            return Err(e);
        }
    };
    if let Some(p) = reply {
        if radio && p[0] == 0 && p[1] == 0x40 && matches!(p[2], 0x0a | 0x0f) {
            refused(io, stage, 6, page, p[2].into());
            return Err(error(
                io::ErrorKind::TimedOut,
                "Apex Mini receiver not ready",
            ));
        }
    }
    Ok(reply)
}

pub(super) fn poll(io: &mut impl Port, radio: bool) -> io::Result<()> {
    use crate::steelseries::{halljoy_apex_mini_depth, halljoy_apex_mini_ranges};

    for (stage, request) in [
        (Stage::Receiver, command(0x90, false)),
        (Stage::Nordic, command(0xd0, false)),
        (Stage::Stm, stm(0x90, radio, 0, 0)),
    ] {
        if !radio && matches!(stage, Stage::Receiver) {
            continue;
        }
        let Some(reply) = exchange(io, radio, request, stage, Filter::None)? else {
            return Ok(());
        };
        io.event(
            c"apex.mini_firmware",
            u64::from_le_bytes(reply[1..9].try_into().unwrap()),
            request[1].into(),
        );
        if reply[0] != 0 || reply[1..8] != *b"3.24.1\0" {
            refused(io, stage, 2, 0, 0);
            return Err(error(
                io::ErrorKind::InvalidData,
                "unreviewed Apex Mini firmware",
            ));
        }
    }
    // A late USB B4 can precede the first echoed B1. The receiver instead
    // requires a clean reconnect before sending any further commands.
    let layout = exchange(io, radio, command(0xb4, radio), Stage::Layout, Filter::None);
    let (ansi, pending) = match layout {
        Ok(Some(reply)) => (reply[..5] == [0; 5], false),
        Ok(None) => return Ok(()),
        Err(e) if !radio && e.kind() == io::ErrorKind::TimedOut => (false, true),
        Err(e) if !radio && e.kind() == io::ErrorKind::InvalidData => (false, false),
        Err(e) => return Err(e),
    };
    let keys = MINI_FACTORY.map(|key| {
        if !ansi && matches!(key, 40 | 42 | 49 | 229 | 230 | 231 | 0x409) {
            0
        } else {
            key
        }
    });
    let mut ranges = [Range::default(); SLOTS];
    for start in (0..PHYSICAL).step_by(15) {
        let count = 15.min(PHYSICAL - start);
        let Some(reply) = exchange(
            io,
            radio,
            stm(0xb1, radio, start, count),
            Stage::Calibration,
            if pending && start == 0 {
                Filter::Layout
            } else {
                Filter::None
            },
        )?
        else {
            return Ok(());
        };
        let envelope = halljoy_apex_mini_ranges(&reply, start as u32, count as u32, &mut ranges);
        if envelope != 0 {
            refused(io, Stage::Calibration, 3, start, envelope);
            return Err(error(
                io::ErrorKind::InvalidData,
                "Apex Mini calibration envelope rejected",
            ));
        }
    }
    let mut first = true;
    let physical: [u32; 3] = std::array::from_fn(|page| {
        keys[page * 32..]
            .iter()
            .take(32)
            .enumerate()
            .fold(
                0,
                |mask, (i, &key)| if key != 0 { mask | (1 << i) } else { mask },
            )
    });
    io.event(c"apex.mini_first_request", 0xa2, 0);
    let airtime = Duration::from_millis(if radio { 32 } else { 8 });
    while !io.cancelled() {
        let started = io.now();
        let mut samples = [0; SLOTS];
        for (page, keys) in keys.chunks(32).enumerate() {
            let start = page * 32;
            let stage = if first {
                Stage::FirstFrame
            } else {
                Stage::Live
            };
            let Some(reply) = exchange(
                io,
                radio,
                stm(0xa2, radio, start, keys.len()),
                stage,
                Filter::None,
            )?
            else {
                return Ok(());
            };
            let envelope = halljoy_apex_mini_depth(
                &reply,
                start as u32,
                keys.len() as u32,
                physical[page],
                &mut samples,
            );
            if envelope != 0 {
                refused(io, stage, 5, start, envelope);
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "Apex Mini sensor envelope rejected",
                ));
            }
        }
        if io.now().saturating_sub(started) > FRAME_TIMEOUT {
            refused(
                io,
                if first {
                    Stage::FirstFrame
                } else {
                    Stage::Live
                },
                if radio { 7 } else { 1 },
                0,
                0,
            );
            return Err(error(
                io::ErrorKind::TimedOut,
                "Apex Mini sensor frame expired",
            ));
        }
        if first {
            if !keys
                .iter()
                .zip(&ranges)
                .any(|(&key, range)| key != 0 && range.calibrated())
            {
                refused(io, Stage::FirstFrame, 4, 0, 0);
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "Apex Mini calibration has no usable keys",
                ));
            }
            first = false;
        }
        if !io.publish(Frame {
            keys: &keys,
            aliases: None,
            ranges: &ranges,
            samples: &samples,
            layout: if ansi { 0 } else { 255 },
        })? {
            return Ok(());
        }
        io.wait(airtime);
    }
    Ok(())
}
