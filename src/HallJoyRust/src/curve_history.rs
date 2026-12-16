use crate::curve_graph::Definition;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

const LIMIT: usize = 50;
const HISTORY_EPSILON: f32 = 1e-5;

pub(crate) fn same_curve(a: &Definition, b: &Definition, epsilon: f32) -> bool {
    a.linear == b.linear
        && a.invert == b.invert
        && a.points
            .iter()
            .zip(b.points)
            .all(|(a, b)| (a.x - b.x).abs() <= epsilon && (a.y - b.y).abs() <= epsilon)
        && a.weights
            .iter()
            .zip(b.weights)
            .all(|(a, b)| (*a - b).abs() <= epsilon)
}

#[derive(Default)]
struct History {
    undo: VecDeque<Definition>,
    redo: VecDeque<Definition>,
}

fn push(stack: &mut VecDeque<Definition>, value: Definition) {
    if stack
        .back()
        .is_some_and(|last| same_curve(last, &value, HISTORY_EPSILON))
    {
        return;
    }
    if stack.len() == LIMIT {
        stack.pop_front();
    }
    stack.push_back(value);
}

#[derive(Default)]
pub struct EditorHistory {
    revision: u64,
    targets: HashMap<u32, History>,
    captured_target: Option<u32>,
}

impl EditorHistory {
    fn sync(&mut self, revision: u64) {
        if self.revision != revision {
            self.revision = revision;
            self.targets.clear();
            self.captured_target = None;
        }
    }

    pub fn record(&mut self, target: u32, captured: bool, old: Definition, new: &Definition) {
        if !captured {
            self.captured_target = None;
        }
        if (captured && self.captured_target == Some(target))
            || same_curve(&old, new, HISTORY_EPSILON)
        {
            return;
        }

        let history = self.targets.entry(target).or_default();
        push(&mut history.undo, old);
        history.redo.clear();
        self.captured_target = captured.then_some(target);
    }

    pub fn available(&self, target: u32) -> u32 {
        self.targets.get(&target).map_or(0, |history| {
            u32::from(!history.undo.is_empty()) | (u32::from(!history.redo.is_empty()) << 1)
        })
    }

    pub fn peek(&self, target: u32, redo: bool) -> Option<Definition> {
        let history = self.targets.get(&target)?;
        let stack = if redo { &history.redo } else { &history.undo };
        stack.back().copied()
    }

    pub fn step(&mut self, target: u32, redo: bool, current: Definition) -> Option<Definition> {
        let history = self.targets.get_mut(&target)?;
        let (source, destination) = if redo {
            (&mut history.redo, &mut history.undo)
        } else {
            (&mut history.undo, &mut history.redo)
        };
        let next = source.pop_back()?;
        push(destination, current);
        self.captured_target = None;
        Some(next)
    }
}

thread_local! {
    static HISTORY: RefCell<EditorHistory> = RefCell::new(EditorHistory::default());
}

fn with_history<T>(revision: u64, f: impl FnOnce(&mut EditorHistory) -> T) -> T {
    HISTORY.with(|state| {
        let mut history = state.borrow_mut();
        history.sync(revision);
        f(&mut history)
    })
}

pub fn reset_curve(curve: &mut Definition) {
    let [start, _, _, end] = curve.points;
    curve.points[1].x = start.x + (end.x - start.x) / 3.0;
    curve.points[1].y = start.y + (end.y - start.y) / 3.0;
    curve.points[2].x = start.x + (end.x - start.x) * 2.0 / 3.0;
    curve.points[2].y = start.y + (end.y - start.y) * 2.0 / 3.0;
    curve.weights = [if curve.linear == 0 { 0.5 } else { 1.0 }; 2];
}

pub fn set_mode(curve: &mut Definition, linear: u32) {
    if curve.linear != linear && linear == 0 {
        curve.weights = [0.5; 2];
    }
    curve.linear = linear;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_history_record(
    revision: u64,
    target: u32,
    captured: u32,
    old: *const Definition,
    new: *const Definition,
) {
    with_history(revision, |history| {
        history.record(target, captured != 0, unsafe { *old }, unsafe { &*new });
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_curve_history_end_gesture(revision: u64) {
    with_history(revision, |history| history.captured_target = None);
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_curve_history_available(revision: u64, target: u32) -> u32 {
    with_history(revision, |history| history.available(target))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_history_step(
    revision: u64,
    target: u32,
    redo: u32,
    current: *const Definition,
    output: *mut Definition,
) -> u32 {
    with_history(revision, |history| {
        if let Some(next) = history.step(target, redo != 0, unsafe { *current }) {
            unsafe { output.write(next) };
            1
        } else {
            0
        }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_editor_same(
    a: *const Definition,
    b: *const Definition,
    epsilon: f32,
) -> u32 {
    same_curve(unsafe { &*a }, unsafe { &*b }, epsilon) as u32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_editor_reset(curve: *mut Definition) {
    reset_curve(unsafe { &mut *curve });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_editor_set_mode(curve: *mut Definition, linear: u32) {
    set_mode(unsafe { &mut *curve }, u32::from(linear != 0));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve_graph::Point;

    fn curve(output: f32) -> Definition {
        Definition {
            points: [
                Point { x: 0.1, y: 0.1 },
                Point { x: 0.4, y: 0.6 },
                Point { x: 0.6, y: 0.9 },
                Point { x: 0.9, y: output },
            ],
            weights: [0.3, 0.9],
            linear: 1,
            invert: 1,
        }
    }

    #[test]
    fn history_groups_a_drag_and_preserves_redo_until_an_actual_edit() {
        let mut history = EditorHistory::default();
        history.record(0, true, curve(1.0), &curve(0.9));
        history.record(0, true, curve(0.9), &curve(0.8));
        history.captured_target = None;
        history.record(0, true, curve(0.8), &curve(0.7));
        assert_eq!(history.step(0, false, curve(0.7)).unwrap().points[3].y, 0.8);
        history.record(0, false, curve(0.8), &curve(0.800001));
        assert_eq!(history.available(0), 3);
        assert_eq!(history.step(0, false, curve(0.8)).unwrap().points[3].y, 1.0);
        assert_eq!(history.step(0, true, curve(1.0)).unwrap().points[3].y, 0.8);
        history.record(0, false, curve(0.8), &curve(0.6));
        assert_eq!(history.available(0), 1);
    }

    #[test]
    fn history_isolates_targets_and_profile_revisions() {
        let mut history = EditorHistory::default();
        history.sync(10);
        for (target, output) in [(0, 0.9), (0x80000004, 0.8), (0x4000019a, 0.7)] {
            history.record(target, true, curve(output), &curve(0.5));
        }
        assert_eq!(history.available(0x400001b3), 0);
        assert_eq!(
            history.step(0x4000019a, false, curve(0.5)).unwrap().points[3].y,
            0.7
        );
        assert_eq!(
            history.step(0x80000004, false, curve(0.5)).unwrap().points[3].y,
            0.8
        );
        assert_eq!(history.step(0, false, curve(0.5)).unwrap().points[3].y, 0.9);
        history.sync(11);
        assert_eq!(history.available(0), 0);
        assert_eq!(history.available(0x4000019a), 0);
        assert!(history.captured_target.is_none());
    }

    #[test]
    fn history_caps_each_target_at_fifty_steps() {
        let mut history = EditorHistory::default();
        for index in 0..55 {
            history.record(
                0,
                false,
                curve(index as f32 / 100.0),
                &curve((index + 1) as f32 / 100.0),
            );
        }
        let mut current = curve(0.55);
        for index in (5..55).rev() {
            current = history.step(0, false, current).unwrap();
            assert_eq!(current.points[3].y, index as f32 / 100.0);
        }
        assert!(history.step(0, false, current).is_none());
    }

    #[test]
    fn reset_and_mode_keep_endpoints_and_inversion() {
        let mut value = curve(0.7);
        set_mode(&mut value, 0);
        assert_eq!(value.weights, [0.5; 2]);
        value.weights = [0.2, 0.4];
        set_mode(&mut value, 0);
        assert_eq!(value.weights, [0.2, 0.4]);
        reset_curve(&mut value);
        assert_eq!(value.weights, [0.5; 2]);
        assert!((value.points[1].x - (0.1 + 0.8 / 3.0)).abs() < 1e-6);
        assert!((value.points[2].y - 0.5).abs() < 1e-6);
        assert_eq!(value.points[0].y, 0.1);
        assert_eq!(value.points[3].y, 0.7);
        assert_eq!(value.invert, 1);
    }
}
