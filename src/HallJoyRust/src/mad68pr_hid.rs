use std::{io, time::Duration};

use super::{Output, Publisher, Transport, depth_frame, error};
use crate::{Depths, madlions::halljoy_mad68pr_depth};

pub const USB: (u16, u16) = (0x373b, 0x1109);
const REVIEWED: u16 = 0x0102;
const DESCRIPTORS: [([u8; 3], u16); 68] =
    include!(concat!(env!("OUT_DIR"), "/mad68pr_hid_keys.rs"));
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

#[derive(Default, Clone, Copy)]
struct Key {
    observed: bool,
    raw: u16,
}

struct Matrix {
    values: [Key; 68],
    full: bool,
    sweep: usize,
    complete_sweeps: u8,
    last_sweep: Option<Duration>,
    start: Duration,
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
        }
    }

    fn observe(&mut self, packet: &Packet, now: Duration) {
        if packet[0] != 0xa0 {
            return;
        }
        let Some(slot) = DESCRIPTORS
            .iter()
            .position(|&(descriptor, _)| descriptor == packet[1..4])
        else {
            return;
        };
        let mut sample = [0; 5];
        if halljoy_mad68pr_depth(packet[..20].try_into().unwrap(), &mut sample) == 0 {
            return;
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
                raw,
            },
        );
        if !self.full
            && old.observed
            && self.complete_sweeps >= 3
            && now >= self.start + FORCED_SWEEP
            && self
                .last_sweep
                .is_some_and(|last| now >= last + SWEEP_QUIET)
            && (1..=1600).contains(&threshold)
            && old.raw.abs_diff(raw) >= 64
            && (old.raw < threshold) != (raw < threshold)
        {
            self.full = true;
        }
    }

    fn coverage(&self) -> usize {
        self.values.iter().filter(|key| key.observed).count()
    }

    fn depths(&self) -> Option<Depths> {
        let wasd = |hid| matches!(hid, 4 | 7 | 22 | 26);
        if !self.full
            && DESCRIPTORS
                .iter()
                .zip(&self.values)
                .any(|(&(_, hid), key)| wasd(hid) && !key.observed)
        {
            return None;
        }
        Some(depth_frame(
            DESCRIPTORS
                .iter()
                .zip(&self.values)
                .filter(|&(&(_, hid), _)| self.full || wasd(hid))
                .map(|(&(_, hid), key)| (hid, f32::from(key.raw) / 1600.0)),
        ))
    }
}

fn command(io: &mut impl Transport, op: u8, state: &mut Matrix, cleanup: bool) -> io::Result<bool> {
    let mut packet = [0; 64];
    packet[..2].copy_from_slice(&[0x55, op]);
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
                return Ok(true);
            }
            if packet[0] == 0xab && packet[1] == op {
                return Ok(false);
            }
            state.observe(&packet, io.now());
        }
    }
    Ok(false)
}

fn release_proof(io: &mut impl Transport) -> io::Result<()> {
    let deadline = io.now() + Duration::from_secs(8);
    let mut released = None;
    while !io.cancelled() && io.now() < deadline {
        let now = io.now();
        if io.keyboard_released()? {
            if now >= *released.get_or_insert(now) + RELEASE_DEBOUNCE {
                return Ok(());
            }
        } else {
            released = None;
        }
        io.wait(Duration::from_millis(25));
    }
    Err(error(
        io::ErrorKind::Interrupted,
        "MAD68 Pro R needs all physical keys released before arming",
    ))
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
        let passive_until = io.now() + Duration::from_millis(1400);
        while io.now() < passive_until && !io.cancelled() {
            if io.read(&mut packet, passive_until)? != Some(64) {
                break;
            }
            state.observe(&packet, io.now());
            if let Some(depths) = state.depths() {
                publisher.update(depths)?;
            }
        }
        if io.cancelled() {
            return Ok(());
        }
        if revision == REVIEWED && state.coverage() < 68 && io.keyboard_released().is_ok() {
            // The Windows route uses A9 before and immediately after A8.
            // Never arm until the original typing mode and the digital idle state are proved.
            if !command(io, 0xa9, &mut state, false)? {
                return Err(error(
                    io::ErrorKind::TimedOut,
                    "MAD68 Pro R did not acknowledge input restoration",
                ));
            }
            release_proof(io)?;
            publisher.clear()?;
            state = Matrix::new(io.now());
            arm_attempted = true;
            let armed = command(io, 0xa8, &mut state, false);
            let restored = command(io, 0xa9, &mut state, true)?;
            if !restored {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "MAD68 Pro R keyboard input restoration was not acknowledged",
                ));
            }
            if !armed? && state.coverage() < 12 {
                return Err(error(
                    io::ErrorKind::TimedOut,
                    "MAD68 Pro R did not start its analog scan",
                ));
            }
        }
        let waiting = io.now() + Duration::from_secs(7);
        while !io.cancelled() {
            let due = io.now() + Duration::from_millis(100);
            if io.read(&mut packet, due)? == Some(64) {
                state.observe(&packet, io.now());
            }
            if let Some(depths) = state.depths() {
                publisher.update(depths)?;
            } else if io.now() >= waiting {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "MAD68 Pro R analog stream was not proved",
                ));
            }
        }
        Ok(())
    })();
    let neutral = publisher.clear();
    let restore = if arm_attempted {
        command(io, 0xa9, &mut state, true).and_then(|acknowledged| {
            if acknowledged {
                Ok(())
            } else {
                Err(error(
                    io::ErrorKind::InvalidData,
                    "MAD68 Pro R could not verify restoration on exit",
                ))
            }
        })
    } else {
        Ok(())
    };
    restore.and(neutral).and(active)
}
