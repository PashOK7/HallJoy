use std::{io, time::Duration};

use super::{Input, Report, Stream, Transport};
use crate::{
    Depths, KEY_COUNT,
    rongyuan::{
        WiredProfile, halljoy_ry_board, halljoy_ry_receiver_status, halljoy_ry_request,
        halljoy_ry_stream_first_rf, radio::{Order, halljoy_ry_rf_page_v1}, halljoy_ry_units, assignments, wired_profile,
    },
};

/// HID class drivers may omit the report ID from the completion count.
/// Always inspect the full initialized buffer, never shift the payload.
pub fn complete_feature(n:usize,bytes:&[u8])->io::Result<&Report>{
    if !matches!(n,64|65)||bytes.first()!=Some(&0){return Err(io::ErrorKind::InvalidData.into());}
    bytes.try_into().map_err(|_|io::ErrorKind::InvalidData.into())
}

#[derive(Clone,Copy,Debug)]
pub enum Progress{
    Discovery{vid:u16,pid:u16,mi02_ffff_0002_controls:usize,interrupts:usize},
    Bootstrap{confirmed:bool},
    Probe { attempt: u8, stage: &'static str },
    ProbeStatus { reading: bool, valid: bool, online: bool, writable: bool, readable: bool, boot: bool },
    Identity{board:u32,recognized:bool},
    Scale{version:u32,units_per_mm:u32},
    Route{interrupt:bool,synchronized_pages:bool},
    Subscribe{sent:bool},
    FirstInterrupt,
    FirstTable,
    Pending{page:usize,elapsed_ms:u128,fetch_sent:bool},
    Completed{page:usize,elapsed_ms:u128},
    Resync{page:usize,elapsed_ms:u128},
    Reissued{page:usize,discarded:bool},
    TableStalled{page:usize,fetch_sent:bool},
    Stopped{fetch_pending:bool,restored:bool},
}
struct Ticket{
    page:usize,units:u32,sequence:[u32;32],started:Duration,reported:bool,
}
impl Ticket{
    fn accept(self,page:usize,units:u32,sequence:&Order)->io::Result<u32>{
        if page!=self.page||units==0||units!=self.units{return Err(io::ErrorKind::InvalidData.into());}
        Ok(sequence.accepted(page,&self.sequence))
    }
}

#[path="qualification/receiver.rs"]
pub(crate) mod fixture;
const TIMEOUT: Duration = Duration::from_millis(200);
const FRESH: Duration = Duration::from_millis(1500);
const HANDOFF: Duration = Duration::from_millis(10);
const YIELD: Duration = Duration::from_millis(1);
type Submit<'a> = &'a mut dyn FnMut(&Depths) -> io::Result<()>;

pub fn candidate(id: (u16, u16)) -> bool {
    matches!(id, (0x3151, 0x5038 | 0x502b | 0x5026) | (0x379a, 0x1804))
}

fn stream_first(id: (u16, u16), board: u32) -> bool {
    halljoy_ry_stream_first_rf(id.0.into(), id.1.into(), board)
}

fn profile(id: (u16, u16), board: u32) -> Option<&'static WiredProfile> {
    match (id, board) {
        // Issue 16: the paired 5075 V3 reports 2807 on this shared dongle.
        // Its physical matrix and version scale belong to the 502F USB profile.
        ((0x3151, 0x5038), 2807) => wired_profile(board, 0x3151, 0x502f),
        ((0x3151, 0x5038), 3793) => wired_profile(board, 0x3151, 0x5030),
        ((0x3151, 0x5026), _) => crate::rongyuan::fun60_radio(board),
        _ if stream_first(id, board) => wired_profile(board, 0x3151, 0x5030),
        ((0x379a, 0x1804), 2800 | 2857 | 2858 | 3627 | 3628 | 3629) => {
            wired_profile(board, 0x379a, 0x1803)
        }
        _ => None,
    }
}

fn control(op: u8, value: u8) -> Report {
    let mut report = [0; 65];
    halljoy_ry_request(op, value, 0, 0, true, false, &mut report);
    report
}

struct Live {
    input: Stream,
    sequence: Order,
    interrupt: bool,
    watching: bool,
    malformed: u8,
    last_good: Duration,
    last_table: [Option<Duration>; 4],
    sent: Option<Depths>,
}

impl Live {
    fn pump(&mut self, io: &mut impl Transport, submit: Submit<'_>) -> io::Result<()> {
        if self.watching {
            for _ in 0..64 {
                match io.read(false)? {
                    Input::Idle => break,
                    Input::Travel(packet, 32) if packet[0] == 5 && packet[1] != 0x1b => {}
                    Input::Travel(packet,size) if size<=packet.len()&&self.input.interrupt(&packet[..size])=>{
                        self.last_good=io.elapsed();
                        if !self.interrupt { io.wireless(Progress::FirstInterrupt); }
                        self.interrupt = true;
                        let slot = usize::from(packet[4]);
                        self.sequence.event(slot);
                        self.publish(submit)?;
                    }
                    _ => self.malformed = self.malformed.saturating_add(1),
                }
            }
        }
        let now = io.elapsed();
        if !self.interrupt {
            for page in 0..4 {
                if self.last_table[page].is_some_and(|age| now >= age + FRESH) {
                    self.last_table[page] = None;
                    for slot in page * 32..page * 32 + 32 {
                        self.set(slot, 0);
                    }
                }
            }
        }
        self.publish(submit)
    }

    fn set(&mut self, slot: usize, depth: u16) {
        if self.input.physical[slot] != 0 {
            self.input.raw[slot] = depth;
            let key = self.input.keys[slot];
            if key != 0 {
                self.input.update_key(key);
            }
        }
    }

    fn publish(&mut self, submit: Submit<'_>) -> io::Result<()> {
        if (self.interrupt || self.last_table.iter().all(Option::is_some) || self.sent.is_some())
            && self.sent != Some(self.input.depths)
        {
            self.sent = Some(self.input.depths);
            submit(&self.input.depths)?;
        }
        Ok(())
    }
}

struct Link<'a, T> {
    io: &'a mut T,
    dispatch: Duration,
    last_dispatch: Duration,
    selected: bool,
    marker: Option<u8>,
    pending: bool,
    fetch_sent: bool,
    fetch_marker: Option<u8>,
    cleanup: bool,
    live: Option<Live>,
    submit: Submit<'a>,
}

impl<T: Transport> Link<'_, T> {
    fn check(&self) -> io::Result<()> {
        if !self.cleanup && self.io.cancelled() {
            Err(io::ErrorKind::Interrupted.into())
        } else {
            Ok(())
        }
    }

    fn pump(&mut self) -> io::Result<()> {
        self.check()?;
        if !self.cleanup
            && let Some(live) = self.live.as_mut()
        {
            live.pump(self.io, self.submit)?;
        }
        Ok(())
    }

    fn pause(&mut self) -> io::Result<()> {
        self.pump()?;
        self.io.receiver_wait(YIELD);
        Ok(())
    }

    fn send(&mut self, report: Report) -> io::Result<()> {
        while self.io.elapsed() < self.last_dispatch {
            self.pause()?;
        }
        self.pump()?;
        let result = self.io.send(report);
        if result.is_ok() && matches!(report[1], 0xf7 | 0xfc) && self.startup_5026() {
            // On untagged receivers, an immediate GET can return the prior
            // status instead of the newly requested F7 or cached 8F reply.
            self.admission_wait(HANDOFF)?;
        }
        if !matches!(report[1], 0xf0 | 0xf7 | 0xfc) {
            self.last_dispatch = self.io.elapsed() + self.dispatch;
        }
        result
    }

    fn bound(&self) -> Duration {
        self.io.elapsed() + if self.cleanup { TIMEOUT / 2 } else { TIMEOUT }
    }

    fn expired(&self, deadline: Duration) -> bool {
        self.io.elapsed() >= deadline
    }

    fn mark(&mut self, allow_unprimed: bool) -> io::Result<()> {
        self.check()?;
        let baseline = self.io.receiver_get().or_else(|failure| {
            if allow_unprimed {
                Ok([0; 65])
            } else {
                Err(failure)
            }
        })?;
        let mut tag=0x80|(baseline[8].wrapping_add(1)&0x7f);
        if self.marker==Some(tag){tag=0x80|(tag.wrapping_add(1)&0x7f);}
        let mut request = control(0xf0, 255u8.wrapping_sub(0xf0).wrapping_sub(tag));
        request[8] = tag;
        request[9..].fill(255);
        self.send(request)?;
        let deadline = self.bound();
        loop {
            let packet = self.io.receiver_get()?;
            if packet[..2] == [0, 0xf0] && packet[8] == tag && packet != request {
                self.marker = Some(tag);
                return Ok(());
            }
            if self.expired(deadline) {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "receiver F0 freshness marker was not echoed",
                ));
            }
            self.pause()?;
        }
    }

    fn replacement(&mut self, old: Option<u8>) -> io::Result<Report> {
        let deadline = self.bound();
        loop {
            self.pump()?;
            let packet = self.io.receiver_get()?;
            if old.is_none_or(|tag| packet[..2] != [0, 0xf0] || packet[8] != tag) {
                return Ok(packet);
            }
            if self.expired(deadline) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.pause()?;
        }
    }

    fn fetch(&mut self) -> io::Result<Report> {
        if !self.fetch_sent {
            if self.marker.is_some() {
                self.mark(false)?;
            }
            self.fetch_marker = self.marker;
            self.fetch_sent = true;
            self.send(control(0xfc, 0))?;
        }
        // A late reply is still owned by this FC. Only GET is allowed here.
        let packet = self.replacement(self.fetch_marker)?;
        self.fetch_sent = false;
        self.pending = false;
        Ok(packet)
    }

    fn startup_5026(&self) -> bool {
        let wire = self.io.wire();
        self.live.is_none() && (wire.vendor, wire.product) == (0x3151, 0x5026)
    }

    // Only during 5026 admission. Stop promptly even inside the OEM's
    // longer retry gap. The live interrupt and table loops never use it.
    fn admission_wait(&mut self, delay: Duration) -> io::Result<()> {
        let until = self.io.elapsed() + delay;
        loop {
            self.check()?;
            let left = until.saturating_sub(self.io.elapsed());
            if left.is_zero() {
                return Ok(());
            }
            self.io.receiver_wait(left.min(HANDOFF));
        }
    }

    fn identity(&mut self) -> io::Result<Report> {
        let request = self.keyboard(0x8f, 0, 0, 0);
        if !self.startup_5026() {
            return self.query(request);
        }
        // The OEM waits for a writable F7, selects the keyboard with F6,
        // polls for the remote reply and retries a missing 8F up to twice.
        // Never repeat a pending FC or retry a foreign board, failed SET,
        // short report, offline link, or bootloader response.
        for attempt in 1..=3 {
            self.io.wireless(Progress::Probe { attempt, stage: "wait_writable" });
            self.prepare()?;
            self.io.wireless(Progress::Probe { attempt, stage: "send_8f" });
            self.send(request)?;
            self.pending = true;
            self.io.wireless(Progress::Probe { attempt, stage: "wait_reply" });
            match self.ready(true) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::TimedOut && attempt < 3 => {
                    self.io.wireless(Progress::Probe { attempt, stage: "late_reply" });
                    self.admission_wait(Duration::from_millis(500))?;
                    // Consume a delayed reply first. Only a fresh, writable
                    // and empty mailbox can retire this read-only request.
                    if !self.wait_ready(true, true)? {
                        self.pending = false;
                        self.selected = false;
                        continue;
                    }
                }
                Err(error) => return Err(error),
            }
            self.io.wireless(Progress::Probe { attempt, stage: "fetch_8f" });
            return self.fetch();
        }
        Err(io::ErrorKind::TimedOut.into())
    }

    fn ready(&mut self, reading: bool) -> io::Result<()> {
        self.wait_ready(reading, false).map(|_| ())
    }

    // The Keydous watchdog and the 5026 identity retry may also accept
    // an online, writable mailbox with no readable response.
    fn wait_ready(&mut self, reading: bool, offer_resync: bool) -> io::Result<bool> {
        let startup = self.startup_5026();
        // Five 100 ms OEM polls with 10 ms gaps on both sides of each F7.
        // Our first poll can succeed immediately. Only slow peers need the rest.
        let deadline = if startup {
            self.io.elapsed() + Duration::from_millis(650)
        } else {
            self.bound()
        };
        let mut first = true;
        if self.marker.is_some() {
            self.mark(false)?;
        }
        loop {
            self.send(control(0xf7, 0))?;
            let report = self.replacement(self.marker)?;
            let mut fields = [0; 6];
            let valid = halljoy_ry_receiver_status(&report, &mut fields);
            if startup && (first || self.expired(deadline)) {
                let [online, send, read, boot, ..] = fields;
                self.io.wireless(Progress::ProbeStatus {
                    reading, valid, online: online != 0, writable: send != 0,
                    readable: read != 0, boot: boot != 0,
                });
                first = false;
            }
            if valid {
                let [online, send, read, boot, ..] = fields;
                if online == 0 || boot != 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::NotConnected,
                        "RongYuan receiver has no awake keyboard",
                    ));
                }
                if let Some(live) = self.live.as_mut() {
                    live.last_good = self.io.elapsed();
                }
                if reading && read != 0 {
                    return Ok(true);
                }
                if offer_resync && send != 0 {
                    return Ok(false);
                }
                if !reading {
                    if read != 0 {
                        self.fetch()?;
                        if self.marker.is_some() {
                            self.mark(false)?;
                        }
                    } else if send != 0 {
                        return Ok(true);
                    }
                }
            }
            if self.expired(deadline) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            if startup {
                self.admission_wait(Duration::from_millis(100).min(deadline.saturating_sub(self.io.elapsed())))?;
            } else {
                self.pause()?;
            }
        }
    }

    // E5 replies contain no page number. Establish a new remote command
    // boundary with the same read-only identity query used at startup.
    // 8F + board 3793 starts with word D18F, impossible at any travel scale.
    // A racing page may arrive first. Never publish it as identity or vice versa.
    fn recover_keydous_page(&mut self, ticket: &Ticket) -> io::Result<()> {
        debug_assert!(self.pending && !self.fetch_sent && self.marker.is_some());
        self.io.wireless(Progress::Resync {
            page: ticket.page,
            elapsed_ms: self.io.elapsed().saturating_sub(ticket.started).as_millis(),
        });
        self.send(self.keyboard(0x8f, 0, 0, 0))?;
        let mut discarded = false;
        loop {
            self.ready(true)?;
            let reply = self.fetch()?;
            if halljoy_ry_board(&reply) == 3793 {
                break;
            }
            // Ambiguous 8F-shaped data cannot prove that the peer is unchanged.
            if discarded || reply[1] == 0x8f
                || halljoy_ry_rf_page_v1(&reply, ticket.page as u32, ticket.units, &mut [0; 32]) != 0
            {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "Keydous recovery lost board identity"));
            }
            discarded = true;
            self.pending = true;
        }
        // Drain any queued duplicate before resuming the same page. Keep
        // the original order fence so interrupts during recovery win too.
        self.prepare()?;
        self.pending = true;
        self.send(self.keyboard(0xe5, 0xfe, 1, ticket.page as u8))?;
        self.io.wireless(Progress::Reissued { page: ticket.page, discarded });
        Ok(())
    }

    fn prepare(&mut self) -> io::Result<()> {
        if self.fetch_sent {
            self.fetch()?;
        } else if self.pending {
            self.ready(true)?;
            self.fetch()?;
        }
        self.ready(false)?;
        if !self.selected {
            self.send(control(0xf6, 0x0a))?;
            self.selected = true;
        }
        Ok(())
    }

    fn keyboard(&self, op: u8, a: u8, b: u8, p: u8) -> Report {
        self.io.wire().request(op, a, b, p)
    }

    fn query(&mut self, request: Report) -> io::Result<Report> {
        self.prepare()?;
        self.pending = true;
        self.send(request)?;
        self.ready(true)?;
        self.fetch()
    }

    fn set_stream(&mut self, enabled: bool) -> io::Result<()> {
        let sent = self.prepare().and_then(|_| {
            self.send(self.keyboard(0x1b, u8::from(enabled), 0, 0))
        });
        // The first travel report (and cancellation) may arrive during the
        // post-dispatch wait. Record the actual send before pumping input.
        if enabled {
            self.io.wireless(Progress::Subscribe { sent: sent.is_ok() });
        }
        sent?;
        while self.io.elapsed() < self.last_dispatch {
            self.pause()?;
        }
        Ok(())
    }

    fn abandon_metadata(&mut self) {
        self.marker = None;
        self.pending = false;
        self.fetch_sent = false;
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rongyuan_stream::{MAX_TRAVEL, Wire};
    use std::{cell::Cell, collections::VecDeque};

    struct Replay {
        time: Cell<Duration>,
        inbox: Option<Report>,
        visible: Report,
        input: VecDeque<Input>,
        history: Vec<(bool, u8)>,
        board: u32,
        stop: bool,
        slot: u8,
        pages: usize,
        marker_works: bool,
        delayed: usize,
    }

    impl Replay {
        fn travel(&mut self, depth: u16) {
            let raw = depth.to_le_bytes();
            let mut packet = [0; MAX_TRAVEL];
            packet[..5].copy_from_slice(&[5, 0x1b, raw[0], raw[1], self.slot]);
            self.input.push_back(Input::Travel(packet, 32));
        }
    }

    impl Transport for Replay {
        fn wire(&self) -> Wire {
            Wire {
                vendor: 0x3151,
                product: 0x5038,
                alternate_input: false,
            }
        }

        fn exchange(&mut self, _: Report) -> io::Result<Report> {
            panic!("receiver must never use wired FEATURE exchange")
        }

        fn send(&mut self, report: Report) -> io::Result<()> {
            let op = report[1];
            self.history.push((true, op));
            match op {
                0xf0 => {
                    if self.marker_works {
                        self.visible = [0; 65];
                        self.visible[1] = 0xf0;
                        self.visible[8] = report[8];
                    }
                }
                0xf7 => {
                    self.visible = [0; 65];
                    self.visible[1] = u8::from(self.inbox.is_some());
                    self.visible[6] = 1;
                    self.visible[7] = 1;
                }
                0xf6 => assert_eq!(report[2], 0x0a),
                0xfc => {
                    if self.pages == 1 && self.delayed == 0 {
                        self.delayed = 210;
                    } else {
                        self.visible = self.inbox.take().expect("FC must own a reply");
                    }
                }
                0x8f => {
                    let mut identity = [0; 65];
                    identity[1] = op;
                    identity[2..6].copy_from_slice(&self.board.to_le_bytes());
                    let version = if matches!(self.board, 2807 | 4226) { 0x0400u16 } else { 0x0200 };
                    identity[8..10].copy_from_slice(&version.to_le_bytes());
                    self.inbox = Some(identity);
                }
                0x80 | 0xe6 => {
                    let mut data = [0; 65];
                    data[1] = op;
                    if op == 0xe6 && self.board != 4226 {
                        data[2] = 0xaa;
                        data[3] = 0;
                    }
                    self.inbox = Some(data);
                }
                0x1b => {
                    if report[2] == 1 {
                        self.travel(100);
                        if !self.marker_works {
                            self.travel(0);
                        }
                    } else {
                        assert_eq!(report[2], 0);
                    }
                }
                0xe5 => {
                    assert!(self.marker_works);
                    self.pages += 1;
                    if self.pages == 1 {
                        // This zero arrives after the request and owns the slot.
                        self.travel(0);
                    }
                    let mut stale = [0; 65];
                    let index = 1 + (usize::from(self.slot) % 32) * 2;
                    if self.pages == 1 {
                        stale[index..index + 2].copy_from_slice(&100u16.to_le_bytes());
                    }
                    self.inbox = Some(stale);
                }
                _ => panic!("unexpected RF command {op:x}"),
            }
            Ok(())
        }

        fn read(&mut self, _: bool) -> io::Result<Input> {
            if self.pages >= 2
                || (!self.marker_works
                    && self.history.iter().any(|entry| *entry == (true, 0x1b))
                    && self.input.is_empty())
            {
                self.stop = true;
            }
            Ok(self.input.pop_front().unwrap_or(Input::Idle))
        }

        fn elapsed(&self) -> Duration {
            self.time.get()
        }

        fn receiver_get(&mut self) -> io::Result<Report> {
            self.history.push((false, 0));
            if self.delayed > 0 {
                self.delayed -= 1;
                if self.delayed == 0 {
                    self.visible = self.inbox.take().unwrap();
                }
            }
            Ok(self.visible)
        }

        fn receiver_wait(&self, duration: Duration) {
            self.time.set(self.time.get() + duration);
        }

        fn has_interrupt(&self) -> bool {
            true
        }
        fn request_depth_page(&mut self, _: Report) -> io::Result<()> {
            unreachable!()
        }
        fn take_depth_page(&mut self) -> Option<io::Result<Report>> {
            unreachable!()
        }
        fn finish_depth_reads(&mut self) -> io::Result<()> {
            unreachable!()
        }
        fn cancelled(&self) -> bool {
            self.stop
        }
    }

    #[test]
    fn receiver_stream_owns_new_release_and_late_fc_retries_only_get() {
        check_stream_first(2807);
        check_stream_first(3365);
        check_stream_first(4226);
    }

    fn check_stream_first(board: u32) {
        let model = profile((0x3151, 0x5038), board).unwrap();
        if board == 4226 {
            assert_eq!(model.layout, Some("GamaKay TK75 TMR ANSI"));
            assert_eq!(model.keys.iter().filter(|&&key| key != 0).count(), 81);
        }
        let slot = model.keys[..32].iter().position(|&key| key != 0).unwrap();
        let key = usize::from(model.keys[slot]);
        for marker_works in [true, false] {
            let mut replay = Replay {
                time: Cell::new(Duration::ZERO),
                inbox: None,
                visible: [0; 65],
                input: VecDeque::new(),
                history: Vec::new(),
                board,
                stop: false,
                slot: slot as u8,
                pages: 0,
                marker_works,
                delayed: 0,
            };
            let mut values = Vec::new();
            let mut selected = Vec::new();
            super::super::drive_depths(
                &mut replay,
                |preset| selected.push(preset),
                |frame| {
                    values.push(frame[key]);
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(selected.as_slice(), model.layout.as_slice());
            if board == 2807 {
                assert_eq!(model.layout, Some("Akko 5075 V3 HE ANSI"));
                assert!(!replay.history.contains(&(true, 0xe6)));
                assert!(values.iter().any(|&v| (v - 100.0 / 350.0).abs() < 1e-6));
            }
            if board == 4226 {
                // 1 mm at 100 units/mm, no precision marker, 3.3 mm range.
                assert!(values.iter().any(|&v| (v - 100.0 / 330.0).abs() < 1e-6));
            }
            assert!(values.iter().any(|&value| value > 0.0));
            assert_eq!(values.last(), Some(&0.0));
            assert_eq!(values.iter().filter(|&&value| value > 0.0).count(), 1);
            let start = replay
                .history
                .iter()
                .position(|entry| *entry == (true, 0x1b))
                .unwrap();
            let stop = replay
                .history
                .iter()
                .rposition(|entry| *entry == (true, 0x1b))
                .unwrap();
            assert!(stop > start);
            if marker_works {
                let table = start
                    + replay.history[start..]
                        .iter()
                        .position(|entry| *entry == (true, 0xe5))
                        .unwrap();
                let fetch = table
                    + replay.history[table..]
                        .iter()
                        .position(|entry| *entry == (true, 0xfc))
                        .unwrap();
                assert!(
                    replay.history[fetch + 1..fetch + 211]
                        .iter()
                        .all(|entry| !entry.0)
                );
            } else {
                assert_eq!(replay.pages, 0);
            }
        }
        assert!(profile((0x3151, 0x502b), board).is_none());
    }
}

pub(super) fn drive(
    io: &mut impl Transport,
    mut select_layout: impl FnMut(&'static str, u32),
    mut on_map: impl FnMut(&[(u16, u16)]) -> bool,
    mut submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let wire = io.wire();
    let id = (wire.vendor, wire.product);
    // Match wired sessions: only select a layout once the first live frame arrives.
    let layout = std::cell::Cell::new(None);
    let mut publish = |frame: &Depths| {
        if let Some((preset, board)) = layout.take() {
            select_layout(preset, board);
        }
        submit(frame)
    };
    let mut link = Link {
        io,
        dispatch: if id.0 == 0x3151 {
            HANDOFF
        } else {
            Duration::ZERO
        },
        last_dispatch: Duration::ZERO,
        selected: false,
        marker: None,
        pending: false,
        fetch_sent: false,
        fetch_marker: None,
        cleanup: false,
        live: None,
        submit: &mut publish,
    };
    if id.0==0x3151{
        let confirmed=link.mark(true).is_ok()&&link.mark(false).is_ok();
        if !confirmed{link.abandon_metadata();}
        link.io.wireless(Progress::Bootstrap{confirmed});
    }
    let identity = link.identity().map_err(|e| {
        io::Error::new(e.kind(), format!("RongYuan RF {:04X}:{:04X} remote 8F identity: {e}", id.0, id.1))
    })?;
    let board = halljoy_ry_board(&identity);
    let candidate = profile(id, board);
    link.io.wireless(Progress::Identity{board,recognized:candidate.is_some()});
    let model = candidate.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unrecognized RongYuan RF keyboard board {board} on {:04X}:{:04X} (8F reply opcode {:02X})", id.0, id.1, identity[1]),
        )
    })?;
    let usb_version = u32::from(u16::from_le_bytes([identity[8], identity[9]]));
    let radio = link.query(link.keyboard(0x80, 0, 0, 0)).ok();
    let version = radio
        .filter(|r| r[..2] == [0, 0x80])
        .map(|r| u32::from(u16::from_le_bytes([r[2], r[3]])))
        .filter(|&v| v != 0 && v != 65535)
        .unwrap_or(usb_version);
    // The V3 uses the firmware revision exclusively. Avoid an unnecessary
    // remote round trip (or waiting for a missing feature list) before input.
    let features = if board == 2807 {
        [0; 65]
    } else {
        link.query(link.keyboard(0xe6, 0, 0, 0)).unwrap_or([0; 65])
    };
    let units = halljoy_ry_units(
        version,
        &features,
        model.board,
        model.vendor,
        model.product,
        model.precision_enum,
        false,
    );
    link.io.wireless(Progress::Scale{version,units_per_mm:units});
    if units == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "RongYuan receiver has no verified travel scale",
        ));
    }
    let stream_first = stream_first(id, board);
    let keys = if board == 3793 && link.marker.is_some() {
        let table = assignments::read(|op, a, b, page| {
            link.query(link.keyboard(op, a, b, page)).ok()
        });
        super::channel_map(model, table, &mut on_map)
    } else {
        model.keys
    };
    if link.pending || link.fetch_sent {
        // A late optional map must never be treated as an untagged depth page.
        link.abandon_metadata();
    }
    let use_table = id.0 == 0x379a || link.marker.is_some();
    let can_listen = link.io.has_interrupt();
    link.io.wireless(Progress::Route{interrupt:can_listen,synchronized_pages:use_table});
    if !use_table && !can_listen {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "RongYuan receiver has no synchronized tables or interrupt collection",
        ));
    }
    layout.set(model.layout.map(|preset| (preset, board)));
    link.live = Some(Live {
        input: Stream::new(keys, units, model, wire),
        sequence: Order::default(),
        interrupt: false,
        watching: false,
        malformed: 0,
        last_good: link.io.elapsed(),
        last_table: [None; 4],
        sent: None,
    });
    let mut owned = false;
    let mut identity_lost = false;
    let active = (|| {
        let mut page = 0;
        let mut pages = 0u32;
        let mut pending = None;
        let keydous_table = board == 3793 && use_table;
        let mut reissued = false;
        let mut page_started = link.io.elapsed();
        while !link.io.cancelled() {
            if can_listen && !owned && (stream_first || !use_table || pages >= 4) {
                owned = true;
                link.live.as_mut().unwrap().watching = true;
                if link.set_stream(true).is_err() {
                    link.live.as_mut().unwrap().watching = false;
                    if !use_table {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                }
            }
            if link.live.as_ref().unwrap().malformed >= 16 {
                let live = link.live.as_mut().unwrap();
                live.watching = false;
                live.interrupt = false;
                live.input.raw.fill(0);
                live.input.depths.fill(0.0);
                live.last_table.fill(None);
                live.malformed = 0;
                if !use_table {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "RongYuan receiver emitted malformed travel reports",
                    ));
                }
            }
            let result = if use_table {
                let read_page = (|| {
                    if pending.is_none() {
                        link.prepare()?;
                        pending=Some(Ticket{page,units,sequence:link.live.as_ref().unwrap().sequence.before(page),
                            started:link.io.elapsed(),reported:false});
                        link.pending = true;
                        link.send(link.keyboard(0xe5, 0xfe, 1, page as u8))?;
                    }
                    if !link.fetch_sent {
                        let ticket = pending.as_ref().unwrap();
                        let recover = keydous_table && !reissued && link.marker.is_some()
                            && link.io.elapsed().saturating_sub(ticket.started) >= TIMEOUT * 2;
                        if !link.wait_ready(true, recover)? {
                            // Never resume an ambiguous 8F transaction as a page.
                            link.recover_keydous_page(ticket).map_err(|e| {
                                identity_lost = e.kind() == io::ErrorKind::InvalidData;
                                io::Error::new(io::ErrorKind::ConnectionAborted, e)
                            })?;
                            reissued = true;
                            link.ready(true)?;
                        }
                    }
                    let data = link.fetch()?;
                    let ticket = pending.take().unwrap();
                    let mut values = [0; 32];
                    if halljoy_ry_rf_page_v1(&data, page as u32, units, &mut values) != 0 {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    let live = link.live.as_mut().unwrap();
                    if ticket.reported{
                        link.io.wireless(Progress::Completed{page,elapsed_ms:link.io.elapsed().saturating_sub(ticket.started).as_millis()});
                    }
                    let accepted=ticket.accept(page,units,&live.sequence)?;
                    for (i, depth) in values.into_iter().enumerate() {
                        if accepted & (1 << i) != 0 {
                            live.set(page * 32 + i, depth);
                        }
                    }
                    if pages == 3 { link.io.wireless(Progress::FirstTable); }
                    page_started = link.io.elapsed();
                    live.last_table[page] = Some(page_started);
                    live.publish(link.submit)?;
                    page = (page + 1) % 4;
                    pages = pages.saturating_add(1);
                    reissued = false;
                    Ok(())
                })();
                read_page
            } else {
                link.prepare().and_then(|_| link.pause())
            };
            match result {
                Ok(()) => (),
                Err(ref failure)
                    if matches!(
                        failure.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::InvalidData
                    ) =>
                {
                    if let Some(request)=pending.as_mut()&& !request.reported{
                        request.reported=true;
                        link.io.wireless(Progress::Pending{page:request.page,
                            elapsed_ms:link.io.elapsed().saturating_sub(request.started).as_millis(),
                            fetch_sent:link.fetch_sent});
                    }
                    link.pause()?;
                }
                Err(failure) => return Err(failure),
            }
            let live = link.live.as_ref().unwrap();
            let now = link.io.elapsed();
            // Online status and independent 1B input cannot make a stuck
            // page fresh. Bound recovery even if the receiver stays online.
            if keydous_table && now >= page_started + FRESH {
                link.io.wireless(Progress::TableStalled { page, fetch_sent: link.fetch_sent });
                return Err(io::Error::new(io::ErrorKind::TimedOut, "Keydous RF table stalled"));
            }
            if now >= live.last_good + FRESH {
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
        Ok(())
    })();
    let was_cancelled = link.io.cancelled();
    let neutral = if link
        .live
        .as_ref()
        .unwrap()
        .sent
        .is_some_and(|frame| frame.iter().any(|&v| v != 0.0))
    {
        (link.submit)(&[0.0; KEY_COUNT])
    } else {
        Ok(())
    };
    link.cleanup=true;
    let fetch_pending=link.fetch_sent;
    // FC is a dispatched local GET, even during a table-only session.
    // Drain it before issuing another SET. Do not wait for a never-ready
    // remote page when we still owe the keyboard an OFF.
    let drain = if fetch_pending { link.fetch().map(|_| ()) } else { Ok(()) };
    let restore = if identity_lost {
        // Do not disable a stream on a different remote keyboard.
        Err(io::ErrorKind::NotConnected.into())
    } else if board == 3793 && drain.is_err() {
        // An outstanding FC still owns the mailbox. No SET may overtake it.
        drain
    } else {
        link.abandon_metadata();
        if owned { link.set_stream(false) } else { Ok(()) }
    };
    link.io.wireless(Progress::Stopped{fetch_pending,restored:restore.is_ok()});
    if was_cancelled {
        neutral.and(restore)
    } else {
        active.and(neutral).and(restore)
    }
}
