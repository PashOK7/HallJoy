//! Read-only RY5088 Feature polling for the ATTACK SHARK catalog.
use std::{io, time::Duration};

use crate::{
    Depths,
    rongyuan::{Report, halljoy_ry_board, halljoy_ry_request, halljoy_shark_depth, wired_profile},
};

use super::{Publisher, depth_frame};

const VENDOR: u16 = 0x3151;
const IDENTIFY_DELAY: Duration = Duration::from_millis(10);

struct Model {
    board: u32,
    product: u16,
    name: &'static str,
    fn_slot: usize,
    factory: [u16; 128],
    layer: [u16; 128],
    fourth_page: bool,
}

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/shark_catalog.rs"));

pub fn candidate((vendor, product): (u16, u16)) -> bool {
    vendor == VENDOR && MODELS.iter().any(|model| model.product == product)
}

fn find_model(board: u32, product: u16) -> Option<&'static Model> {
    MODELS.iter().find(|m| {
        m.board == board
            && (m.product == product || (product == 0x5029 && matches!(board, 3650 | 3086)))
    })
}

pub trait FeatureTransport {
    fn verified_board(&mut self, _board: u32) {}
    fn stage_layout(&mut self, _preset: &'static str, _map: &[(u16, u16)]) -> bool {
        false
    }
    fn exchange(&mut self, request: Report, delay: Duration) -> io::Result<Report>;
    fn now(&self) -> Duration;
    fn cancelled(&self) -> bool;
}

fn query(
    io: &mut impl FeatureTransport,
    command: u8,
    page: usize,
    delay: Duration,
) -> io::Result<Report> {
    let mut request = [0; 65];
    let (a, b) = if command == 0xe5 { (0xfe, 1) } else { (0, 0) };
    halljoy_ry_request(command, a, b, page as u8, false, false, &mut request);
    io.exchange(request, delay)
}

fn identity(io: &mut impl FeatureTransport) -> io::Result<(u32, u16)> {
    let first = query(io, 0x8f, 0, IDENTIFY_DELAY)?;
    let second = query(io, 0x8f, 0, IDENTIFY_DELAY)?;
    let board = halljoy_ry_board(&second);
    if board != 0 && halljoy_ry_board(&first) == board {
        return Ok((board, u16::from_le_bytes([second[8], second[9]])));
    }
    Ok((0, 0))
}

fn poll_page(model: &Model, cycle: usize) -> usize {
    let fn_page = model.fn_slot / 32;
    let other = if fn_page == 1 { 2 } else { 1 };
    if model.fourth_page {
        [fn_page, 0, other, 3][cycle % 4]
    } else if cycle % 128 == 0 {
        3
    } else {
        [fn_page, 0, 0, 0, 0, fn_page, other, other][(cycle - 1) % 8]
    }
}

struct DepthState {
    raw: [[u32; 32]; 4],
    time: [Option<Duration>; 4],
    layer: [u8; 128],
}

impl DepthState {
    fn new() -> Self {
        Self {
            raw: [[0; 32]; 4],
            time: [None; 4],
            layer: [0; 128],
        }
    }

    fn frame(&mut self, model: &Model, now: Duration, delay: u64, units: u32) -> Depths {
        let budget = Duration::from_millis(150.max(delay * 20 + 100));
        let fresh = self
            .time
            .map(|sample| sample.is_some_and(|time| now.saturating_sub(time) <= budget));
        let fn_page = model.fn_slot / 32;
        let fn_down = fresh[fn_page] && self.raw[fn_page][model.fn_slot % 32] > 0;
        depth_frame(
            self.raw
                .iter()
                .flatten()
                .copied()
                .enumerate()
                .map(|(slot, value)| {
                    let raw = if fresh[fn_page] && fresh[slot / 32] {
                        value
                    } else {
                        0
                    };
                    if raw == 0 {
                        self.layer[slot] = 0;
                    } else if self.layer[slot] == 0 {
                        self.layer[slot] = if fn_down && model.layer[slot] != 0 {
                            2
                        } else {
                            1
                        };
                    }
                    let key = if self.layer[slot] == 2 {
                        model.layer[slot]
                    } else {
                        model.factory[slot]
                    };
                    (key, crate::halljoy_depth_ratio(raw * 10, units * 35))
                }),
        )
    }
}

/// Returns false when this USB device answers as a different board family.
pub fn drive(
    io: &mut impl FeatureTransport,
    (vendor, product): (u16, u16),
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<bool> {
    if !candidate((vendor, product)) {
        return Ok(false);
    }
    let mut board = None;
    for _ in 0..3 {
        if io.cancelled() {
            return Ok(true);
        }
        let (id, version) = identity(io)?;
        if id != 0 {
            if wired_profile(id, vendor.into(), product.into()).is_some() {
                return Ok(false);
            }
            board = find_model(id, product)
                .filter(|_| version != 0)
                .map(|model| (model, version));
            break;
        }
    }
    let Some((model, usb_version)) = board else {
        return Ok(false);
    };
    io.verified_board(model.board);
    if let Some(preset) = crate::verified_layout::shark(model.board) {
        io.stage_layout(preset, &[]);
    }
    let radio = (|| {
        query(io, 0x80, 0, IDENTIFY_DELAY)?;
        query(io, 0x80, 0, IDENTIFY_DELAY)
    })()
    .ok()
    .filter(|reply| reply[..2] == [0, 0x80]);
    let version = radio
        .map(|r| u16::from_le_bytes([r[2], r[3]]))
        .filter(|&value| value != 0)
        .unwrap_or(usb_version);
    let units = match version {
        0x500.. => 200,
        0x300.. => 100,
        _ => 10,
    };
    let mut publisher = Publisher::new(submit);
    let active = poll(io, model, units, &mut publisher);
    let neutral = publisher.clear();
    active.and(neutral).map(|_| true)
}

fn poll(
    io: &mut impl FeatureTransport,
    model: &Model,
    units: u32,
    publisher: &mut Publisher<impl FnMut(&Depths) -> io::Result<()>>,
) -> io::Result<()> {
    let mut state = DepthState::new();
    let mut cycle = 0;
    let mut last_page = None;
    let mut delay = 1;
    let mut invalid = 0;
    while !io.cancelled() {
        let page = poll_page(model, cycle);
        let wait = Duration::from_millis(delay);
        // Page numbers are absent in replies. Repeat the request across a page transition.
        if last_page != Some(page) {
            query(io, 0xe5, page, wait)?;
        }
        let reply = query(io, 0xe5, page, wait)?;
        last_page = Some(page);
        let mut values = [0; 32];
        if find_model(halljoy_ry_board(&reply), model.product).is_none()
            && halljoy_shark_depth(&reply, &mut values)
        {
            invalid = 0;
            state.raw[page] = values;
            state.time[page] = Some(io.now());
        } else {
            invalid += 1;
            if invalid == 3 {
                delay = match delay {
                    1 => 5,
                    5 => 10,
                    _ => {
                        return Err(io::Error::other(format!(
                            "{}: invalid depth pages",
                            model.name
                        )));
                    }
                };
                invalid = 0;
            }
        }
        publisher.update(state.frame(model, io.now(), delay, units))?;
        cycle += 1;
        if cycle % 1024 == 0 {
            last_page = None;
            if identity(io)?.0 != model.board {
                return Err(io::Error::other("Shark board identity changed"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    fn proof(board: u32) -> Report {
        let mut reply = [0; 65];
        reply[1] = 0x8f;
        reply[2..6].copy_from_slice(&board.to_le_bytes());
        reply[8..10].copy_from_slice(&0x301u16.to_le_bytes());
        reply
    }

    struct Replay {
        time: Duration,
        steps: VecDeque<(u8, u8, Report)>,
    }

    impl FeatureTransport for Replay {
        fn exchange(&mut self, request: Report, delay: Duration) -> io::Result<Report> {
            let (command, page, reply) = self.steps.pop_front().unwrap();
            assert_eq!((request[1], request[4]), (command, page));
            self.time += delay * 2;
            Ok(reply)
        }

        fn now(&self) -> Duration {
            self.time
        }

        fn cancelled(&self) -> bool {
            self.steps.is_empty()
        }
    }

    #[test]
    fn shared_pid_distinguishes_shark_and_foreign_boards() {
        let mut io = Replay {
            time: Duration::ZERO,
            steps: [(0x8f, 0, proof(111)), (0x8f, 0, proof(111))].into(),
        };
        assert!(!drive(&mut io, (VENDOR, 0x502f), |_| panic!("foreign board")).unwrap());
        assert!(io.steps.is_empty());
        assert!(find_model(3650, 0x5029).is_some());
        assert!(find_model(3650, 0x502f).is_none());
    }

    #[test]
    fn poll_discards_previous_page_then_releases_on_exit() {
        let mut depth = [0; 65];
        depth[1 + 16 * 2..3 + 16 * 2].copy_from_slice(&350u16.to_le_bytes());
        let mut io = Replay {
            time: Duration::ZERO,
            steps: [
                (0x8f, 0, proof(2308)),
                (0x8f, 0, proof(2308)),
                (0x80, 0, [0; 65]),
                (0x80, 0, [0; 65]),
                (0xe5, 3, depth),
                (0xe5, 3, [0; 65]),
                (0xe5, 2, depth),
                (0xe5, 2, [0; 65]),
                (0xe5, 0, [0; 65]),
                (0xe5, 0, depth),
            ]
            .into(),
        };
        let mut z = vec![];
        assert!(
            drive(&mut io, (VENDOR, 0x502f), |depths| {
                z.push(depths[29]);
                Ok(())
            })
            .unwrap()
        );
        assert_eq!(z, [0.0, 1.0, 0.0]);
    }

    #[test]
    fn fn_assignment_is_latched_to_the_key_onset_and_expires() {
        let model = find_model(2308, 0x502f).unwrap();
        let mut state = DepthState::new();
        state.time[0] = Some(Duration::ZERO);
        state.time[2] = Some(Duration::ZERO);
        state.raw[0][7] = 350;
        assert_eq!(state.frame(model, Duration::ZERO, 1, 100)[30], 1.0);
        state.raw[2][1] = 350;
        assert_eq!(state.frame(model, Duration::ZERO, 1, 100)[58], 0.0);
        state.raw[0][7] = 0;
        state.frame(model, Duration::ZERO, 1, 100);
        state.raw[0][7] = 350;
        assert_eq!(state.frame(model, Duration::ZERO, 1, 100)[58], 1.0);
        state.raw[2][1] = 0;
        assert_eq!(state.frame(model, Duration::ZERO, 1, 100)[58], 1.0);
        assert_eq!(
            state.frame(model, Duration::from_millis(151), 1, 100)[58],
            0.0
        );
    }
}
