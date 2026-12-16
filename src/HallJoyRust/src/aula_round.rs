//! Atomic RM 6x21 publication units. The transport validates framing and checksums.
//! Neither half of a scan nor a partially refreshed remap may escape to the caller.
use super::halljoy_win_max_depth;
pub(crate) const SLOTS: usize = 126;
pub(crate) type Factory = [u8; SLOTS];
pub(crate) type Matrix = [u16; SLOTS];

// GK8440 v1.0.6/7, read-only 2B row pairs. This is sensor order, not
// WEB LAB's padded LED indices. Code 1 represents the physical Fn key.
#[rustfmt::skip]
pub(crate) const GAMMA_FACTORY: Factory = [
    41, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 0, 70, 71, 72, 0, 0, 0, 0,
    53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 73, 74, 75, 0, 0, 0, 0,
    43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 76, 77, 78, 0, 0, 0, 0,
    57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 0, 40, 0, 0, 0, 0, 0, 0, 0,
    225, 0, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, 0, 229, 0, 82, 0, 0, 0, 0, 0,
    224, 227, 226, 0, 0, 0, 44, 0, 0, 0, 230, 1, 101, 228, 80, 81, 79, 0, 0, 0, 0,
];

pub(crate) fn published(value: u16) -> u16 {
    match value {
        4..=0xe7 => value,
        0xf001 => 0x409,
        _ => 0,
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum Fault<E> {
    Transport(E),
    Cancelled,
    Map(u8),
    Unstable,
    Travel(u8),
    Range(u8),
}

pub(crate) fn active<E>(
    board: u32,
    factory: &Factory,
    mut read: impl FnMut(u8, &[u8; 57]) -> Result<Option<[u8; 57]>, E>,
) -> Result<Matrix, Fault<E>> {
    let result = read_assignments(factory, &mut read);
    // A profile transition or unavailable assignments must not silence an
    // independently known physical matrix. Never swallow transport failures.
    if direct_poll(board, factory) {
        let fallback = match &result {
            Ok(map) => map.iter().all(|&code| published(code) == 0),
            Err(Fault::Unstable | Fault::Map(_)) => true,
            _ => false,
        };
        if fallback {
            return Ok(physical_functions(factory));
        }
    }
    result
}

// Only an exact, already verified Gamma uses response-driven polling.
// Keep the original pacing on other RM boards, including generic admission.
pub(crate) fn direct_poll(board: u32, factory: &Factory) -> bool {
    board == 0x02040101 && factory == &GAMMA_FACTORY
}

fn read_assignments<E>(
    factory: &Factory,
    read: &mut impl FnMut(u8, &[u8; 57]) -> Result<Option<[u8; 57]>, E>,
) -> Result<Matrix, Fault<E>> {
    let mut seen = [false; 256];
    for &key in factory.iter().filter(|&&key| key != 0) {
        if std::mem::replace(&mut seen[key as usize], true) {
            return Err(Fault::Map(0));
        }
    }
    let mut scan = AssignmentScan::default();
    while !scan.step(factory, &mut *read)? {}
    Ok(scan.first)
}

// Two complete generations, including non-publishable functions and padding.
// The initial proof runs to completion. The live Gamma worker executes just
// one batch between full travel frames to avoid a 14-transaction blind spot.
// State belongs to the exclusive session and is discarded on any I/O failure.
#[repr(C)]
pub(crate) struct AssignmentScan {
    first: Matrix,
    second: Matrix,
    next: u8,
}

impl Default for AssignmentScan {
    fn default() -> Self {
        Self { first: [0; SLOTS], second: [0; SLOTS], next: 0 }
    }
}

impl AssignmentScan {
    fn step<E>(
        &mut self,
        factory: &Factory,
        mut read: impl FnMut(u8, &[u8; 57]) -> Result<Option<[u8; 57]>, E>,
    ) -> Result<bool, Fault<E>> {
        let mut slots = [0; SLOTS];
        let mut count = 0usize;
        for (i, &key) in factory.iter().enumerate() {
            if key != 0 {
                slots[count] = i as u8;
                count += 1;
            }
        }
        let batches = count.div_ceil(14) as u8;
        if self.next >= 2 * batches {
            return Err(Fault::Map(0));
        }
        let batch = self.next % batches;
        let start = usize::from(batch) * 14;
        let chunk = &slots[start..count.min(start + 14)];
        let slot = |i: usize| chunk[i.min(chunk.len() - 1)] as usize;
        let mut query = [0; 57];
        for (i, record) in query[1..].chunks_exact_mut(4).enumerate() {
            record[0] = factory[slot(i)];
        }
        let reply = read(batch, &query)
            .map_err(Fault::Transport)?
            .ok_or(Fault::Cancelled)?;
        if reply[0] != 0 {
            return Err(Fault::Map(batch));
        }
        let functions = if self.next < batches { &mut self.first } else { &mut self.second };
        for (i, received) in reply[1..].chunks_exact(4).enumerate() {
            let pos = slot(i);
            let value = u16::from_le_bytes([received[2], received[3]]);
            if received[..2] != [factory[pos], 0] || (i >= chunk.len() && functions[pos] != value) {
                return Err(Fault::Map(batch));
            }
            functions[pos] = value;
        }
        self.next += 1;
        if self.next < 2 * batches {
            return Ok(false);
        }
        if self.first != self.second {
            return Err(Fault::Unstable);
        }
        Ok(true)
    }

    pub(crate) fn refresh<E>(
        &mut self,
        read: impl FnMut(u8, &[u8; 57]) -> Result<Option<[u8; 57]>, E>,
    ) -> Result<Refresh, Fault<E>> {
        let result = self.step(&GAMMA_FACTORY, read);
        if matches!(result, Ok(false)) {
            return Ok(Refresh::Pending);
        }
        // Every occupied slot is overwritten on the next scan.
        self.next = 0;
        match result {
            // Profile change across generations: retain the last coherent map.
            Err(Fault::Unstable | Fault::Map(_)) => Ok(Refresh::Retain),
            Err(error) => Err(error),
            Ok(_) if self.first.iter().all(|&code| published(code) == 0) => {
                Ok(Refresh::Ready(physical_functions(&GAMMA_FACTORY)))
            }
            Ok(_) => Ok(Refresh::Ready(self.first)),
        }
    }
}

pub(crate) enum Refresh {
    Pending,
    Retain,
    Ready(Matrix),
}

fn physical_functions(factory: &Factory) -> Matrix {
    factory.map(|key| if key == 1 { 0xf001 } else { u16::from(key) })
}

pub(crate) fn travel<E>(
    factory: &Factory,
    precision: u16,
    min: u16,
    max: u16,
    mut read: impl FnMut(u8, &[u8; 4]) -> Result<Option<[u8; 128]>, E>,
) -> Result<Matrix, Fault<E>> {
    if !(1..=100).contains(&precision) || min > max || !(500..=10000).contains(&max) {
        return Err(Fault::Range(1));
    }
    let limit = max + (precision * 8).max(200);
    let mut matrix = [0; SLOTS];
    for (i, rows) in matrix.chunks_exact_mut(63).enumerate() {
        let half = i as u8 + 1;
        let reply = read(half, &[2, half, 255, 255])
            .map_err(Fault::Transport)?
            .ok_or(Fault::Cancelled)?;
        let mut decoded = [[0; 21]; 3];
        if !halljoy_win_max_depth(&reply, &mut decoded) {
            return Err(Fault::Travel(half));
        }
        for (j, raw) in decoded.into_iter().flatten().enumerate() {
            if raw > limit && factory[i * 63 + j] != 0 {
                return Err(Fault::Range(half));
            }
            rows[j] = raw;
        }
    }
    Ok(matrix)
}

#[cfg(windows)]
mod bridge {
    use super::*;
    use std::ffi::c_void;
    type Read = unsafe extern "C" fn(*mut c_void, u8, u8, *const u8, *mut u8) -> bool;
    // The C++ callback is synchronous and copies the verified response payload only.
    fn fetch<const N: usize>(
        ctx: *mut c_void,
        read: Read,
        op: u8,
        index: u8,
        query: &[u8],
    ) -> Result<Option<[u8; N]>, ()> {
        let mut reply = [0; N];
        if unsafe { read(ctx, op, index, query.as_ptr(), reply.as_mut_ptr()) } {
            Ok(Some(reply))
        } else {
            Err(())
        }
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn halljoy_rm_direct_v1(board: u32, factory: &Factory) -> bool {
        direct_poll(board, factory)
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn halljoy_rm_refresh_v1(
        scan: &mut AssignmentScan,
        ctx: *mut c_void,
        read: Read,
        functions: &mut Matrix,
        keys: &mut Matrix,
    ) -> u8 {
        match scan.refresh(|i, q| fetch(ctx, read, 0x23, i, q)) {
            Ok(Refresh::Ready(map)) => {
                *functions = map;
                *keys = map.map(published);
                0
            }
            Ok(Refresh::Pending) => 1,
            Ok(Refresh::Retain) => 2,
            Err(_) => 3,
        }
    }
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn halljoy_rm_active_v2(
        board: u32,
        ctx: *mut c_void,
        read: Read,
        factory: &Factory,
        functions: &mut Matrix,
        keys: &mut Matrix,
        index: &mut u8,
    ) -> u8 {
        match active(board, factory, |i, q| fetch(ctx, read, 0x23, i, q)) {
            Ok(map) => {
                *functions = map;
                *keys = map.map(published);
                0
            }
            Err(Fault::Unstable) => 2,
            Err(Fault::Map(i)) => {
                *index = i;
                1
            }
            Err(_) => 3,
        }
    }
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn halljoy_rm_travel_v1(
        ctx: *mut c_void,
        read: Read,
        factory: &Factory,
        precision: u16,
        min: u16,
        max: u16,
        matrix: &mut Matrix,
        index: &mut u8,
    ) -> u8 {
        match travel(factory, precision, min, max, |i, q| {
            fetch(ctx, read, 0x12, i, q)
        }) {
            Ok(scan) => {
                *matrix = scan;
                0
            }
            Err(Fault::Travel(i)) => {
                *index = i;
                1
            }
            Err(Fault::Range(i)) => {
                *index = i;
                2
            }
            Err(_) => 3,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gamma_interleaved_map_never_publishes_partial_or_mixed_generations() {
        assert_eq!(std::mem::size_of::<AssignmentScan>(), 506);
        assert_eq!(std::mem::offset_of!(AssignmentScan, next), 504);
        assert!(direct_poll(0x02040101, &GAMMA_FACTORY));
        assert!(!direct_poll(0, &GAMMA_FACTORY));
        let mut other = GAMMA_FACTORY;
        other[0] = 0;
        assert!(!direct_poll(0x02040101, &other));
        let mut scan = AssignmentScan::default();
        for change in [true, false] {
            for index in 0..14 {
                let step = scan.refresh(|batch, q| {
                    assert_eq!(batch, index % 7);
                    let mut reply = *q;
                    for r in reply[1..].chunks_exact_mut(4) {
                        r[2] = if change && index == 7 { 7 } else { r[0] };
                    }
                    Ok::<_, ()>(Some(reply))
                }).unwrap();
                match (index, change, step) {
                    (13, true, Refresh::Retain) => {}
                    (13, false, Refresh::Ready(map)) => assert_eq!(map, GAMMA_FACTORY.map(u16::from)),
                    (0..=12, _, Refresh::Pending) => {}
                    _ => panic!("incorrect map refresh step {index}"),
                }
            }
        }
        assert!(matches!(scan.refresh(|_, _| Err(42)), Err(Fault::Transport(42))));
        assert!(matches!(scan.refresh(|_, _| Ok::<_, ()>(None)), Err(Fault::Cancelled)));
        assert_eq!(scan.next, 0);
    }

    #[test]
    fn fn0_compares_generations_and_checks_padded_records() {
        let mut factory = [0; SLOTS];
        for i in 0..15 {
            factory[i * 8] = 4 + i as u8;
        }
        for fault in 0..4 {
            let mut reads = 0;
            let map = active(0, &factory, |batch, q| {
                assert_eq!(batch, reads % 2);
                reads += 1;
                let mut reply = *q;
                for r in reply[1..].chunks_exact_mut(4) {
                    if batch == 1 {
                        assert_eq!(r[0], 18);
                    }
                    let value = match r[0] {
                        4 => 0xf001u16,
                        18 if reads == 4 && fault == 1 => 0xf003,
                        18 => 0xf002,
                        k => k as u16,
                    };
                    r[2..].copy_from_slice(&value.to_le_bytes());
                }
                if reads == 2 && fault == 2 {
                    reply[56] ^= 1;
                }
                if reads == 4 && fault == 3 {
                    reply[1] ^= 1;
                }
                Ok::<_, ()>(Some(reply))
            });
            match fault {
                0 => {
                    let keys = map.unwrap().map(published);
                    assert_eq!((keys[0], keys[8], keys[112]), (0x409, 5, 0));
                }
                1 => assert_eq!(map, Err(Fault::Unstable)),
                _ => assert_eq!(map, Err(Fault::Map(1))),
            }
        }
    }
    #[test]
    fn scan_drops_torn_frames_and_validates_only_physical_positions() {
        let mut factory = [0; SLOTS];
        factory[0] = 4;
        factory[63] = 7;
        for fault in 0..5 {
            let result = travel(&factory, 10, 0, 3400, |half, q| {
                assert_eq!(*q, [2, half, 255, 255]);
                let mut reply = [255; 128];
                reply[..2].copy_from_slice(&[0, 2]);
                reply[2..4]
                    .copy_from_slice(&(if half == 1 { 1701u16 } else { 3600 }).to_le_bytes());
                if half == 2 {
                    match fault {
                        1 => return Ok(None),
                        2 => return Err(9),
                        3 => reply[1] = 3,
                        4 => reply[2] += 1,
                        _ => (),
                    }
                }
                Ok(Some(reply))
            });
            match fault {
                0 => {
                    let v = result.unwrap();
                    assert_eq!((v[0], v[63]), (1701, 3600));
                }
                1 => assert_eq!(result, Err(Fault::Cancelled)),
                2 => assert_eq!(result, Err(Fault::Transport(9))),
                3 => assert_eq!(result, Err(Fault::Travel(2))),
                _ => assert_eq!(result, Err(Fault::Range(2))),
            }
        }
    }
}
