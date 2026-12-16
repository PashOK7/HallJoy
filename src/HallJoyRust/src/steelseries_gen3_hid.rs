use super::*;
use crate::steelseries::halljoy_apex_gen3_depth;

const RANGE_PAGE: usize = 11;
const DEPTH_PAGE: usize = 20;
const ALIAS_PAGE: usize = 10;

fn command(op: u8) -> Report {
    let mut command = [0; 65];
    command[1] = op;
    command
}

fn page(op: u8, start: usize, count: usize) -> Report {
    let (opcode, count_at, stride) = match op {
        0x51 => (0xf3, 4, 5),
        0x50 => (0xf3, 3, 3),
        _ => (0xb6, 3, 6),
    };
    let mut command = command(opcode);
    if opcode == 0xf3 {
        command[2] = op;
    }
    command[count_at] = count as u8;
    for (i, &key) in FACTORY[start..start + count].iter().enumerate() {
        command[count_at + 1 + stride * i] = key as u8;
    }
    command
}

fn header(reply: &Report, op: u8) -> bool {
    reply[..3] == [0, op, 0]
}

fn zero_tail(reply: &Report, offset: usize) -> bool {
    reply[offset..].iter().all(|&b| b == 0)
}

fn exchange(io: &mut impl Port, command: Report) -> io::Result<Option<Report>> {
    io.exchange(command, FRAME_TIMEOUT, Filter::None)
}

fn sensor(io: &mut impl Port, request: Report) -> io::Result<Option<Report>> {
    io.exchange(request, FRAME_TIMEOUT, Filter::Metadata)
}

fn range_page(io: &mut impl Port, offset: usize, ranges: &mut [Range; SLOTS]) -> io::Result<bool> {
    let count = RANGE_PAGE.min(PHYSICAL - offset);
    let Some(reply) = sensor(io, page(0x51, offset, count))? else {
        return Ok(false);
    };
    let why = halljoy_apex_ranges(&reply, offset as u32, count as u32, true, &FACTORY, ranges);
    if why != ResultCode::Ok {
        io.event(
            c"apex.gen3_ranges_refused",
            ((offset as u64) << 32) | why as u64,
            reply[2] as u64,
        );
        return Err(error(
            io::ErrorKind::InvalidData,
            "Gen 3 calibration report rejected",
        ));
    }
    Ok(true)
}

fn regional_keys(layout: u8) -> [u16; SLOTS] {
    FACTORY.map(|key| {
        let physical = match layout {
            0 => !matches!(key, 50 | 100 | 135..=139),
            1 => !matches!(key, 49 | 135..=139),
            _ => !matches!(key, 49 | 100 | 231),
        };
        if !physical {
            0
        } else if key == 240 {
            0x409
        } else {
            key
        }
    })
}

fn check_ranges(keys: &[u16; SLOTS], ranges: &mut [Range; SLOTS]) -> io::Result<()> {
    for (&key, range) in keys.iter().zip(ranges) {
        if key == 0 {
            *range = Range::default();
        } else if (4..=29).contains(&key) && !range.calibrated() {
            return Err(error(
                io::ErrorKind::InvalidData,
                "Gen 3 key calibration unavailable",
            ));
        }
    }
    Ok(())
}

fn mapping(reply: &Report, offset: usize, keys: &mut [Mapping; SLOTS]) -> bool {
    let count = ALIAS_PAGE.min(PHYSICAL - offset);
    if !header(reply, 0xb6)
        || reply[3] != 0
        || usize::from(reply[4]) != count
        || !zero_tail(reply, 5 + count * 6)
    {
        return false;
    }
    let entries = reply[5..5 + count * 6].chunks_exact(6);
    if entries
        .clone()
        .zip(&FACTORY[offset..offset + count])
        .any(|(r, &key)| u16::from(r[0]) != key)
    {
        return false;
    }
    for (cell, entry) in keys[offset..offset + count].iter_mut().zip(entries) {
        if cell.assigned == 0 {
            continue;
        }
        cell.kind = match entry[1] {
            0 => 1,
            0x51 if entry[3..6] == [0, 0, 0] && entry[2] == 0 => 1,
            0x51 if entry[3..6] == [0, 0, 0] => {
                cell.assigned = if entry[2] == 240 {
                    0x409
                } else {
                    entry[2].into()
                };
                0
            }
            0x51 => 7,
            0x61 => 3,
            0x62 => 4,
            0x71 => 5,
            1..=8 | 0x31..=0x34 => 2,
            _ => 6,
        };
    }
    true
}

pub(super) fn poll(io: &mut impl Port, refresh_delay: Duration) -> io::Result<()> {
    io.event(c"apex.gen3_revision", 2, 0);
    io.event(c"apex.gen3_stage", 1, 0);
    let Some(version) = exchange(io, command(0x90))? else {
        return Ok(());
    };
    let fw = u64::from_le_bytes(version[3..11].try_into().unwrap());
    io.event(c"apex.gen3_firmware_ascii_le", fw, version[2].into());
    if !header(&version, 0x90) || version[3..10] != *b"1.19.7\0" || !zero_tail(&version, 10) {
        io.event(c"apex.gen3_firmware_not_admitted", fw, 0);
        return Err(error(
            io::ErrorKind::InvalidData,
            "unreviewed Apex TKL Gen 3 firmware",
        ));
    }
    io.event(c"apex.gen3_stage", 2, 0);
    let Some(layout) = exchange(io, command(0xf2))? else {
        return Ok(());
    };
    if !header(&layout, 0xf2) || layout[3] > 2 || !zero_tail(&layout, 4) {
        io.event(
            c"apex.gen3_layout_refused",
            layout[2].into(),
            layout[3].into(),
        );
        return Err(error(
            io::ErrorKind::InvalidData,
            "unknown Apex TKL Gen 3 layout",
        ));
    }
    let keys = regional_keys(layout[3]);
    // Region supplements the UI; the F2 result already identifies the physical matrix.
    let region = match exchange(io, command(0xf5)) {
        Ok(Some(p)) if header(&p, 0xf5) && zero_tail(&p, 4) => p[3],
        Ok(None) => return Ok(()),
        other => {
            io.event(
                c"apex.gen3_region_refused",
                u64::from(other.is_err()),
                other.ok().flatten().map_or(0, |p| p[2].into()),
            );
            255
        }
    };
    io.event(
        c"apex.gen3_layout_region",
        (u64::from(layout[3]) << 32) | u64::from(region),
        0,
    );
    io.event(c"apex.gen3_stage", 3, 0);

    let mut ranges = [Range::default(); SLOTS];
    for offset in (0..PHYSICAL).step_by(RANGE_PAGE) {
        if !range_page(io, offset, &mut ranges)? {
            return Ok(());
        }
    }
    check_ranges(&keys, &mut ranges)
        .inspect_err(|_| io.event(c"apex.gen3_calibration_unusable", 0, 0))?;
    io.event(c"apex.gen3_stage", 4, 0);
    let factory = keys.map(|assigned| Mapping { assigned, kind: 0 });
    let mut aliases = None;
    let mut pending_aliases = factory;
    let mut pending_ranges = [Range::default(); SLOTS];
    let mut refresh = io.now();
    const RANGE_PARTS: usize = PHYSICAL.div_ceil(RANGE_PAGE);
    const ALIAS_PARTS: usize = PHYSICAL.div_ceil(ALIAS_PAGE);
    let mut part = 0;
    while !io.cancelled() {
        let started = io.now();
        let mut samples = [0; SLOTS];
        for offset in (0..PHYSICAL).step_by(DEPTH_PAGE) {
            let count = DEPTH_PAGE.min(PHYSICAL - offset);
            let Some(reply) = sensor(io, page(0x50, offset, count))? else {
                return Ok(());
            };
            let why = halljoy_apex_gen3_depth(
                &reply,
                offset as u32,
                count as u32,
                &FACTORY,
                &mut samples,
            );
            if why != ResultCode::Ok {
                io.event(
                    c"apex.gen3_depth_refused",
                    ((offset as u64) << 32) | why as u64,
                    reply[2].into(),
                );
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "Gen 3 depth page rejected",
                ));
            }
        }
        if io.now().saturating_sub(started) > FRAME_TIMEOUT {
            io.event(
                c"apex.gen3_frame_expired",
                io.now().saturating_sub(started).as_millis() as u64,
                0,
            );
            return Err(error(io::ErrorKind::TimedOut, "Gen 3 sensor frame expired"));
        }
        let faults = ranges
            .iter()
            .zip(samples)
            .filter(|(range, value)| range.calibrated() && !(124..=3970).contains(value))
            .count();
        if faults > 0 {
            io.event(c"apex.gen3_sensor_faults", faults as u64, 0);
            return Err(error(
                io::ErrorKind::InvalidData,
                "Gen 3 sensor outside operating window",
            ));
        }
        if !io.publish(Frame {
            keys: &keys,
            aliases: aliases.as_ref(),
            ranges: &ranges,
            samples: &samples,
            layout: layout[3],
        })? {
            return Ok(());
        }
        if io.now() >= refresh {
            if part < RANGE_PARTS {
                if !range_page(io, part * RANGE_PAGE, &mut pending_ranges)? {
                    return Ok(());
                }
                part += 1;
                if part == RANGE_PARTS {
                    check_ranges(&keys, &mut pending_ranges)
                        .inspect_err(|_| io.event(c"apex.gen3_refresh_refused", part as u64, 0))?;
                    if ranges
                        .iter()
                        .zip(&pending_ranges)
                        .any(|(a, b)| a.calibrated() != b.calibrated())
                    {
                        io.event(c"apex.gen3_population_changed", 0, 0);
                        return Err(error(
                            io::ErrorKind::InvalidData,
                            "Gen 3 calibrated population changed",
                        ));
                    }
                    ranges = pending_ranges;
                    pending_aliases = factory;
                }
            } else {
                let offset = (part - RANGE_PARTS) * ALIAS_PAGE;
                let tx = page(0xb6, offset, ALIAS_PAGE.min(PHYSICAL - offset));
                match exchange(io, tx) {
                    Ok(Some(reply)) if mapping(&reply, offset, &mut pending_aliases) => {
                        part += 1;
                        if part == RANGE_PARTS + ALIAS_PARTS {
                            aliases = Some(pending_aliases);
                            part = 0;
                        }
                    }
                    Ok(None) => return Ok(()),
                    _ => {
                        io.event(c"apex.gen3_mapping_refused", offset as u64, 0);
                        aliases = None;
                        part = 0;
                    }
                }
                if part == 0 {
                    refresh = io.now() + refresh_delay;
                }
            }
        }
    }
    Ok(())
}
