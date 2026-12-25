use std::{
    io,
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::{
    Depths,
    rongyuan::{
        Report, halljoy_ry_board, halljoy_ry_depth, halljoy_ry_request, halljoy_ry_travel,
        halljoy_ry_units, halljoy_ry_valid_assignments,
    },
};

use super::{Publisher, depth_frame, error};

const VENDOR: u16 = 0x3151;
const WAIT_REPLY: Duration = Duration::from_millis(50);
const FRESH: Duration = Duration::from_millis(150);
const GET_INTERVAL: Duration = Duration::from_millis(1);
const SLOTS: usize = 128;

struct Model {
    board: u32,
    pid: u16,
    range_um: u32,
    factory: &'static [u16; SLOTS],
}

impl Model {
    fn cache(&self) -> bool {
        self.board == 1674
    }

    fn has_fixed_map(&self) -> bool {
        matches!(self.board, 1674 | 3091 | 3113 | 3131 | 3163)
    }
}

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/rongyuan_snapshot_catalog.rs"));

// No physical MG75S key may cross the end of page 108.
const _:()={
    let mut m=0;
    while m<MODELS.len(){
        if MODELS[m].board==1674{
            let mut slot=115;
            while slot<SLOTS{assert!(MODELS[m].factory[slot]==0);slot+=1;}
        }
        m+=1;
    }
};

#[path="qualification/snapshot.rs"]
pub(crate) mod fixture;

pub fn candidate((vendor, product): (u16, u16)) -> bool {
    vendor == VENDOR && matches!(product, 0x4035 | 0x5009 | 0x5029 | 0x5030)
}

pub trait FeatureTransport {
    fn verified_board(&mut self, _board: u32) {}
    fn stage_layout(&mut self, _preset: &'static str, _map: &[(u16, u16)]) -> bool {
        false
    }
    fn set(&mut self, request: Report) -> io::Result<()>;
    fn get(&mut self) -> io::Result<Report>;
    fn now(&self) -> Duration;
    fn cancelled(&self) -> bool;
    fn wait(&self, duration: Duration);
}

fn request(command: u8, a: u8, b: u8, page: u8) -> Report {
    let mut report = [0; 65];
    halljoy_ry_request(command, a, b, page, false, true, &mut report);
    report
}

fn next_nonce() -> [u8; 8] {
    static NONCE: OnceLock<AtomicU64> = OnceLock::new();
    NONCE
        .get_or_init(|| {
            let time = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            AtomicU64::new(time.as_nanos() as u64 ^ u64::from(std::process::id()))
        })
        .fetch_add(1, Ordering::Relaxed)
        .to_le_bytes()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BoardPath {
    Standard,
    Cache1674,
}

struct Session<'a, T> {
    io: &'a mut T,
    path: BoardPath,
    previous: Option<Report>,
    last_frame: Option<Duration>,
}

impl<T: FeatureTransport> Session<'_, T> {
    fn query(
        &mut self,
        request: Report,
        live: bool,
        accepts: impl Fn(&Report) -> bool,
        mut expired: impl FnMut() -> io::Result<()>,
    ) -> io::Result<Option<Report>> {
        if self.io.cancelled() {
            return Ok(None);
        }
        self.io.set(request)?;
        let deadline = self.io.now() + WAIT_REPLY;
        loop {
            if self.io.cancelled() {
                return Ok(None);
            }
            if live
                && self
                    .last_frame
                    .is_some_and(|last| self.io.now().saturating_sub(last) >= FRESH)
            {
                expired()?;
                self.last_frame = None;
            }
            let answer = self.io.get()?;
            if self.io.cancelled() {
                return Ok(None);
            }
            let cmd = request[1];
            let cached = self.path == BoardPath::Cache1674;
            let is_echo = (matches!(cmd, 0x8a | 0xe5) || cached) && answer[1..9] == request[1..9];
            let is_retained = cached && cmd != 0x8f && self.previous == Some(answer);
            let fence_reply = answer[..2] == [0, 0x80]
                && (answer[2] != 0 || answer[3] != 0)
                && answer[25..].iter().all(|&value| value == 255);
            let old_fence = cached && matches!(cmd, 0x89 | 0xe5) && fence_reply;
            let accepted = accepts(&answer);
            let awaiting_fence = cached && cmd == 0x80 && !accepted;
            let pending = is_echo || is_retained || old_fence || awaiting_fence;
            if !pending && accepted {
                self.previous = Some(answer);
                return Ok(Some(answer));
            }
            // Wait for GET to complete the original transaction. A second SET
            // could overwrite the page still being produced on the device.
            if self.io.now() >= deadline && !(pending && (live || cached)) {
                return Ok(None);
            }
            self.io.wait(GET_INTERVAL);
        }
    }

    fn read(
        &mut self,
        report: Report,
        accepts: impl Fn(&Report) -> bool,
    ) -> io::Result<Option<Report>> {
        self.query(report, false, accepts, || Ok(()))
    }

    fn fence(
        &mut self,
        live: bool,
        expired: &mut impl FnMut() -> io::Result<()>,
    ) -> io::Result<bool> {
        let mut tx = request(0x80, 0, 0, 0);
        tx[9..].fill(255);
        tx[9..17].copy_from_slice(&next_nonce());
        let answer = self.query(
            tx,
            live,
            |r| r[..2] == [0, 0x80] && (r[2] != 0 || r[3] != 0) && r[9..] == tx[9..],
            expired,
        )?;
        let Some(answer) = answer else {
            return Ok(false);
        };
        if answer[2..4] != [0, 2] {
            return Err(error(
                io::ErrorKind::InvalidData,
                "unreviewed RongYuan 1674 cache firmware",
            ));
        }
        Ok(true)
    }

    fn travel(
        &mut self,
        model: &Model,
        units: u32,
        live: bool,
        expired: &mut impl FnMut() -> io::Result<()>,
    ) -> io::Result<Option<[u16; SLOTS]>> {
        let mut next = [0; SLOTS];
        let mut acquired = [Duration::ZERO; 4];
        if model.cache() {
            for (part, stamp) in acquired[..2].iter_mut().enumerate() {
                if !self.fence(live, expired)? {
                    return Ok(None);
                }
                let physical = |i: usize| (part * 64 + i).checked_sub(13);
                let answer = self.query(
                    request(0xe5, 7, 1, 107 + part as u8),
                    live,
                    |r| {
                        r[0] == 0
                            && r[1..].iter().enumerate().all(|(index, &value)| {
                                physical(index)
                                    .is_none_or(|slot| model.factory[slot] == 0 || value <= 60)
                            })
                    },
                    &mut *expired,
                )?;
                let Some(answer) = answer else {
                    return Ok(None);
                };
                *stamp = self.io.now();
                for (i, &raw) in answer[1..].iter().enumerate() {
                    if let Some(slot) = physical(i) {
                        next[slot] = u16::from(raw);
                    }
                }
            }
        } else {
            for (page, (slots, stamp)) in next.chunks_exact_mut(32).zip(&mut acquired).enumerate() {
                let mut values = [0; 32];
                let keys = &model.factory[page * 32..(page + 1) * 32];
                // The shared full-page decoder checks every slot. On the
                // fixed-map boards only populated physical slots hold depths.
                let Some(answer) = self.query(
                    request(0xe5, 0xfe, 1, page as u8),
                    live,
                    |r| {
                        if !model.has_fixed_map() {
                            return halljoy_ry_travel(r, units, &mut [0; 32]);
                        }
                        r[0] == 0
                            && r[1..].chunks_exact(2).zip(keys).all(|(raw, &key)| {
                                key == 0
                                    || u32::from(u16::from_le_bytes([raw[0], raw[1]])) <= units * 6
                            })
                    },
                    &mut *expired,
                )?
                else {
                    return Ok(None);
                };
                for (src, value) in answer[1..].chunks_exact(2).zip(&mut values) {
                    *value = u16::from_le_bytes([src[0], src[1]]);
                }
                *stamp = self.io.now();
                slots.copy_from_slice(&values);
            }
        }

        // Reading a later page can take long enough to make an earlier one
        // stale. Its samples must not resurrect when the sweep is published.
        let now = self.io.now();
        let stale = |stamp| now.saturating_sub(stamp) >= FRESH;
        if model.cache() {
            if stale(acquired[0]) {
                next[..51].fill(0);
            }
            if stale(acquired[1]) {
                next[51..].fill(0);
            }
        } else {
            for (slots, stamp) in next.chunks_exact_mut(32).zip(acquired) {
                if stale(stamp) {
                    slots.fill(0);
                }
            }
        }
        Ok(Some(next))
    }

    fn assignments(&mut self, model: &Model) -> io::Result<Option<[u16; SLOTS]>> {
        let mut keys = [0; SLOTS];
        let cached = model.cache();
        if cached && !self.fence(false, &mut || Ok(()))? {
            return Ok(None);
        }
        let profile_command = if cached { 0x85 } else { 0x84 };
        let Some(profile) = self.read(request(profile_command, 255, 0, 0), |r| {
            r[..2] == [0, profile_command] && r[2] < 8
        })?
        else {
            return Ok(None);
        };
        for (page, keys) in keys.chunks_exact_mut(16).enumerate() {
            if cached && !self.fence(false, &mut || Ok(()))? {
                return Ok(None);
            }
            let tx = if cached {
                request(0x89, profile[2], page as u8, 0)
            } else {
                request(0x8a, profile[2], 255, page as u8)
            };
            let Some(answer) = self.read(tx, |r| halljoy_ry_valid_assignments(r))? else {
                return Ok(None);
            };
            for (record, key) in answer[1..].chunks_exact(4).zip(keys) {
                *key = match record {
                    [0, 0, hid, 0] => u16::from(*hid),
                    [10, 1, ..] => 0x409,
                    _ => 0,
                };
            }
        }
        Ok(Some(keys))
    }
}

pub fn drive(
    io: &mut impl FeatureTransport,
    id: (u16, u16),
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<bool> {
    if !candidate(id) {
        return Ok(false);
    }
    let mut session = Session {
        io,
        path: BoardPath::Standard,
        previous: None,
        last_frame: None,
    };
    let tx = request(0x8f, 0, 0, 0);
    let Some(identity) = session.read(tx, |r| halljoy_ry_board(r) != 0)? else {
        return Ok(false);
    };
    let board = halljoy_ry_board(&identity);
    let Some(model) = MODELS
        .iter()
        .find(|m| m.board == board && (m.pid == id.1 || (m.cache() && id.1 == 0x5009)))
    else {
        return Ok(false);
    };
    if model.has_fixed_map() {
        let repeat = session.read(tx, |r| halljoy_ry_board(r) != 0)?;
        if session.io.cancelled() {
            return Ok(true);
        }
        if repeat.is_none_or(|r| halljoy_ry_board(&r) != board) {
            return Err(error(
                io::ErrorKind::InvalidData,
                "RongYuan Snapshot board proof changed",
            ));
        }
    }

    let units = if model.cache() {
        session.path = BoardPath::Cache1674;
        if !session.fence(false, &mut || Ok(()))? {
            return Ok(true);
        }
        10
    } else {
        let features = session.read(request(0xe6, 0, 0, 0), |r| r[..3] == [0, 0xe6, 0xaa])?;
        let version = u16::from_le_bytes([identity[8], identity[9]]);
        halljoy_ry_units(
            u32::from(version),
            &features.unwrap_or([0; 65]),
            board,
            u32::from(id.0),
            u32::from(id.1),
            false,
            true,
        )
    };
    if units == 0 {
        return Err(error(
            io::ErrorKind::InvalidData,
            "unsupported RongYuan Snapshot units",
        ));
    }

    // Before allowing any physical values through, prove the complete matrix.
    if session
        .travel(model, units, false, &mut || Ok(()))?
        .is_none()
    {
        return if session.io.cancelled() {
            Ok(true)
        } else {
            Err(error(
                io::ErrorKind::TimedOut,
                "RongYuan Snapshot initial matrix incomplete",
            ))
        };
    }
    let aliases = match session.assignments(model) {
        Ok(map) => map,
        Err(error)
            if model.has_fixed_map()
                && !model.cache()
                && matches!(
                    error.kind(),
                    io::ErrorKind::TimedOut
                        | io::ErrorKind::Unsupported
                        | io::ErrorKind::InvalidData
                ) =>
        {
            None
        }
        Err(error) => return Err(error),
    };
    if session.io.cancelled() {
        return Ok(true);
    }
    if aliases.is_none() && !model.has_fixed_map() {
        return Err(error(
            io::ErrorKind::InvalidData,
            "legacy RongYuan Snapshot assignment proof incomplete",
        ));
    }

    session.io.verified_board(board);
    let physical = crate::verified_layout::snapshot(board).is_some_and(|preset| {
        let map: Vec<_> = aliases.as_ref().map(|assigned| {
            model.factory.iter().copied().zip(assigned.iter().copied())
                .filter(|&(key, _)| key != 0).collect()
        }).unwrap_or_default();
        session.io.stage_layout(preset, &map)
    });
    let mut poll = |publisher: &mut Publisher<_>| -> io::Result<()> {
        while !session.io.cancelled() {
            let mut expire = || publisher.clear();
            let Some(raw) = session.travel(model, units, true, &mut expire)? else {
                if session.io.cancelled() {
                    return Ok(());
                }
                return Err(error(
                    io::ErrorKind::TimedOut,
                    "RongYuan Snapshot matrix incomplete",
                ));
            };
            let keys = model
                .factory
                .iter()
                .enumerate()
                .flat_map(|(slot, &factory)| {
                    let milli = halljoy_ry_depth(u32::from(raw[slot]), units, model.range_um);
                    let assigned = if physical || factory == 0 {
                        0
                    } else {
                        aliases.as_ref().map_or(0, |keys| keys[slot])
                    };
                    [(factory, milli), (assigned, milli)]
                });
            crate::report_rates::received(crate::report_rates::Kind::MatrixScan);
            publisher.update(depth_frame(keys))?;
            session.last_frame = Some(session.io.now());
            session.io.wait(GET_INTERVAL);
        }
        Ok(())
    };
    let mut publisher = Publisher::new(submit);
    poll(&mut publisher).and(publisher.clear()).map(|()| true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Wire {
        clock: Cell<Duration>,
        board: u32,
        pending: Report,
        last_fence: Report,
        gets: usize,
        writes: Vec<(u8, u8)>,
        nonces: Vec<[u8; 8]>,
        sweeps: usize,
        stop: bool,
        fence_version: u16,
        delay_page: Option<u8>,
    }

    impl Wire {
        fn new(board: u32) -> Self {
            Self {
                clock: Cell::new(Duration::ZERO),
                board,
                pending: [0; 65],
                last_fence: [0; 65],
                gets: 0,
                writes: Vec::new(),
                nonces: Vec::new(),
                sweeps: 0,
                stop: false,
                fence_version: 0x0200,
                delay_page: None,
            }
        }

        fn travel(&self, out: &mut Report) {
            let model = MODELS.iter().find(|m| m.board == self.board).unwrap();
            let positions = |start: usize, keys: &[u16], bytes: &mut [u8], width| {
                for (offset, record) in bytes.chunks_exact_mut(width).enumerate() {
                    let Some(&key) = keys.get(start + offset) else {
                        continue;
                    };
                    let depth: u16 = match (self.sweeps, key) {
                        (2, 4) => 20,
                        (2 | 3, 7) => 40,
                        (3, 14) => 30,
                        _ => 0,
                    };
                    let bytes = depth.to_le_bytes();
                    record.copy_from_slice(&bytes[..width]);
                }
            };
            let page = usize::from(self.pending[4]);
            if self.board == 1674 {
                if page == 107 {
                    positions(0, model.factory, &mut out[14..], 1);
                } else {
                    positions(51, model.factory, &mut out[1..], 1);
                }
            } else {
                positions(page * 32, model.factory, &mut out[1..], 2);
            }
        }
    }

    impl FeatureTransport for Wire {
        fn set(&mut self, request: Report) -> io::Result<()> {
            let command = request[1];
            let page = request[4];
            self.writes.push((command, page));
            self.pending = request;
            self.gets = 0;
            if command == 0xe5 && (page == 0 || page == 107) {
                self.sweeps += 1;
                self.stop = self.sweeps == 4;
            }
            if command == 0x80 {
                self.nonces.push(request[9..17].try_into().unwrap());
            }
            Ok(())
        }
        fn get(&mut self) -> io::Result<Report> {
            self.gets += 1;
            let mut answer = [0; 65];
            match self.pending[1] {
                0x8f => {
                    answer[1] = 0x8f;
                    answer[2..6].copy_from_slice(&self.board.to_le_bytes());
                    answer[8..10].copy_from_slice(&0x0100u16.to_le_bytes());
                }
                0x80 => {
                    if self.gets == 1 && self.last_fence != [0; 65] {
                        return Ok(self.last_fence);
                    }
                    answer = self.pending;
                    answer[2..4].copy_from_slice(&self.fence_version.to_le_bytes());
                    self.last_fence = answer;
                }
                0xe6 => return Ok(self.pending), // legacy scale fallback
                0x84 | 0x85 => answer[1] = self.pending[1],
                0x89 | 0x8a => {}
                0xe5 => {
                    if self.gets == 1 {
                        return Ok(self.pending);
                    }
                    if self.board == 1674 && self.gets == 2 {
                        return Ok(self.last_fence);
                    }
                    if self.delay_page == Some(self.pending[4])
                        && self.sweeps == 3
                        && self.gets <= 170
                    {
                        return Ok(self.pending);
                    }
                    self.travel(&mut answer);
                }
                _ => panic!("unexpected command"),
            }
            Ok(answer)
        }
        fn now(&self) -> Duration {
            self.clock.get()
        }
        fn cancelled(&self) -> bool {
            self.stop
        }
        fn wait(&self, duration: Duration) {
            self.clock.set(self.now() + duration);
        }
    }

    #[test]
    fn snapshot_and_cached_1674_prove_simultaneous_depths_and_independent_release() {
        for (board, pid) in [
            (3091, 0x5029),
            (3163, 0x5029),
            (1674, 0x5009),
            (1674, 0x4035),
        ] {
            let mut wire = Wire::new(board);
            let mut values = vec![];
            assert!(
                drive(&mut wire, (0x3151, pid), |frame| {
                    values.push((frame[4], frame[7]));
                    Ok(())
                })
                .unwrap()
            );
            assert_eq!(values, [(0.5, 1.0), (0.0, 1.0), (0.0, 0.0)]);
            assert_eq!(&wire.writes[..2], &[(0x8f, 0), (0x8f, 0)]);
            if board == 1674 {
                let set: std::collections::BTreeSet<_> = wire.nonces.iter().collect();
                assert_eq!(set.len(), wire.nonces.len());
                assert!(
                    wire.writes
                        .iter()
                        .filter(|(cmd, _)| *cmd == 0xe5)
                        .all(|&(_, page)| matches!(page, 107 | 108))
                );
                for request in wire.writes.windows(2) {
                    if request[1].0 == 0xe5 {
                        assert_eq!(request[0].0, 0x80);
                    }
                }
            }
        }
    }

    #[test]
    fn delayed_page_neutralizes_held_values_while_get_waits_without_another_set() {
        let mut wire = Wire::new(1674);
        wire.delay_page = Some(107);
        let mut values = vec![];
        assert!(
            drive(&mut wire, (0x3151, 0x5009), |frame| {
                values.push((frame[4], frame[7]));
                Ok(())
            })
            .unwrap()
        );
        assert_eq!(values, [(0.5, 1.0), (0.0, 0.0), (0.0, 1.0), (0.0, 0.0)]);
        assert_eq!(
            wire.writes.iter().filter(|&&(cmd, _)| cmd == 0xe5).count(),
            7
        );
    }

    #[test]
    fn later_cache_page_cannot_remake_an_expired_earlier_page_current() {
        let model = MODELS.iter().find(|m| m.board == 1674).unwrap();
        let mut wire = Wire::new(1674);
        wire.sweeps = 2;
        wire.delay_page = Some(108);
        let mut session = Session {
            io: &mut wire,
            path: BoardPath::Cache1674,
            previous: None,
            last_frame: None,
        };
        let frame = session
            .travel(model, 10, true, &mut || Ok(()))
            .unwrap()
            .unwrap();
        assert_eq!(frame[21], 0); // D on the expired page.
        assert_eq!(frame[51], 30); // K on the page just received.
    }

    #[test]
    fn shared_usb_id_and_unknown_cache_layout_cannot_poll_depth() {
        let mut foreign = Wire::new(1846);
        assert!(!drive(&mut foreign, (0x3151, 0x5009), |_| panic!("foreign board")).unwrap());
        assert_eq!(foreign.writes, [(0x8f, 0)]);
        let mut wrong = Wire::new(1674);
        wrong.fence_version = 0x0201;
        assert_eq!(
            drive(&mut wrong, (0x3151, 0x5009), |_| panic!("unreviewed"))
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(wrong.writes, [(0x8f, 0), (0x8f, 0), (0x80, 0)]);
    }
}
