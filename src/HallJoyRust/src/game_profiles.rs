use std::{ffi::c_void, mem::size_of, slice};

const KEEP: i32 = -1;
const DEFAULT: i32 = -2;

fn same<T: Copy + Into<u32>>(a: &[T], b: &[T], fold: impl Fn(u32) -> u32) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(&left, &right)| {
            let (left, right) = (left.into(), right.into());
            left == right || fold(left) == fold(right)
        })
}

fn slash(unit: u32) -> bool {
    unit == u32::from(b'/') || unit == u32::from(b'\\')
}

fn score<T: Copy + Into<u32>>(
    path: &[T],
    file: &[T],
    title: &[T],
    rule_exe: &[T],
    rule_title: &[T],
    fold: impl Fn(u32) -> u32 + Copy,
) -> Option<i32> {
    let full = rule_exe.iter().any(|&unit| slash(unit.into()));
    if !same(if full { path } else { file }, rule_exe, fold) {
        return None;
    }
    if !rule_title.is_empty()
        && !title
            .windows(rule_title.len())
            .any(|part| same(part, rule_title, fold))
    {
        return None;
    }
    Some(2 * i32::from(full) + i32::from(!rule_title.is_empty()))
}

#[repr(C)]
#[derive(Default)]
struct WideText {
    data: *const c_void,
    length: usize,
}

impl WideText {
    unsafe fn units<T>(&self) -> Option<&[T]> {
        if self.length == 0 {
            return Some(&[]);
        }
        let data = self.data.cast::<T>();
        if data.is_null()
            || !data.is_aligned()
            || self.length > (isize::MAX as usize) / size_of::<T>()
        {
            return None;
        }
        // The adapter provides immutable wide-character storage through this call.
        Some(unsafe { slice::from_raw_parts(data, self.length) })
    }
}

#[repr(C)]
#[derive(Default)]
struct RuleView {
    exe: WideText,
    title: WideText,
}

type ReadRule = unsafe extern "C" fn(*const c_void, usize, *mut RuleView);
type FoldUnit = unsafe extern "C" fn(u32) -> u32;

unsafe fn matching_rule<T: Copy + Into<u32>>(
    path: &[T],
    title: &[T],
    count: usize,
    context: *const c_void,
    read_rule: ReadRule,
    fold: FoldUnit,
) -> i32 {
    if path.is_empty() {
        return KEEP;
    }
    let file = path
        .iter()
        .rposition(|&unit| slash(unit.into()))
        .map_or(path, |i| &path[i + 1..]);
    let mut best = KEEP;
    let mut best_score = -1;
    for index in 0..count {
        let mut rule = RuleView::default();
        // The callback fills a view of the current rule. Its strings outlive this scan.
        unsafe { read_rule(context, index, &mut rule) };
        let (Some(rule_exe), Some(rule_title)) = (unsafe { rule.exe.units::<T>() }, unsafe {
            rule.title.units::<T>()
        }) else {
            continue;
        };
        let rank = score(path, file, title, rule_exe, rule_title, |unit| unsafe {
            fold(unit)
        });
        if let Some(rank) = rank
            && rank > best_score
        {
            best = index as i32;
            best_score = rank;
            if rank == 3 {
                break;
            }
        }
    }
    best
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_game_profile_match(
    focus: *const RuleView,
    unit_width: u32,
    rule_count: usize,
    context: *const c_void,
    read_rule: Option<ReadRule>,
    fold: Option<FoldUnit>,
) -> i32 {
    let (Some(focus), Some(read_rule), Some(fold)) = (unsafe { focus.as_ref() }, read_rule, fold)
    else {
        return KEEP;
    };
    if rule_count > i32::MAX as usize {
        return KEEP;
    }
    // C++ wchar_t has the stated width. Both views use that width throughout.
    match unit_width {
        2 => match (unsafe { focus.exe.units::<u16>() }, unsafe {
            focus.title.units::<u16>()
        }) {
            (Some(path), Some(title)) => unsafe {
                matching_rule(path, title, rule_count, context, read_rule, fold)
            },
            _ => KEEP,
        },
        4 => match (unsafe { focus.exe.units::<u32>() }, unsafe {
            focus.title.units::<u32>()
        }) {
            (Some(path), Some(title)) => unsafe {
                matching_rule(path, title, rule_count, context, read_rule, fold)
            },
            _ => KEEP,
        },
        _ => KEEP,
    }
}

#[repr(C)]
#[derive(Default)]
struct ProfileState {
    game_pid: u32,
    own_focused: bool,
    left_manual_context: bool,
}

#[repr(C)]
struct Focus {
    pid: u32,
    rule: i32,
    has_exe: bool,
    own_window: bool,
}

#[repr(C)]
struct ProfileEvent {
    kind: u8,
    automatic: bool,
    manual: bool,
    keep_game: bool,
    focus: Focus,
    same_manual_process: bool,
    anchor_rule: i32,
    exited_pid: u32,
}

const ON_FOCUS: u8 = 0;
const GAME_EXIT: u8 = 1;
const REEVALUATE: u8 = 2;
const MANUAL_SELECTION: u8 = 3;
const RESUME_AFTER_MANUAL: u8 = 4;
const FORGET_GAME: u8 = 5;

impl ProfileState {
    fn choose(&mut self, event: &ProfileEvent) -> i32 {
        if event.focus.own_window || !event.focus.has_exe || !event.automatic || event.manual {
            return KEEP;
        }
        if event.focus.rule >= 0 {
            self.game_pid = event.focus.pid;
            return event.focus.rule;
        }
        if event.keep_game && self.game_pid != 0 {
            return KEEP;
        }
        self.game_pid = 0;
        DEFAULT
    }

    fn step(&mut self, event: &ProfileEvent) -> i32 {
        match event.kind {
            ON_FOCUS => {
                self.own_focused = event.focus.own_window;
                self.choose(event)
            }
            GAME_EXIT => {
                if event.exited_pid == 0 || event.exited_pid != self.game_pid {
                    return KEEP;
                }
                self.game_pid = 0;
                if !event.automatic || event.manual || self.own_focused {
                    return KEEP;
                }
                if event.focus.pid == event.exited_pid {
                    return DEFAULT;
                }
                self.choose(event)
            }
            REEVALUATE if !self.own_focused => self.choose(event),
            MANUAL_SELECTION => {
                self.left_manual_context = event.focus.own_window;
                KEEP
            }
            RESUME_AFTER_MANUAL => {
                if !event.automatic {
                    return KEEP;
                }
                if event.focus.own_window {
                    self.left_manual_context = true;
                    return KEEP;
                }
                if !event.focus.has_exe {
                    return KEEP;
                }
                let changed = !event.same_manual_process || event.focus.rule != event.anchor_rule;
                if event.focus.rule >= 0 && (self.left_manual_context || changed) {
                    return 1;
                }
                self.left_manual_context |= changed;
                KEEP
            }
            FORGET_GAME => {
                self.game_pid = 0;
                KEEP
            }
            _ => KEEP,
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_game_profile_step(
    state: *mut ProfileState,
    event: *const ProfileEvent,
) -> i32 {
    // The controller is UI-thread owned, and the event is borrowed for this call.
    if let (Some(state), Some(event)) = unsafe { (state.as_mut(), event.as_ref()) } {
        state.step(event)
    } else {
        KEEP
    }
}

const _: () = {
    assert!(size_of::<ProfileState>() == 8);
    assert!(size_of::<Focus>() == 12);
    assert!(size_of::<ProfileEvent>() == 28);
    assert!(std::mem::offset_of!(ProfileEvent, focus) == 4);
    assert!(std::mem::offset_of!(ProfileEvent, anchor_rule) == 20);
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_path_beats_a_title_only_filename_match() {
        let fold = |ch| u32::from((ch as u8).to_ascii_lowercase());
        let path = b"C:/Emu/Game.exe";
        let title = b"Loaded Game";
        assert_eq!(
            score(path, b"Game.exe", title, b"GAME.exe", b"GAME", fold),
            Some(1)
        );
        assert_eq!(
            score(path, b"Game.exe", title, b"c:/emu/game.exe", b"", fold),
            Some(2)
        );
        assert_eq!(
            score(
                path,
                b"Game.exe",
                title,
                b"c:/emu/game.exe",
                b"missing",
                fold
            ),
            None
        );
    }

    #[test]
    fn unrelated_exit_keeps_the_game_and_own_window_keeps_the_profile() {
        let mut state = ProfileState::default();
        let mut event = ProfileEvent {
            kind: ON_FOCUS,
            automatic: true,
            manual: false,
            keep_game: true,
            focus: Focus {
                pid: 3,
                rule: 4,
                has_exe: true,
                own_window: false,
            },
            same_manual_process: false,
            anchor_rule: KEEP,
            exited_pid: 0,
        };
        assert_eq!(state.step(&event), 4);
        event.focus.own_window = true;
        assert_eq!(state.step(&event), KEEP);
        event.kind = GAME_EXIT;
        event.exited_pid = 2;
        assert_eq!(state.step(&event), KEEP);
        assert_eq!(state.game_pid, 3);
        event.exited_pid = 3;
        assert_eq!(state.step(&event), KEEP);
        assert_eq!(state.game_pid, 0);
        event.kind = ON_FOCUS;
        event.focus = Focus {
            pid: 5,
            rule: KEEP,
            has_exe: true,
            own_window: false,
        };
        assert_eq!(state.step(&event), DEFAULT);
    }
}
