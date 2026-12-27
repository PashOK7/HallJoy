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
#[derive(Clone, Default)]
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForegroundWindow {
    pub pid: u32,
    pub path: String,
    pub title: String,
}

/// Native Rust entry points to the same rule ranking and focus policy as the Windows host.
#[derive(Clone, Default)]
pub struct Tracker {
    state: ProfileState,
    manual: bool,
    // Copy once on the shortcut, not on each frame's switch rollback checkpoint.
    anchor: Option<std::sync::Arc<ForegroundWindow>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Selection {
    Keep,
    Default,
    Match(usize),
}

pub fn best_match<'a>(
    path: &str,
    title: &str,
    rules: impl Iterator<Item = (&'a str, &'a str)>,
) -> Option<usize> {
    if path.is_empty() {
        return None;
    }
    // Keep the ASCII path allocation free. Fold Unicode before converting to
    // bytes, including length-changing case mappings in titles and folders.
    fn lower(s: &str) -> std::borrow::Cow<'_, str> {
        if s.is_ascii() { s.into() } else { s.to_lowercase().into() }
    }
    let path = lower(path);
    let title = lower(title);
    let file = path.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut best = None;
    let mut priority = -1;
    for (i, (exe, contains)) in rules.enumerate() {
        if let Some(rank) = score(
            path.as_bytes(),
            file.as_bytes(),
            title.as_bytes(),
            lower(exe).as_bytes(),
            lower(contains).as_bytes(),
            |u| (u as u8).to_ascii_lowercase().into(),
        ) {
            if rank > priority {
                priority = rank;
                best = Some(i);
            }
        }
    }
    best
}

impl Tracker {
    pub fn tracked(&self) -> u32 {
        self.state.game_pid
    }
    pub fn editing(&self) -> bool {
        self.manual
    }
    pub fn manual_selection(&mut self) {
        // The user selected a profile inside HallJoy. Resume on the next matched game.
        self.manual = true;
        self.anchor = None;
        self.state.left_manual_context = true;
        self.state.game_pid = 0;
    }
    /// A global shortcut can be used without giving HallJoy focus.
    pub fn manual_selection_at(&mut self, window: &ForegroundWindow) {
        self.manual_selection();
        if window.pid != 0 && !window.path.is_empty() {
            self.anchor = Some(std::sync::Arc::new(window.clone()));
            self.state.left_manual_context = false;
        }
    }

    pub fn update_window<'a>(
        &mut self,
        window: &ForegroundWindow,
        own_window: bool,
        rules: impl Iterator<Item = (&'a str, &'a str)> + Clone,
        keep_game: bool,
        exited_pid: u32,
    ) -> Selection {
        let rank = |w: &ForegroundWindow| {
            best_match(&w.path, &w.title, rules.clone())
                .and_then(|i| i.try_into().ok()).unwrap_or(KEEP)
        };
        // Rank the original title against the current catalog. A changing FPS
        // counter is the same context, a new emulator title rule may not be.
        let anchor = self.anchor.as_ref().filter(|w| {
            w.pid == window.pid && !own_window && !self.state.left_manual_context
                && (w.path.eq_ignore_ascii_case(&window.path)
                    || w.path.to_lowercase() == window.path.to_lowercase())
        }).map(|w| rank(w));
        let focus = Focus {
            pid: window.pid,
            rule: rank(window),
            has_exe: window.pid != 0 && !window.path.is_empty(),
            own_window,
        };
        self.advance(focus, anchor, keep_game, exited_pid)
    }

    pub fn update(
        &mut self,
        pid: u32,
        own_window: bool,
        matched: Option<usize>,
        keep_game: bool,
        exited_pid: u32,
    ) -> Selection {
        let focus = Focus {
            pid,
            rule: matched.and_then(|i| i.try_into().ok()).unwrap_or(KEEP),
            has_exe: pid != 0,
            own_window,
        };
        self.advance(focus, None, keep_game, exited_pid)
    }

    fn advance(
        &mut self,
        focus: Focus,
        anchor: Option<i32>,
        keep_game: bool,
        exited_pid: u32,
    ) -> Selection {
        let mut event = ProfileEvent {
            kind: ON_FOCUS,
            automatic: true,
            manual: self.manual,
            keep_game,
            focus,
            same_manual_process: anchor.is_some(),
            anchor_rule: anchor.unwrap_or(KEEP),
            exited_pid,
        };
        if self.manual {
            event.kind = RESUME_AFTER_MANUAL;
            if self.state.step(&event) == 1 {
                self.manual = false;
            }
            if !self.manual || self.state.left_manual_context {
                self.anchor = None;
            }
            event.manual = self.manual;
        }
        event.kind = ON_FOCUS;
        let mut result = self.state.step(&event);
        if exited_pid != 0 && exited_pid == self.state.game_pid {
            event.kind = GAME_EXIT;
            result = self.state.step(&event);
        }
        match result {
            DEFAULT => Selection::Default,
            KEEP => Selection::Keep,
            index => Selection::Match(index as usize),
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
    fn new_filename_rules_follow_other_installations_but_precise_rules_keep_priority() {
        let rules = [
            ("Игра.exe", ""),
            ("Игра.exe", "ГОНКИ"),
            (r"C:\Игры\Игра.EXE", "Гонки"),
        ];
        for (path, title, expected) in [
            (r"C:\ИГРЫ\игра.exe", "мои гонки", Some(2)),
            (r"D:\Games\ИГРА.EXE", "Мои Гонки", Some(1)),
            ("/tmp/игра.exe", "другой", Some(0)),
            ("/tmp/игра1.exe", "Гонки", None),
        ] {
            assert_eq!(best_match(path, title, rules.into_iter()), expected);
        }
    }

    #[test]
    fn desktop_focus_retains_manual_edits_until_a_game_and_tracks_exit() {
        let rules = [("emu", "Racer"), ("/opt/emu", ""), ("/opt/emu", "racer")];
        assert_eq!(
            best_match("/opt/emu", "Racer 2", rules.into_iter()),
            Some(2)
        );
        assert_eq!(
            best_match("/usr/bin/emu", "Racer 2", rules.into_iter()),
            Some(0)
        );
        let mut tracker = Tracker::default();
        tracker.manual_selection();
        assert_eq!(tracker.update(5, false, None, true, 0), Selection::Keep);
        assert!(tracker.editing());
        assert_eq!(
            tracker.update(8, false, Some(2), true, 0),
            Selection::Match(2)
        );
        assert!(!tracker.editing());
        assert_eq!(tracker.update(5, false, None, true, 0), Selection::Keep);
        assert_eq!(tracker.update(5, false, None, true, 8), Selection::Default);
        assert_eq!(tracker.tracked(), 0);
        assert_eq!(
            tracker.update(6, false, Some(1), false, 0),
            Selection::Match(1)
        );
        assert_eq!(tracker.update(7, true, None, false, 0), Selection::Keep);
        assert_eq!(tracker.update(9, false, None, false, 0), Selection::Default);
    }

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
