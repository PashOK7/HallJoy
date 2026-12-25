//! IPI Cloud98 USB. The hub reads a physical 6x21 DEFKEY table on each connection.
//! Never infer the map from the shared USB pair. Only read operations are used.
use crate::aula::{halljoy_mg75_depth, halljoy_win_max_checksum};
use std::ffi::c_void;

pub const NAME: &str = "CLOUD98 Keyboard";
pub const RANGE: u16 = 3500;
pub const SLOTS: usize = 126;

#[repr(C)]
pub struct Map {
    pub board: u32,
    pub version_field: u16,
    pub fallback: u16,
    pub factory: [u16; SLOTS],
    pub assigned: [u16; SLOTS],
}

impl Default for Map {
    fn default() -> Self {
        Self {
            board: 0,
            version_field: 0,
            fallback: 0,
            factory: [0; SLOTS],
            assigned: [0; SLOTS],
        }
    }
}

pub fn matches(id: (u16, u16), name: &str) -> bool {
    id == (0x1c4f, 0xee88) && name.trim_end().eq_ignore_ascii_case(NAME)
}

type Exchange<'a> = dyn FnMut([u8; 64], &mut [u8; 256]) -> usize + 'a;

fn read(
    exchange: &mut Exchange<'_>,
    op: u8,
    payload: &[u8],
    reply: &mut [u8; 256],
) -> Result<usize, u32> {
    let mut tx = [0; 64];
    tx[..3].copy_from_slice(&[0x5c, payload.len() as u8, op]);
    tx[4..4 + payload.len()].copy_from_slice(payload);
    tx[3] = halljoy_win_max_checksum(tx[1], op, payload.last().copied().unwrap_or(0));
    let n = exchange(tx, reply);
    if !(5..=256).contains(&n)
        || reply[0] != 0x5c
        || reply[2] != (op | 0x80)
        || n != 4 + usize::from(reply[1])
        || reply[4] != 0
        || reply[3] != halljoy_win_max_checksum(reply[1], reply[2], reply[n - 1])
    {
        return Err(op as u32);
    }
    Ok(n)
}

pub fn sample(exchange: &mut Exchange<'_>, depths: &mut [u16; SLOTS]) -> Result<(), u32> {
    let mut buf = [0; 256];
    let mut next = [0; SLOTS];
    for half in [1u8, 2] {
        let n = read(exchange, 0x12, &[2, half, 255, 255], &mut buf)?;
        let offset = usize::from(half - 1) * 63;
        if n != 132
            || !halljoy_mg75_depth(
                buf[..132].try_into().unwrap(),
                (&mut next[offset..offset + 63]).try_into().unwrap(),
            )
        {
            return Err(0x1200 + u32::from(half));
        }
    }
    *depths = next;
    Ok(())
}

pub fn setup(exchange: &mut Exchange<'_>, map: &mut Map) -> Result<(), u32> {
    let mut buf = [0; 256];
    let n = read(exchange, 1, &[1, 2, 3, 4, 255, 255], &mut buf)?;
    if n >= 12 {
        if buf[11] == 0xff {
            return Err(0x1ff);
        }
        map.board = u32::from_le_bytes(buf[5..9].try_into().unwrap());
        map.version_field = u16::from_le_bytes([buf[9], buf[10]]);
    }
    // Prove both halves before considering optional assignment metadata.
    sample(exchange, &mut [0; SLOTS])?;
    for row in [0u8, 2, 4] {
        let n = read(exchange, 0x2b, &[0, row, row + 1], &mut buf)?;
        if n < 49 || buf[5] != row || buf[27] != row + 1 {
            return Err(0x2b00 + u32::from(row));
        }
        for (i, key) in buf[6..27].iter().chain(&buf[28..49]).enumerate() {
            map.factory[usize::from(row) * 21 + i] = match *key {
                1 => 0xf001,
                4..=0xe7 => u16::from(*key),
                _ => 0,
            };
        }
    }
    if !map.factory.iter().any(|&v| v != 0) {
        return Err(0x2bff);
    }
    // The hub requests up to fourteen base-layer records at a time.
    // Unknown or missing records retain the corresponding physical key.
    let mut cursor = 0;
    while cursor < SLOTS {
        let mut slots = [0usize; 14];
        let mut payload = [0; 57];
        let mut count = 0;
        while cursor < SLOTS && count < 14 {
            let code = map.factory[cursor];
            if code != 0 {
                slots[count] = cursor;
                payload[1 + 4 * count] = code as u8;
                map.assigned[cursor] = decode(code);
                count += 1;
            }
            cursor += 1;
        }
        if count == 0 {
            break;
        }
        let n = read(exchange, 0x23, &payload, &mut buf)?;
        for (j, &slot) in slots[..count].iter().enumerate() {
            let pos = 5 + j * 4;
            if n >= pos + 4 && buf[pos] == payload[1 + j * 4] && buf[pos + 1] == 0 {
                let v = u16::from_le_bytes([buf[pos + 2], buf[pos + 3]]);
                if v <= 255 || v == 0xf001 {
                    map.assigned[slot] = decode(v);
                    continue;
                }
            }
            map.fallback += 1;
        }
    }
    Ok(())
}

fn decode(code: u16) -> u16 {
    if code == 0xf001 { 0x409 } else { code }
}

type Callback = extern "C" fn(*mut c_void, *const u8, *mut u8) -> usize;

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_cloud98_setup(ctx: *mut c_void, cb: Callback, map: &mut Map) -> u32 {
    *map = Map::default();
    setup(&mut |tx, rx| cb(ctx, tx.as_ptr(), rx.as_mut_ptr()), map)
        .err()
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_cloud98_sample(
    ctx: *mut c_void,
    cb: Callback,
    values: &mut [u16; SLOTS],
) -> u32 {
    sample(&mut |tx, rx| cb(ctx, tx.as_ptr(), rx.as_mut_ptr()), values)
        .err()
        .unwrap_or(0)
}
