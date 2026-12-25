//! RY5088 admission, old/new depth units, stale pages and one-key releases.
//! Keep expected USB identities independent of the compiled driver inventory.
use super::ensure;
use crate::{
    rongyuan::Report,
    vendor_hid::shark::{self, FeatureTransport},
};
use std::{io, time::Duration};

struct Wire {
    board: u32,
    version: u16,
    verified: Option<u32>,
    preset: Option<&'static str>,
    last_page: Option<u8>,
    steps: u32,
    samples: u32,
    time: Duration,
}
impl FeatureTransport for Wire {
    fn verified_board(&mut self, board: u32) {
        self.verified = Some(board);
    }
    fn stage_layout(&mut self, layout: &'static str, _: &[(u16, u16)]) -> bool {
        self.preset = Some(layout);
        true
    }
    fn now(&self) -> Duration {
        self.time
    }
    fn cancelled(&self) -> bool {
        self.samples >= 3
    }
    fn exchange(&mut self, r: Report, delay: Duration) -> io::Result<Report> {
        self.steps += 1;
        self.time += delay * 2;
        ensure(self.steps < 100, "Shark replay command bound")?;
        let mut reply = [0; 65];
        match r[1] {
            0x8f => {
                reply[1] = 0x8f;
                reply[2..6].copy_from_slice(&self.board.to_le_bytes());
                reply[8..10].copy_from_slice(&0x301u16.to_le_bytes());
            }
            0x80 => {
                reply[1] = 0x80;
                reply[2..4].copy_from_slice(&self.version.to_le_bytes());
            }
            0xe5 => {
                ensure(r[2..4] == [0xfe, 1] && r[4] < 4, "Shark page query")?;
                if self.last_page.replace(r[4]) != Some(r[4]) {
                    // The preceding page is still in the transport. If
                    // consumed, it would publish several unrelated keys.
                    for word in reply[1..].chunks_exact_mut(2) {
                        word.copy_from_slice(&5_u16.to_le_bytes());
                    }
                } else if r[4] == 0 {
                    let full = match self.version {
                        0x500.. => 700u16,
                        0x100..=0x2ff => 35,
                        _ => 350,
                    };
                    for (slot, value) in [
                        (9, if self.samples == 0 { full / 2 } else { 0 }),
                        (21, if self.samples < 2 { full } else { 0 }),
                    ] {
                        reply[1 + slot * 2..3 + slot * 2].copy_from_slice(&value.to_le_bytes());
                    }
                    self.samples += 1;
                }
            }
            _ => return Err(io::Error::other("unexpected Shark command")),
        }
        Ok(reply)
    }
}

fn one(product: u16, board: u32, version: u16, valid: bool) -> io::Result<()> {
    let mut wire = Wire {
        board,
        version,
        verified: None,
        preset: None,
        last_page: None,
        steps: 0,
        samples: 0,
        time: Duration::ZERO,
    };
    let mut frames = Vec::new();
    let recognized = shark::drive(&mut wire, (0x3151, product), |d| {
        ensure(
            d.iter()
                .enumerate()
                .all(|(i, &v)| matches!(i, 4 | 7) || v == 0.),
            "Shark stale page",
        )?;
        let frame = [d[4], d[7]];
        if frames.last() != Some(&frame) {
            frames.push(frame);
        }
        Ok(())
    })?;
    if !valid {
        return ensure(
            !recognized
                && frames.is_empty()
                && wire.steps == 2
                && wire.verified.is_none()
                && wire.preset.is_none(),
            "Shark shared identity accepted",
        );
    }
    let half = if version == 0x101 { 17. / 35. } else { 0.5 };
    ensure(
        recognized
            && wire.verified == Some(board)
            && wire.preset == crate::verified_layout::shark(board),
        "Shark identity or physical layout",
    )?;
    ensure(
        frames == [[0., 0.], [half, 1.], [0., 1.], [0., 0.]],
        "Shark scaling or release",
    )
}

pub(super) fn qualify() -> io::Result<()> {
    for &(product, boards) in &[
        (
            0x5029,
            &[2929, 2942, 2982, 3123, 3743, 3754, 3650, 3086][..],
        ),
        (
            0x502d,
            &[2268, 2270, 2472, 2552, 2660, 2755, 2844, 2902, 3334, 3650],
        ),
        (0x502f, &[2308, 2356, 2370, 2798, 2901]),
        (
            0x5030,
            &[
                2633, 2650, 2769, 2792, 2793, 2833, 2852, 2935, 2938, 2964, 2968, 2978, 3086, 3221,
                3737, 3748,
            ],
        ),
    ] {
        for &board in boards {
            one(product, board, 0, true)?;
        }
    }
    for version in [0x101, 0x501] {
        one(0x502f, 2308, version, true)?;
    }
    one(0x502f, 3650, 0, false)?;
    one(0x502f, 111, 0, false)
}
