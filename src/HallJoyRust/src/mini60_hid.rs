use std::{io, time::Duration};

use crate::Depths;

use super::{Output, Transport, reply, sonix_stream};

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/mini60_factory.rs"));

pub fn name(product: u16) -> Option<&'static str> {
    Some(match product {
        0x8032 => "Aula MINI60 HE ANSI",
        0x80a1 => "Aula MINI60 HE MAX ANSI",
        0x80a2 => "Aula MINI60 HE Pro ANSI",
        _ => return None,
    })
}

pub fn pro_name(product: &str) -> bool {
    product
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .flat_map(char::to_uppercase)
        .collect::<String>()
        .contains("MINI60HEPRO")
}

fn word(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

fn write(
    io: &mut impl Transport,
    output: Output,
    command: u8,
    size: usize,
    offset: usize,
) -> io::Result<()> {
    let mut payload = [0; 64];
    payload[..5].copy_from_slice(&[0xaa, command, size as u8, offset as u8, (offset >> 8) as u8]);
    payload[6] = u8::from(command != 0x12 || offset + size == 512);
    io.write(&payload, output)
}

fn exchange(
    io: &mut impl Transport,
    output: Output,
    command: u8,
    size: usize,
    offset: usize,
) -> io::Result<Option<[u8; 64]>> {
    write(io, output, command, size, offset)?;
    reply(io, Duration::from_millis(450), |packet, received| {
        let echoed = received == 64
            && packet[..3] == [0x55, command, size as u8]
            && usize::from(word(&packet[3..5])) == offset;
        Ok(echoed.then_some(*packet))
    })
}

fn verify(packet: &[u8; 64], product: u16, named_pro: bool) -> bool {
    word(&packet[12..]) == 0x0c45
        && word(&packet[14..]) == product
        && word(&packet[20..]) == 0x0166
        && (product != 0x80a2 || named_pro || word(&packet[22..]) == 0x110c)
}

fn prove(io: &mut impl Transport, product: u16, named_pro: bool) -> io::Result<Option<Output>> {
    let mut failure = io::Error::new(
        io::ErrorKind::TimedOut,
        "MINI60 device info did not respond",
    );
    for output in [Output::Interrupt, Output::Control] {
        for _ in 0..2 {
            if io.cancelled() {
                return Ok(None);
            }
            match exchange(io, output, 0x10, 56, 0) {
                Ok(Some(packet)) if verify(&packet, product, named_pro) => return Ok(Some(output)),
                Ok(Some(_)) => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "MINI60 device info does not confirm the requested model",
                    ));
                }
                Ok(None) => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotConnected | io::ErrorKind::PermissionDenied
                    ) =>
                {
                    return Err(error);
                }
                Err(error) if error.kind() == io::ErrorKind::Unsupported => break,
                Err(error) => failure = error,
            }
        }
    }
    if io.cancelled() {
        Ok(None)
    } else {
        Err(failure)
    }
}

fn assignment(factory: u16, record: &[u8]) -> u16 {
    match record {
        _ if factory == 0 => 0,
        [0, ..] => factory,
        [2, 0, 0xaf, 0] => 0x409,
        [2, 0, key @ (4..=0xa4 | 0xe0..=0xe7), 0] => u16::from(*key),
        [2, modifier, 0, 0] if modifier.is_power_of_two() => 224 + modifier.trailing_zeros() as u16,
        _ => 0,
    }
}

fn load_map(io: &mut impl Transport, output: Output) -> io::Result<Option<[u16; 126]>> {
    let mut map = [0; 512];
    for (page, chunk) in map.chunks_mut(56).enumerate() {
        let mut answer = None;
        for _ in 0..2 {
            if io.cancelled() {
                return Ok(None);
            }
            answer = exchange(io, output, 0x12, chunk.len(), page * 56)?;
            if answer.is_some() {
                break;
            }
        }
        let Some(answer) = answer else {
            if io.cancelled() {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "MINI60 keymap incomplete",
            ));
        };
        chunk.copy_from_slice(&answer[8..8 + chunk.len()]);
    }
    Ok(Some(std::array::from_fn(|slot| {
        assignment(FACTORY[slot], &map[slot * 4..slot * 4 + 4])
    })))
}

fn sample(packet: &[u8; 64], size: usize) -> Option<(u8, f32)> {
    if size != 64 || packet[..2] != [0x55, 0xfb] || packet[3] > 1 {
        return None;
    }
    let slot = packet[2];
    if FACTORY.get(usize::from(slot)).copied().unwrap_or(0) == 0 {
        return None;
    }
    let travel = word(&packet[10..]);
    let stroke = word(&packet[12..]);
    let depth = if travel <= 1000 && (10..=50).contains(&stroke) {
        crate::halljoy_depth_ratio(travel.into(), u32::from(stroke) * 10)
    } else {
        0.0
    };
    Some((slot, depth))
}

pub fn drive(
    io: &mut impl Transport,
    product: u16,
    named_pro: bool,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let Some(output) = prove(io, product, named_pro)? else {
        return Ok(());
    };
    let Some(keys) = load_map(io, output)? else {
        return Ok(());
    };
    if io.cancelled() {
        return Ok(());
    }
    let active = write(io, output, 0x66, 0, 0).and_then(|()| {
        let expires = io.now() + Duration::from_secs(2);
        let mut confirmed = false;
        sonix_stream(io, keys, submit, |packet: &[u8; 64], size, now| {
            let travel = sample(packet, size);
            confirmed |= travel.is_some() || (size == 64 && packet[..5] == [0x55, 0x66, 0, 0, 0]);
            if !confirmed && now >= expires {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "MINI60 start was not confirmed",
                ));
            }
            Ok(travel)
        })
    });
    let other = if output == Output::Interrupt {
        Output::Control
    } else {
        Output::Interrupt
    };
    let stop = write(io, output, 0x67, 0, 0).or_else(|_| write(io, other, 0x67, 0, 0));
    active.and(stop)
}
