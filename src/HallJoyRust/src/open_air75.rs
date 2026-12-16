//! Read-only analog polling for open-air75he's version 3 USB protocol.

#[cfg(feature = "portable-hid-catalog")]
use std::{io, time::Duration};

#[cfg(feature = "portable-hid-catalog")]
use crate::vendor_hid::{Output, Publisher, Transport, reply};
use crate::{Depths, KEY_COUNT};

pub const USB: (u16, u16) = (0x19f5, 0x6120);
pub const PRODUCT: &str = "Air75 HE (open-air75he)";
pub const COLLECTION: u32 = 0xff60_0061;
pub const PACKET_BYTES: usize = 64;
const GET_INFO: u8 = 0x40;
const GET_DEPTH: u8 = 0x44;
const MAX_PAGE: usize = 30;
#[cfg(feature = "portable-hid-catalog")]
const REPLY_TIMEOUT: Duration = Duration::from_millis(80);
#[cfg(feature = "portable-hid-catalog")]
const MIN_ROUND: Duration = Duration::from_millis(4);

type Packet = [u8; PACKET_BYTES];

// USB position order documented by open-air75he v1.8.0, firmware/keymap.json.
// The device assigns no standard HID usage to its physical Fn switch.
const KEYS: [u16; 84] = [
    41, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 73, 76, 53, 30, 31, 32, 33, 34, 35, 36,
    37, 38, 39, 45, 46, 42, 75, 43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 78, 57, 4,
    22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 40, 74, 225, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, 229,
    82, 77, 224, 227, 226, 44, 230, 0x409, 228, 80, 81, 79,
];

#[derive(Debug, PartialEq, Eq)]
#[repr(u32)]
enum Fault {
    Transport = 1,
    Identity = 2,
    Frame = 3,
}

fn request(opcode: u8, offset: usize, count: usize) -> Packet {
    let mut packet = [0; PACKET_BYTES];
    packet[..3].copy_from_slice(&[opcode, offset as u8, count as u8]);
    packet
}

fn matches(command: &Packet, response: &Packet) -> bool {
    response[0] == command[0] && (command[0] != GET_DEPTH || response[1] == command[1])
}

fn prove(mut exchange: impl FnMut(&Packet) -> Option<Packet>) -> Result<(), Fault> {
    let command = request(GET_INFO, 0, 0);
    let response = exchange(&command).ok_or(Fault::Transport)?;
    // Version 3 defines the depth fields. The full round proves all 84 positions.
    if !matches(&command, &response) || response[1] != 3 {
        return Err(Fault::Identity);
    }
    Ok(())
}

fn frame(mut exchange: impl FnMut(&Packet) -> Option<Packet>) -> Result<Depths, Fault> {
    let mut depths = [0.0; KEY_COUNT];
    for (page, keys) in KEYS.chunks(MAX_PAGE).enumerate() {
        let command = request(GET_DEPTH, page * MAX_PAGE, keys.len());
        let response = exchange(&command).ok_or(Fault::Transport)?;
        if !matches(&command, &response) || usize::from(response[2]) != keys.len() {
            return Err(Fault::Frame);
        }
        for (&key, raw) in keys.iter().zip(response[3..].chunks_exact(2)) {
            let travel = u16::from_le_bytes([raw[0], raw[1]]);
            if travel > 1000 {
                return Err(Fault::Frame);
            }
            depths[usize::from(key)] = f32::from(travel) / 1000.0;
        }
    }
    Ok(depths)
}

#[cfg(feature = "portable-hid-catalog")]
fn exchange(io: &mut impl Transport, command: &Packet) -> io::Result<Option<Packet>> {
    if io.cancelled() {
        return Ok(None);
    }
    io.discard_pending()?;
    io.write(command, Output::Interrupt)?;
    reply(io, REPLY_TIMEOUT, |packet, size| {
        if size != PACKET_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "open-air75he HID reply is not 64 bytes",
            ));
        }
        Ok(matches(command, packet).then_some(*packet))
    })
}

#[cfg(feature = "portable-hid-catalog")]
pub fn drive(
    io: &mut impl Transport,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let mut publications = Publisher::new(submit);
    let mut run = || {
        let identity = transact(io, "identity", |send| prove(send));
        if io.cancelled() {
            return Ok(());
        }
        identity?;
        while !io.cancelled() {
            let started = io.now();
            let next = transact(io, "depth round", |send| frame(send));
            if io.cancelled() {
                break;
            }
            publications.update(next?)?;
            io.wait(MIN_ROUND.saturating_sub(io.now().saturating_sub(started)));
        }
        Ok(())
    };
    let result = run();
    result.and(publications.clear())
}

#[cfg(feature = "portable-hid-catalog")]
fn transact<T>(
    io: &mut impl Transport,
    stage: &str,
    run: impl FnOnce(&mut dyn FnMut(&Packet) -> Option<Packet>) -> Result<T, Fault>,
) -> io::Result<T> {
    let mut transport_error = None;
    let result = run(&mut |command| match exchange(io, command) {
        Ok(response) => response,
        Err(error) => {
            transport_error = Some(error);
            None
        }
    });
    result.map_err(|fault| transport_error.unwrap_or_else(|| protocol_error(fault, stage)))
}

#[cfg(feature = "portable-hid-catalog")]
fn protocol_error(fault: Fault, stage: &str) -> io::Error {
    let (kind, reason) = match fault {
        Fault::Transport => (io::ErrorKind::TimedOut, "no matching reply"),
        Fault::Identity => (
            io::ErrorKind::InvalidData,
            "expected configuration protocol v3",
        ),
        Fault::Frame => (io::ErrorKind::InvalidData, "invalid page header or depth"),
    };
    io::Error::new(kind, format!("open-air75he {stage}: {reason}"))
}

type Exchange = extern "C" fn(*mut core::ffi::c_void, *const u8, *mut u8) -> u32;

fn foreign_exchange(
    callback: Exchange,
    context: *mut core::ffi::c_void,
    command: &Packet,
) -> Option<Packet> {
    let mut response = [0; PACKET_BYTES];
    (callback(context, command.as_ptr(), response.as_mut_ptr()) != 0).then_some(response)
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_open_air75_prove_v1(
    callback: Option<Exchange>,
    context: *mut core::ffi::c_void,
) -> u32 {
    let Some(callback) = callback else {
        return Fault::Transport as u32;
    };
    prove(|command| foreign_exchange(callback, context, command))
        .map_or_else(|fault| fault as u32, |()| 0)
}

/// The caller supplies space for an entire HallJoy depth frame.
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_open_air75_frame_v1(
    callback: Option<Exchange>,
    context: *mut core::ffi::c_void,
    output: *mut Depths,
) -> u32 {
    let Some(callback) = callback.filter(|_| !output.is_null()) else {
        return Fault::Transport as u32;
    };
    match frame(|command| foreign_exchange(callback, context, command)) {
        Ok(depths) => {
            // SAFETY: the C ABI requires a full, writable, aligned depth frame.
            unsafe { output.write(depths) };
            0
        }
        Err(fault) => fault as u32,
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_open_air75_key_v1(slot: u32) -> u16 {
    KEYS.get(slot as usize).copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "portable-hid-catalog")]
    use std::cell::Cell;

    #[cfg(feature = "portable-hid-catalog")]
    struct Replay {
        time: Cell<Duration>,
        requests: Vec<[u8; 3]>,
        fail: Option<usize>,
    }

    #[cfg(feature = "portable-hid-catalog")]
    impl Transport for Replay {
        fn now(&self) -> Duration {
            self.time.get()
        }
        fn cancelled(&self) -> bool {
            false
        }
        fn wait(&self, duration: Duration) {
            self.time.set(self.now() + duration);
        }
        fn require_idle(&mut self) -> io::Result<()> {
            Ok(())
        }
        fn discard_pending(&mut self) -> io::Result<()> {
            Ok(())
        }
        fn write(&mut self, data: &[u8], output: Output) -> io::Result<()> {
            assert!(output == Output::Interrupt);
            assert_eq!(data.len(), PACKET_BYTES);
            assert!(data[3..].iter().all(|&b| b == 0));
            self.requests.push(data[..3].try_into().unwrap());
            Ok(())
        }
        fn read(&mut self, buffer: &mut [u8], _: Duration) -> io::Result<Option<usize>> {
            let query = self.requests.len() - 1;
            let [op, offset, count] = self.requests[query];
            if self.fail == Some(query) {
                return Ok(None);
            }
            buffer[..3].copy_from_slice(&[op, offset, count]);
            if op == GET_INFO {
                buffer[1] = 3;
                buffer[5] = 0; // Metadata does not gate the proven complete frame.
            } else {
                let cycle = (query - 1) / 3;
                for (i, dst) in buffer[3..]
                    .chunks_exact_mut(2)
                    .take(count as usize)
                    .enumerate()
                {
                    let key = KEYS[usize::from(offset) + i];
                    let raw: u16 = match (cycle, key) {
                        (0 | 1, 70) => 1000,
                        (0, 4) => 4,
                        (0 | 1, 0x409) => 500,
                        _ => 0,
                    };
                    dst.copy_from_slice(&raw.to_le_bytes());
                }
            }
            Ok(Some(PACKET_BYTES))
        }
    }

    #[test]
    #[cfg(feature = "portable-hid-catalog")]
    fn complete_pages_publish_together_and_errors_clear_held_keys() {
        let mut io = Replay {
            time: Cell::default(),
            requests: vec![],
            fail: Some(8),
        };
        let mut frames = vec![];
        let error = drive(&mut io, |depths| {
            frames.push((depths[70], depths[4], depths[0x409]));
            Ok(())
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(io.requests[0], [GET_INFO, 0, 0]);
        assert_eq!(
            &io.requests[1..4],
            &[[GET_DEPTH, 0, 30], [GET_DEPTH, 30, 30], [GET_DEPTH, 60, 24]]
        );
        assert_eq!(
            frames,
            [(1.0, 0.004, 0.5), (1.0, 0.0, 0.5), (0.0, 0.0, 0.0)]
        );
    }

    #[test]
    fn malformed_depths_or_varying_page_sizes_do_not_produce_snapshots() {
        assert_eq!(prove(|_| Some([0; PACKET_BYTES])), Err(Fault::Identity));
        for change in 0..3 {
            assert_eq!(
                frame(|command| {
                    let mut packet = *command;
                    if command[1] == 60 {
                        match change {
                            0 => packet[1] -= 1,
                            1 => packet[2] -= 1,
                            _ => packet[3..5].copy_from_slice(&1001u16.to_le_bytes()),
                        }
                    }
                    Some(packet)
                }),
                Err(Fault::Frame)
            );
        }
    }
}
