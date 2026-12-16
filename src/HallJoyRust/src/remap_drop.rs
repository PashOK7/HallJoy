#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Cancel,
    Remove,
    Replace,
    Append,
    ClearAndAppend,
    Swap,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropPlan {
    pub operation: Operation,
    pub remove_source: bool,
}

impl DropPlan {
    const fn new(operation: Operation, remove_source: bool) -> Self {
        Self { operation, remove_source }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_key_drop(
    source: u16,
    target: u16,
    modifier_copy: bool,
    modifier_append: bool,
    is_button: bool,
    _is_trigger: bool,
    target_occupied: bool,
    same_action: bool,
) -> DropPlan {
    use Operation::*;
    let move_source = !modifier_copy;
    if source == 0 || target == source {
        return DropPlan::new(Cancel, false);
    }
    if target == 0 {
        return DropPlan::new(if move_source { Remove } else { Cancel }, move_source);
    }
    if modifier_append {
        return DropPlan::new(Append, move_source);
    }
    if move_source && target_occupied {
        if !same_action {
            return DropPlan::new(Swap, true);
        }
        if is_button {
            return DropPlan::new(Remove, true);
        }
    }
    let operation = if !is_button && move_source {
        ClearAndAppend
    } else if modifier_copy {
        Append
    } else {
        Replace
    };
    DropPlan::new(operation, move_source)
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaletteDrop {
    pub target: u16,
    pub append: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_palette_drop(
    target: u16,
    mouse_left: u16,
    shift: bool,
) -> PaletteDrop {
    PaletteDrop {
        target: if target == 0 && shift { mouse_left } else { target },
        append: target != 0 && shift,
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragPose {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub padding: f32,
}

/// Predict the visible destination in the same pad/action order as the key painter.
/// A hidden fifth binding is still allowed to commit, but has no snap target.
#[repr(C)]
#[derive(Debug, PartialEq, Eq)]
pub struct BadgeSlot {
    pub count: i32,
    pub slot: i32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_badge_slot(
    masks: &[u32; 4],
    pads: u32,
    pad: u32,
    action: u32,
    replaced: u32,
    operation: Operation,
    full_append: bool,
    has_midi: bool,
    incoming_midi: bool,
) -> BadgeSlot {
    let hidden = BadgeSlot { count: 0, slot: -1 };
    let mut count = 0;
    let mut slot = -1;
    for (index, &existing) in masks.iter().take(pads as usize).enumerate() {
        let mut mask = existing;
        if !incoming_midi && index as u32 == pad {
            let Some(bit) = 1u32.checked_shl(action) else { return hidden };
            match operation {
                Operation::Replace | Operation::ClearAndAppend => mask = bit,
                Operation::Append if full_append && mask & bit == 0 => return hidden,
                Operation::Append => mask |= bit,
                Operation::Swap => {
                    let Some(old) = 1u32.checked_shl(replaced) else { return hidden };
                    mask = (mask & !old) | bit;
                }
                Operation::Cancel | Operation::Remove => {}
            }
            if mask & bit != 0 {
                slot = count + (mask & (bit - 1)).count_ones() as i32;
            }
        }
        count += mask.count_ones() as i32;
    }
    if has_midi {
        if incoming_midi {
            slot = count;
        }
        count += 1;
    }
    if slot < 0 || slot >= 4 {
        hidden
    } else {
        BadgeSlot { count: count.min(4), slot }
    }
}

/// The transparent drag surface stays fixed. Only its glyph shrinks.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_drag_target(
    x: i32, y: i32, slot_size: i32, width: i32, height: i32,
) -> DragPose {
    let snapped = slot_size > 0;
    let size = if snapped { slot_size } else { width };
    DragPose {
        x: (x - (width - slot_size) / 2) as f32,
        y: (y - (height - slot_size) / 2) as f32,
        size: size as f32,
        padding: if snapped { 0.075 } else { 0.135 },
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_step_drag(
    current: &DragPose,
    target: &DragPose,
    elapsed: f32,
    snapped: bool,
) -> DragPose {
    let rate = if snapped { 24.0 } else { 18.0 };
    let blend = -(-rate * elapsed.clamp(0.0, 0.05)).exp_m1();
    let step = |from: f32, to: f32, tolerance: f32| {
        let next = from + (to - from) * blend;
        if (to - next).abs() <= tolerance { to } else { next }
    };
    DragPose {
        x: step(current.x, target.x, 0.125),
        y: step(current.y, target.y, 0.125),
        size: step(current.size, target.size, 0.125),
        padding: step(current.padding, target.padding, 0.001),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_drag_landed(current: &DragPose, target: &DragPose) -> bool {
    (current.x - target.x).abs() <= 0.125
        && (current.y - target.y).abs() <= 0.125
        && (current.size - target.size).abs() <= 0.125
        && (current.padding - target.padding).abs() <= 0.001
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_remap_hover_alpha(from: f32, elapsed_ms: u32, highlighted: bool) -> f32 {
    let (to, t) = if highlighted {
        (1.0, elapsed_ms as f32 * 3.0 / 115.0)
    } else {
        (0.0, elapsed_ms as f32 / 160.0)
    };
    if t >= 1.0 {
        return to;
    }
    from + (to - from) * (t * t * (3.0 - 2.0 * t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Operation::*;

    #[test]
    fn predicts_badge_order_capacity_and_midi_visibility() {
        let slot = |masks, op, full, midi, incoming| {
            halljoy_remap_badge_slot(&masks, 2, 1, 3, 1, op, full, midi, incoming)
        };
        let hidden = BadgeSlot { count: 0, slot: -1 };
        assert_eq!(slot([1, 18, 0, 0], Swap, false, true, false), BadgeSlot { count: 4, slot: 1 });
        assert_eq!(slot([1, 18, 0, 0], Append, false, true, false), BadgeSlot { count: 4, slot: 2 });
        assert_eq!(slot([1, 18, 0, 0], Replace, false, true, false), BadgeSlot { count: 3, slot: 1 });
        assert_eq!(slot([1, 18, 0, 0], Append, true, false, false), hidden);
        assert_eq!(slot([1, 8, 0, 0], Append, true, false, false), BadgeSlot { count: 2, slot: 1 });
        assert_eq!(slot([1, 18, 0, 0], Replace, false, true, true), BadgeSlot { count: 4, slot: 3 });
        assert_eq!(slot([3, 18, 0, 0], Replace, false, true, true), hidden);
        assert_eq!(slot([15, 0, 0, 0], Replace, false, false, false), hidden);
        assert_eq!(halljoy_remap_drag_target(-7, 42, 17, 46, 46),
            DragPose { x: -21.0, y: 28.0, size: 17.0, padding: 0.075 });
        assert_eq!(halljoy_remap_drag_target(-7, 42, 0, 46, 46),
            DragPose { x: -30.0, y: 19.0, size: 46.0, padding: 0.135 });
    }

    #[test]
    fn drag_position_and_size_share_the_same_progress_when_retargeted() {
        let start = DragPose { x: 0.0, y: 0.0, size: 46.0, padding: 0.135 };
        let snapped = DragPose { x: 120.0, y: -64.0, size: 18.0, padding: 0.075 };
        let mid = halljoy_remap_step_drag(&start, &snapped, 0.016, true);
        let progress = mid.x / snapped.x;
        assert!(progress > 0.0 && progress < 1.0);
        assert!((mid.size - (46.0 - 28.0 * progress)).abs() < 1e-5);
        assert!((mid.padding - (0.135 - 0.06 * progress)).abs() < 1e-6);
        let detached = halljoy_remap_step_drag(&mid, &start, 0.016, false);
        assert!(detached.size > mid.size && detached.size < start.size);
        let mut pose = mid;
        for _ in 0..80 {
            pose = halljoy_remap_step_drag(&pose, &snapped, 0.004, true);
        }
        assert_eq!(pose, snapped);
    }

    #[test]
    fn early_release_continues_from_the_last_visible_pose() {
        let start = DragPose { x: 30.0, y: 130.0, size: 46.0, padding: 0.135 };
        let target = DragPose { x: 105.0, y: 40.0, size: 17.0, padding: 0.075 };
        let release = halljoy_remap_step_drag(&start, &target, 0.008, true);
        assert!(!halljoy_remap_drag_landed(&release, &target));
        let next = halljoy_remap_step_drag(&release, &target, 0.008, true);
        assert!(release.x < next.x && next.x < target.x);
        assert!(release.size > next.size && next.size > target.size);
        let mut pose = next;
        for _ in 0..15 {
            pose = halljoy_remap_step_drag(&pose, &target, 0.02, true);
        }
        assert!(halljoy_remap_drag_landed(&pose, &target));
    }

    #[test]
    fn swapped_badges_grow_and_shrink_at_the_same_progress() {
        let a = DragPose { x: 38.0, y: 30.0, size: 31.0, padding: 0.087 };
        let b = DragPose { x: 120.0, y: 50.0, size: 16.0, padding: 0.075 };
        let a_target = DragPose { x: 112.0, y: 47.0, size: 18.0, padding: 0.075 };
        let b_target = DragPose { x: 23.0, y: 28.0, size: 36.0, padding: 0.075 };
        let moved_a = halljoy_remap_step_drag(&a, &a_target, 0.012, true);
        let moved_b = halljoy_remap_step_drag(&b, &b_target, 0.012, true);
        let progress_a = (moved_a.x - a.x) / (a_target.x - a.x);
        let progress_b = (moved_b.x - b.x) / (b_target.x - b.x);
        assert!((progress_a - progress_b).abs() < 1e-6);
        assert!((moved_a.size - (a.size + (a_target.size - a.size) * progress_a)).abs() < 1e-5);
        assert!((moved_b.size - (b.size + (b_target.size - b.size) * progress_b)).abs() < 1e-5);
        assert!(moved_a.size < a.size && moved_b.size > b.size);
    }

    #[test]
    fn hover_reverses_from_current_opacity_and_reaches_the_endpoints() {
        let lit = halljoy_remap_hover_alpha(0.0, 20, true);
        assert!(lit > 0.0 && lit < 1.0);
        assert_eq!(halljoy_remap_hover_alpha(lit, 0, false), lit);
        let fading = halljoy_remap_hover_alpha(lit, 80, false);
        assert!(fading > 0.0 && fading < lit);
        assert_eq!(halljoy_remap_hover_alpha(fading, 0, true), fading);
        assert_eq!(halljoy_remap_hover_alpha(lit, 160, false), 0.0);
        assert!(halljoy_remap_hover_alpha(0.0, 38, true) < 1.0);
        assert_eq!(halljoy_remap_hover_alpha(fading, 39, true), 1.0);
        assert_eq!(halljoy_remap_hover_alpha(1.0, 80, false), 0.5);
    }

    #[test]
    fn resolves_move_copy_append_and_swap() {
        let cases = [
            (0, false, false, false, false, false, false, Remove, true),
            (0, true, false, false, false, false, false, Cancel, false),
            (4, false, false, true, false, true, true, Cancel, false),
            (7, false, false, true, false, true, true, Remove, true),
            (7, false, false, true, false, true, false, Swap, true),
            (7, false, false, false, true, true, false, Swap, true),
            (7, false, false, false, false, true, false, Swap, true),
            (7, false, true, false, false, true, false, Append, true),
            (7, true, true, false, false, true, false, Append, false),
            (7, false, false, true, false, false, false, Replace, true),
            (7, true, false, true, false, true, false, Append, false),
            (7, false, false, false, true, false, false, ClearAndAppend, true),
            (7, true, false, false, true, false, false, Append, false),
            (7, false, false, false, false, false, false, ClearAndAppend, true),
            (7, true, false, false, false, false, false, Append, false),
        ];
        for (target, copy, shift, button, trigger, occupied, same, op, remove) in cases {
            assert_eq!(
                halljoy_remap_key_drop(4, target, copy, shift, button, trigger, occupied, same),
                DropPlan::new(op, remove),
            );
        }
    }

    #[test]
    fn palette_shift_appends_to_keys_or_binds_mouse_left() {
        let cases = [(4, false, 4, false), (4, true, 4, true), (0, true, 400, false), (0, false, 0, false)];
        for (target, shift, expected, append) in cases {
            assert_eq!(
                halljoy_remap_palette_drop(target, 400, shift),
                PaletteDrop { target: expected, append },
            );
        }
    }
}
