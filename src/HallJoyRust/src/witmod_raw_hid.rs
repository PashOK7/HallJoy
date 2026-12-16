use super::*;

const SENSOR_MASK: [u32; 6] = [0xffbd, 0xdfff, 0xdfff, 0xdffd, 0xeffd, 0xfc47];
const ROW_TIMEOUT: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Default)]
struct Channel {
    recent: [u16; 3],
    cursor: usize,
    reference: u16,
    full: u16,
}

impl Channel {
    fn ajazz(&mut self, slot: usize, adc: u16) -> f32 {
        if adc == 0 {
            return 0.0;
        }
        if self.reference == 0 {
            self.recent.fill(adc);
            self.reference = adc;
            self.full = match slot {
                69 => 1355,
                70 => 1366,
                71 => 1431,
                72 => 1341,
                90 => 1345,
                91 => 1317,
                92 => 1293,
                93 => 1382,
                94 => 1301,
                121 => 1289,
                _ => 1353,
            };
        }
        self.recent[self.cursor] = adc;
        self.cursor = (self.cursor + 1) % 3;
        let mut order = self.recent;
        order.sort_unstable();
        let value = order[1];
        self.reference = self.reference.max(value);
        self.full = self.full.min(value);
        if u32::from(self.reference) <= u32::from(self.full) + 32 {
            return 0.0;
        }
        crate::halljoy_depth_ratio((self.reference - value).into(), (self.reference - self.full).into())
    }

    fn viper(&mut self, adc: u16) -> Option<f32> {
        let value = adc >> 3;
        if value > 400 {
            return None;
        }
        self.reference = self.reference.max(value);
        if self.reference < 190 {
            return None;
        }
        let denominator = (self.reference - 150) / 40;
        Some(crate::halljoy_depth_ratio(u32::from(self.reference - value) * 6, u32::from(denominator) * 200))
    }
}

fn host_key(key: u8) -> u16 {
    if key == 0xfa { 0x409 } else { u16::from(key) }
}

fn stream(
    io: &mut impl Transport,
    product: u16,
    board: Board,
    output: Output,
    keys: Keys,
    aliases: Keys,
    publisher: &mut Publisher<impl FnMut(&Depths) -> io::Result<()>>,
) -> io::Result<()> {
    let viper = board == Board::Viper;
    let started = io.now();
    let mut next_ping = started + HEARTBEAT;
    let mut expires = started + LINK_TIMEOUT;
    let mut observed = [None; 6];
    let mut packet = [0; 64];
    let mut channels = [Channel::default(); SLOTS];
    let mut depths = [0.0; SLOTS];
    while !io.cancelled() {
        let now = io.now();
        if viper {
            if now >= expires {
                return Err(error(
                    io::ErrorKind::TimedOut,
                    "Witmod Raw heartbeat expired",
                ));
            }
            if now >= next_ping {
                request(io, output, 0x0d, 0, None)?;
                next_ping = now + HEARTBEAT;
            }
        } else if observed.iter().any(|stamp| {
            now.saturating_sub(stamp.unwrap_or(started)) >= stamp.map_or(WAIT, |_| ROW_TIMEOUT)
        }) {
            return Err(error(
                io::ErrorKind::TimedOut,
                "AJAZZ raw scanner row expired",
            ));
        }
        let Some(length) = io.read(&mut packet, now + Duration::from_millis(20))? else {
            continue;
        };
        if io.cancelled() {
            return Ok(());
        }
        if viper && let Some(reported) = identity(&packet, length, product) {
            if reported != Some(board) {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "Witmod Raw identity changed",
                ));
            }
            expires = io.now() + LINK_TIMEOUT;
        }
        if length != 64
            || packet[..4] != [1, 0x23, 0, 0]
            || !(1..=6).contains(&packet[4])
            || packet[5] != 44
        {
            continue;
        }
        let row = usize::from(packet[4] - 1);
        observed[row] = Some(io.now());
        let mut valid = false;
        for (i, bytes) in packet[6..50].chunks_exact(2).enumerate() {
            let slot = row * COLUMNS + i;
            if keys[slot] == 0 {
                continue;
            }
            let adc = u16::from_be_bytes([bytes[0], bytes[1]]);
            let value = if viper {
                channels[slot].viper(adc)
            } else {
                Some(channels[slot].ajazz(slot, adc))
            };
            if let Some(depth) = value {
                depths[slot] = depth;
                valid = true;
            }
        }
        if valid && (viper || observed.iter().all(Option::is_some)) {
            let depths =
                keys.into_iter()
                    .zip(aliases)
                    .zip(depths)
                    .flat_map(|((key, alias), depth)| {
                        [(host_key(key), depth), (host_key(alias), depth)]
                    });
            publisher.update(depth_frame(depths))?;
        }
    }
    Ok(())
}

pub(super) fn drive(
    io: &mut impl Transport,
    product: u16,
    board: Board,
    output: Output,
    assignments: Option<Keys>,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let valid_key = |key| matches!(key, 4..=0xe7 | 0xfa);
    let (keys, aliases) = if board == Board::Ajazz {
        let Some(map) = assignments else {
            return Err(error(
                io::ErrorKind::InvalidData,
                "AJAZZ raw scanner requires its live assignment positions",
            ));
        };
        let keys = std::array::from_fn(|slot| {
            let key = map[slot];
            let sensor = SENSOR_MASK[slot / COLUMNS] & (1 << (slot % COLUMNS)) != 0;
            if sensor && valid_key(key) { key } else { 0 }
        });
        if keys.iter().all(|&key| key == 0) {
            return Err(error(
                io::ErrorKind::InvalidData,
                "AJAZZ raw scanner has no mapped positions",
            ));
        }
        (keys, [0; SLOTS])
    } else {
        let keys = board.factory();
        let aliases = assignments.unwrap_or([0; SLOTS]);
        let aliases = std::array::from_fn(|slot| {
            let key = aliases[slot];
            if keys[slot] != 0 && valid_key(key) {
                key
            } else {
                0
            }
        });
        request(io, output, 0x21, 3, None)?;
        (keys, aliases)
    };
    if io.cancelled() {
        return Ok(());
    }

    let mut command = [0; 63];
    command[0] = 0x23;
    command[5] = 1;
    let mut publisher = Publisher::new(submit);
    let active = io
        .write(&command, output)
        .and_then(|()| stream(io, product, board, output, keys, aliases, &mut publisher));
    let neutral = publisher.clear();
    command[5] = 0;
    let stop = io.write(&command, output);
    active.and(neutral).and(stop)
}
