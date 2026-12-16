//! One transaction per drop. Only the host owns storage and notifications.
use crate::{
    ACTION_COUNT, Configuration, KEY_COUNT, SIDE_COUNT,
    remap_drop::{Operation, halljoy_remap_key_drop},
};
pub const MIDI_BASE: usize = 0x1000;
pub const CLEAR: u32 = u32::MAX;

pub fn contains(c: &Configuration, a: usize, h: u16) -> bool {
    let k = h as usize;
    h != 0
        && k < KEY_COUNT
        && a < ACTION_COUNT
        && if a < SIDE_COUNT {
            crate::side_contains(&c.sides[a], h)
        } else {
            c.button_masks[a - SIDE_COUNT][k / 64] & (1u64 << (k % 64)) != 0
        }
}

#[repr(u32)]
#[derive(PartialEq, Eq, Debug)]
pub enum Edit {
    Cancel,
    Applied,
    Full,
}

/// Source zero denotes palette. Target zero denotes release outside the keyboard.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_edit_v1(
    c: &mut Configuration,
    action: u32,
    source: u16,
    target: u16,
    copy: bool,
    append: bool,
) -> Edit {
    if source.max(target) as usize >= KEY_COUNT || source == target {
        return Edit::Cancel;
    }
    if action == CLEAR && source != 0 && target == 0 {
        if !(0..ACTION_COUNT).any(|a| contains(c, a, source)) {
            return Edit::Cancel;
        }
        clear_key(c, source);
        return Edit::Applied;
    }
    let a = action as usize;
    if a >= ACTION_COUNT || (source != 0 && !contains(c, a, source)) {
        return Edit::Cancel;
    }
    let old = if source != 0 && target != 0 {
        (0..ACTION_COUNT).find(|&n| contains(c, n, target))
    } else {
        None
    };
    // Ctrl from the palette joins the group. From a key it copies the
    // existing binding, including its membership, without replacing peers.
    let join = source == 0 && copy && a < SIDE_COUNT;
    let (op, remove) = if source == 0 {
        (
            if append || join {
                Operation::Append
            } else {
                Operation::Replace
            },
            false,
        )
    } else {
        let p = halljoy_remap_key_drop(
            source,
            target,
            copy,
            append,
            a >= SIDE_COUNT,
            (8..SIDE_COUNT).contains(&a),
            old.is_some(),
            old == Some(a),
        );
        (p.operation, p.remove_source)
    };
    if op == Operation::Cancel {
        return Edit::Cancel;
    }
    // An append with no free slot is the only fallible case. A move frees
    // its source slot, and a swap frees both directions before inserting.
    if op == Operation::Append
        && !remove
        && a < SIDE_COUNT
        && !contains(c, a, target)
        && !c.sides[a].contains(&0)
    {
        return Edit::Full;
    }
    let member = |action: usize, hid: u16| {
        action < SIDE_COUNT && c.sides[action].contains(&(hid | crate::COMPOUND_KEY))
    };
    let compound = join || (source == 0 && !append) || member(a, source);
    let other_compound = old.is_some_and(|other| member(other, target));
    if remove {
        remove_action(c, a, source)
    }
    if op == Operation::Remove {
        return Edit::Applied;
    }
    if matches!(op, Operation::Replace | Operation::ClearAndAppend) {
        clear_key(c, target)
    }
    if op == Operation::Swap {
        let other = old.expect("occupied swap");
        remove_action(c, other, target);
        add(c, other, source, false, other_compound).expect("freed target");
    }
    add(c, a, target, op == Operation::Replace, compound).expect("capacity checked before mutation");
    Edit::Applied
}

#[repr(C)]
#[derive(Default, Debug, PartialEq, Eq)]
pub struct MidiEdit {
    pub source: u16,
    pub target: u16,
    pub write_source: bool,
    pub write_target: bool,
}

/// One publication, including both ends of a swap. An explicit assignment
/// clears the old QWERTY layers at exactly the endpoints it changes.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_midi_v1(
    source: u16,
    target: u16,
    code: u16,
    from: u16,
    to: u16,
    copy: bool,
    append: bool,
) -> MidiEdit {
    let mut result = MidiEdit::default();
    if source == target
        || source.max(target) as usize >= KEY_COUNT
        || !(1..=2066).contains(&code)
        || (source != 0 && from != code)
    {
        return result;
    }
    let plan = halljoy_remap_key_drop(
        source,
        target,
        copy,
        append,
        false,
        false,
        to != 0,
        code == to,
    );
    result.write_source = plan.remove_source;
    result.write_target = target != 0;
    if plan.operation == Operation::Swap {
        result.source = to;
    }
    if result.write_target {
        result.target = code;
    }
    result
}

fn add(config: &mut Configuration, action: usize, hid: u16, replace: bool, compound: bool) -> Result<(), ()> {
    if action < SIDE_COUNT {
        let keys = &mut config.sides[action];
        if replace {
            keys.fill(0);
        }
        let index = keys.iter().position(|&v| crate::side_hid(v) == hid)
            .or_else(|| keys.iter().position(|&v| v == 0)).ok_or(())?;
        if keys[index] == 0 || compound {
            keys[index] = if compound { hid | crate::COMPOUND_KEY } else { hid };
        }
    } else {
        let key = usize::from(hid);
        config.button_masks[action - SIDE_COUNT][key / 64] |= 1 << (key % 64);
    }
    Ok(())
}

fn remove_action(config: &mut Configuration, action: usize, hid: u16) {
    if action < SIDE_COUNT {
        let keys = &mut config.sides[action];
        if let Some(index) = keys.iter().position(|&key| crate::side_hid(key) == hid) {
            keys[index..].rotate_left(1);
            keys[crate::SIDE_CAPACITY - 1] = 0;
        }
    } else {
        let key = usize::from(hid);
        config.button_masks[action - SIDE_COUNT][key / 64] &= !(1 << (key % 64));
    }
}

pub(crate) fn clear_key(config: &mut Configuration, key: u16) {
    for action in 0..ACTION_COUNT {
        remove_action(config, action, key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn config() -> Configuration {
        Configuration {
            sides: [[0; 8]; 10],
            button_masks: [[0; crate::MASK_CHUNKS]; 15],
            snappy_joystick: 0,
            last_key_priority: 0,
            sensitivity: 1.,
        }
    }
    #[test]
    fn edit_move_copy_remove_swap_across_all_actions() {
        for a in 0..ACTION_COUNT {
            for b in 0..ACTION_COUNT {
                let mut c = config();
                let edit = |c: &mut Configuration, n: usize, s, t, copy, append| {
                    halljoy_remap_edit_v1(c, n as u32, s, t, copy, append)
                };
                assert_eq!(edit(&mut c, a, 0, 4, false, false), Edit::Applied);
                assert_eq!(edit(&mut c, b, 0, 246, false, true), Edit::Applied);
                assert_eq!(edit(&mut c, a, 4, 246, false, false), Edit::Applied);
                assert!(contains(&c, a, 246));
                if a != b {
                    assert!(contains(&c, b, 4));
                    assert!(!contains(&c, b, 246));
                }
                assert_eq!(edit(&mut c, a, 246, 0x483, true, true), Edit::Applied);
                assert!(contains(&c, a, 246) && contains(&c, a, 0x483));
                assert_eq!(edit(&mut c, a, 246, 0, false, false), Edit::Applied);
                assert!(!contains(&c, a, 246) && contains(&c, a, 0x483));
            }
        }
    }
    #[test]
    fn full_axis_and_stale_drags_do_not_destroy_bindings() {
        let mut c = config();
        c.sides[1] = [4, 5, 6, 7, 8, 9, 10, 11];
        let initial = c.sides;
        for (s, t, expected) in [
            (0, 44, Edit::Full),
            (4, 44, Edit::Full),
            (44, 45, Edit::Cancel),
            (4, 4, Edit::Cancel),
            (4, 0xffff, Edit::Cancel),
        ] {
            assert_eq!(halljoy_remap_edit_v1(&mut c, 1, s, t, true, true), expected);
            assert_eq!(initial, c.sides);
        }
        assert_eq!(
            halljoy_remap_edit_v1(&mut c, 1, 4, 44, false, true),
            Edit::Applied
        );
        assert_eq!(c.sides[1], [5, 6, 7, 8, 9, 10, 11, 44]);
    }
    #[test]
    fn midi_controls_notes_and_external_drop() {
        let edit = halljoy_remap_midi_v1;
        assert_eq!(
            edit(4, 44, 61, 61, 2051, false, false),
            MidiEdit {
                source: 2051,
                target: 61,
                write_source: true,
                write_target: true
            }
        );
        assert_eq!(edit(0, 245, 2066, 0, 0, false, false).target, 2066);
        assert!(!edit(4, 6, 61, 61, 72, true, false).write_source);
        assert_eq!(edit(4, 6, 61, 61, 72, false, true).source, 0);
        assert!(!edit(4, 0, 61, 61, 0, true, false).write_source);
        assert!(edit(4, 0, 61, 61, 0, false, false).write_source);
        assert_eq!(edit(4, 6, 61, 62, 0, false, false), MidiEdit::default());
    }
}
