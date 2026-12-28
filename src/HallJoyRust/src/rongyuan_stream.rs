use std::{io, time::Duration};

#[path = "rongyuan_receiver.rs"]
pub mod receiver;
#[path="rongyuan_womier.rs"]
pub mod womier;
#[path="qualification/wired.rs"]
pub(crate) mod fixture;

pub use crate::io_status::busy;

use crate::{
    Depths, KEY_COUNT,
    rongyuan::{
        WiredProfile, WiredSubscription, WiredTravel, halljoy_ry_board, halljoy_ry_depth,
        halljoy_ry_request, halljoy_ry_units, assignments, stream_sample, wired_profile,
    },
};

#[cfg(test)]
use crate::route::map_depths;
#[cfg(test)]
use crate::{Configuration, Frame, State};

pub type Report = crate::rongyuan::Report;
pub const MAX_TRAVEL: usize = 65;

pub enum Input {
    Idle,
    Malformed,
    Travel([u8; MAX_TRAVEL], usize),
}

#[derive(Clone, Copy)]
pub struct Wire {
    pub vendor: u16,
    pub product: u16,
    pub alternate_input: bool,
}

impl Wire {
    fn snapshot_tail(self) -> bool {
        !matches!((self.vendor, self.product), (0x379a, 0x1803 | 0x1804 | 0x1809))
    }

    fn request(self, command: u8, a: u8, b: u8, page: u8) -> Report {
        let mut request = [0; 65];
        halljoy_ry_request(
            command,
            a,
            b,
            page,
            false,
            self.snapshot_tail(),
            &mut request,
        );
        request
    }
}

const CHECK_INTERVAL: Duration = Duration::from_millis(50);
const RETRY_DELAY: Duration = Duration::from_millis(250);
const DRAIN_LIMIT: usize = 64;

/// Acquire both collections before the first identity exchange. Drop the
/// control claim if the stream disappeared, is busy or shutdown was requested.
pub fn open_pair<T>(
    cancelled:impl Fn()->bool,
    control:impl FnOnce()->io::Result<T>,
    lock_control:impl FnOnce(&T)->io::Result<()>,
    input:impl FnOnce(&T)->io::Result<Option<T>>,
    lock_input:impl FnOnce(&T)->io::Result<()>,
)->io::Result<(T,Option<T>)>{
    let check=||if cancelled(){Err(io::Error::from(io::ErrorKind::Interrupted))}else{Ok(())};
    check()?;
    let control=control()?;
    lock_control(&control)?;
    check()?;
    let input=input(&control)?;
    if let Some(ref file)=input{lock_input(file)?;}
    check()?;
    Ok((control,input))
}

/// Bounded, structural evidence only. No raw reports, key identities or travel values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WiredEvent {
    Collections { controls: usize, inputs: usize },
    OpenFailed { stage: &'static str, kind: io::ErrorKind },
    IdentityFailed(io::ErrorKind),
    IdentityRejected { board: u32, opcode: u8, alternate: bool },
    ScaleRejected { board: u32, version: u32 },
    ControlPages { board: u32, version: u32, units_per_mm: u32, assignments: bool },
    ControlPageFailed { page: u8, kind: io::ErrorKind },
    Subscribe { board: u32, version: u32, units_per_mm: u32, assignments: bool },
    InvalidSample { bytes: usize, reason: &'static str },
    FirstSample,
    Chord,
    Release,
    Cleanup { enabled: bool, read_ok: bool, stopped: bool },
}

pub trait Transport {
    fn wired(&mut self, _event: WiredEvent) {}
    fn womier(&mut self,_event:womier::Evidence){}
    fn wireless(&mut self,_event:receiver::Progress){}
    fn reference(&mut self,_down:&mut [bool;KEY_COUNT])->bool{false}
    fn wire(&self) -> Wire;
    fn exchange(&mut self, request: Report) -> io::Result<Report>;
    fn send(&mut self, report: Report) -> io::Result<()>;
    fn read(&mut self, wait: bool) -> io::Result<Input>;
    fn elapsed(&self) -> Duration;
    fn request_depth_page(&mut self, request: Report) -> io::Result<()>;
    fn take_depth_page(&mut self) -> Option<io::Result<Report>>;
    fn finish_depth_reads(&mut self) -> io::Result<()>;
    fn receiver_get(&mut self) -> io::Result<Report> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn receiver_wait(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
    fn has_interrupt(&self) -> bool { false }
    fn cancelled(&self) -> bool;
}

#[cfg(test)]
fn drive(
    transport: &mut impl Transport,
    bindings: &Configuration,
    mut submit: impl FnMut(&Frame) -> io::Result<()>,
) -> io::Result<()> {
    let mut state = State::default();
    let mut last = None;
    drive_depths(transport, |_| {}, |depths| {
        let next = map_depths(depths, bindings, &mut state);
        if last.as_ref() != Some(&next) {
            submit(last.insert(next))?;
        }
        Ok(())
    })
}

#[cfg(test)]
fn drive_depths(
    transport: &mut impl Transport,
    select_layout: impl FnMut(&'static str),
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let mut select_layout = select_layout;
    drive_with_layout(transport, |preset, _| select_layout(preset), |_| false, submit)
}

pub fn drive_with_layout(
    transport:&mut impl Transport,
    layout:impl FnMut(&'static str,u32),
    on_map:impl FnMut(&[(u16,u16)])->bool,
    submit:impl FnMut(&Depths)->io::Result<()>,
)->io::Result<()>{
    drive_with_diagnostics(transport,layout,on_map,|_,classes|classes.fill(0),submit)
}

pub fn drive_with_diagnostics(
    transport: &mut impl Transport,
    mut select_layout: impl FnMut(&'static str, u32),
    mut on_map: impl FnMut(&[(u16, u16)]) -> bool,
    mut bound:impl FnMut(&[u16],&mut[u8]),
    mut submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    if transport.cancelled() {
        return Ok(());
    }
    let wire = transport.wire();
    if receiver::candidate((wire.vendor, wire.product)) {
        return receiver::drive(transport, select_layout, on_map, submit);
    }
    let traced_usb = crate::rongyuan::trace_wired((wire.vendor, wire.product));
    let response = transport.exchange(wire.request(0x8f, 0, 0, 0)).inspect_err(|e| {
        if traced_usb { transport.wired(WiredEvent::IdentityFailed(e.kind())); }
    })?;
    let board = halljoy_ry_board(&response);
    let version = u32::from(u16::from_le_bytes([response[8], response[9]]));
    let profile = wired_profile(board, wire.vendor.into(), wire.product.into())
        .filter(|_| !wire.alternate_input || board == 2729)
        .ok_or_else(|| {
            if traced_usb {
                transport.wired(WiredEvent::IdentityRejected {
                    board, opcode: response[1], alternate: wire.alternate_input,
                });
            }
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("RongYuan board {board} is not admitted on {:04x}:{:04x} with this report shape", wire.vendor, wire.product),
            )
        })?;
    if transport.cancelled() {
        return Ok(());
    }
    let radio = transport
        .exchange(wire.request(0x80, 0, 0, 0))
        .ok()
        .filter(|r| r[..2] == [0, 0x80]);
    let version = radio
        .map(|r| u32::from(u16::from_le_bytes([r[2], r[3]])))
        .filter(|&value| value != 0 && value != 0xffff)
        .unwrap_or(version);
    if transport.cancelled() {
        return Ok(());
    }
    let tmr = (board, profile.vendor, profile.product) == crate::rongyuan::AKKO_TMR_ID;
    let mx82 = crate::rongyuan::is_mx82((board, profile.vendor, profile.product));
    let trace = tmr || mx82 || (board, profile.vendor, profile.product) == crate::rongyuan::TAC75_RY_ID;
    let features = if tmr || mx82 {
        // Both models scale by version. Neither implements E6.
        [0; 65]
    } else {
        transport.exchange(wire.request(0xe6, 0, 0, 0)).unwrap_or([0; 65])
    };
    let units = halljoy_ry_units(
        version,
        &features,
        profile.board,
        profile.vendor,
        profile.product,
        profile.precision_enum,
        false,
    );
    if units == 0 {
        if trace { transport.wired(WiredEvent::ScaleRejected { board, version }); }
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "RongYuan travel scale unverified",
        ));
    }
    if transport.cancelled() {
        return Ok(());
    }

    let table = assignments::read(|op, a, b, page| {
        if transport.cancelled() { return None; }
        transport.exchange(wire.request(op, a, b, page)).ok()
    });
    let reference_keys=if board==3719{Some(table.as_ref().map_or(profile.keys,|t|assignments::channels(profile,t)))}else{None};
    let assignments = table.is_some();
    let keys = channel_map(profile, table, &mut on_map);
    if transport.cancelled() {
        return Ok(());
    }
    let mut subscription = WiredSubscription::default();
    let mut output_active = false;
    let mut layout = profile.layout;
    let mut monitor=reference_keys.map(|keys|Box::new(womier::Monitor::new(keys)));
    let mut publish = |depths: &Depths| {
        if let Some(preset) = layout.take() {
            select_layout(preset, board);
        }
        let active = depths.iter().any(|&value| value != 0.0);
        output_active |= active;
        submit(depths)?;
        output_active = active;
        Ok(())
    };
    let stream = Stream::new(keys, units, profile, wire);
    let (enabled, active) = if mx82 && !transport.has_interrupt() {
        transport.wired(WiredEvent::ControlPages { board, version, units_per_mm: units, assignments });
        (false, pump_mx82_pages(transport, stream, &mut publish))
    } else {
        if trace {
            transport.wired(WiredEvent::Subscribe { board, version, units_per_mm: units, assignments });
        }
        let enable = transport.send(subscription.start());
        (enable.is_ok(), enable.and_then(|()| {
            pump(transport, stream, &mut bound, monitor.as_deref_mut(), &mut publish)
        }))
    };
    let neutral = if output_active {
        submit(&[0.0; KEY_COUNT])
    } else {
        Ok(())
    };
    // Neutral output takes priority over waiting for an in-flight control read.
    // Finish that read before issuing a stop feature on the same collection.
    if let Some(m)=monitor{m.finish(transport);}
    let reader = transport.finish_depth_reads();
    // A SET_FEATURE timeout does not prove that the device rejected it.
    let stop = subscription.stop().map_or(Ok(()), |report| {
        let first = transport.send(report);
        subscription.finish_stop(first.is_ok());
        if let Some(retry) = subscription.stop() {
            let sent = transport.send(retry);
            subscription.finish_stop(sent.is_ok());
            sent
        } else {
            first
        }
    });
    if trace {
        transport.wired(WiredEvent::Cleanup {
            enabled, read_ok: active.is_ok() && reader.is_ok(), stopped: stop.is_ok(),
        });
    }
    active.and(neutral).and(reader).and(stop)
}

fn channel_map(
    profile: &WiredProfile,
    table: Option<[u8; 512]>,
    on_map: &mut impl FnMut(&[(u16, u16)]) -> bool,
) -> [u16; 128] {
    let Some(table) = table else { return profile.keys; };
    let assigned = assignments::channels(profile, &table);
    if profile.layout.is_none() { return assigned; }
    // A duplicated factory usage cannot uniquely identify a physical switch.
    // Keep slot-based aggregation in that case, as for a headless client.
    let mut seen = [false; KEY_COUNT];
    let mut pairs = [(0, 0); 128];
    let mut count = 0;
    for (factory, key) in profile.keys.into_iter().zip(assigned) {
        if factory == 0 { continue; }
        let Some(used) = seen.get_mut(usize::from(factory)) else { return assigned; };
        if std::mem::replace(used, true) { return assigned; }
        pairs[count] = (factory, key);
        count += 1;
    }
    if count > 0 && on_map(&pairs[..count]) { profile.keys } else { assigned }
}

// MX 8.2 v321 updates the calibrated matrix even with 1B disabled.
// A host exposing only the exact FFFF:0002 feature can therefore use E5.
// Never mix two full sweeps with a live interrupt queue or issue an unpaired
// start/stop. A transport error returns immediately to the neutral cleanup.
fn pump_mx82_pages(
    transport: &mut impl Transport,
    mut input: Stream,
    submit: &mut impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    input.travel = WiredTravel::for_stream(true, Some(input.physical));
    input.table_source = true;
    let mut published = false;
    while !transport.cancelled() {
        let request = input.travel.begin_page().ok_or(io::ErrorKind::InvalidData)?;
        // Exactly one outstanding page. The reply does not contain its index.
        let reply = transport.exchange(request).inspect_err(|error| {
            transport.wired(WiredEvent::ControlPageFailed { page: request[4], kind: error.kind() });
        })?;
        if transport.cancelled() {
            break;
        }
        let (valid, changed) = input.reconcile(Some(&reply));
        if !valid {
            transport.wired(WiredEvent::InvalidSample { bytes: reply.len(), reason: "invalid E5 page" });
            return Err(io::ErrorKind::InvalidData.into());
        }
        // An idle keyboard already supplied a valid sample. Resolve its
        // physical layout once, without re-publishing every unchanged page.
        if changed || !published {
            input.milestones(transport);
            submit(&input.depths)?;
            published = true;
        }
    }
    Ok(())
}

fn pump(
    transport: &mut impl Transport,
    mut input: Stream,
    bound:&mut impl FnMut(&[u16],&mut[u8]),
    mut monitor:Option<&mut womier::Monitor>,
    submit: &mut impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let mut next_check = Duration::ZERO;
    let mut published = false;
    while !transport.cancelled() {
        if let Some(m)=monitor.as_mut(){m.tick(transport,bound,&input.raw);}
        let packet = read(transport, true)?;
        if let Input::Travel(packet, size) = packet
            && input.consume(transport,&packet,size,monitor.as_deref_mut())
        {
            submit(&input.depths)?;
            published = true;
        }
        if let Some(reply) = transport.take_depth_page() {
            let mut queue_empty = false;
            for _ in 0..DRAIN_LIMIT {
                match read(transport, false)? {
                    Input::Idle => {
                        queue_empty = true;
                        break;
                    }
                    Input::Travel(packet, size) if input.consume(transport,&packet,size,monitor.as_deref_mut()) => {
                        submit(&input.depths)?;
                        published = true;
                    }
                    _ => {}
                }
            }
            if transport.cancelled() {
                break;
            }
            // If the queue is still busy, this page may predate a queued
            // interrupt. Wait for another check instead of applying it.
            let reply = reply.ok().filter(|_| queue_empty);
            let before=monitor.as_ref().and_then(|_|input.travel.pending_page().map(|p|(p,input.raw)));
            let (valid, changed) = input.reconcile(reply.as_ref());
            if let Some(m)=monitor.as_mut(){
                if let (true,Some((page,raw)),Some(answer))=(valid,before,reply.as_ref()){
                    m.page(transport,answer,page,&raw);
                }else if queue_empty{m.failure(transport);}
            }
            if changed && input.trace { input.milestones(transport); }
            if changed || (valid && input.table_source && !published) {
                submit(&input.depths)?;
                published = true;
            }
            if !valid {
                next_check = transport.elapsed() + RETRY_DELAY;
            }
        }
        if !transport.cancelled()
            && monitor.as_ref().is_none_or(|m|m.scanning())
            && transport.elapsed() >= next_check
            && let Some(request) = input.travel.begin_page()
        {
            // M68: one in-flight read, immediately cycle populated pages.
            // Other boards only recheck held keys at the normal idle cadence.
            next_check = if let Some(m)=monitor.as_mut(){
                m.requested(transport.elapsed());transport.elapsed()
            }else{transport.elapsed()+CHECK_INTERVAL};
            if transport.request_depth_page(request).is_err() {
                input.reconcile(None);
                if let Some(m)=monitor.as_mut(){m.failure(transport);}
                next_check = transport.elapsed() + RETRY_DELAY;
            }
        }
    }
    Ok(())
}

fn read(transport: &mut impl Transport, wait: bool) -> io::Result<Input> {
    let report = transport.read(wait);
    if transport.cancelled() {
        return Ok(Input::Idle);
    }
    match report {
        Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(Input::Malformed),
        other => other,
    }
}

const NO_SLOT: u8 = u8::MAX;

struct Stream {
    keys: [u16; 128],
    physical: &'static [u16; 128],
    heads: [u8; KEY_COUNT],
    siblings: [u8; 128],
    raw: [u16; 128],
    units: u32,
    range_um: u32,
    alternate_input: bool,
    table_source: bool,
    trace: bool,
    first: bool,
    chord: bool,
    released: bool,
    previous: u32,
    rejected: bool,
    depths: Depths,
    travel: WiredTravel,
}

impl Stream {
    fn new(keys: [u16; 128], units: u32, profile: &'static WiredProfile, wire: Wire) -> Self {
        let mut heads = [NO_SLOT; KEY_COUNT];
        let mut siblings = [NO_SLOT; 128];
        for (slot, &key) in keys.iter().enumerate() {
            if key != 0 {
                siblings[slot] = std::mem::replace(&mut heads[usize::from(key)], slot as u8);
            }
        }
        // Womier's paired firmware uses the travel table as an additional
        // source, including keys whose interrupt was never delivered.
        let table_source = profile.board == 3719;
        let scan_all = table_source.then_some(&profile.keys);
        Self {
            keys,
            physical: &profile.keys,
            heads,
            siblings,
            raw: [0; 128],
            units,
            range_um: profile.range_um,
            alternate_input: wire.alternate_input,
            table_source,
            trace: crate::rongyuan::is_mx82((profile.board, profile.vendor, profile.product))
                || matches!((profile.board, profile.vendor, profile.product),
                crate::rongyuan::AKKO_TMR_ID | crate::rongyuan::TAC75_RY_ID),
            first: false, chord: false, released: false, previous: 0, rejected: false,
            depths: [0.0; KEY_COUNT],
            travel: WiredTravel::for_stream(wire.snapshot_tail(), scan_all),
        }
    }

    fn consume(&mut self,io:&mut impl Transport,packet:&[u8],size:usize,monitor:Option<&mut womier::Monitor>)->bool{
        let Some(report)=packet.get(..size) else{return false};
        if !self.interrupt(report) {
            if self.trace && !self.rejected {
                let reason = match stream_sample(report, false) {
                    None => "expected 32-byte 05/1B report and slot below 128",
                    Some((slot, _)) if self.physical[slot as usize] == 0 => "non-switch slot",
                    Some(_) => "depth exceeds 6 mm",
                };
                io.wired(WiredEvent::InvalidSample { bytes: size, reason });
                self.rejected = true;
            }
            return false;
        }
        self.milestones(io);
        if let Some(m)=monitor{
            let slot=report[4] as usize;
            m.interrupt(io,slot,self.raw[slot]);
        }
        true
    }

    fn milestones(&mut self, io: &mut impl Transport) {
        if self.trace && !(self.chord && self.released) {
            let held = if self.table_source {
                self.depths.iter().filter(|&&value| value > 0.0).count() as u32
            } else {
                self.travel.active_count()
            };
            if !self.first {
                self.first = true;
                io.wired(WiredEvent::FirstSample);
            }
            if !self.chord && held > 1 {
                self.chord = true;
                io.wired(WiredEvent::Chord);
            }
            if !self.released && held < self.previous {
                self.released = true;
                io.wired(WiredEvent::Release);
            }
            self.previous = held;
        }
    }
    fn interrupt(&mut self, packet: &[u8]) -> bool {
        let Some((slot, raw)) = stream_sample(packet, self.alternate_input) else {
            return false;
        };
        if self.physical[usize::from(slot)] == 0 || u32::from(raw) > self.units * 6 {
            return false;
        }
        self.travel.observe(slot, raw);
        self.raw[usize::from(slot)] = raw;
        let key = self.keys[usize::from(slot)];
        if key != 0 {
            self.update_key(key);
        }
        true
    }

    fn reconcile(&mut self, reply: Option<&Report>) -> (bool, bool) {
        // One bit per list head: keys sharing a destination are recomputed once,
        // after every raw value of the page is in place.
        let mut pending = 0u128;
        let valid = self.travel.finish_page(reply, self.units, |slot, raw| {
            let slot = usize::from(slot);
            if self.raw[slot] != raw {
                self.raw[slot] = raw;
                let key = self.keys[slot];
                if key != 0 {
                    pending |= 1 << self.heads[usize::from(key)];
                }
            }
        });
        let mut changed = false;
        while pending != 0 {
            let head = pending.trailing_zeros() as usize;
            pending &= pending - 1;
            changed |= self.update_key(self.keys[head]);
        }
        (valid, changed)
    }

    fn update_key(&mut self, key: u16) -> bool {
        let key = usize::from(key);
        let mut raw = 0;
        let mut slot = self.heads[key];
        while slot != NO_SLOT {
            raw = raw.max(self.raw[usize::from(slot)]);
            slot = self.siblings[usize::from(slot)];
        }
        let next = halljoy_ry_depth(raw.into(), self.units, self.range_um);
        let previous = std::mem::replace(&mut self.depths[key], next);
        previous != next
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::route::pilot_bindings;
    use std::collections::VecDeque;

    type Travel = [u8; 32];

    struct Replay {
        wire: Wire,
        precision: Option<u8>,
        assignments: Option<[u8; 128]>,
        reports: VecDeque<Travel>,
        queued_on_reply: VecDeque<Travel>,
        board: u32,
        version: u16,
        writes: Vec<u8>,
        pause: bool,
        pause_after_identity: bool,
        pages: VecDeque<(Duration, Report)>,
        requested: Vec<u8>,
        reply: Option<(Duration, Report)>,
        elapsed: Duration,
        enable_timeout: bool,
        stop_timeout: bool,
    }

    impl Transport for Replay {
        fn wire(&self) -> Wire {
            self.wire
        }

        fn exchange(&mut self, request: Report) -> io::Result<Report> {
            match request[1] {
                0xe6 if self.precision.is_some() => {
                    let mut reply = [0; 65];
                    reply[..4].copy_from_slice(&[0, 0xe6, 0xaa, self.precision.unwrap()]);
                    return Ok(reply);
                }
                0x84 if self.assignments.is_some() => {
                    let mut reply = [0; 65];
                    reply[1] = 0x84;
                    return Ok(reply);
                }
                0x8a if self.assignments.is_some() => {
                    let mut reply = [0; 65];
                    let start = usize::from(request[4]) * 16;
                    for (i, &key) in self.assignments.as_ref().unwrap()[start..start + 16]
                        .iter()
                        .enumerate()
                    {
                        reply[3 + i * 4] = key;
                    }
                    return Ok(reply);
                }
                0x80 | 0xe6 | 0x84 => return Ok(request), // Optional metadata not ready.
                _ => {}
            }
            assert_eq!(request[..9], [0, 0x8f, 0, 0, 0, 0, 0, 0, 0x70]);
            let mut answer = [0; 65];
            answer[1] = 0x8f;
            answer[2..6].copy_from_slice(&self.board.to_le_bytes());
            answer[8..10].copy_from_slice(&self.version.to_le_bytes());
            if self.pause_after_identity {
                self.pause = true;
            }
            Ok(answer)
        }

        fn send(&mut self, report: Report) -> io::Result<()> {
            let value = report[2];
            assert_eq!(report[..9], [0, 0x1b, value, 0, 0, 0, 0, 0, 0xe4 - value]);
            self.writes.push(value);
            let fail = if value == 1 {
                &mut self.enable_timeout
            } else {
                &mut self.stop_timeout
            };
            if std::mem::take(fail) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            Ok(())
        }

        fn read(&mut self, wait: bool) -> io::Result<Input> {
            if let Some(packet) = self.reports.pop_front() {
                let mut padded = [0; MAX_TRAVEL];
                padded[..packet.len()].copy_from_slice(&packet);
                return Ok(Input::Travel(padded, packet.len()));
            }
            if !wait {
                return Ok(Input::Idle);
            }
            if !self.pages.is_empty() || self.reply.is_some() {
                self.elapsed += Duration::from_millis(10);
                return Ok(Input::Idle);
            }
            Err(io::ErrorKind::NotConnected.into())
        }

        fn elapsed(&self) -> Duration {
            self.elapsed
        }

        fn request_depth_page(&mut self, request: Report) -> io::Result<()> {
            assert_eq!(request[..4], [0, 0xe5, 0xfe, 1]);
            assert!(self.reply.is_none());
            self.requested.push(request[4]);
            self.reply = self
                .pages
                .pop_front()
                .map(|(delay, reply)| (self.elapsed + delay, reply));
            Ok(())
        }

        fn take_depth_page(&mut self) -> Option<io::Result<Report>> {
            if self
                .reply
                .as_ref()
                .is_some_and(|(ready, _)| self.elapsed >= *ready)
            {
                self.reports.append(&mut self.queued_on_reply);
                return self.reply.take().map(|(_, reply)| Ok(reply));
            }
            None
        }

        fn finish_depth_reads(&mut self) -> io::Result<()> {
            self.reply = None;
            Ok(())
        }

        fn cancelled(&self) -> bool {
            self.pause && self.reports.is_empty()
        }
    }

    fn replay(board: u32, version: u16, samples: &[(u8, u16)]) -> Replay {
        Replay {
            wire: Wire {
                vendor: 0x379a,
                product: 0x1809,
                alternate_input: false,
            },
            precision: None,
            assignments: None,
            reports: samples
                .iter()
                .map(|&(slot, raw)| {
                    let mut packet = [0; 32];
                    let [lo, hi] = raw.to_le_bytes();
                    packet[..5].copy_from_slice(&[5, 0x1b, lo, hi, slot]);
                    packet
                })
                .collect(),
            queued_on_reply: VecDeque::new(),
            board,
            version,
            writes: Vec::new(),
            pause: false,
            pause_after_identity: false,
            pages: VecDeque::new(),
            requested: Vec::new(),
            reply: None,
            elapsed: Duration::ZERO,
            enable_timeout: false,
            stop_timeout: false,
        }
    }

    #[test]
    fn iso_assignment_reaches_the_desktop_once_and_stays_physical_in_manual_mode() {
        let mut device = replay(4211, 0x501, &[(10, 200), (10, 0)]);
        device.wire.vendor = 0x38ee;
        device.wire.product = 0x0040;
        let mut keys = [0; 128];
        keys[10] = 4;
        device.assignments = Some(keys);
        let mut maps = vec![];
        let mut frames = vec![];
        let error = drive_with_layout(&mut device, |layout, _| assert_eq!(layout, "MonsGeek M1 V5 TMR UK ISO"),
            |map| { maps.push(map.to_vec()); true },
            |frame| { frames.push((frame[100], frame[4])); Ok(()) }).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotConnected);
        assert_eq!(maps.len(), 1);
        assert!(maps[0].contains(&(100, 4)));
        assert_eq!(frames, [(0.25, 0.), (0., 0.)]);
    }

    #[test]
    fn m1_v5_tmr_selects_verified_ansi_and_iso_layouts_and_preserves_depth() {
        for (board, vendor, product, iso) in [
            (2247, 0x3151, 0x5030, false),
            (2536, 0x3151, 0x5030, true),
            (2679, 0x3151, 0x5030, false),
            (2949, 0x3151, 0x5030, false),
            (4158, 0x38ee, 1, true),
            (4211, 0x38ee, 0x0040, true),
            (4212, 0x38ee, 0x0040, false),
        ] {
            let (slot, hid) = if iso { (10, 100) } else { (80, 49) };
            let mut device = replay(board, 0x501, &[(126, 400), (slot, 199), (slot, 200)]);
            device.wire.vendor = vendor;
            device.wire.product = product;
            let mut layout = None;
            let mut depths = Vec::new();
            let error = drive_depths(&mut device, |preset| assert!(layout.replace(preset).is_none()),
                |frame| { depths.push(frame[hid]); Ok(()) }).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::NotConnected);
            assert_eq!(layout, Some(if iso { "MonsGeek M1 V5 TMR UK ISO" } else { "MonsGeek M1 V5 TMR ANSI" }));
            assert_eq!(depths, [199.0 / 800.0, 0.25, 0.0]);
            assert_eq!(device.writes, [1, 0]);
        }

        for (board, product) in [(4211, 1), (4158, 0x0040), (9999, 0x0040)] {
            let mut device = replay(board, 0x501, &[]);
            device.wire.vendor = 0x38ee;
            device.wire.product = product;
            let error = drive_depths(&mut device, |_| panic!("unverified layout"),
                |_| panic!("unverified depth")).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert!(device.writes.is_empty());
        }
    }

    #[test]
    fn ronin_wired_revisions_use_physical_ansi_channels_and_native_precision() {
        for (board, max_um) in [(3669, 4000), (3934, 3300)] {
            let model = wired_profile(board, 0x3151, 0x5029).unwrap();
            assert_eq!(model.range_um, max_um);
            assert_eq!(model.keys.iter().filter(|&&key| key != 0).count(), 66);
            assert_eq!((model.keys[10], model.keys[65], model.keys[92]), (0, 0x409, 0));
            for (version, precision, units) in [
                (0x205, None, 10), (0x400, None, 100), (0x501, None, 200),
                (0x501, Some(0), 100), (0x400, Some(1), 200), (0x300, Some(2), 1000),
            ] {
                let full = (max_um * units / 1000) as u16;
                let half = full / 2;
                let mut device = replay(board, version, &[
                    (10, full), (90, full), (14, full - 1), (14, full),
                    (21, half), (14, 0), (21, 0), (65, full), (65, 0),
                ]);
                device.wire.vendor = 0x3151;
                device.wire.product = 0x5029;
                device.precision = precision;
                let mut depths = Vec::new();
                let mut layout = None;
                let error = drive_depths(&mut device,
                    |preset| assert!(layout.replace(preset).is_none()),
                    |frame| { depths.push((frame[26], frame[7], frame[0x409])); Ok(()) },
                ).unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::NotConnected);
                assert_eq!(layout, Some("EvoFox Ronin HS65 ANSI"));
                let part = f32::from(half) / f32::from(full);
                assert_eq!(depths, [
                    (f32::from(full - 1) / f32::from(full), 0.0, 0.0), (1.0, 0.0, 0.0),
                    (1.0, part, 0.0), (0.0, part, 0.0), (0.0, 0.0, 0.0),
                    (0.0, 0.0, 1.0), (0.0, 0.0, 0.0),
                ]);
                assert_eq!(device.writes, [1, 0]);
            }
        }
    }

    #[test]
    fn gamakay_tk75_tmr_4226_reads_wired_depth_with_the_ansi_preset() {
        let mut device = replay(4226, 0x400, &[(126, 330), (14, 110), (21, 220), (14, 0), (21, 0)]);
        device.wire.vendor = 0x3151;
        device.wire.product = 0x5030;
        let mut layout = None;
        let mut depths = Vec::new();
        let error = drive_depths(
            &mut device,
            |preset| assert!(layout.replace(preset).is_none()),
            |frame| { depths.push((frame[26], frame[7])); Ok(()) },
        ).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotConnected);
        assert_eq!(layout, Some("GamaKay TK75 TMR ANSI"));
        assert_eq!(depths, [(1.0 / 3.0, 0.0), (1.0 / 3.0, 2.0 / 3.0),
            (0.0, 2.0 / 3.0), (0.0, 0.0)]);
        assert_eq!(device.writes, [1, 0]);

        let mut unknown = replay(4227, 0x400, &[]);
        unknown.wire.vendor = 0x3151;
        unknown.wire.product = 0x5030;
        assert!(drive_depths(&mut unknown, |_| panic!("unverified layout"),
            |_| panic!("unverified depth")).is_err());
        assert!(unknown.writes.is_empty());
    }

    #[test]
    fn maps_independent_depth_on_ansi_and_iso_and_neutralizes_disconnect() {
        for (board, version) in [
            (2853, 0x515), (2856, 0x510), (2876, 0x519),
            (2919, 0x515), (2920, 0x518), (2920, 0x520),
        ] {
            let mut device = replay(board, version, &[(128, 350), (9, 350), (15, 700), (9, 0)]);
            let mut frames = Vec::new();
            let error = drive(&mut device, &pilot_bindings(), |frame| {
                frames.push(frame.axes);
                Ok(())
            })
            .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::NotConnected);
            assert_eq!(device.writes, [1, 0]);
            assert_eq!(
                frames,
                [
                    [-16384, 0, 0, 0],
                    [-16384, -32768, 0, 0],
                    [0, -32768, 0, 0],
                    [0; 4],
                ]
            );
        }
    }

    #[test]
    fn cleans_up_failed_start_and_retries_failed_stop() {
        let mut device = replay(2920, 0x518, &[]);
        device.enable_timeout = true;
        device.stop_timeout = true;
        let error = drive(&mut device, &pilot_bindings(), |_| {
            panic!("unexpected output")
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(device.writes, [1, 0, 0]);
    }

    #[test]
    fn unknown_identity_or_cancelled_proof_cannot_write() {
        for (board, version) in [(2800, 0x518), (2920, 0), (2920, 0x518)] {
            let mut device = replay(board, version, &[]);
            device.pause_after_identity = version != 0;
            let result = drive(&mut device, &pilot_bindings(), |_| {
                panic!("unexpected output")
            });
            assert_eq!(result.is_ok(), board == 2920 && version == 0x518);
            assert!(device.writes.is_empty());
        }
    }

    #[test]
    fn pause_and_resume_start_with_a_new_neutral_state() {
        let mut device = replay(2920, 0x518, &[(9, 350), (15, 700)]);
        device.pause = true;
        let mut axes = Vec::new();
        drive(&mut device, &pilot_bindings(), |frame| {
            axes.push(frame.axes);
            Ok(())
        })
        .unwrap();
        assert_eq!(device.writes, [1, 0]);
        assert_eq!(axes, [[-16384, 0, 0, 0], [0; 4]]);
        let mut resumed = replay(2920, 0x518, &[(15, 700), (9, 0)]);
        resumed.pause = true;
        drive(&mut resumed, &pilot_bindings(), |frame| {
            axes.push(frame.axes);
            Ok(())
        })
        .unwrap();
        assert_eq!(resumed.writes, [1, 0]);
        assert_eq!(axes[2..], [[0, -32768, 0, 0], [0; 4]]);
    }

    #[test]
    fn fun60_ultra_he_uses_its_ansi_layout_and_independent_modifier_depths() {
        for (board, product) in [(2381, 0x502d), (2387, 0x5030)] {
            let mut device = replay(
                board,
                0x302,
                &[(59, 200), (65, 0), (65, 100), (83, 200), (65, 0), (83, 0)],
            );
            device.wire.vendor = 0x3151;
            device.wire.product = product;
            let mut presets = Vec::new();
            let mut depths = Vec::new();
            let result = drive_depths(
                &mut device,
                |preset| presets.push(preset),
                |values| {
                    depths.push([values[230], values[228]]);
                    Ok(())
                },
            );
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotConnected);
            assert_eq!(device.writes, [1, 0]);
            assert_eq!(presets, ["MonsGeek FUN60 Ultra HE ANSI"]);
            assert_eq!(
                depths,
                [[0.0, 0.0], [0.25, 0.0], [0.25, 0.5], [0.0, 0.5], [0.0, 0.0]]
            );

            let mut wrong_pid = replay(board, 0x302, &[]);
            wrong_pid.wire.vendor = 0x3151;
            wrong_pid.wire.product = if product == 0x502d { 0x5030 } else { 0x502d };
            let result = drive_depths(
                &mut wrong_pid,
                |_| panic!("unexpected layout"),
                |_| panic!("unexpected travel"),
            );
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
            assert!(wrong_pid.writes.is_empty());
        }
    }

    #[test]
    fn matches_a_non_hator_board_and_preserves_a_held_duplicate_remap() {
        let mut device = replay(4088, 0x503, &[(9, 100), (15, 350), (15, 0), (9, 0)]);
        device.wire = Wire {
            vendor: 0x38ee,
            product: 1,
            alternate_input: false,
        };
        let mut keys = [0; 128];
        keys[9] = 4;
        keys[15] = 4;
        device.assignments = Some(keys);
        let mut x = Vec::new();
        let outcome = drive(&mut device, &pilot_bindings(), |frame| {
            x.push(frame.axes[0]);
            Ok(())
        });
        assert_eq!(outcome.unwrap_err().kind(), io::ErrorKind::NotConnected);
        assert_eq!(device.writes, [1, 0]);
        assert_eq!(x.last(), Some(&0));
        assert_eq!(x.len(), 4);
        assert!(x[1] < x[0] && x[0] < 0 && x[2] == x[0]);
    }

    #[test]
    fn tk75_v2_usb_selects_by_board_and_keeps_iso_channels_separate() {
        for (board, layout, slots) in [
            (3138, "GamaKay TK75 HE V2 UK ISO", &[(10, 100), (75, 50), (81, 40), (80, 49)][..]),
            (3167, "GamaKay TK75 HE + TK75 HE V2 ANSI", &[(75, 40), (81, 49)][..]),
        ] {
            for &(slot, usage) in slots {
                let mut device = replay(board, 0x506, &[(slot, 200), (slot, 800), (slot, 0)]);
                device.wire.vendor = 0x3151;
                device.wire.product = 0x5030;
                let mut selected = None;
                let mut samples = Vec::new();
                let error = drive_depths(&mut device, |s| assert!(selected.replace(s).is_none()),
                    |depth| {
                        samples.push(depth[usage]);
                        assert!(depth.iter().enumerate().all(|(i, &v)| i == usage || v == 0.));
                        Ok(())
                    }).unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::NotConnected);
                assert_eq!(selected, Some(layout));
                assert_eq!(samples, [0.25, 1., 0.]);
                assert_eq!(device.writes, [1, 0]);
            }
        }
        assert!(wired_profile(3138, 0x3151, 0x5029).is_none());
    }

    #[test]
    fn page_coalesces_shared_targets_including_the_last_slot_and_keeps_newer_input() {
        let profile = wired_profile(3138, 0x3151, 0x5030).unwrap();
        let mut keys = [0; 128];
        keys[0] = 4;
        keys[1] = 4;
        keys[127] = 4;
        let mut stream = Stream::new(keys, 200, profile,
            Wire { vendor: 0x3151, product: 0x5030, alternate_input: false });
        for i in [0, 1, 2] {
            stream.travel.observe(i, 100);
            stream.raw[i as usize] = 100;
        }
        assert!(stream.update_key(4));
        let mut reply = [0; 65];
        reply[1..3].copy_from_slice(&400u16.to_le_bytes());
        reply[3..5].copy_from_slice(&600u16.to_le_bytes());
        stream.travel.begin_page().unwrap();
        assert_eq!(stream.reconcile(Some(&reply)), (true, true));
        assert_eq!(stream.depths[4], 0.75);
        stream.travel.begin_page().unwrap();
        stream.travel.observe(0, 200);
        stream.raw[0] = 200;
        assert_eq!(stream.reconcile(Some(&[0; 65])), (true, true));
        assert_eq!(stream.depths[4], 0.25);
        stream.travel.begin_page().unwrap();
        assert_eq!(stream.reconcile(Some(&[0; 65])), (true, true));
        assert_eq!(stream.depths[4], 0.);
        assert_eq!(stream.reconcile(None), (false, false));
    }

    #[test]
    fn lost_release_after_a_confirmed_hold_is_recovered_from_the_next_page() {
        let mut device = replay(2920, 0x518, &[(9, 350), (15, 700)]);
        let mut held = [0; 65];
        held[19..21].copy_from_slice(&350u16.to_le_bytes());
        held[31..33].copy_from_slice(&700u16.to_le_bytes());
        let mut released = held;
        released[19..21].fill(0);
        // The first reply can overlap the second key's interrupt.
        device.pages.extend([
            (Duration::from_millis(10), held),
            (Duration::from_millis(10), released),
        ]);
        let mut frames = Vec::new();
        let outcome = drive(&mut device, &pilot_bindings(), |frame| {
            frames.push(frame.axes);
            Ok(())
        });
        assert_eq!(outcome.unwrap_err().kind(), io::ErrorKind::NotConnected);
        assert_eq!(device.requested, [0, 0]);
        assert_eq!(device.writes, [1, 0]);
        assert_eq!(
            frames,
            [
                [-16384, 0, 0, 0],
                [-16384, -32768, 0, 0],
                [0, -32768, 0, 0],
                [0; 4],
            ]
        );
    }

    #[test]
    fn queued_press_wins_over_a_snapshot_that_arrived_first() {
        let mut device = replay(2920, 0x518, &[(9, 350), (15, 700)]);
        device.queued_on_reply = replay(2920, 0x518, &[(9, 700)]).reports;
        device.pages.push_back((Duration::from_millis(10), [0; 65]));
        let mut frames = Vec::new();
        let outcome = drive(&mut device, &pilot_bindings(), |frame| {
            frames.push(frame.axes);
            Ok(())
        });
        assert_eq!(outcome.unwrap_err().kind(), io::ErrorKind::NotConnected);
        assert_eq!(device.requested, [0]);
        assert_eq!(
            frames,
            [
                [-16384, 0, 0, 0],
                [-16384, -32768, 0, 0],
                [-32768, -32768, 0, 0],
                [0; 4],
            ]
        );
    }

    #[test]
    fn a_full_interrupt_backlog_discards_the_snapshot() {
        let mut device = replay(2920, 0x518, &[(9, 350), (15, 700)]);
        for _ in 0..=DRAIN_LIMIT {
            device.queued_on_reply.push_back([0; 32]);
        }
        device.pages.push_back((Duration::from_millis(10), [0; 65]));
        let mut frames = Vec::new();
        let outcome = drive(&mut device, &pilot_bindings(), |frame| {
            frames.push(frame.axes);
            Ok(())
        });
        assert_eq!(outcome.unwrap_err().kind(), io::ErrorKind::NotConnected);
        assert_eq!(device.requested, [0]);
        assert_eq!(frames, [[-16384, 0, 0, 0], [-16384, -32768, 0, 0], [0; 4]]);
    }

    #[test]
    fn output_failure_neutralizes_and_cleans_up() {
        let mut device = replay(2920, 0x518, &[(9, 350)]);
        let mut frames = Vec::new();
        let outcome = drive(&mut device, &pilot_bindings(), |frame| {
            frames.push(frame.axes);
            if *frame == Frame::default() {
                Ok(())
            } else {
                Err(io::ErrorKind::BrokenPipe.into())
            }
        });
        assert_eq!(outcome.unwrap_err().kind(), io::ErrorKind::BrokenPipe);
        assert_eq!(device.writes, [1, 0]);
        assert_eq!(frames, [[-16384, 0, 0, 0], [0; 4]]);
    }
}
