//! One logical frame per enabled pad. Drivers only acknowledge accepted reports.
use crate::vigem_transport::Report;

pub mod hid;

pub const CAPACITY: usize = 4;
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_output_count_v1(requested: u32, enabled: u32) -> u32 {
    if enabled == 0 {
        0
    } else {
        requested.clamp(1, CAPACITY as u32)
    }
}

pub fn changed_mask<'a, T: PartialEq + 'a>(
    current: &[T],
    previous: impl Fn(usize) -> Option<&'a T>,
) -> u32 {
    current
        .iter()
        .take(CAPACITY)
        .enumerate()
        .fold(0, |mask, (i, value)| {
            mask | (u32::from(previous(i) != Some(value)) << i)
        })
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_output_changed_v1(
    count: u32,
    current: &[Report; CAPACITY],
    previous: &[Report; CAPACITY],
    valid: &[u8; CAPACITY],
) -> u32 {
    changed_mask(&current[..(count as usize).min(CAPACITY)], |i| {
        (valid[i] != 0).then_some(&previous[i])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn four_outputs_preserve_single_step_and_retries() {
        let last = [Report::default(); 4];
        let mut next = last;
        next[0].lx = -1;
        next[1].right_trigger = 1;
        next[3].buttons = 0x8000;
        assert_eq!(halljoy_output_changed_v1(4, &next, &last, &[1; 4]), 0b1011);
        assert_eq!(halljoy_output_changed_v1(4, &last, &next, &[1; 4]), 0b1011);
        assert_eq!(halljoy_output_changed_v1(2, &next, &last, &[0; 4]), 3);
        assert_eq!(halljoy_output_changed_v1(4, &next, &next, &[1, 1, 0, 1]), 4);
        assert_eq!(halljoy_output_changed_v1(0, &next, &last, &[0; 4]), 0);
        for count in 0..=6 {
            assert_eq!(halljoy_output_count_v1(count, 0), 0);
            assert_eq!(halljoy_output_count_v1(count, 1), count.clamp(1, 4));
        }
    }
}
