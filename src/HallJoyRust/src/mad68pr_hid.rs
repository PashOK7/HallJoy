use std::{io, time::Duration};

use super::{Output, Publisher, Transport, depth_frame, error};
use crate::{
    Depths,
    madlions::{halljoy_mad68pr_depth, halljoy_mad68pr_edge_matches, halljoy_mad68pr_post_sweep},
};

pub const USB: (u16, u16) = (0x373b, 0x1109);
pub const REVIEWED: u16 = 0x0102;
const DESCRIPTORS: [([u8; 3], u16); 68] =
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/mad68pr_hid_keys.rs"));
const ACK_TIMEOUT: Duration = Duration::from_millis(650);
const RELEASE_DEBOUNCE: Duration = Duration::from_millis(500);
const FORCED_SWEEP: Duration = Duration::from_millis(4500);
const SWEEP_QUIET: Duration = Duration::from_millis(150);
type Packet = [u8; 64];

fn ack(packet: &Packet, command: u8) -> bool {
    if packet[..2] != [0xaa, command] {
        return false;
    }
    let xor = packet[2];
    let length = usize::from(packet[4] ^ xor);
    length <= 56
        && (packet[3] ^ xor)
            == packet[4..8 + length]
                .iter()
                .map(|&byte| byte ^ xor)
                .fold(0, u8::wrapping_add)
}

#[path = "mad68pr_watch.rs"]
mod watch;
use watch::{Digital, Edge, Recovery};

fn wasd(hid: u16) -> bool {
    matches!(hid, 4 | 7 | 22 | 26)
}

#[derive(Default, Clone, Copy)]
struct Key {
    observed: bool,
    at: Duration,
    raw: u16,
    threshold: u16,
    edge: Option<Edge>,
    muted: bool,
}

struct Matrix {
    values: [Key; 68],
    full: bool,
    sweep: usize,
    complete_sweeps: u8,
    last_sweep: Option<Duration>,
    start: Duration,
    latest: Duration,
    pending: u128,
    coverage: usize,
    movement_keys: u32,
    dirty: bool,
}

impl Matrix {
    fn new(start: Duration) -> Self {
        Self {
            values: [Key::default(); 68],
            full: false,
            sweep: 0,
            complete_sweeps: 0,
            last_sweep: None,
            start,
            latest: start,
            pending: 0,
            coverage: 0,
            movement_keys: 0,
            dirty: false,
        }
    }

    fn observe(&mut self, packet: &Packet, now: Duration) -> bool {
        if packet[0] != 0xa0 {
            return false;
        }
        let Some(slot) = DESCRIPTORS
            .iter()
            .position(|&(descriptor, _)| descriptor == packet[1..4])
        else {
            return false;
        };
        let mut sample = [0; 5];
        if halljoy_mad68pr_depth(packet[..20].try_into().unwrap(), &mut sample) == 0 {
            return false;
        }
        if slot == self.sweep {
            self.sweep += 1;
            if self.sweep == DESCRIPTORS.len() {
                self.sweep = 0;
                self.complete_sweeps = self.complete_sweeps.saturating_add(1);
                self.last_sweep = Some(now);
            }
        } else {
            self.sweep = usize::from(slot == 0);
        }
        let [raw, _, _, threshold, _] = sample;
        let old = std::mem::replace(
            &mut self.values[slot],
            Key {
                observed: true,
                at: now,
                raw,
                threshold,
                edge: None,
                muted: false,
            },
        );
        self.pending &= !(1u128 << slot);
        self.latest = now;
        let hid = DESCRIPTORS[slot].1;
        if !old.observed {
            self.coverage += 1;
            if wasd(hid) {
                self.movement_keys |= 1 << hid;
            }
        }
        self.dirty |= (self.full || wasd(hid)) && (!old.observed || old.muted || old.raw != raw);
        if !self.full
            && self.coverage == DESCRIPTORS.len()
            && old.observed
            && now >= self.start + FORCED_SWEEP
            && self.last_sweep.is_none_or(|last| now >= last + SWEEP_QUIET)
        {
            // The Windows route admits a physical edge only when the corresponding
            // A0 is fresh. Without that proof require three ordered scanner passes.
            let paired = old.edge.is_some_and(|edge| {
                edge.at >= self.start + FORCED_SWEEP
                    && now >= edge.at
                    && (halljoy_mad68pr_edge_matches(edge.down.into(), threshold, old.raw, raw)
                        != 0
                        || old.raw.abs_diff(raw) >= 8)
            });
            let crossed = self.complete_sweeps >= 3
                && halljoy_mad68pr_post_sweep(old.raw, raw, threshold) != 0;
            if paired || crossed {
                self.full = true;
                self.dirty = true;
            }
        }
        true
    }

    fn ready(&self) -> bool {
        self.full || self.movement_keys.count_ones() == 4
    }

    fn depths(&self) -> Option<Depths> {
        if !self.ready() {
            return None;
        }
        Some(depth_frame(
            DESCRIPTORS
                .iter()
                .zip(&self.values)
                .filter(|&(&(_, hid), key)| !key.muted && (self.full || wasd(hid)))
                .map(|(&(_, hid), key)| (hid, f32::from(key.raw) / 1600.0)),
        ))
    }

    fn publish<F: FnMut(&Depths) -> io::Result<()>>(
        &mut self,
        publisher: &mut Publisher<F>,
    ) -> io::Result<()> {
        if std::mem::take(&mut self.dirty)
            && let Some(depths) = self.depths()
        {
            publisher.update(depths)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reply {
    Ack,
    Rejected,
    Missing,
}

fn request(op: u8) -> Packet {
    let mut packet = [0; 64];
    packet[..2].copy_from_slice(&[0x55, op]);
    packet
}

/// Complete interrupt report, including the unnumbered HID prefix.
/// The recovery helper cannot request the arming opcode.
pub fn restore_report() -> [u8; 65] {
    let mut report = [0; 65];
    report[1..].copy_from_slice(&request(0xa9));
    report
}

fn command(
    io: &mut impl Transport,
    op: u8,
    state: &mut Matrix,
    cleanup: bool,
) -> io::Result<Reply> {
    let mut packet = request(op);
    io.write(&packet, Output::Interrupt)?;
    let deadline = io.now() + ACK_TIMEOUT;
    while io.now() < deadline {
        let size = if cleanup {
            io.read_cleanup(&mut packet, deadline)?
        } else {
            io.read(&mut packet, deadline)?
        };
        let Some(size) = size else { break };
        if size == 64 {
            if ack(&packet, op) {
                return Ok(Reply::Ack);
            }
            if packet[0] == 0xab && packet[1] == op {
                return Ok(Reply::Rejected);
            }
            state.observe(&packet, io.now());
        }
    }
    Ok(Reply::Missing)
}

fn restore(io: &mut impl Transport, state: &mut Matrix, cleanup: bool) -> io::Result<()> {
    match command(io, 0xa9, state, cleanup)? {
        Reply::Ack => io.restore_pending(false),
        Reply::Rejected => Err(error(
            io::ErrorKind::InvalidData,
            "MAD68 Pro R rejected input restoration",
        )),
        Reply::Missing => Err(error(
            io::ErrorKind::TimedOut,
            "MAD68 Pro R did not acknowledge input restoration",
        )),
    }
}

/// A8 rebases the sensors and briefly suppresses typing. Never postpone A9
/// for stream validation, a failed read, cancellation, or a negative reply.
fn arm(io: &mut impl Transport, state: &mut Matrix) -> io::Result<()> {
    io.restore_pending(true)?;
    let reply = command(io, 0xa8, state, false);
    let observed_while_arming = state.coverage;
    restore(io, state, true)?;
    match reply? {
        Reply::Ack => Ok(()),
        Reply::Rejected => Err(error(
            io::ErrorKind::InvalidData,
            "MAD68 Pro R rejected stream activation",
        )),
        Reply::Missing if observed_while_arming >= 12 => Ok(()),
        Reply::Missing => Err(error(
            io::ErrorKind::TimedOut,
            "MAD68 Pro R did not start its analog scan",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(descriptor: [u8; 3], value: u16) -> Packet {
        let mut packet = [0; 64];
        packet[0] = 0xa0;
        packet[1..4].copy_from_slice(&descriptor);
        packet[4..6].copy_from_slice(&value.to_be_bytes());
        packet[14..16].copy_from_slice(&400u16.to_be_bytes());
        packet
    }

    #[test]
    fn mad68pr_requires_post_sweep_proof_for_keys_outside_wasd() {
        let mut matrix = Matrix::new(Duration::ZERO);
        for at in 0..3 {
            for &(descriptor, _) in &DESCRIPTORS {
                matrix.observe(&report(descriptor, 0), Duration::from_secs(at));
            }
        }
        let descriptor = DESCRIPTORS.iter().find(|&&(_, hid)| hid == 0x14).unwrap().0;
        matrix.observe(&report(descriptor, 800), Duration::from_secs(3));
        assert_eq!(matrix.depths().unwrap()[0x14], 0.0);
        matrix.observe(&report(descriptor, 0), Duration::from_secs(5));
        assert!(matrix.full);
        matrix.observe(&report(descriptor, 800), Duration::from_secs(6));
        assert_eq!(matrix.depths().unwrap()[0x14], 0.5);
        let mut packet = [0; 64];
        packet[..4].copy_from_slice(&[0xaa, 0xa9, 0, 0]);
        assert!(ack(&packet, 0xa9));
        packet[4] = 56;
        assert!(!ack(&packet, 0xa9));
    }
}

pub fn drive(
    io: &mut impl Transport,
    revision: u16,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let mut state = Matrix::new(io.now());
    let mut publisher = Publisher::new(submit);
    let mut packet = [0; 64];
    let mut arm_attempted = false;
    let active = (|| {
        let mut digital = Digital::start(io);
        let mut recovery = Recovery::default();
        let passive_until = io.now() + Duration::from_millis(1400);
        let mut initial = revision == REVIEWED && digital.available;
        let mut waiting = passive_until + Duration::from_secs(7);
        let mut arming_since = None;
        while !io.cancelled() {
            let poll = if digital.available { 10 } else { 100 };
            let due = io.now() + Duration::from_millis(poll);
            let fresh = io.read(&mut packet, due)? == Some(64) && state.observe(&packet, io.now());
            if io.cancelled() {
                break;
            }
            let missing = digital.update(io, &mut state);
            state.publish(&mut publisher)?;
            let now = io.now();
            let writable = revision == REVIEWED && digital.available;
            if fresh && !initial {
                recovery.cancel();
            }
            if initial && (state.coverage == DESCRIPTORS.len() || !writable) {
                initial = false;
                recovery.cancel();
            }
            if initial && now >= passive_until {
                if arming_since.is_none() {
                    recovery.schedule(now);
                    arming_since = Some(now);
                }
                if arming_since.is_some_and(|start| now >= start + Duration::from_secs(8)) {
                    // A partially useful passive stream remains available.
                    if !state.ready() {
                        return Err(error(
                            io::ErrorKind::Interrupted,
                            "MAD68 Pro R needs all physical keys released before arming",
                        ));
                    }
                    initial = false;
                    recovery.cancel();
                }
            } else if !initial && missing && writable && !fresh {
                recovery.schedule(now);
            }
            if writable && recovery.permitted(io) && !io.cancelled() {
                let latest = state.latest;
                restore(io, &mut state, false)?;
                if io.cancelled() {
                    break;
                }
                if (!initial && state.latest != latest)
                    || state.coverage == DESCRIPTORS.len() && initial
                {
                    // Traffic recovered while the preflight ACK was in flight.
                    initial = false;
                    recovery.cancel();
                    continue;
                }
                if !io.keyboard_released()? {
                    recovery.defer();
                    continue;
                }
                publisher.clear()?;
                if io.cancelled() {
                    break;
                }
                if !io.keyboard_released()? {
                    state.dirty = true;
                    recovery.defer();
                    continue;
                }
                state = Matrix::new(io.now());
                arm_attempted = true;
                if !initial {
                    recovery.record(io.now());
                } else {
                    recovery.cancel();
                }
                initial = false;
                arm(io, &mut state)?;
                digital = Digital::start(io);
                waiting = io.now() + Duration::from_secs(7);
                state.publish(&mut publisher)?;
            } else if !initial && !state.ready() && now >= waiting {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "MAD68 Pro R analog stream was not proved",
                ));
            }
        }
        Ok(())
    })();
    let neutral = publisher.clear();
    let restored = if arm_attempted {
        restore(io, &mut state, true)
    } else {
        Ok(())
    };
    restored.and(neutral).and(active)
}

#[cfg(test)]
#[path = "mad68pr_watch_tests.rs"]
mod watch_tests;
