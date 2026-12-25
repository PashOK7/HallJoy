use std::{io, time::Duration};

use super::{Output, Publisher, Transport, depth_frame, error};
use crate::{
    Depths,
    drunkdeer::{CELLS, Depths as Matrix, Report, Status, Tracking, decode_depth},
};

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/drunkdeer_catalog.rs"));

pub const VENDOR: u16 = 0x352d;
pub const REPORT_ID: u8 = 4;
pub const REPORT_SIZE: usize = crate::drunkdeer::REPORT_SIZE;
const TIMEOUT: Duration = Duration::from_millis(100);
const INTERVAL: Duration = Duration::from_millis(1);

#[derive(Clone, Copy)]
struct Profile {
    keys: &'static [u16; CELLS],
    tracking: Tracking,
}

const COMPATIBILITY: Profile = Profile {
    keys: &A75Ansi,
    tracking: Tracking::Legacy,
};

pub fn legacy_usb(product: u16) -> bool {
    matches!(product, 0x2382 | 0x2383 | 0x2384 | 0x2386 | 0x2391)
}

pub fn candidate(product: u16) -> bool {
    legacy_usb(product) || matches!(product, 0x2387 | 0x238f | 0x2390 | 0x2394 | 0x23b3..=0x23b6)
}

fn profile(product: u16, reply: Report) -> io::Result<Profile> {
    use Tracking::{HighPrecision as High, Legacy, Wide};
    if reply[..4] == [REPORT_ID, 0xa0, 2, 0] {
        let signature = [reply[5], reply[6], reply[7]];
        let (keys, tracking) = match (product, signature) {
            (0x2390, [11, 2, 3]) | (0x23b4, [11, 16, 1]) | (0x23b5, [11, 18, 1]) => (&G65, High),
            (0x2394, [11, 3, 3]) | (0x23b3, [11, 19, 1]) | (0x23b6, [11, 21, 1]) => (&G60, High),
            (0x2387, [11, 4, 4]) => (&A75Ansi, Wide),
            (0x2387 | 0x238f, [11, 5, 4]) => (&A75MasterMap, Wide),
            (0x238f | 0x2382, [11, 2, 5]) => (&G65, Legacy),
            _ => {
                let (expected, keys, threshold) = match signature {
                    [11, 1, 1] | [11, 4, 1] => (0x2383, &A75Ansi, 35),
                    [11, 4, 3] => (0x2383, &A75Pro, 17),
                    [11, 4, 2] => (0x2383, &A75Iso, 25),
                    [11, 3, 1] => (0x2384, &G60, 0),
                    [11, 2, 1] | [15, 1, 1] => (0x2382, &G65, 0),
                    [11, 4, 5] => (0x2386, &G75Ansi, 0),
                    [11, 4, 7] => (0x2391, &G75Jis, 0),
                    [11, 4, 4] if matches!(product, 0x2383 | 0x238f) => {
                        return Ok(Profile {
                            keys: &A75Ansi,
                            tracking: Wide,
                        });
                    }
                    [11, 4, 4] => return Err(unverified()),
                    _ if legacy_usb(product) => return Ok(COMPATIBILITY),
                    _ => return Err(unverified()),
                };
                if product != expected && product != 0x238f {
                    return Err(unverified());
                }
                // Antler concatenates the two decimal fields, including multi-digit lows.
                let low = u32::from(reply[8]);
                let firmware = u32::from(reply[9]) * 10u32.pow(low.max(1).ilog10() + 1) + low;
                let tracking = if threshold != 0 && firmware >= threshold {
                    High
                } else {
                    Legacy
                };
                (keys, tracking)
            }
        };
        return Ok(Profile { keys, tracking });
    }
    if legacy_usb(product) {
        return Ok(COMPATIBILITY);
    }
    Err(unverified())
}

fn unverified() -> io::Error {
    error(io::ErrorKind::InvalidData, "unverified DrunkDeer identity")
}

fn read_matrix(io: &mut impl Transport, tracking: Tracking) -> io::Result<Option<Matrix>> {
    io.discard_pending()?;
    let mut command = [0; REPORT_SIZE - 1];
    let (selector, limit) = if matches!(tracking, Tracking::Wide) {
        (0xfd, 8)
    } else {
        (0xb6, 3)
    };
    command[..3].copy_from_slice(&[selector, 3, 1]);
    io.write(&command, Output::Interrupt)?;
    let deadline = io.now() + TIMEOUT;
    let mut reports = [[0; REPORT_SIZE]; 8];
    let mut matrix = [0.0; CELLS];
    for index in 0..limit {
        let length = io.read(&mut reports[index], deadline)?;
        if io.cancelled() {
            return Ok(None);
        }
        let Some(length) = length else {
            return Err(error(
                io::ErrorKind::TimedOut,
                "DrunkDeer matrix reply timed out",
            ));
        };
        if length != REPORT_SIZE {
            break;
        }
        match decode_depth(tracking, &reports[..=index], &mut matrix) {
            Status::Incomplete => {}
            Status::Invalid => break,
            Status::Ready => return Ok(Some(matrix)),
        }
    }
    Err(error(
        io::ErrorKind::InvalidData,
        "invalid DrunkDeer matrix reply",
    ))
}

fn poll(
    io: &mut impl Transport,
    product: u16,
    publisher: &mut Publisher<impl FnMut(&Depths) -> io::Result<()>>,
) -> io::Result<()> {
    if !candidate(product) {
        return Err(unverified());
    }
    let mut command = [0; REPORT_SIZE - 1];
    command[..2].copy_from_slice(&[0xa0, 2]);
    io.discard_pending()?;
    io.write(&command, Output::Interrupt)?;
    let deadline = io.now() + TIMEOUT;
    let mut reply = [0; REPORT_SIZE];
    let length = io.read(&mut reply, deadline)?;
    if io.cancelled() {
        return Ok(());
    }
    if length != Some(REPORT_SIZE) {
        reply.fill(0);
    }
    let profile = profile(product, reply)?;
    // A legacy compatibility read can use the A75 matrix without proving
    // an A75. Only publish the signatures used by the Windows selector.
    if reply[..4] == [REPORT_ID, 0xa0, 2, 0] {
        let preset = match &reply[5..8] {
            [11, 1, 1] | [11, 4, 1] | [11, 4, 4] if product != 0x2387 => Some("DrunkDeer A75 ANSI"),
            [11, 4, 3] => Some("DrunkDeer A75 Pro"),
            [11, 4, 2] => Some("DrunkDeer A75 ISO"),
            [11, 3, 1] => Some("DrunkDeer G60 ANSI"),
            [11, 2, 1] | [15, 1, 1] => Some("DrunkDeer G65 ANSI"),
            [11, 4, 5] => Some("DrunkDeer G75 ANSI"),
            [11, 4, 7] => Some("DrunkDeer G75 JIS"),
            _ => None,
        };
        if let Some(name) = preset {
            io.stage_layout(name, &[]);
        }
    }
    while !io.cancelled() {
        let next = io.now() + INTERVAL;
        let Some(matrix) = read_matrix(io, profile.tracking)? else {
            break;
        };
        crate::report_rates::received(crate::report_rates::Kind::MatrixScan);
        publisher.update(depth_frame(profile.keys.iter().copied().zip(matrix)))?;
        io.wait(next.saturating_sub(io.now()));
    }
    Ok(())
}

pub fn drive(
    io: &mut impl Transport,
    product: u16,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    if io.cancelled() {
        return Ok(());
    }
    let mut publisher = Publisher::new(submit);
    poll(io, product, &mut publisher).and(publisher.clear())
}
