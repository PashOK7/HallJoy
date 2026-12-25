use std::{io, time::Duration};

use super::mhub::{checksum, request};
use super::{Output, Publisher, Transport, depth_frame, error};
use crate::{
    Depths,
    mchose::{halljoy_mhub_fields, halljoy_mhub_hid},
};

pub const USB: (u16, u16) = (0x19f5, 0xfb28);
pub(super) const KEYS: [u16; 29] = include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/mhub_fury_m30_keys.rs"));
type Packet = [u8; 64];

struct Session<'a, T> {
    io: &'a mut T,
    limits: [u16; 29],
    pending: [Option<u16>; 29],
    changed: bool,
}

impl<T: Transport> Session<'_, T> {
    fn sample(&mut self, packet: &Packet) {
        if packet[0] == 0xa2 || (packet[0] == 0xa1 && packet[2] != 0) {
            self.changed = true;
        }
        if packet[0] == 0xa0 {
            let code = halljoy_mhub_hid(packet[1], packet[2], packet[3], true);
            if let Some(slot) = KEYS.iter().position(|&hid| hid == code) {
                let mut fields = [0; 2];
                halljoy_mhub_fields(packet, &mut fields);
                if fields[0] <= 375 {
                    self.pending[slot] = Some(fields[0]);
                }
            }
        }
    }

    fn exchange(&mut self, query: Packet, cleanup: bool) -> io::Result<Packet> {
        if !cleanup && self.io.cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.io.write(&query, Output::Interrupt)?;
        let deadline = self.io.now() + Duration::from_millis(650);
        let mut reply = [0; 64];
        while self.io.now() < deadline {
            let received = if cleanup {
                self.io.read_cleanup(&mut reply, deadline)?
            } else {
                self.io.read(&mut reply, deadline)?
            };
            let Some(size) = received else { break };
            if size != 64 {
                continue;
            }
            let length = if query[1] == 3 { 22 } else { query[4] };
            if reply[..3] == [0xaa, query[1], 0]
                && reply[4] == length
                && reply[5..8] == query[5..8]
                && reply[3] == checksum(&reply)
            {
                return Ok(reply);
            }
            if !cleanup {
                self.sample(&reply);
            }
        }
        Err(error(
            io::ErrorKind::TimedOut,
            "FuryCube M30HE control reply timed out",
        ))
    }

    fn settings(&mut self, cleanup: bool) -> io::Result<[u8; 256]> {
        let mut settings = [0; 256];
        for (page, bytes) in settings.chunks_mut(56).enumerate() {
            let reply =
                self.exchange(request(5, (page * 56) as u32, bytes.len() as u8), cleanup)?;
            bytes.copy_from_slice(&reply[8..8 + bytes.len()]);
        }
        if settings[2..4] != [0xaa, 0xbb] {
            return Err(error(
                io::ErrorKind::InvalidData,
                "FuryCube M30HE settings rejected",
            ));
        }
        Ok(settings)
    }

    fn flag(&mut self, mut before: [u8; 256], next: u8, cleanup: bool) -> io::Result<()> {
        let mut write = request(6, 7, 1);
        write[8] = next;
        write[3] = checksum(&write);
        let _acknowledgement = self.exchange(write, cleanup);
        before[7] = next;
        if self.settings(cleanup)? == before {
            Ok(())
        } else {
            Err(error(
                io::ErrorKind::InvalidData,
                "FuryCube M30HE flag readback did not match",
            ))
        }
    }

    fn publish(
        &self,
        publisher: &mut Publisher<impl FnMut(&Depths) -> io::Result<()>>,
    ) -> io::Result<()> {
        if self.pending.iter().any(Option::is_some) {
            publisher.update(depth_frame(KEYS.into_iter().zip(
                self.pending.iter().zip(self.limits).map(|(&raw, max)| {
                    crate::halljoy_depth_ratio(raw.unwrap_or(0).into(), max.into())
                }),
            )))
        } else {
            Ok(())
        }
    }
}

pub fn drive(
    io: &mut impl Transport,
    activation:&mut super::mhub::Activation,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let mut session = Session {
        io,
        limits: [375; 29],
        changed: false,
        pending: [None; 29],
    };
    let info = session.exchange(request(3, 0, 0), false)?;
    if info[8..10] != [0x11, 0x01] || !info[10..].starts_with(b"Nov 24 2025,11:42:21") {
        return Err(error(
            io::ErrorKind::InvalidData,
            "FuryCube M30HE firmware does not match stock 1.11",
        ));
    }
    let before = session.exchange(request(4, 0, 4), false)?;
    let settings = session.settings(false)?;
    let after = session.exchange(request(4, 0, 4), false)?;
    if before[8] != 0 || after[8] != 0 || session.changed {
        return Err(error(
            io::ErrorKind::InvalidData,
            "FuryCube M30HE requires a stable first profile",
        ));
    }
    if let Some(original)=activation.recovery(&settings)? {
        if settings[7]!=original {
            let check=session.settings(false)?;
            if check!=settings || session.changed {
                return Err(error(io::ErrorKind::InvalidData,"FuryCube M30HE settings changed before recovery"));
            }
            session.flag(settings,original,true)?;
        }
        activation.restored();
        return Err(error(io::ErrorKind::InvalidData,"FuryCube M30HE restored the previous activation. Resume to try again."));
    }
    let original = settings[7];
    let mut owned = false;
    let mut publisher = Publisher::new(submit);
    let active = (|| {
        if original & 8 == 0 && !session.io.cancelled() {
            if settings[0] & 1 != 0 {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "FuryCube M30HE reset flag prohibits activation",
                ));
            }
            activation.reserve(Some(original))?;
            owned = true;
            session.flag(settings, original | 8, false)?;
            if session.exchange(request(4, 0, 4), false)?[8] != 0 {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "FuryCube M30HE profile changed during activation",
                ));
            }
        }
        for start in (0..KEYS.len()).step_by(7) {
            let count = (KEYS.len() - start).min(7);
            let Ok(reply) =
                session.exchange(request(0xa0, (start * 8) as u32, (count * 8) as u8), false)
            else {
                break;
            };
            for slot in 0..count {
                session.limits[start + slot] = match reply[8 + 8 * slot] & 31 {
                    1 => 341,
                    2 => 351,
                    _ => 375,
                };
            }
        }
        if session.changed {
            return Err(io::ErrorKind::InvalidData.into());
        }
        session.publish(&mut publisher)?;
        let mut packet = [0; 64];
        while !session.io.cancelled() {
            if session
                .io
                .read(&mut packet, session.io.now() + Duration::from_millis(100))?
                != Some(64)
            {
                continue;
            }
            session.sample(&packet);
            if session.changed || matches!(packet[0], 0xaa | 0xab) {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "FuryCube M30HE configuration changed",
                ));
            }
            session.publish(&mut publisher)?;
        }
        Ok(())
    })();
    let neutral = publisher.clear();
    let restore = if owned {
        session.settings(true).and_then(|current| {
            if current[7] == original {
                return Ok(());
            }
            if current[7] != original | 8 || current[0] & 1 != 0 {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "FuryCube M30HE saved settings changed before restoration",
                ));
            }
            session.flag(current, original, true)
        })
    } else {
        Ok(())
    };
    if owned && restore.is_ok(){activation.restored();}
    if session.io.cancelled() {
        restore.and(neutral)
    } else {
        restore.and(neutral).and(active)
    }
}
