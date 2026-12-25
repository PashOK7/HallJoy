use std::{io, time::Duration};

use super::{Output, Publisher, Transport, depth_frame, error};
use crate::{Depths, k70_session};
use k70_session::SNAPSHOT;
pub use k70_session::USB;
pub const INTERFACE: u16 = 1;
// Win32 includes a synthetic zero report ID. hidraw reads only the 256 payload bytes.
pub const PAYLOAD: usize = 256;

fn exchange(
    io: &mut impl Transport,
    property: u8,
    subcommand: u8,
) -> io::Result<Option<[u8; PAYLOAD + 1]>> {
    if io.cancelled() {
        return Ok(None);
    }
    let mut request = [0; PAYLOAD];
    request[..3].copy_from_slice(&[0x08, 0x02, property]);
    request[4] = subcommand;
    let wait = if property == SNAPSHOT { 100 } else { 250 };
    let deadline = io.now() + Duration::from_millis(wait);
    io.write(&request, Output::Interrupt)?;
    let mut response = [0; PAYLOAD + 1];
    let size = io.read(&mut response[1..], deadline)?;
    if io.cancelled() {
        return Ok(None);
    }
    match size {
        None => Err(error(
            io::ErrorKind::TimedOut,
            "K70 property reply timed out",
        )),
        Some(PAYLOAD) if response[..4] == [0, 0, 2, 0] => {
            if property == 0x41 {
                let region = u32::from_le_bytes(response[4..8].try_into().unwrap());
                if let Some(name) = crate::verified_layout::corsair(USB, region) {
                    io.stage_layout(name, &[]);
                }
            }
            Ok(Some(response))
        }
        Some(_) => Err(error(
            io::ErrorKind::InvalidData,
            "invalid K70 property reply",
        )),
    }
}

pub fn drive(
    io: &mut impl Transport,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let mut publisher = Publisher::new(submit);
    io.discard_pending()?;
    k70_session::run(
        |id, sub| exchange(io, id, sub),
        |_, _, _| {},
        |_, keys, _, depths| {
            publisher.update(depth_frame(
                keys.iter()
                    .copied()
                    .zip(depths.iter().copied())
                    .filter(|&(key, _)| key != 0),
            ))
        },
    )
    .and(publisher.clear())
}
