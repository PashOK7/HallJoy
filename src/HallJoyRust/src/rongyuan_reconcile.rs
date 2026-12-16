//! Merge slow travel pages with newer interrupt samples. The Windows reader
//! and page worker run concurrently. Linux serializes both on one transport.
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

const SLOTS: usize = 128;
const PAGE: usize = 32;
type Sequence = [u32; PAGE];

pub(crate) fn apply_page(
    values: &[u16; PAGE],
    mut eligible: u32,
    mut apply: impl FnMut(usize, u16),
) {
    while eligible != 0 {
        let i = eligible.trailing_zeros() as usize;
        eligible &= eligible - 1;
        apply(i, values[i]);
    }
}

// One writer per sample cell. Pack sequence and travel into the same atomic
// so a snapshot cannot observe a new depth with an old sequence.
#[repr(C)]
struct Reconcile {
    sample: [AtomicU64; SLOTS],
    checked: [AtomicU32; SLOTS],
}
#[repr(C)]
#[derive(Default, Copy, Clone, Debug)]
struct Correction {
    slot: u8,
    seq: u32,
    raw: u16,
    stream: u16,
}
const _: () = assert!(size_of::<Reconcile>() == 1536 && size_of::<Correction>() == 12);

fn seq(word: u64) -> u32 {
    (word >> 32) as u32
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_ry_observe_v1(r: &Reconcile, slot: u32, raw: u16) {
    if let Some(cell) = r.sample.get(slot as usize) {
        let next = seq(cell.load(Relaxed)).wrapping_add(1);
        cell.store((u64::from(next) << 32) | u64::from(raw), Relaxed);
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_ry_next_page_v1(r: &Reconcile) -> i32 {
    for (i, sample) in r.sample.iter().enumerate() {
        let value = sample.load(Relaxed);
        if value as u16 != 0 && seq(value) != r.checked[i].load(Relaxed) {
            return (i / PAGE) as i32;
        }
    }
    -1
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_ry_before_v1(r: &Reconcile, page: u32, output: &mut Sequence) {
    if page as usize >= SLOTS / PAGE {
        output.fill(0);
        return;
    }
    for (i, value) in output.iter_mut().enumerate() {
        *value = seq(r.sample[page as usize * PAGE + i].load(Relaxed));
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_ry_correct_v1(
    r: &Reconcile,
    page: u32,
    before: &Sequence,
    values: &[u16; PAGE],
    out: &mut [Correction; PAGE],
) -> u32 {
    if page as usize >= SLOTS / PAGE {
        return 0;
    }
    let mut count = 0;
    apply_page(values, u32::MAX, |i, raw| {
        let slot = page as usize * PAGE + i;
        let word = r.sample[slot].load(Relaxed);
        r.checked[slot].store(before[i], Relaxed);
        if seq(word) == before[i] && word as u16 != raw {
            out[count] = Correction {
                slot: slot as u8,
                seq: before[i],
                raw,
                stream: word as u16,
            };
            count += 1;
        }
    });
    count as u32
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_ry_accept_v1(r: &Reconcile, c: &Correction) -> u32 {
    r.sample
        .get(c.slot as usize)
        .is_some_and(|s| {
            let word = s.load(Relaxed);
            seq(word) == c.seq && word as u16 != c.raw
        })
        .into()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_races_do_not_overwrite_new_samples_or_releases() {
        let r = Reconcile {
            sample: [const { AtomicU64::new(0) }; SLOTS],
            checked: [const { AtomicU32::new(0) }; SLOTS],
        };
        let mut before = [0; PAGE];
        let mut out = [Correction::default(); PAGE];
        for i in [31, 32, 33, 127, 128] {
            halljoy_ry_observe_v1(&r, i, 340);
        }
        assert_eq!(halljoy_ry_next_page_v1(&r), 0);
        halljoy_ry_observe_v1(&r, 31, 0);
        assert_eq!(halljoy_ry_next_page_v1(&r), 1);
        halljoy_ry_before_v1(&r, 1, &mut before);
        halljoy_ry_observe_v1(&r, 33, 350);
        assert_eq!(
            halljoy_ry_correct_v1(&r, 1, &before, &[0; PAGE], &mut out),
            1
        );
        assert_eq!(out[0].slot, 32);
        assert_eq!(halljoy_ry_accept_v1(&r, &out[0]), 1);
        halljoy_ry_observe_v1(&r, 32, 0);
        halljoy_ry_observe_v1(&r, 32, 340);
        assert_eq!(halljoy_ry_accept_v1(&r, &out[0]), 0);
        halljoy_ry_observe_v1(&r, 32, 0);
        halljoy_ry_observe_v1(&r, 33, 0);
        assert_eq!(halljoy_ry_next_page_v1(&r), 3);
        halljoy_ry_before_v1(&r, 3, &mut before);
        let mut held = [0; PAGE];
        held[31] = 340;
        assert_eq!(halljoy_ry_correct_v1(&r, 3, &before, &held, &mut out), 0);
        assert_eq!(halljoy_ry_next_page_v1(&r), -1);
    }
}
