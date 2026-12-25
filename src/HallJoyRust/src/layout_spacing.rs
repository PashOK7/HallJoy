//! LayoutPreset preserves row membership independently of exact Y. Auto
//! spacing orders by original X and then by file index, also for duplicates.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(C)]
pub struct Slot {
    pub row: i32,
    pub x: i32,
    pub width: i32,
}

pub fn positions(keys: &[Slot], gap: i32, out: &mut [i32]) {
    assert_eq!(keys.len(), out.len());
    let mut order: Vec<_> = (0..keys.len()).collect();
    order.sort_unstable_by_key(|&i| (keys[i].row, keys[i].x, i));
    let gap = gap.clamp(0, 120);
    for ids in order.chunk_by(|&a, &b| keys[a].row == keys[b].row) {
        let mut x = keys[ids[0]].x;
        for &idx in ids {
            out[idx] = x;
            x = x.saturating_add(keys[idx].width).saturating_add(gap);
        }
    }
}

/// # Safety
/// Both non-null arrays must hold count elements and must not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_layout_spacing_v1(
    keys: *const Slot, count: usize, gap: i32, out: *mut i32,
) -> bool {
    if count == 0 { return true; }
    if count > 512 || keys.is_null() || out.is_null() { return false; }
    // SAFETY: the C++ layout adapters pass separate contiguous vectors.
    let keys = unsafe { std::slice::from_raw_parts(keys, count) };
    let out = unsafe { std::slice::from_raw_parts_mut(out, count) };
    positions(keys, gap, out);
    true
}

#[test]
fn spacing_preserves_each_left_edge_and_stable_order() {
    let keys = [
        Slot { row: 1, x: 91, width: 23 }, Slot { row: 0, x: 13, width: 18 },
        Slot { row: 1, x: 12, width: 30 }, Slot { row: 1, x: 12, width: 25 },
    ];
    let mut out = [0; 4];
    positions(&keys, 8, &mut out);
    assert_eq!(out, [83, 13, 12, 50]);
    assert!(unsafe { halljoy_layout_spacing_v1(keys.as_ptr(), 4, 121, out.as_mut_ptr()) });
    assert_eq!(out, [307, 13, 12, 162]);
    assert!(!unsafe { halljoy_layout_spacing_v1(keys.as_ptr(), 513, 15, out.as_mut_ptr()) });
}
