use std::{io, time::Duration};

use crate::{Depths, aula};

use super::{Output, Publisher, Transport, depth_frame, error, reply};

#[path="qualification/witmod.rs"]
pub(crate) mod fixture;
#[path = "witmod_raw_hid.rs"]
mod raw;

const WAIT: Duration = Duration::from_millis(1200);
const HEARTBEAT: Duration = Duration::from_secs(1);
const LINK_TIMEOUT: Duration = Duration::from_secs(3);
const COLUMNS: usize = 22;
const SLOTS: usize = 6 * COLUMNS;
type Packet = [u8; 64];
type Keys = [u8; SLOTS];

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/nd75_factory.rs"));
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/witmod_factory.rs"));

#[derive(Clone, Copy, PartialEq, Eq)]
enum Board {
    Nd75,
    Na87,
    Hz94,
    Viper,
    Ajazz,
}

impl Board {
    fn factory(self) -> Keys {
        match self {
            Self::Nd75 => ND75_FACTORY,
            Self::Na87 => NA87_FACTORY,
            Self::Hz94 => HZ94_FACTORY,
            Self::Viper => VIPER_FACTORY,
            Self::Ajazz => [0; SLOTS],
        }
    }
}

pub fn candidate((vendor, product): (u16, u16)) -> bool {
    vendor == 0x0416 && matches!(product, 0x7372 | 0x7402 | 0x7472..=0x7474)
}

fn identity(packet: &Packet, size: usize, product_id: u16) -> Option<Option<Board>> {
    if size != 64 || packet[..3] != [1, 0x0d, 0] || packet[4] != 0 {
        return None;
    }
    let end = usize::from(packet[5]) + 1;
    let payload = packet.get(6..end)?;
    let fields = payload.split(|&byte| byte == 0).next()?;
    let mut fields = fields.split(|&byte| byte == b',');
    let controller = fields.next()?;
    let product = fields.nth(3)?;
    let firmware = fields.next().unwrap_or(&[]);
    let valid = |field: &[u8], maximum| {
        field.len() <= maximum && field.iter().all(|byte| (0x20..=0x7e).contains(byte))
    };
    if controller.is_empty()
        || product.is_empty()
        || !valid(controller, 15)
        || !valid(product, 31)
        || !valid(firmware, 23)
        || fields.next().is_some()
    {
        return None;
    }
    Some(match (product_id, controller, product) {
        (0x7372, b"M484", b"X86HERGB") => Some(Board::Nd75),
        (0x7372, b"M484", b"GK8260HERGB") => Some(Board::Na87),
        (0x7372, b"M484", b"SG8994HERGB") if firmware.trim_ascii_end() == b"V1.13.17" => {
            Some(Board::Ajazz)
        }
        (_, controller, name)
            if controller.trim_ascii_end() == b"M484"
                && name.trim_ascii_end() == b"GK8163HERGB" =>
        {
            Some(Board::Viper)
        }
        (_, _, name) if name.trim_ascii_end() == b"7187_AUSXHERGB" => Some(Board::Hz94),
        _ => None,
    })
}

fn request(
    io: &mut impl Transport,
    output: Output,
    opcode: u8,
    action: u8,
    keys: Option<&Keys>,
) -> io::Result<()> {
    let mut report = [0; 63];
    report[0] = opcode;
    if opcode == 0x21 {
        report[4] = 0x18;
        report[5] = action;
        if let Some(keys) = keys {
            for (slot, &key) in keys.iter().enumerate() {
                if key != 0 {
                    report[6 + slot % COLUMNS] |= 1 << (slot / COLUMNS);
                }
            }
        }
    }
    io.write(&report, output)
}

fn prove_on(io: &mut impl Transport, output: Output, product: u16) -> io::Result<Option<Board>> {
    io.discard_pending()?;
    request(io, output, 0x0d, 0, None)?;
    let board = match reply(io, WAIT, |packet, size| Ok(identity(packet, size, product)))? {
        Some(Some(board)) => board,
        Some(None) => {
            return Err(error(
                io::ErrorKind::InvalidData,
                "unrecognized Witmod board",
            ));
        }
        None => return Ok(None),
    };
    if io.cancelled() {
        return Ok(None);
    }
    request(io, output, 0x21, 4, None)?;
    let result = reply(io, WAIT, |packet: &Packet, size| {
        if size != 64 || packet[..2] != [1, 0x21] || packet[5] < 2 || packet[6] != 4 {
            return Ok(None);
        }
        let scale = packet[7];
        if board != Board::Viper && (scale > 40 || (board != Board::Nd75 && scale != 40)) {
            return Err(error(
                io::ErrorKind::InvalidData,
                "unsupported Witmod travel scale",
            ));
        }
        Ok(Some(board))
    })?;
    if board == Board::Viper && !io.cancelled() {
        return Ok(Some(board));
    }
    Ok(result)
}

fn prove(io: &mut impl Transport, product: u16) -> io::Result<Option<(Board, Output)>> {
    let mut failure = error(
        io::ErrorKind::TimedOut,
        "Witmod identity or capability timed out",
    );
    for output in [Output::Interrupt, Output::Control] {
        if io.cancelled() {
            return Ok(None);
        }
        match prove_on(io, output, product) {
            Ok(Some(board)) => return Ok(Some((board, output))),
            Ok(None) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::InvalidData
                        | io::ErrorKind::NotConnected
                        | io::ErrorKind::PermissionDenied
                ) =>
            {
                return Err(error);
            }
            Err(error) if error.kind() == io::ErrorKind::Unsupported => {}
            Err(error) => failure = error,
        }
    }
    if io.cancelled() {
        Ok(None)
    } else {
        Err(failure)
    }
}

fn assignments(io: &mut impl Transport, output: Output) -> io::Result<Option<Keys>> {
    request(io, output, 0x10, 0, None)?;
    let mut keys = [0; SLOTS];
    let mut seen = 0u8;
    let deadline = io.now() + WAIT;
    let mut packet = [0; 64];
    while io.now() < deadline && !io.cancelled() {
        let Some(size) = io.read(&mut packet, deadline)? else {
            break;
        };
        if size != 64 || packet[..3] != [1, 0x10, 0] || packet[5] != 22 {
            continue;
        }
        let row = match (packet[3], packet[4]) {
            (0, n @ 1..=5) => usize::from(n - 1),
            (255, 255) => 5,
            _ => continue,
        };
        let row_keys = &mut keys[row * COLUMNS..(row + 1) * COLUMNS];
        let values = &packet[6..6 + COLUMNS];
        let bit = 1 << row;
        if seen & bit != 0 && row_keys != values {
            return Ok(None);
        }
        row_keys.copy_from_slice(values);
        seen |= bit;
        if seen == 0x3f {
            return Ok(Some(keys));
        }
    }
    Ok(None)
}

fn sample(packet: &Packet, size: usize, board: Board) -> Option<(usize, u8)> {
    let mut fields = [0; 3];
    if size != 64
        || (board != Board::Nd75 && packet[2..6] != [0, 0, 0, 3])
        || !aula::halljoy_matrix_21_event(packet, false, &mut fields)
        || fields[2] > 40
    {
        return None;
    }
    Some((
        usize::from(fields[0]) * COLUMNS + usize::from(fields[1]),
        fields[2] as u8,
    ))
}

fn read_events(
    io: &mut impl Transport,
    product: u16,
    board: Board,
    output: Output,
    keys: Keys,
    publisher: &mut Publisher<impl FnMut(&Depths) -> io::Result<()>>,
) -> io::Result<()> {
    let heartbeat = board != Board::Nd75;
    let mut next_ping = io.now() + HEARTBEAT;
    let mut expires = io.now() + LINK_TIMEOUT;
    let mut last = [0.0; SLOTS];
    let mut packet = [0; 64];
    while !io.cancelled() {
        let now = io.now();
        if heartbeat {
            if now >= expires {
                return Err(error(io::ErrorKind::TimedOut, "Witmod heartbeat expired"));
            }
            if now >= next_ping {
                request(io, output, 0x0d, 0, None)?;
                next_ping = now + HEARTBEAT;
            }
        }
        let mut deadline = now + Duration::from_millis(100);
        if heartbeat {
            deadline = deadline.min(next_ping).min(expires);
        }
        let Some(size) = io.read(&mut packet, deadline)? else {
            continue;
        };
        if io.cancelled() {
            return Ok(());
        }
        if heartbeat && let Some(reported) = identity(&packet, size, product) {
            if reported != Some(board) {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "Witmod identity changed during heartbeat",
                ));
            }
            expires = io.now() + LINK_TIMEOUT;
        }
        if let Some((slot, travel)) = sample(&packet, size, board)
            && keys[slot] != 0
        {
            last[slot] = crate::halljoy_depth_ratio(travel.into(), 40);
            publisher.update(depth_frame(keys.into_iter().zip(last).map(
                |(key, depth)| (host_key(key),depth),
            )))?;
        }
    }
    Ok(())
}

fn host_key(key:u8)->u16{if key==0xfa{0x409}else{key.into()}}

fn physical_assignments(factory:&Keys,map:&Keys)->Option<Vec<(u16,u16)>>{
    let mut pairs=Vec::with_capacity(SLOTS);
    for (&key,&assigned) in factory.iter().zip(map){
        if key==0{continue;}
        if !matches!(assigned,0|4..=0xe7|0xfa){return None;}
        pairs.push((host_key(key),host_key(assigned)));
    }
    (!pairs.is_empty()).then_some(pairs)
}

pub fn drive(
    io: &mut impl Transport,
    (vendor, product): (u16, u16),
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    if !candidate((vendor, product)) {
        return Err(error(
            io::ErrorKind::Unsupported,
            "unlisted Witmod USB identity",
        ));
    }
    let Some((board, output)) = prove(io, product)? else {
        return Ok(());
    };
    use crate::verified_layout::find;
    let preset = match board {
        Board::Hz94 => find("witmod-hz94", "7187-AUSHERGB-ANSI"),
        Board::Viper => find("witmod-viper", "GK8163HERGB-ANSI"),
        Board::Ajazz => find("ajazz-m484", "SG8994HERGB"),
        Board::Na87 => Some("IROK NA87 Mag ANSI"),
        Board::Nd75 => None,
    };
    let mut keys = board.factory();
    let aliases=if board==Board::Nd75{None}else{assignments(io,output)?};
    if io.cancelled(){return Ok(());}
    if let Some(name)=preset{
        // A valid device can have a partial or unsupported action table.
        // Stage all assignments atomically. A partial map must never turn
        // a sensor into two active controls or remove the physical channel.
        let pairs=aliases.as_ref().and_then(|map|physical_assignments(&keys,map));
        io.stage_layout(name,pairs.as_deref().unwrap_or_default());
    }
    if matches!(board, Board::Viper | Board::Ajazz) {
        return raw::drive(io, product, board, output, aliases, submit);
    }
    if board != Board::Nd75 {
        if board == Board::Na87
            && let Some(aliases) = aliases
        {
            for (key, alias) in keys.iter_mut().zip(aliases) {
                // Capture-defined physical channels keep their codes. A complete
                // live map can supply positions outside the captured NA87 region.
                if *key == 0 && matches!(alias, 4..=0xe7 | 0xfa) {
                    *key = alias;
                }
            }
        }
        if io.cancelled() {
            return Ok(());
        }
        request(io, output, 0x21, 3, None)?;
    }
    if io.cancelled() {
        return Ok(());
    }
    let mut publisher = Publisher::new(submit);
    let active = request(io, output, 0x21, 2, Some(&keys))
        .and_then(|()| read_events(io, product, board, output, keys, &mut publisher));
    let neutral = publisher.clear();
    let stop = request(io, output, 0x21, 3, None);
    active.and(neutral).and(stop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, collections::VecDeque};

    struct Wire {
        info: &'static [u8],
        time: Cell<Duration>,
        inbox: VecDeque<Packet>,
        writes: Vec<(u8, u8)>,
        subscribed: bool,
        end: Option<Duration>,
        map_rows: u8,
        scale: u8,
        ping_replies: bool,
    }

    impl Wire {
        fn new(info: &'static [u8]) -> Self {
            Self {
                info,
                time: Cell::new(Duration::ZERO),
                inbox: VecDeque::new(),
                writes: Vec::new(),
                subscribed: false,
                end: None,
                map_rows: 0,
                scale: 40,
                ping_replies: true,
            }
        }

        fn id(&self) -> Packet {
            let mut answer = [0; 64];
            answer[..2].copy_from_slice(&[1, 0x0d]);
            answer[5] = (5 + self.info.len()) as u8;
            answer[6..6 + self.info.len()].copy_from_slice(self.info);
            answer
        }
    }

    impl Transport for Wire {
        fn now(&self) -> Duration {
            self.time.get()
        }
        fn cancelled(&self) -> bool {
            self.end.is_some_and(|end| self.now() >= end)
        }
        fn wait(&self, duration: Duration) {
            self.time.set(self.now() + duration);
        }
        fn discard_pending(&mut self) -> io::Result<()> {
            self.require_idle()
        }
        fn require_idle(&mut self) -> io::Result<()> {
            assert!(self.inbox.is_empty());
            Ok(())
        }
        fn read(&mut self, output: &mut [u8], deadline: Duration) -> io::Result<Option<usize>> {
            if let Some(packet) = self.inbox.pop_front() {
                self.wait(Duration::from_millis(1));
                output.copy_from_slice(&packet);
                Ok(Some(64))
            } else {
                self.time.set(deadline);
                Ok(None)
            }
        }
        fn write(&mut self, request: &[u8], channel: Output) -> io::Result<()> {
            assert!(channel == Output::Interrupt);
            let pair = (request[0], request[5]);
            self.writes.push(pair);
            match pair {
                (0x0d, 0) => {
                    if !self.subscribed || self.ping_replies {
                        self.inbox.push_back(self.id());
                    }
                }
                (0x21, 4) => {
                    let mut answer = [0; 64];
                    answer[..8].copy_from_slice(&[1, 0x21, 0, 0, 0, 2, 4, self.scale]);
                    self.inbox.push_back(answer);
                }
                (0x10, 0) => {
                    for row in 0..self.map_rows {
                        let mut answer = [0; 64];
                        let marker = if row == 5 { [255, 255] } else { [0, row + 1] };
                        answer[..6].copy_from_slice(&[1, 0x10, 0, marker[0], marker[1], 22]);
                        // Disabled, repeated, and extra assigned positions.
                        answer[10..13].fill(4);
                        if row == 3
                            && self
                                .info
                                .windows(10)
                                .any(|s| matches!(s, b"SG8994HERG" | b"GK8163HERG"))
                        {
                            answer[8] = 4;
                            answer[10] = 7;
                        }
                        self.inbox.push_back(answer);
                    }
                }
                (0x21, 2) => {
                    assert_ne!(request[8] & (1 << 3), 0);
                    assert_ne!(request[10] & (1 << 3), 0);
                    self.subscribed = true;
                    for (col, depth) in [(2, 20), (4, 40), (2, 0)] {
                        let mut answer = [0; 64];
                        answer[..10].copy_from_slice(&[1, 0x21, 0, 0, 0, 3, 1, 3, col, depth]);
                        self.inbox.push_back(answer);
                    }
                }
                (0x21, 3) => self.subscribed = false,
                (0x23, 1) => {
                    let ajazz = self.info.windows(10).any(|s| s == b"SG8994HERG");
                    for frame in 0..7 {
                        for row in 0..6 {
                            let mut answer = [0; 64];
                            answer[..6].copy_from_slice(&[1, 0x23, 0, 0, row + 1, 44]);
                            for (col, raw) in answer[6..50].chunks_exact_mut(2).enumerate() {
                                let resting = 2400u16;
                                let a = if ajazz { 1800 } else { 2000 };
                                let d = if ajazz { 1366 } else { 1600 };
                                let value = match (row, col, frame) {
                                    (3, 2, 1 | 2) => a,
                                    (3, 4, 1..=4) => d,
                                    _ => resting,
                                };
                                raw.copy_from_slice(&value.to_be_bytes());
                            }
                            self.inbox.push_back(answer);
                        }
                    }
                    self.end = Some(self.now() + Duration::from_millis(43));
                }
                (0x23, 0) => {}
                _ => panic!("unexpected Witmod command"),
            }
            Ok(())
        }
    }

    #[test]
    fn na87_and_hz94_keep_physical_channels_through_map_variation_and_idle() {
        for (product, info, rows) in [
            (0x7372, b"M484,01,KB,FR,GK8260HERGB,V1.01".as_slice(), 6),
            (
                0x7474,
                b"M484,01,KB,FR,7187_AUSXHERGB ,V1_13_05".as_slice(),
                3,
            ),
        ] {
            let mut wire = Wire::new(info);
            wire.end = Some(Duration::from_secs(5));
            wire.map_rows = rows;
            let mut frames = vec![];
            drive(&mut wire, (0x0416, product), |frame| {
                frames.push((frame[4], frame[7]));
                Ok(())
            })
            .unwrap();
            assert_eq!(frames, [(0.5, 0.0), (0.5, 1.0), (0.0, 1.0), (0.0, 0.0)]);
            assert_eq!(
                &wire.writes[..5],
                &[(0x0d, 0), (0x21, 4), (0x10, 0), (0x21, 3), (0x21, 2)]
            );
            assert!(wire.writes[5..].contains(&(0x0d, 0)));
            assert_eq!(wire.writes.last(), Some(&(0x21, 3)));
        }
    }

    #[test]
    fn heartbeat_timeout_releases_held_key_and_removes_subscription() {
        let mut wire = Wire::new(b"M484,01,KB,FR,GK8260HERGB,V1.01");
        wire.ping_replies = false;
        let mut held = vec![];
        let error = drive(&mut wire, (0x0416, 0x7372), |frame| {
            held.push(frame[7]);
            Ok(())
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(wire.now() >= LINK_TIMEOUT);
        assert_eq!(held, [0.0, 1.0, 1.0, 0.0]);
        assert_eq!(wire.writes.last(), Some(&(0x21, 3)));
    }

    #[test]
    fn raw_witmod_modes_preserve_multikey_and_stop_after_release() {
        for info in [
            b"M484,01,KB,FR,GK8163HERGB,V1_13_06".as_slice(),
            b"M484,01,KB,FR,SG8994HERGB,V1.13.17  ".as_slice(),
        ] {
            let mut wire = Wire::new(info);
            wire.map_rows = 6;
            let mut output = vec![];
            drive(&mut wire, (0x0416, 0x7372), |frame| {
                output.push((frame[4], frame[7]));
                Ok(())
            })
            .unwrap();
            assert!(output.iter().any(|&(a, d)| a > 0.0 && d > 0.0));
            assert!(output.iter().any(|&(a, d)| a == 0.0 && d > 0.0));
            assert_eq!(output.last(), Some(&(0.0, 0.0)));
            assert!(wire.writes.contains(&(0x23, 1)));
            assert!(!wire.writes.contains(&(0x21, 2)));
            assert_eq!(wire.writes.last(), Some(&(0x23, 0)));
        }
    }

    #[test]
    fn foreign_board_and_scale_refuse_before_subscription() {
        let mut foreign = Wire::new(b"M484,01,KB,FR,GK8163HERGBX,V1.01");
        assert!(
            drive(&mut foreign, (0x0416, 0x7372), |_| panic!(
                "unexpected output"
            ))
            .is_err()
        );
        assert_eq!(foreign.writes, [(0x0d, 0)]);
        let mut wrong_scale = Wire::new(b"M484,01,KB,FR,GK8260HERGB,V1.01");
        wrong_scale.scale = 39;
        assert!(
            drive(&mut wrong_scale, (0x0416, 0x7372), |_| panic!(
                "unexpected output"
            ))
            .is_err()
        );
        assert_eq!(wrong_scale.writes, [(0x0d, 0), (0x21, 4)]);
    }
}
