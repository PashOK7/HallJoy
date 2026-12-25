use std::{
    io,
    sync::{
        OnceLock,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use super::{Output, Publisher, Transport, depth_frame, error};
pub use crate::vanguard_session::{PAYLOAD, USB};
use crate::{
    Depths,
    vanguard_session::{Packet, Session, Wire},
};
pub const INTERFACE: u16 = 2;

fn token() -> u32 {
    static TOKENS: OnceLock<AtomicU32> = OnceLock::new();
    TOKENS
        .get_or_init(|| {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            AtomicU32::new(now.subsec_nanos() ^ std::process::id())
        })
        .fetch_add(1, Ordering::Relaxed)
}

struct Link<'a, T>(&'a mut T);
impl<T: Transport> Wire for Link<'_, T> {
    fn exchange(&mut self, packet: Packet, calibration: bool, cleanup: bool) -> io::Result<Packet> {
        if !cleanup && self.0.cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let deadline = self.0.now() + Duration::from_millis(if cleanup { 100 } else { 250 });
        self.0.write(&packet, Output::Interrupt)?;
        let mut answer = [0; PAYLOAD];
        for _ in 0..16 {
            if self.0.now() >= deadline {
                break;
            }
            let size = if cleanup {
                self.0.read_cleanup(&mut answer, deadline)?
            } else {
                self.0.read(&mut answer, deadline)?
            };
            match size {
                None => break,
                Some(PAYLOAD) => {}
                Some(_) => return Err(broken("unexpected Vanguard HID reply length")),
            }
            if answer[0] != 0 || answer[2] != packet[2] {
                continue;
            }
            if answer[1] != 0 {
                return Err(broken("Vanguard session returned an error"));
            }
            if !calibration && answer[3] != packet[3] {
                continue;
            }
            if !calibration && answer[4] != 0 {
                return Err(broken("Vanguard command returned an error"));
            }
            return Ok(answer);
        }
        Err(error(
            io::ErrorKind::TimedOut,
            "Vanguard transaction did not return a matching reply",
        ))
    }
}
fn broken(detail: &'static str) -> io::Error {
    error(io::ErrorKind::InvalidData, detail)
}

pub fn drive(
    io: &mut impl Transport,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    if io.cancelled() {
        return Ok(());
    }
    io.discard_pending()?;
    let mut session = Session::new(Link(io));
    let mut publisher = Publisher::new(submit);
    let active = (|| {
        let profile = session.prepare(token())?;
        if let Some(name) = crate::verified_layout::corsair(USB, profile.region().into()) {
            session.io.0.stage_layout(name, &[]);
        }
        while !session.io.0.cancelled() {
            let (values, _) = session.sample(&profile)?;
            if !session.io.0.cancelled() {
                publisher.update(depth_frame(profile.keys().iter().copied().zip(values)))?;
            }
        }
        Ok(())
    })();
    let neutral = publisher.clear();
    let cleanup = session.close();
    if session.io.0.cancelled() {
        return neutral.and(cleanup);
    }
    active.and(neutral).and(cleanup)
}
