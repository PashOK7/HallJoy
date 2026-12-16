use crate::curve_graph::Definition;
use crate::curve_history::same_curve;
use std::cell::RefCell;
use std::mem::MaybeUninit;
use std::ptr;

pub const AUTO_MATCH: i32 = i32::MIN;
const READ_UNCHANGED: u32 = 1;
const READ_LOADED: u32 = 2;
const EPSILON: f32 = 1.0e-4;

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowKind {
    None,
    Preset,
    Create,
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    modified: u64,
    bytes: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Entry {
    stamp: Stamp,
    curve: Definition,
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Decision {
    pub row: i32,
    pub dirty: u32,
}

impl Decision {
    const CUSTOM: Self = Self { row: -1, dirty: 0 };
}

type ReadEntry = unsafe extern "C" fn(u32, *const Stamp, *mut Entry) -> u32;

thread_local! {
    static CATALOG: RefCell<Vec<Option<Entry>>> = const { RefCell::new(Vec::new()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_curve_preset_row_kind(row: i32, count: u32) -> RowKind {
    if row < 0 || row as u32 > count {
        RowKind::None
    } else if row as u32 == count {
        RowKind::Create
    } else {
        RowKind::Preset
    }
}

pub fn resolve(
    current: &Definition,
    row: i32,
    count: u32,
    mut curve_at: impl FnMut(u32) -> Option<Definition>,
) -> Decision {
    if row == AUTO_MATCH {
        for index in 0..count.min(i32::MAX as u32) {
            if curve_at(index).is_some_and(|curve| same_curve(current, &curve, EPSILON)) {
                return Decision {
                    row: index as i32,
                    dirty: 0,
                };
            }
        }
        Decision::CUSTOM
    } else if halljoy_curve_preset_row_kind(row, count) == RowKind::Preset {
        curve_at(row as u32).map_or(Decision::CUSTOM, |curve| Decision {
            row,
            dirty: u32::from(!same_curve(current, &curve, EPSILON)),
        })
    } else {
        Decision::CUSTOM
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_curve_preset_catalog_reset() {
    CATALOG.with(|cache| cache.borrow_mut().clear());
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_curve_preset_resolve(
    current: &Definition,
    row: i32,
    count: u32,
    read_entry: ReadEntry,
) -> Decision {
    CATALOG.with(|cache| {
        let Ok(mut cache) = cache.try_borrow_mut() else {
            return Decision::CUSTOM;
        };
        cache.resize(count as usize, None);
        resolve(current, row, count, |index| {
            let slot = &mut cache[index as usize];
            let previous = slot.as_ref().map_or(ptr::null(), |old| &old.stamp);
            let mut loaded = MaybeUninit::uninit();
            let status = unsafe { read_entry(index, previous, loaded.as_mut_ptr()) };
            match status {
                READ_UNCHANGED => {}
                // The caller only returns LOADED after writing a complete Entry.
                READ_LOADED => *slot = Some(unsafe { loaded.assume_init() }),
                _ => *slot = None,
            }
            slot.map(|entry| entry.curve)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_curve_preset_delete_confirmed(
    shift: u32,
    same_preset: u32,
    elapsed_ms: u32,
    timeout_ms: u32,
) -> u32 {
    u32::from(shift != 0 || (same_preset != 0 && elapsed_ms <= timeout_ms))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve_graph::Point;

    fn curve(end: f32) -> Definition {
        Definition {
            points: [
                Point::default(),
                Point { x: 0.3, y: 0.3 },
                Point { x: 0.7, y: 0.7 },
                Point { x: 1.0, y: end },
            ],
            weights: [0.5; 2],
            linear: 0,
            invert: 0,
        }
    }

    #[test]
    fn auto_selection_skips_missing_rows_and_stops_at_first_matching_curve() {
        let entries = [None, Some(curve(0.7)), Some(curve(0.7))];
        let mut seen = Vec::new();
        let decision = resolve(&curve(0.7), AUTO_MATCH, 3, |index| {
            seen.push(index);
            entries[index as usize]
        });
        assert_eq!(decision, Decision { row: 1, dirty: 0 });
        assert_eq!(seen, [0, 1]);
        assert_eq!(
            resolve(&curve(0.2), AUTO_MATCH, 3, |i| entries[i as usize]),
            Decision::CUSTOM
        );
    }

    #[test]
    fn edits_keep_selected_row_and_only_mark_comparable_saved_curves_dirty() {
        let saved = curve(0.8);
        let mut inverted = saved;
        inverted.invert = 1;
        assert_eq!(
            resolve(&inverted, 1, 2, |_| Some(saved)),
            Decision { row: 1, dirty: 1 }
        );
        assert_eq!(
            resolve(&saved, 1, 2, |_| Some(saved)),
            Decision { row: 1, dirty: 0 }
        );
        assert_eq!(resolve(&saved, 1, 2, |_| None), Decision::CUSTOM);
        assert_eq!(resolve(&saved, 2, 2, |_| unreachable!()), Decision::CUSTOM);
        assert_eq!(resolve(&saved, -1, 2, |_| unreachable!()), Decision::CUSTOM);
        assert_eq!(halljoy_curve_preset_row_kind(2, 2), RowKind::Create);
        assert_eq!(halljoy_curve_preset_row_kind(3, 2), RowKind::None);
    }

    #[test]
    fn catalog_reuses_a_loaded_curve_until_its_file_stamp_changes() {
        use std::cell::Cell;
        thread_local! {
            static FILE: Cell<(u64, u32)> = const { Cell::new((1, 0)) };
        }

        unsafe extern "C" fn read(_row: u32, previous: *const Stamp, output: *mut Entry) -> u32 {
            FILE.with(|file| {
                let (modified, loads) = file.get();
                if modified == 0 {
                    return 0;
                }
                let stamp = Stamp {
                    modified,
                    bytes: 42,
                };
                if unsafe { previous.as_ref() } == Some(&stamp) {
                    return READ_UNCHANGED;
                }
                let entry = Entry {
                    stamp,
                    curve: curve(modified as f32 * 0.3),
                };
                unsafe {
                    output.write(entry);
                }
                file.set((modified, loads + 1));
                READ_LOADED
            })
        }

        halljoy_curve_preset_catalog_reset();
        let initial = curve(0.3);
        assert_eq!(halljoy_curve_preset_resolve(&initial, 0, 1, read).dirty, 0);
        assert_eq!(halljoy_curve_preset_resolve(&initial, 0, 1, read).dirty, 0);
        assert_eq!(FILE.with(Cell::get), (1, 1));
        FILE.with(|file| file.set((2, 1)));
        assert_eq!(halljoy_curve_preset_resolve(&initial, 0, 1, read).dirty, 1);
        assert_eq!(FILE.with(Cell::get), (2, 2));
        FILE.with(|file| file.set((0, 2)));
        assert_eq!(
            halljoy_curve_preset_resolve(&initial, 0, 1, read),
            Decision::CUSTOM
        );
    }

    #[test]
    fn deletion_accepts_shift_or_a_second_click_for_the_same_file_in_time() {
        assert_eq!(halljoy_curve_preset_delete_confirmed(0, 1, 1600, 1600), 1);
        assert_eq!(halljoy_curve_preset_delete_confirmed(0, 1, 1601, 1600), 0);
        assert_eq!(halljoy_curve_preset_delete_confirmed(0, 0, 100, 1600), 0);
        assert_eq!(halljoy_curve_preset_delete_confirmed(1, 0, 0, 1600), 1);
    }
}
