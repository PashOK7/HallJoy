//! Read the active bank and its eight pages into a private matrix.
//! USB and radio adapters keep their own framing and cancellation.
use super::{Report, halljoy_ry_valid_assignments};

pub fn read(mut query: impl FnMut(u8, u8, u8, u8) -> Option<Report>) -> Option<[u8; 512]> {
    let bank = query(0x84, 255, 0, 0)?;
    if bank[..2] != [0, 0x84] || bank[2] >= 8 {
        return None;
    }
    let mut result = [0; 512];
    for (page, group) in result.chunks_exact_mut(64).enumerate() {
        let reply = query(0x8a, bank[2], 255, page as u8)?;
        if !halljoy_ry_valid_assignments(&reply) {
            return None;
        }
        group.copy_from_slice(&reply[1..]);
    }
    Some(result)
}

#[cfg(feature = "portable-hid-catalog")]
pub fn channels(profile: &super::WiredProfile, matrix: &[u8; 512]) -> [u16; 128] {
    std::array::from_fn(|index| {
        if profile.keys[index] == 0 {
            0
        } else {
            super::wired_assignment(profile, &matrix[index * 4..index * 4 + 4])
        }
    })
}

type Query = unsafe extern "C" fn(*mut std::ffi::c_void, u8, u8, u8, u8, &mut Report) -> bool;

// The callback owns the transport until this synchronous call returns.
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_ry_assignments_v1(
    ctx: *mut std::ffi::c_void,
    query: Query,
    out: &mut [u8; 512],
) -> bool {
    let Some(matrix) = read(|op, a, b, p| {
        let mut reply = [0; 65];
        unsafe { query(ctx, op, a, b, p, &mut reply) }.then_some(reply)
    }) else {
        return false;
    };
    *out = matrix;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Replay {
        turn: u8,
        fail: u8,
        malformed: bool,
    }
    unsafe extern "C" fn next(
        ctx: *mut std::ffi::c_void,
        op: u8,
        a: u8,
        b: u8,
        page: u8,
        reply: &mut Report,
    ) -> bool {
        let state = unsafe { &mut *ctx.cast::<Replay>() };
        let turn = state.turn;
        state.turn += 1;
        if turn == 0 {
            assert_eq!([op, a, b, page], [0x84, 255, 0, 0]);
            reply[1] = 0x84;
            reply[2] = if state.fail == turn { 8 } else { 6 };
        } else {
            assert_eq!([op, a, b, page], [0x8a, 6, 255, turn - 1]);
            reply[3] = turn;
            reply[63] = turn + 8;
            if state.fail == turn {
                if !state.malformed {
                    return false;
                }
                reply[64] = 255;
            }
        }
        true
    }
    #[test]
    fn active_bank_and_eight_pages_are_transactional_through_bridge() {
        for fail in 0..=9 {
            for malformed in [true, false] {
                let mut state = Replay {
                    turn: 0,
                    fail,
                    malformed,
                };
                let mut result = [0xa5; 512];
                let success = unsafe {
                    halljoy_ry_assignments_v1(
                        std::ptr::from_mut(&mut state).cast(),
                        next,
                        &mut result,
                    )
                };
                assert_eq!(success, fail == 9);
                assert_eq!(state.turn, (fail + 1).min(9));
                if success {
                    for (index, page) in result.chunks_exact(64).enumerate() {
                        assert_eq!(page[2], index as u8 + 1);
                        assert_eq!(page[62], index as u8 + 9);
                    }
                } else {
                    assert_eq!(result, [0xa5; 512]);
                }
            }
        }
    }
}
