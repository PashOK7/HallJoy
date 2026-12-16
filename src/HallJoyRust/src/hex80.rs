#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Reading {
    adc: u16,
    pub(crate) travel: u16,
    status: u16,
    pub(crate) milli: u16,
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_hex80_payload(
    data: *const u8,
    size: usize,
    operation: u8,
    subcommand: u8,
) -> i32 {
    if data.is_null() || size < 3 {
        return -1;
    }
    // Only the envelope at offset zero or one is interpreted.
    let data = unsafe { std::slice::from_raw_parts(data, size.min(4)) };
    let prefix = [operation, 0x96, subcommand];
    if data.starts_with(&prefix) {
        0
    } else if data[0] == 0 && data[1..].starts_with(&prefix) {
        1
    } else {
        -1
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_hex80_depth(raw: u16, maximum: u16, deadzone: u16) -> f32 {
    crate::calibrated_depth(raw.into(), deadzone, maximum)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_hex80_milli(raw: u16, maximum: u16, deadzone: u16) -> u16 {
    if raw <= deadzone || maximum <= deadzone {
        return 0;
    }
    let span = u32::from(maximum - deadzone);
    ((u32::from(raw - deadzone) * 1000 + span / 2) / span).min(1000) as u16
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_hex80_chunk(
    data: *const u8,
    size: usize,
    offset: u16,
    count: u8,
    maximum: u16,
    deadzone: u16,
    output: &mut [Reading; 4],
) -> bool {
    if data.is_null() || !(1..=4).contains(&count) {
        return false;
    }
    let needed = 8 + usize::from(count) * 5;
    if size < needed {
        return false;
    }
    // The platform has stripped the optional HID report ID.
    let data = unsafe { std::slice::from_raw_parts(data, needed) };
    if u16::from_be_bytes([data[5], data[6]]) != offset || data[7] != count {
        return false;
    }
    let limit = u32::from(maximum.max(3300)) * 2;
    let mut decoded = [Reading::default(); 4];
    for (bytes, sample) in data[8..].chunks_exact(5).zip(&mut decoded) {
        let travel = u16::from_be_bytes([bytes[2], bytes[3]]);
        if u32::from(travel) > limit {
            return false;
        }
        *sample = Reading {
            adc: u16::from_be_bytes([bytes[0], bytes[1]]),
            travel,
            status: bytes[4].into(),
            milli: halljoy_hex80_milli(travel, maximum, deadzone),
        };
    }
    *output = decoded;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_publishes_neutral_and_keeps_good_data_on_rejection() {
        let mut report = [
            0, 2, 0x96, 0x1c, 0, 0, 0, 12, 2, 1, 0, 0x06, 0x79, 3, 2, 0, 0, 0, 4,
        ];
        let offset = unsafe { halljoy_hex80_payload(report.as_ptr(), report.len(), 2, 0x1c) };
        assert_eq!(offset, 1);
        let data = &mut report[1..];
        let mut output = [Reading::default(); 4];
        assert!(unsafe {
            halljoy_hex80_chunk(data.as_ptr(), data.len(), 12, 2, 3300, 8, &mut output)
        });
        assert_eq!(
            (
                output[0].adc,
                output[0].travel,
                output[0].status,
                output[0].milli
            ),
            (256, 1657, 3, 501)
        );
        assert_eq!(output[1].milli, 0);
        data[15] = 255;
        assert!(!unsafe {
            halljoy_hex80_chunk(data.as_ptr(), data.len(), 12, 2, 3300, 8, &mut output)
        });
        assert_eq!(output[0].milli, 501);
    }
}

// A missed chunk invalidates sweep statistics. Only consecutive misses
// terminate a session, including failures that straddle a sweep boundary.
#[repr(u8)]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Sweep {
    Cancelled,
    Complete,
    Partial,
    Lost,
}

pub(crate) fn sweep<E>(
    slots: usize,
    failures: &mut u8,
    mut chunk: impl FnMut(usize, u8, u32) -> Result<Option<bool>, E>,
) -> Result<Sweep, E> {
    if !(1..=256).contains(&slots) { return Ok(Sweep::Lost); }
    let mut result = Sweep::Complete;
    for offset in (0..slots).step_by(4) {
        let count = (slots - offset).min(4) as u8;
        match chunk(offset, count, 30)? {
            None => return Ok(Sweep::Cancelled),
            Some(true) => *failures = 0,
            Some(false) => {
                result = Sweep::Partial;
                *failures = failures.saturating_add(1);
                if *failures >= 8 { return Ok(Sweep::Lost); }
            }
        }
    }
    Ok(result)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_hex_sweep_v1(
    slots: usize,
    failures: &mut u8,
    context: *mut std::ffi::c_void,
    poll: extern "C" fn(*mut std::ffi::c_void, u16, u8, u32) -> i32,
) -> u8 {
    let Ok(result) = sweep::<std::convert::Infallible>(slots, failures, |offset, count, timeout| {
        Ok(match poll(context, offset as u16, count, timeout) {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        })
    });
    result as u8
}

#[test]
fn hex_sweep_handles_short_tail_cancel_and_lost_pages_across_rounds() {
    let mut misses = 0;
    let mut chunks = Vec::new();
    let result = sweep::<()>(75, &mut misses, |offset, count, timeout| {
        chunks.push((offset, count, timeout));
        Ok(Some(offset < 48))
    });
    assert_eq!(result, Ok(Sweep::Partial));
    assert_eq!(chunks.len(), 19);
    assert_eq!(chunks.last(), Some(&(72, 3, 30)));
    assert_eq!(misses, 7);
    assert_eq!(sweep::<()>(75, &mut misses, |offset, _, _| {
        assert_eq!(offset, 0);
        Ok(Some(false))
    }), Ok(Sweep::Lost));
    assert_eq!(sweep::<()>(80, &mut misses, |offset, _, _| {
        assert!(offset <= 4);
        Ok((offset == 0).then_some(true))
    }), Ok(Sweep::Cancelled));
    assert_eq!(misses, 0);
    assert_eq!(sweep::<()>(80, &mut misses, |_, _, _| Ok(Some(true))), Ok(Sweep::Complete));
}
