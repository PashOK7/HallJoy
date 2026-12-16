//! W669 live subscription after product, matrix and travel proof.
//! A write failure can mean that the device processed the command but the
//! host did not receive completion. Always release after an attempted enable.
use super::{halljoy_matrix_21_event, halljoy_w669_analog_control};
use std::io;
use std::time::{Duration, Instant};
pub type Report = [u8; 64];
pub type Matrix = [u8; 6 * 22];

pub trait Transport {
    fn cancelled(&self) -> bool;
    fn send(&mut self, report: &Report) -> io::Result<()>;
    fn read_until(&mut self, deadline: Instant) -> io::Result<Option<Report>>;
}

pub fn mask(matrix: &Matrix) -> Report {
    let mut report = [0; 64];
    halljoy_w669_analog_control(2, true, &mut report);
    for (slot, &key) in matrix.iter().enumerate() {
        if key != 0 {
            report[7 + slot % 22] |= 1 << (slot / 22);
        }
    }
    report
}

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Ready,
    Sample,
    Invalid,
    Idle,
    Neutral,
}
pub fn drive(
    t: &mut impl Transport,
    matrix: &Matrix,
    win68: bool,
    floor: u16,
    mut observe: impl FnMut(Event, [u16; 4]) -> io::Result<()>,
) -> io::Result<()> {
    if t.cancelled() {
        return Ok(());
    }
    let active = (|| {
        t.send(&mask(matrix)).map_err(|e| context("subscribe", e))?;
        observe(Event::Ready, [0; 4])?;
        let mut failures = 0;
        while !t.cancelled() {
            let read = t.read_until(Instant::now() + Duration::from_millis(100));
            if t.cancelled() {
                break;
            }
            let mut fields = [0; 3];
            let event = match read {
                Ok(Some(r)) => {
                    failures = 0;
                    if halljoy_matrix_21_event(&r, true, &mut fields) {
                        Event::Sample
                    } else if r[..2] == [1, 0x21] && r[6] == 1 {
                        Event::Invalid
                    } else {
                        Event::Idle
                    }
                }
                Ok(None) => Event::Idle,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) && failures < 2 =>
                {
                    failures += 1;
                    Event::Idle
                }
                Err(e) => return Err(context("stream read", e)),
            };
            let [row, col, raw] = fields;
            observe(event, [row, col, raw, if raw <= floor { 0 } else { raw }])?;
        }
        Ok(())
    })();
    let neutral = observe(Event::Neutral, [0; 4]);
    let mut disable = [0; 64];
    halljoy_w669_analog_control(3, win68, &mut disable);
    let release = t
        .send(&disable)
        .or_else(|_| t.send(&disable))
        .map_err(|e| context("unsubscribe", e));
    active.and(neutral).and(release)
}
fn context(stage: &str, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("W669 {stage}: {e}"))
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::ffi::c_void;
    #[repr(C)]
    struct Host {
        port: *mut c_void,
        cancelled: extern "C" fn() -> bool,
        send: extern "C" fn(*mut c_void, &Report) -> bool,
        read: extern "C" fn(*mut c_void, &mut Report, u32) -> i32,
    }
    impl Transport for Host {
        fn cancelled(&self) -> bool {
            (self.cancelled)()
        }
        fn send(&mut self, r: &Report) -> io::Result<()> {
            if (self.send)(self.port, r) {
                Ok(())
            } else {
                Err(io::ErrorKind::WriteZero.into())
            }
        }
        fn read_until(&mut self, until: Instant) -> io::Result<Option<Report>> {
            let mut report = [0; 64];
            let timeout = until
                .saturating_duration_since(Instant::now())
                .as_micros()
                .div_ceil(1000)
                .clamp(1, 100) as u32;
            match (self.read)(self.port, &mut report, timeout) {
                1 => Ok(Some(report)),
                0 => Ok(None),
                -1 => Err(io::ErrorKind::Interrupted.into()),
                _ => Err(io::ErrorKind::NotConnected.into()),
            }
        }
    }

    #[unsafe(no_mangle)]
    extern "C" fn halljoy_w669_stream_v1(
        io: &mut Host,
        map: &Matrix,
        win68: bool,
        floor: u16,
        ctx: *mut c_void,
        callback: extern "C" fn(*mut c_void, u32, &[u16; 4]) -> bool,
    ) -> bool {
        drive(io, map, win68, floor, |event, data| {
            if callback(ctx, event as u32, &data) {
                Ok(())
            } else {
                Err(io::ErrorKind::BrokenPipe.into())
            }
        })
        .is_ok()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    struct Replay {
        writes: Vec<u8>,
        reads: usize,
        fail: bool,
    }
    impl Transport for Replay {
        fn cancelled(&self) -> bool {
            false
        }
        fn send(&mut self, r: &Report) -> io::Result<()> {
            self.writes.push(r[6]);
            if self.writes.len() == 2 {
                return Err(io::ErrorKind::TimedOut.into());
            }
            Ok(())
        }
        fn read_until(&mut self, _: Instant) -> io::Result<Option<Report>> {
            self.reads += 1;
            if self.fail {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let mut r = [0; 64];
            r[..11].copy_from_slice(&[1, 33, 0, 0, 0, 5, 1, 1, 2, 9, 0]);
            Ok(Some(r))
        }
    }
    #[test]
    fn read_and_publish_failures_neutralize_and_retry_unsubscribe() {
        for fail in [true, false] {
            let mut t = Replay {
                writes: vec![],
                reads: 0,
                fail,
            };
            let mut events = vec![];
            let result = drive(&mut t, &[4; 132], true, 9, |evt, data| {
                events.push(evt);
                if evt == Event::Sample {
                    assert_eq!(data, [1, 2, 9, 0]);
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
                Ok(())
            });
            assert!(result.is_err());
            assert!(
                events.first() == Some(&Event::Ready) && events.last() == Some(&Event::Neutral)
            );
            assert_eq!(t.reads, if fail { 3 } else { 1 });
            assert_eq!(t.writes, [2, 3, 3]);
        }
    }
}
