#[cfg(feature = "portable-hid-catalog")]
use std::{io, time::Duration};

#[cfg(feature = "portable-hid-catalog")]
use crate::vendor_hid::{Output, Publisher, Transport, reply};
#[cfg(feature = "portable-hid-catalog")]
use crate::{Depths, KEY_COUNT};

pub const USB: (u16, u16) = (0x369b, 0x00b0);
pub const PRODUCT: &str = "EPOMAKER Magcore 87";
pub const COLLECTION: u32 = 0xff60_0061;
pub const PAYLOAD_BYTES: usize = 32;
#[cfg(feature = "portable-hid-catalog")]
const WAIT_REPLY: Duration = Duration::from_millis(32);

#[derive(Clone, Copy)]
struct Channel {
    row: u8,
    column: u8,
    hid: u16,
}

// The wired key IDs agree across the stock desktop and WebHID configurators.
const CHANNELS: [Channel; 88] = [
    Channel { row: 2, column: 8, hid: 0x029 },
    Channel { row: 2, column: 9, hid: 0x03a },
    Channel { row: 2, column: 10, hid: 0x03b },
    Channel { row: 3, column: 1, hid: 0x03c },
    Channel { row: 3, column: 9, hid: 0x03d },
    Channel { row: 3, column: 10, hid: 0x03e },
    Channel { row: 4, column: 1, hid: 0x03f },
    Channel { row: 4, column: 9, hid: 0x040 },
    Channel { row: 5, column: 8, hid: 0x041 },
    Channel { row: 5, column: 1, hid: 0x042 },
    Channel { row: 5, column: 10, hid: 0x043 },
    Channel { row: 1, column: 9, hid: 0x044 },
    Channel { row: 1, column: 0, hid: 0x045 },
    Channel { row: 1, column: 5, hid: 0x07f },
    Channel { row: 1, column: 6, hid: 0x046 },
    Channel { row: 1, column: 1, hid: 0x047 },
    Channel { row: 0, column: 2, hid: 0x048 },
    Channel { row: 2, column: 7, hid: 0x035 },
    Channel { row: 2, column: 0, hid: 0x01e },
    Channel { row: 2, column: 1, hid: 0x01f },
    Channel { row: 2, column: 3, hid: 0x020 },
    Channel { row: 3, column: 0, hid: 0x021 },
    Channel { row: 3, column: 8, hid: 0x022 },
    Channel { row: 3, column: 3, hid: 0x023 },
    Channel { row: 4, column: 8, hid: 0x024 },
    Channel { row: 4, column: 10, hid: 0x025 },
    Channel { row: 4, column: 11, hid: 0x026 },
    Channel { row: 5, column: 0, hid: 0x027 },
    Channel { row: 5, column: 2, hid: 0x02d },
    Channel { row: 5, column: 3, hid: 0x02e },
    Channel { row: 1, column: 8, hid: 0x02a },
    Channel { row: 0, column: 7, hid: 0x049 },
    Channel { row: 0, column: 8, hid: 0x04a },
    Channel { row: 0, column: 9, hid: 0x04b },
    Channel { row: 2, column: 6, hid: 0x02b },
    Channel { row: 2, column: 15, hid: 0x014 },
    Channel { row: 2, column: 2, hid: 0x01a },
    Channel { row: 3, column: 7, hid: 0x008 },
    Channel { row: 3, column: 15, hid: 0x015 },
    Channel { row: 3, column: 2, hid: 0x017 },
    Channel { row: 4, column: 0, hid: 0x01c },
    Channel { row: 4, column: 2, hid: 0x018 },
    Channel { row: 4, column: 3, hid: 0x00c },
    Channel { row: 4, column: 4, hid: 0x012 },
    Channel { row: 5, column: 9, hid: 0x013 },
    Channel { row: 5, column: 11, hid: 0x02f },
    Channel { row: 5, column: 4, hid: 0x030 },
    Channel { row: 1, column: 3, hid: 0x031 },
    Channel { row: 0, column: 0, hid: 0x04c },
    Channel { row: 0, column: 1, hid: 0x04d },
    Channel { row: 0, column: 3, hid: 0x04e },
    Channel { row: 2, column: 13, hid: 0x039 },
    Channel { row: 2, column: 14, hid: 0x004 },
    Channel { row: 2, column: 11, hid: 0x016 },
    Channel { row: 3, column: 6, hid: 0x007 },
    Channel { row: 3, column: 14, hid: 0x009 },
    Channel { row: 3, column: 11, hid: 0x00a },
    Channel { row: 4, column: 14, hid: 0x00b },
    Channel { row: 4, column: 5, hid: 0x00d },
    Channel { row: 4, column: 12, hid: 0x00e },
    Channel { row: 5, column: 14, hid: 0x00f },
    Channel { row: 5, column: 12, hid: 0x033 },
    Channel { row: 5, column: 5, hid: 0x034 },
    Channel { row: 1, column: 7, hid: 0x028 },
    Channel { row: 2, column: 5, hid: 0x0e1 },
    Channel { row: 3, column: 12, hid: 0x01d },
    Channel { row: 3, column: 5, hid: 0x01b },
    Channel { row: 3, column: 13, hid: 0x006 },
    Channel { row: 4, column: 15, hid: 0x019 },
    Channel { row: 4, column: 6, hid: 0x005 },
    Channel { row: 4, column: 13, hid: 0x011 },
    Channel { row: 5, column: 15, hid: 0x010 },
    Channel { row: 5, column: 7, hid: 0x036 },
    Channel { row: 5, column: 13, hid: 0x037 },
    Channel { row: 1, column: 4, hid: 0x038 },
    Channel { row: 1, column: 2, hid: 0x0e5 },
    Channel { row: 0, column: 10, hid: 0x052 },
    Channel { row: 2, column: 12, hid: 0x0e0 },
    Channel { row: 2, column: 4, hid: 0x0e3 },
    Channel { row: 3, column: 4, hid: 0x0e2 },
    Channel { row: 4, column: 7, hid: 0x02c },
    Channel { row: 5, column: 6, hid: 0x0e6 },
    Channel { row: 0, column: 13, hid: 0x409 },
    Channel { row: 0, column: 6, hid: 0x065 },
    Channel { row: 0, column: 12, hid: 0x0e4 },
    Channel { row: 0, column: 5, hid: 0x050 },
    Channel { row: 0, column: 11, hid: 0x051 },
    Channel { row: 0, column: 4, hid: 0x04f },
];

fn request(channel: Channel) -> [u8; PAYLOAD_BYTES] {
    let mut packet = [0; PAYLOAD_BYTES];
    // The firmware clears byte five after reading depth. A guarded or echo-only
    // path leaves the marker in place, including when all keys are released.
    packet[..6].copy_from_slice(&[0xf4, 3, 0, channel.row, channel.column, 0xff]);
    packet
}

fn decode(channel: Channel, packet: &[u8]) -> Option<u8> {
    (packet.len() == PAYLOAD_BYTES
        && packet[..6] == [0xf4, 3, 0, channel.row, channel.column, 0])
        .then(|| packet[6])
}

#[cfg(feature = "portable-hid-catalog")]
fn poll(io: &mut impl Transport, channel: Channel) -> io::Result<Option<u8>> {
    io.write(&request(channel), Output::Interrupt)?;
    reply(io, WAIT_REPLY, |packet: &[u8; PAYLOAD_BYTES], size| {
        Ok(decode(channel, &packet[..size]))
    })
}

#[cfg(feature = "portable-hid-catalog")]
pub fn drive(
    io: &mut impl Transport,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    io.require_idle()?;
    io.discard_pending()?;
    let mut depths = [0.0; KEY_COUNT];
    let mut publisher = Publisher::new(submit);
    let result = (|| {
        let mut complete = false;
        while !io.cancelled() {
            for channel in CHANNELS {
                if io.cancelled() {
                    return Ok(());
                }
                let Some(raw) = poll(io, channel)? else {
                    if io.cancelled() {
                        return Ok(());
                    }
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "Magcore 87 addressed depth reply missing"));
                };
                depths[usize::from(channel.hid)] = f32::from(raw) / 255.0;
                if complete {
                    publisher.update(depths)?;
                }
            }
            crate::report_rates::received(crate::report_rates::Kind::MatrixScan);
            publisher.update(depths)?;
            complete = true;
        }
        Ok(())
    })();
    result.and(publisher.clear())
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_magcore87_key_v1(slot: usize) -> u16 {
    CHANNELS.get(slot).map_or(0, |channel| channel.hid)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_magcore87_request_v1(slot: usize, report: &mut [u8; 33]) -> bool {
    let Some(&channel) = CHANNELS.get(slot) else { return false };
    report[0] = 0;
    report[1..].copy_from_slice(&request(channel));
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_magcore87_sample_v1(
    slot: usize,
    report: &[u8; 33],
    size: usize,
    depth: &mut f32,
) -> bool {
    let Some(&channel) = CHANNELS.get(slot) else { return false };
    if size != report.len() || report[0] != 0 {
        return false;
    }
    let Some(value) = decode(channel, &report[1..]) else { return false };
    *depth = f32::from(value) / 255.0;
    true
}
