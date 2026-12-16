//! HJP1 through HJP4 profile wire. Firmware and desktop both use slot order.
use super::{MAX, SIZES, crc32};
use crate::keychron_depth::SLOTS;
#[repr(C)]
pub struct Mapping {
    pub sides: [[u8; 8]; 8],
    pub triggers: [u8; 2],
    pub flags: u8,
    pub sensitivity: f32,
    pub buttons: [u16; SLOTS],
    pub thresholds: [u16; SLOTS],
}
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Default)]
pub struct Curve {
    pub x: [f32; 4],
    pub y: [f32; 4],
    pub weights: [f32; 2],
    pub linear: u8,
    pub invert: u8,
}
impl Curve {
    pub fn bytes(&self) -> [u8; 42] {
        let mut out = [0; 42];
        for (dest, v) in out
            .chunks_exact_mut(4)
            .zip(self.x.iter().chain(&self.y).chain(&self.weights))
        {
            dest.copy_from_slice(&v.to_le_bytes());
        }
        out[40] = self.linear;
        out[41] = self.invert;
        out
    }
    fn valid(&self) -> bool {
        self.linear <= 1
            && self.invert <= 1
            && self.x.windows(2).all(|p| p[0] <= p[1])
            && self
                .x
                .iter()
                .chain(&self.y)
                .all(|v| (0.0..=1.0).contains(v))
            && self.weights.iter().all(|v| (0.0..=200.0).contains(v))
    }
}
#[repr(C)]
pub struct Profile {
    pub mapping: Mapping,
    pub curves: [Curve; SLOTS],
    pub overrides: [u8; 3072],
}
fn word(data: &[u8]) -> usize {
    u16::from_le_bytes([data[0], data[1]]) as usize
}
fn valid_overrides(data: &[u8; 3072]) -> bool {
    let count = word(data);
    let records = word(&data[2..]);
    let start = 4 + count * 42;
    if count > 255 || start + records * 3 > data.len() {
        return false;
    }
    for c in data[4..start].chunks_exact(42) {
        let value = |i: usize| f32::from_le_bytes(c[i..i + 4].try_into().unwrap());
        let curve = Curve {
            x: std::array::from_fn(|i| value(i * 4)),
            y: std::array::from_fn(|i| value(16 + i * 4)),
            weights: [value(32), value(36)],
            linear: c[40],
            invert: c[41],
        };
        if !curve.valid() {
            return false;
        }
    }
    let mut last = None;
    for r in data[start..start + records * 3].chunks_exact(3) {
        let key = (r[0], r[1]);
        if r[0] as usize >= SLOTS
            || r[1] >= 25
            || r[2] as usize >= count
            || last.is_some_and(|k| k >= key)
        {
            return false;
        }
        last = Some(key);
    }
    true
}
impl Profile {
    pub fn encode(&self, dst: &mut [u8; MAX]) -> Option<usize> {
        let m = &self.mapping;
        let physical = |&v: &u8| v == 255 || (v as usize) < SLOTS;
        if m.flags & !15 != 0
            || !(0.02..=0.95).contains(&m.sensitivity)
            || !m.triggers.iter().all(physical)
            || m.sides.iter().any(|side| {
                side.iter()
                    .enumerate()
                    .any(|(i, k)| !physical(k) || (*k != 255 && side[..i].contains(k)))
            })
            || m.buttons.iter().any(|v| v & 0x8000 != 0)
            || m.thresholds.iter().any(|&v| v > 1000)
            || !self.curves.iter().all(Curve::valid)
            || !valid_overrides(&self.overrides)
        {
            return None;
        }
        let version = if word(&self.overrides[2..]) != 0 {
            3
        } else if m
            .buttons
            .iter()
            .zip(m.thresholds)
            .any(|(&mask, v)| mask != 0 && !matches!(v, 0 | 100))
        {
            2
        } else if m.sides.iter().any(|row| row[1..].iter().any(|&k| k != 255)) {
            1
        } else {
            0
        };
        let size = SIZES[version];
        let data = &mut dst[..size];
        data.fill(0);
        data[..3].copy_from_slice(b"HJP");
        data[3] = b'1' + version as u8;
        data[4..6].copy_from_slice(&(size as u16).to_le_bytes());
        data[6] = m.flags;
        data[8..12].copy_from_slice(&m.sensitivity.to_le_bytes());
        for (i, side) in m.sides.iter().enumerate() {
            data[12 + i] = side[0];
            if version >= 1 {
                data[5040 + i * 7..5047 + i * 7].copy_from_slice(&side[1..]);
            }
        }
        data[20..22].copy_from_slice(&m.triggers);
        for i in 0..SLOTS {
            data[24 + 2 * i..26 + 2 * i].copy_from_slice(&m.buttons[i].to_le_bytes());
            data[252 + 42 * i..294 + 42 * i].copy_from_slice(&self.curves[i].bytes());
            if version >= 2 {
                let t = m.thresholds[i];
                data[5096 + 2 * i..5098 + 2 * i]
                    .copy_from_slice(&if t == 0 { 100 } else { t }.to_le_bytes());
            }
        }
        if version == 3 {
            data[5324..size - 4].copy_from_slice(&self.overrides);
        }
        let crc = crc32(&data[..size - 4]);
        data[size - 4..].copy_from_slice(&crc.to_le_bytes());
        Some(size)
    }
}
#[unsafe(no_mangle)]
extern "C" fn halljoy_k4_profile_v1(profile: &Profile, wire: &mut [u8; MAX]) -> usize {
    profile.encode(wire).unwrap_or(0)
}
const _: () = {
    assert!(size_of::<Curve>() == 44);
    assert!(size_of::<Mapping>() == 528);
    assert!(size_of::<Profile>() == 8616);
};
