//! USB MADLIONS travel polling on the same maps and scheduler as Windows.

use super::{CHUNKS, MAX_REPLY_BYTES, PER_CHUNK, PollState, REQUEST_BYTES, SLOTS, matrix, request};
use crate::{Depths, KEY_COUNT};
use std::{
    io, thread,
    time::{Duration, Instant},
};

#[path = "qualification/lightless.rs"]
pub(crate) mod fixture;
pub const COLLECTION:u32=0xff60_0061;
pub const OUTPUT_BYTES:usize=REQUEST_BYTES-1;
pub fn collection(usage:u32,input_id:u8,input_bytes:usize,output_id:u8,output_bytes:usize)->bool{
    usage==COLLECTION&&input_id==0&&(27..MAX_REPLY_BYTES).contains(&input_bytes)&&output_id==0&&output_bytes==OUTPUT_BYTES
}

pub fn supported(id: (u16, u16)) -> bool {
    !matrix(id.0, id.1).is_empty()
}

pub fn encoding(id: (u16, u16)) -> Option<(&'static [u16], u16)> {
    let keys = matrix(id.0, id.1);
    (!keys.is_empty()).then_some((keys, super::FULL_SCALE))
}

pub fn layout(id: (u16, u16)) -> Option<&'static str> {
    (super::halljoy_madlions_layout_v1(id.0, id.1) == super::MAD68_HE_ANSI)
        .then_some("MADLIONS MAD68HE ANSI")
}

pub trait Transport {
    fn cancelled(&self) -> bool;
    fn exchange(&mut self, request: &[u8; REQUEST_BYTES], reply: &mut [u8]) -> io::Result<usize>;
}

pub fn drive(
    transport: &mut impl Transport,
    id: (u16, u16),
    mut publish: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let layout = matrix(id.0, id.1);
    if layout.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "MADLIONS identity is not in the polling catalog",
        ));
    }
    let mut state = PollState {
        raw: [0; SLOTS],
        failures: [0; CHUNKS],
        sweep: 0,
    };
    let mut positions = [0.0; SLOTS];
    let mut bytes = [0; MAX_REPLY_BYTES];
    let mut published = false;
    let mut current = [0.0; KEY_COUNT];
    let result = (|| {
        while !transport.cancelled() {
            let started = Instant::now();
            let mut valid = false;
            let result = state.round(
                layout,
                &mut bytes,
                |offset, reply| {
                    if transport.cancelled() { return None; }
                    let data = transport.exchange(&request(offset), reply);
                    (!transport.cancelled()).then_some(data)
                },
                |offset, next, sample| {
                    valid |= sample;
                    let start = usize::from(offset);
                    let count = PER_CHUNK.min(layout.len() - start);
                    positions[start..start + count].copy_from_slice(&next[..count]);
                },
            );
            if transport.cancelled() { break; }
            let failure = result.err().map(|failed| {
                let offset = failed.offset;
                let error = failed.transport.unwrap_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "short MADLIONS travel reply")
                });
                let fatal = (!published && !valid) || failed.reconnect || matches!(
                    error.kind(),
                    io::ErrorKind::NotConnected | io::ErrorKind::UnexpectedEof | io::ErrorKind::PermissionDenied
                );
                (fatal, io::Error::new(error.kind(), format!("MADLIONS travel chunk {offset}: {error}")))
            });
            if let Some((true, error)) = failure {
                return Err(error);
            }
            if valid || published {
                let mut frame = [0.0; KEY_COUNT];
                for (&key, &depth) in layout.iter().zip(&positions) {
                    if key != 0 {
                        frame[usize::from(key)] =
                            f32::max(frame[usize::from(key)], depth);
                    }
                }
                if !published || current != frame {
                    published = true;
                    publish(&frame)?;
                    current = frame;
                }
            }
            let interval = if failure.is_some() { 4 } else { 1 };
            thread::sleep(Duration::from_millis(interval).saturating_sub(started.elapsed()));
        }
        Ok(())
    })();
    let neutral = if published {
        publish(&[0.0; KEY_COUNT])
    } else {
        Ok(())
    };
    result.and(neutral)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Replay {
        calls: usize,
        reject: bool,
    }

    impl Transport for Replay {
        fn cancelled(&self) -> bool {
            self.calls >= 24
        }
        fn exchange(
            &mut self,
            request: &[u8; REQUEST_BYTES],
            reply: &mut [u8],
        ) -> io::Result<usize> {
            self.calls += 1;
            assert_eq!(request[..7], [0, 2, 0x96, 0x1c, 0, 0, 0]);
            assert_eq!(request[8], 4);
            reply[..33].fill(0);
            if self.reject {
                return Ok(26);
            }
            if self.calls == 1 {
                reply[11..13].copy_from_slice(&350u16.to_be_bytes());
                reply[16..18].copy_from_slice(&123u16.to_be_bytes());
            }
            Ok(33)
        }
    }

    #[test]
    fn catalog_and_polled_release_are_shared_with_windows() {
        assert_eq!(
            (0..=u16::MAX)
                .filter(|&pid| supported((0x373b, pid)))
                .count(),
            11
        );
        assert_eq!(layout((0x373b, 0x1057)), Some("MADLIONS MAD68HE ANSI"));
        for id in [(0x373b, 0x2023), (0x373b, 0x105b), (0x372e, 0x1057)] {
            assert!(!supported(id));
            assert_eq!(layout(id), None);
        }
        for id in [(0x373b, 0x1053), (0x373b, 0x1057), (0x373b, 0x10a7)] {
            let mut replay = Replay {
                calls: 0,
                reject: false,
            };
            let mut pressure = vec![];
            drive(&mut replay, id, |depth| {
                pressure.push((depth[0x29], depth[0x1e]));
                Ok(())
            })
            .unwrap();
            assert_eq!(pressure, [(1.0, 123.0 / 350.0), (0., 0.), (0., 0.)]);
            let mut replay = Replay {
                calls: 0,
                reject: true,
            };
            let error = drive(&mut replay, id, |_| {
                panic!("short first report must not publish")
            })
            .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        }
    }
}
