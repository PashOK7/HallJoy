use std::{fmt, io};

use crate::{
    Depths, KEY_COUNT, keychron_depth::{SLOTS, Session, SessionError, Transport},
};
#[cfg(test)]
use crate::{
    BUTTON_COUNT, Configuration, DEFAULT_BUTTON_THRESHOLD, Frame, Input, MASK_CHUNKS,
    SIDE_CAPACITY, SIDE_COUNT, State, build_frame,
};

pub const K4_SLOTS: [u16; SLOTS] = include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/k4_slots.rs"));

#[cfg(test)]
pub fn pilot_bindings() -> Configuration {
    let mut sides = [[0; SIDE_CAPACITY]; SIDE_COUNT];
    for (side, hid) in sides.iter_mut().zip([4, 7, 22, 26, 80, 79, 81, 82, 20, 8]) {
        side[0] = hid; // A/D, S/W, arrows, Q/E.
    }
    let mut buttons = [[0; MASK_CHUNKS]; BUTTON_COUNT];
    buttons[0][0] = 1u64 << 44; // Space.
    buttons[1][0] = 1u64 << 40; // Enter.
    Configuration {
        sides,
        button_masks: buttons,
        snappy_joystick: 0,
        last_key_priority: 0,
        sensitivity: 0.0,
    }
}

#[derive(Debug)]
pub enum End {
    Proof(SessionError),
    Read(SessionError),
}

impl fmt::Display for End {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Proof(error) => write!(out, "passive mode proof failed ({error:?})"),
            Self::Read(error) => write!(out, "depth read ended ({error:?})"),
        }
    }
}

// One opened source owns one mapper state. Every exit from this function
// clears the output before the caller can reopen or resume the source.
#[cfg(test)]
pub fn drive(
    transport: &mut impl Transport,
    bindings: &Configuration,
    curve: impl Fn(u16, f32) -> f32,
    mut submit: impl FnMut(&Frame) -> io::Result<()>,
) -> io::Result<End> {
    let mut state = State::default();
    let mut previous = None;
    let end = drive_depths(transport, curve, |_| {}, |filtered| {
        let next = map_depths(filtered, bindings, &mut state);
        if previous.as_ref() != Some(&next) {
            submit(&next)?;
            previous = Some(next);
        }
        Ok(())
    });
    let reset = if previous.is_some_and(|frame| frame != Frame::default()) {
        submit(&Frame::default())
    } else {
        Ok(())
    };
    reset.and(end)
}

pub fn drive_depths(
    transport: &mut impl Transport,
    curve: impl Fn(u16, f32) -> f32,
    capability: impl FnOnce(Option<crate::keychron_depth::onboard::Firmware>),
    mut submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<End> {
    let mut session = Session::default();
    match session.prove_firmware(transport) {
        Ok(supported) => capability(supported),
        Err(reason) => return Ok(End::Proof(reason)),
    }
    session.pump(transport, |travel| submit(&map(travel, &curve))).map(End::Read)
}

pub fn map(travel: &[f32; SLOTS], curve: &impl Fn(u16, f32) -> f32) -> Depths {
    let mut filtered: Depths = [0.0; KEY_COUNT];
    for (&hid, &depth) in K4_SLOTS.iter().zip(travel).filter(|(hid, _)| **hid != 0) {
        filtered[usize::from(hid)] = curve(hid, depth);
    }
    filtered
}

#[cfg(test)]
pub fn map_depths(filtered: &Depths, bindings: &Configuration, state: &mut State) -> Frame {
    build_frame(
        bindings,
        &Input {
            filtered,
            action_filtered: [None; crate::ACTION_COUNT],
            button_thresholds: &[DEFAULT_BUTTON_THRESHOLD; KEY_COUNT],
            mouse: None,
        },
        state,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keychron_depth::Packet;

    struct Replay {
        frames: std::collections::VecDeque<Packet>,
        commands: Vec<u8>,
        cancel_on_empty: bool,
        passive: bool,
    }

    impl Transport for Replay {
        fn now_ms(&self) -> u64 {
            0
        }
        fn cancelled(&self) -> bool {
            self.cancel_on_empty && self.frames.is_empty()
        }
        fn flush_read_queue(&mut self) -> bool {
            true
        }
        fn exchange(&mut self, request: &Packet) -> Option<Packet> {
            self.commands.push(request[1]);
            match request[1] {
                0x70 => {
                    let mut status = [0; 32];
                    status[..4].copy_from_slice(&[0xa9, 0x70, 0, 0]);
                    status[8..12].copy_from_slice(b"HJO1");
                    status[16] = u8::from(!self.passive);
                    Some(status)
                }
                0x7e => self.read(),
                _ => panic!("unexpected command"),
            }
        }
        fn read(&mut self) -> Option<Packet> {
            self.frames.pop_front()
        }
    }

    fn report(samples: &[(u8, u16)]) -> Packet {
        let mut page = [0; 32];
        page[..5].copy_from_slice(&[0xa9, 0x7e, 1, 3, 1]);
        page[13] = samples.len() as u8;
        for (index, (slot, depth)) in samples.iter().enumerate() {
            let index = 14 + index * 3;
            page[index] = *slot;
            page[index + 1..index + 3].copy_from_slice(&depth.to_le_bytes());
        }
        let crc = page[..30].iter().fold(0xffffu16, |crc, &byte| {
            (0..8).fold(crc ^ u16::from(byte) << 8, |crc, _| {
                crc << 1 ^ if crc & 0x8000 == 0 { 0 } else { 0x1021 }
            })
        });
        page[30..].copy_from_slice(&crc.to_le_bytes());
        page
    }

    fn replay(frames: impl IntoIterator<Item = Packet>) -> Replay {
        Replay {
            frames: frames.into_iter().collect(),
            commands: Vec::new(),
            cancel_on_empty: false,
            passive: true,
        }
    }

    #[test]
    fn keeps_press_and_release_independent_and_maps_the_actual_depth() {
        assert_eq!(K4_SLOTS.iter().filter(|&&key| key != 0).count(), 100);
        let mut input = replay([
            report(&[(40, 32768), (60, 65535), (101, 65535)]),
            report(&[(60, 65535), (101, 65535)]),
            report(&[]),
        ]);
        let mut frames = Vec::new();
        let end = drive(
            &mut input,
            &pilot_bindings(),
            |_, depth| depth,
            |frame| {
                frames.push((frame.axes, frame.buttons));
                Ok(())
            },
        )
        .unwrap();
        assert!(matches!(end, End::Read(SessionError::Exchange)));
        assert_eq!(input.commands, [0x70, 0x7e, 0x7e, 0x7e, 0x7e]);
        assert_eq!(
            frames,
            [
                ([32767, 16384, 0, 0], 1),
                ([32767, 0, 0, 0], 1),
                ([0; 4], 0),
            ]
        );
    }

    #[test]
    fn neutralizes_inverted_bindings_when_the_source_disappears_or_pauses() {
        for pause in [false, true] {
            let mut input = replay([report(&[]), report(&[(40, 65535)])]);
            input.cancel_on_empty = pause;
            let mut frames = Vec::new();
            let end = drive(
                &mut input,
                &pilot_bindings(),
                |key, depth| {
                    if key == 26 { 1.0 - depth } else { depth }
                },
                |frame| {
                    frames.push(frame.axes);
                    Ok(())
                },
            )
            .unwrap();
            let expected = if pause {
                SessionError::Cancelled
            } else {
                SessionError::Exchange
            };
            assert!(matches!(end, End::Read(error) if error == expected));
            assert_eq!(frames, [[0, 32767, 0, 0], [0; 4]]);
        }
    }

    #[test]
    fn refuses_onboard_and_propagates_output_failure() {
        let mut input = replay([report(&[(60, 65535)])]);
        input.passive = false;
        let end = drive(
            &mut input,
            &pilot_bindings(),
            |_, x| x,
            |_| panic!("unexpected output"),
        );
        assert!(matches!(end.unwrap(), End::Proof(SessionError::Status)));
        assert_eq!(input.commands, [0x70]);
        input.passive = true;
        let error = drive(
            &mut input,
            &pilot_bindings(),
            |_, x| x,
            |_| Err(io::ErrorKind::BrokenPipe.into()),
        );
        assert_eq!(error.unwrap_err().kind(), io::ErrorKind::BrokenPipe);
    }
}
