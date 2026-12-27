//! Read-only USB FAR and legacy travel sessions for Keychron and Lemokey.

use std::{
    io, thread,
    time::{Duration, Instant},
};

use crate::{
    Depths, KEY_COUNT,
    keychron::{Matrix, StockTravel},
    keychron_depth::Transport,
};

#[path="qualification/keychron.rs"]
pub(crate) mod fixture;
pub const COLLECTION: u32 = 0xff60_0061;
use crate::keychron_round::{self as round, MAX_SLOTS};
#[cfg(test)]
use crate::keychron::{self, Packet};

#[derive(Clone, Copy)]
pub struct Model {
    id: (u16, u16),
    rows: u8,
    columns: u8,
    far_only: bool,
    hids: &'static [u16],
    layout: &'static str,
}

impl Model {
    pub fn matrix(self) -> &'static [u16] {
        self.hids
    }

    pub fn layout(self) -> &'static str {
        self.layout
    }
}

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/keychron_catalog.rs"));

pub fn model(id: (u16, u16)) -> Option<Model> {
    let index = MODELS.binary_search_by_key(&id, |model| model.id).ok()?;
    Some(MODELS[index])
}

fn legacy(
    transport: &mut impl Transport,
    model: Model,
    matrix: Matrix,
    group: usize,
    stock: StockTravel,
    depths: &mut [f32],
    active: &mut [u8; MAX_SLOTS],
) -> bool {
    let mut digital = [false; KEY_COUNT];
    transport.digital_keys(&mut digital);
    let mut down = [0; MAX_SLOTS];
    for (&hid, slot) in model.hids.iter().zip(&mut down) {
        *slot = u8::from(digital.get(usize::from(hid)).copied().unwrap_or(false));
    }
    round::legacy(transport, model.hids, &down, matrix, group, stock, depths, active)
}

pub fn drive(
    transport: &mut impl Transport,
    model: Model,
    publish: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    drive_observed(transport, model, |_| {}, publish)
}

/// The USB identifier alone does not distinguish custom FAR from stock travel.
/// Announce the route only after the first complete, validated round.
pub fn drive_observed(
    transport: &mut impl Transport,
    model: Model,
    mut on_stock: impl FnMut(bool),
    publish: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    drive_measured(transport, model, |stock, _| on_stock(stock), publish)
}

/// Report the actual decoder saturation point, including negotiated wide travel.
pub fn drive_measured(
    transport: &mut impl Transport,
    model: Model,
    mut on_format: impl FnMut(bool, u16),
    mut publish: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let matrix =
        Matrix::new(model.rows, model.columns).expect("non-empty Keychron catalog geometry");
    let stock = round::open(transport, model.id, model.far_only);
    if transport.cancelled() { return Ok(()); }
    let stock = stock.map_err(|reason| match reason {
        None => io::Error::new(io::ErrorKind::TimedOut, "Keychron version query: no matching reply"),
        Some(0) => io::Error::new(io::ErrorKind::InvalidData,
            "Keychron firmware does not expose the required travel protocol"),
        Some(_) => io::Error::new(io::ErrorKind::InvalidData,
            "Keychron stock travel: unsupported packet version or missing depth scale"),
    })?;
    let mut active = [0; MAX_SLOTS];
    let mut depths = [0.0; MAX_SLOTS];
    let depths = &mut depths[..matrix.slots()];
    let mut group = 0;
    let mut published = false;
    let mut output = [0.0; KEY_COUNT];
    let mut previous = output;
    let result = (|| {
        while !transport.cancelled() {
            let started = Instant::now();
            let received = match stock {
                None => round::far(transport, matrix, depths),
                Some(stock) => legacy(transport, model, matrix, group, stock, depths, &mut active),
            };
            if transport.cancelled() {
                break;
            }
            if !received {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Keychron travel query: incomplete round",
                ));
            }
            group = (group + 1) % model.hids.len().div_ceil(4);
            output.fill(0.0);
            for (&key, &value) in model.hids.iter().zip(depths.iter()) {
                if key != 0 {
                    let slot = &mut output[usize::from(key)];
                    *slot = f32::max(*slot, value);
                }
            }
            if !published || output != previous {
                if !published {
                    let full = stock.map(|s| s.maximum).filter(|&v| v != 0)
                        .unwrap_or(crate::keychron::BYTE_FULL);
                    on_format(stock.is_some(), full);
                }
                published = true;
                publish(&output)?;
                previous = output;
            }
            thread::sleep(Duration::from_millis(1).saturating_sub(started.elapsed()));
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
    use std::collections::VecDeque;

    struct Wire {
        queue: VecDeque<Packet>,
        frames: Vec<Vec<Packet>>,
        requests: Vec<Packet>,
        far: bool,
        complete: bool,
        stopped: bool,
        key_down: Option<u16>,
    }

    impl Transport for Wire {
        fn now_ms(&self) -> u64 {
            0
        }
        fn cancelled(&self) -> bool {
            self.stopped
        }
        fn digital_keys(&mut self, down: &mut [bool; KEY_COUNT]) {
            if let Some(hid) = self.key_down {
                down[usize::from(hid)] = true;
            }
        }
        fn flush_read_queue(&mut self) -> bool {
            self.queue.clear();
            true
        }
        fn exchange(&mut self, request: &Packet) -> Option<Packet> {
            self.requests.push(*request);
            let mut answer = *request;
            match request[1] {
                1 => {
                    answer[2] = 4;
                    answer[31] = if self.far { 0x45 } else { 0 };
                    Some(answer)
                }
                0x31 => {
                    if self.frames.is_empty() {
                        self.stopped = self.complete;
                        return None;
                    }
                    self.queue.extend(self.frames.remove(0));
                    self.read()
                }
                0x30 => {
                    // Finish the second group so its held-key release is submitted.
                    if self.requests.len() == 16 {
                        self.stopped = true;
                        return None;
                    }
                    answer[6] = if request[3] == 0 && self.requests.len() == 2 {
                        235
                    } else {
                        0
                    };
                    Some(answer)
                }
                _ => panic!("unexpected request"),
            }
        }
        fn read(&mut self) -> Option<Packet> {
            self.queue.pop_front()
        }
    }

    fn wire(far: bool) -> Wire {
        Wire {
            queue: VecDeque::new(),
            frames: Vec::new(),
            requests: Vec::new(),
            far,
            complete: true,
            stopped: false,
            key_down: None,
        }
    }

    #[test]
    fn every_windows_model_has_a_keychron_matrix() {
        assert_eq!(MODELS.len(), 41);
        for expected in MODELS {
            let model = model(expected.id).unwrap();
            assert_eq!(
                model.hids.len(),
                usize::from(model.rows) * usize::from(model.columns)
            );
            assert!(model.hids.contains(&4) && model.hids.contains(&7));
        }
        assert!(model((0x3434, 0xffff)).is_none());
    }

    #[test]
    fn far_reports_multikey_release_without_publishing_a_partial_frame() {
        let model = model((0x3434, 0x0e41)).unwrap();
        let matrix = Matrix::new(model.rows, model.columns).unwrap();
        let sample = |a: u8, d: u8| {
            let mut pages = vec![keychron::far_request(); matrix.far_pages()];
            for (slot, &key) in model.hids.iter().enumerate() {
                pages[slot / 30][2 + slot % 30] = match key {
                    4 => a,
                    7 => d,
                    _ => 0,
                };
            }
            pages
        };
        let mut wire = wire(true);
        wire.frames = vec![sample(235, 0), sample(0, 235), sample(0, 0)[..1].to_vec()];
        let mut frames = vec![];
        let mut proof = Vec::new();
        let err = drive_measured(&mut wire, model, |stock, full| proof.push((stock, full)), |d| {
            frames.push((d[4], d[7]));
            Ok(())
        })
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert_eq!(proof, [(false, 235)]);
        assert_eq!(frames, [(1.0, 0.0), (0.0, 1.0), (0.0, 0.0)]);
    }

    #[test]
    fn legacy_prioritizes_digital_keys_outside_the_sweep_group() {
        let model = model((0x3434, 0x0e40)).unwrap();
        let matrix = Matrix::new(model.rows, model.columns).unwrap();
        let slot = model.hids.iter().position(|&hid| hid == 4).unwrap();
        assert!(slot >= 4);
        let mut transport = wire(false);
        transport.key_down = Some(4);
        let mut depths = vec![0.0; matrix.slots()];
        let mut active = [0; MAX_SLOTS];
        let version = transport.exchange(&keychron::version_request()).unwrap();
        let stock = StockTravel::open(model.id, &version, |_| None).unwrap();
        assert!(legacy(&mut transport, model, matrix, 0, stock, &mut depths, &mut active));
        assert!(transport.requests.contains(&matrix.legacy_request(slot).unwrap()));
    }

    #[test]
    fn legacy_tracks_releases_and_is_refused_for_far_only_models() {
        let mut legacy = wire(false);
        let mut frames = vec![];
        let mut proof = Vec::new();
        drive_observed(&mut legacy, model((0x3434, 0x0e40)).unwrap(), |stock| proof.push(stock), |d| {
            frames.push(d[0x29]);
            Ok(())
        })
        .unwrap();
        assert_eq!(proof, [true]);
        assert_eq!(frames, [1.0, 0.0, 0.0]);
        let mut wrong = wire(false);
        let err = drive(&mut wrong, model((0x3434, 0x0e41)).unwrap(), |_| {
            panic!("legacy is unproved here")
        })
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert_eq!(wrong.requests, [keychron::version_request()]);
    }
}
