use std::ffi::c_void;

const KEY_COUNT: usize = 256;
const CAPTURE_FIRST: usize = 4;
const CAPTURE_LAST: usize = 231;
const FIRST_MODIFIER: usize = 224;
const MODIFIERS: std::ops::RangeInclusive<usize> = FIRST_MODIFIER..=CAPTURE_LAST;
const ACTION_COUNT: usize = 20;
const ANALOG_KEYS: usize = CAPTURE_LAST - CAPTURE_FIRST + 1;
const FIRED_CAPACITY: usize = 4;
const ESCAPE: usize = 41;
const ANALOG_ON: u32 = 120;
const ANALOG_OFF: u32 = 60;
const CAPTURE_CANCELLED: u32 = 0x10000;
const PASSED: u8 = 1;
const SWALLOWED: u8 = 2;

type Bindings = [u32; ACTION_COUNT];

fn key(binding: u32) -> usize {
    (binding & 255) as usize
}

fn mods(binding: u32) -> u32 {
    (binding >> 8) & 15
}

fn make(key: usize, modifiers: u32) -> u32 {
    key as u32 | modifiers << 8
}

fn valid_key(hid: usize) -> bool {
    (CAPTURE_FIRST..=CAPTURE_LAST).contains(&hid)
}

pub(crate) fn valid(binding: u32) -> bool {
    binding == 0
        || binding >> 12 == 0
            && valid_key(key(binding))
            && (!MODIFIERS.contains(&key(binding)) || mods(binding) == 0)
}

fn modifier(hid: usize) -> u32 {
    [2, 4, 1, 8][(hid - FIRST_MODIFIER) % 4]
}

fn modifiers_match(
    required: u32,
    main: usize,
    mut held: impl FnMut(usize) -> bool,
    bound: impl Fn(usize) -> bool,
) -> bool {
    let mut matched = 0;
    for hid in MODIFIERS {
        if hid == main || !held(hid) {
            continue;
        }
        let bit = modifier(hid);
        if required & bit != 0 {
            matched |= bit;
        } else if !bound(hid) {
            return false;
        }
    }
    matched == required
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Predicate {
    context: *mut c_void,
    test: extern "C" fn(*mut c_void, u32) -> bool,
}

trait Test: Copy {
    fn at(self, value: usize) -> bool;
}

impl Test for Predicate {
    fn at(self, value: usize) -> bool {
        (self.test)(self.context, value as u32)
    }
}

#[repr(C)]
struct Reader {
    context: *mut c_void,
    read: extern "C" fn(*mut c_void, u32) -> f32,
}

#[repr(C)]
struct Engine {
    digital: [u8; KEY_COUNT],
    analog: [u8; KEY_COUNT],
    route: [u8; KEY_COUNT],
    consumed: [u8; KEY_COUNT],
    stale: [u8; KEY_COUNT],
    latched: [u8; KEY_COUNT],
    capturing: u32,
    result: u32,
    pending_modifier: u32,
}

#[repr(u32)]
enum ResumeObservation {
    None = 0,
    Capture,
    AlreadyPressed,
    Unmatched,
    WrongModifiers = 5,
    NotApplicable,
    AnalogHeld,
}

impl Engine {
    fn pressed(&self, hid: usize) -> bool {
        self.digital[hid] != 0 || self.analog[hid] != 0
    }

    fn on_press(
        &mut self,
        hid: usize,
        bindings: &Bindings,
        applicable: impl Test,
        bound: impl Test,
    ) -> u32 {
        if self.stale[hid] != 0 {
            return 0;
        }
        if self.capturing != 0 {
            if MODIFIERS.contains(&hid) {
                if self.pending_modifier == 0 {
                    self.pending_modifier = hid as u32;
                }
                return 0;
            }
            let held = MODIFIERS
                .filter(|&m| self.pressed(m))
                .fold(0, |mask, m| mask | modifier(m));
            self.result = if hid == ESCAPE && held == 0 {
                CAPTURE_CANCELLED
            } else {
                make(hid, held)
            };
            self.cancel_capture();
            return 0;
        }

        for (index, &binding) in bindings.iter().enumerate() {
            if binding != 0
                && valid(binding)
                && key(binding) == hid
                && modifiers_match(mods(binding), hid, |m| self.pressed(m), |m| bound.at(m))
                && applicable.at(index + 1)
            {
                self.consumed[hid] = 1;
                self.latched[hid] = 1;
                return (index + 1) as u32;
            }
        }
        0
    }

    fn on_release(&mut self, hid: usize) {
        self.consumed[hid] = 0;
        self.stale[hid] = 0;
        if self.capturing != 0 && self.pending_modifier == hid as u32 {
            self.result = make(hid, 0);
            self.cancel_capture();
        }
    }

    fn digital(
        &mut self,
        hid: usize,
        down: bool,
        bindings: &Bindings,
        applicable: impl Test,
        bound: impl Test,
    ) -> (bool, u32) {
        if hid == 0 || hid >= KEY_COUNT {
            return (false, 0);
        }
        let was = self.pressed(hid);
        if down {
            let mut action = 0;
            if self.digital[hid] == 0 {
                self.digital[hid] = 1;
                self.latched[hid] = 0;
                if !was {
                    action = self.on_press(hid, bindings, applicable, bound);
                }
            }
            if self.route[hid] == 0 {
                self.route[hid] = if self.consumed[hid] != 0 {
                    SWALLOWED
                } else {
                    PASSED
                };
            }
            return (self.route[hid] == SWALLOWED, action);
        }

        let swallow = self.route[hid] == SWALLOWED;
        self.route[hid] = 0;
        self.digital[hid] = 0;
        if was && !self.pressed(hid) {
            self.on_release(hid);
        }
        (swallow, 0)
    }

    fn analog(
        &mut self,
        hid: usize,
        milli: f32,
        bindings: &Bindings,
        applicable: impl Test,
        bound: impl Test,
    ) -> u32 {
        if hid == 0 || hid >= KEY_COUNT {
            return 0;
        }
        let prev = self.analog[hid] != 0;
        let next = if prev {
            milli > ANALOG_OFF as f32
        } else {
            milli >= ANALOG_ON as f32
        };
        if milli <= ANALOG_OFF as f32 {
            self.latched[hid] = 0;
        }
        if next == prev {
            return 0;
        }
        let was = self.pressed(hid);
        self.analog[hid] = u8::from(next);
        if !was && next && self.latched[hid] == 0 {
            return self.on_press(hid, bindings, applicable, bound);
        }
        if was && !self.pressed(hid) {
            self.on_release(hid);
        }
        0
    }

    fn latch_focused_resume(
        &mut self,
        binding: u32,
        hid: usize,
        held: Predicate,
        bound: Predicate,
    ) -> bool {
        if self.capturing != 0
            || binding == 0
            || !valid(binding)
            || key(binding) != hid
            || !modifiers_match(mods(binding), hid, |m| held.at(m), |m| bound.at(m))
        {
            return false;
        }
        self.latched[hid] = 1;
        true
    }

    fn inspect_resume(
        &self,
        binding: u32,
        applicable: bool,
        bound: Predicate,
    ) -> ResumeObservation {
        let hid = key(binding);
        if !valid(binding) {
            ResumeObservation::None
        } else if self.capturing != 0 {
            ResumeObservation::Capture
        } else if self.digital[hid] != 0 {
            ResumeObservation::AlreadyPressed
        } else if self.analog[hid] != 0 {
            ResumeObservation::AnalogHeld
        } else if !modifiers_match(mods(binding), hid, |m| self.pressed(m), |m| bound.at(m)) {
            ResumeObservation::WrongModifiers
        } else if !applicable {
            ResumeObservation::NotApplicable
        } else {
            ResumeObservation::Unmatched
        }
    }

    fn seed(&mut self, hid: usize) {
        if hid == 0 || hid >= KEY_COUNT {
            return;
        }
        self.digital[hid] = 1;
        if self.route[hid] == 0 {
            self.route[hid] = PASSED;
        }
        self.stale[hid] = 1;
    }

    fn reset_analog(&mut self) {
        for hid in 0..KEY_COUNT {
            if self.analog[hid] != 0 {
                self.analog[hid] = 0;
                if !self.pressed(hid) {
                    self.on_release(hid);
                }
            }
        }
    }

    fn begin_capture(&mut self) {
        self.capturing = 1;
        self.result = 0;
        self.pending_modifier = 0;
        for hid in 0..KEY_COUNT {
            self.stale[hid] = u8::from(self.pressed(hid));
        }
    }

    fn cancel_capture(&mut self) {
        self.capturing = 0;
        self.pending_modifier = 0;
    }

    fn analog_keys(&self, bindings: &Bindings, keys: &mut [u8; ANALOG_KEYS]) -> usize {
        if self.capturing != 0 {
            for (slot, hid) in keys.iter_mut().zip(CAPTURE_FIRST..=CAPTURE_LAST) {
                *slot = hid as u8;
            }
            return keys.len();
        }
        let mut count = 0;
        let mut seen = [false; KEY_COUNT];
        for &binding in bindings {
            if binding != 0 && valid(binding) && !seen[key(binding)] {
                let hid = key(binding);
                seen[hid] = true;
                keys[count] = hid as u8;
                count += 1;
            }
        }
        if count != 0 {
            for hid in MODIFIERS.filter(|&hid| !seen[hid]) {
                keys[count] = hid as u8;
                count += 1;
            }
        }
        count
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_shortcut_control_v1(engine: &mut Engine, operation: u32, hid: u32) -> u32 {
    match operation {
        1 => engine.seed(hid as usize),
        2 => engine.reset_analog(),
        3 => engine.begin_capture(),
        4 => engine.cancel_capture(),
        5 => return std::mem::take(&mut engine.result),
        _ => {}
    }
    0
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_shortcut_digital_v1(
    engine: &mut Engine,
    hid: u32,
    down: bool,
    bindings: &Bindings,
    applicable: Predicate,
    bound: Predicate,
) -> u32 {
    let (swallow, action) = engine.digital(hid as usize, down, bindings, applicable, bound);
    action << 8 | u32::from(swallow)
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_shortcut_analog_v1(
    engine: &mut Engine,
    hid: u32,
    milli: u32,
    bindings: &Bindings,
    applicable: Predicate,
    bound: Predicate,
) -> u32 {
    engine.analog(hid as usize, milli as f32, bindings, applicable, bound)
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_shortcut_focus_resume_v1(
    engine: &mut Engine,
    binding: u32,
    hid: u32,
    held: Predicate,
    bound: Predicate,
) -> bool {
    engine.latch_focused_resume(binding, hid as usize, held, bound)
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_shortcut_resume_observation_v1(
    engine: &Engine,
    binding: u32,
    applicable: bool,
    bound: Predicate,
) -> u32 {
    engine.inspect_resume(binding, applicable, bound) as u32
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_shortcut_analog_keys_v1(
    engine: &Engine,
    bindings: &Bindings,
    keys: &mut [u8; ANALOG_KEYS],
) -> usize {
    engine.analog_keys(bindings, keys)
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_shortcut_poll_v2(
    engine: &mut Engine,
    bindings: &Bindings,
    applicable: Predicate,
    bound: Predicate,
    reader: Reader,
    actions: &mut [u8; FIRED_CAPACITY],
) -> usize {
    let mut keys = [0; ANALOG_KEYS];
    let len = engine.analog_keys(bindings, &mut keys);
    let mut count = 0;
    for &hid in &keys[..len] {
        let milli = (reader.read)(reader.context, u32::from(hid));
        let action = engine.analog(usize::from(hid), milli, bindings, applicable, bound);
        if action != 0 && count < actions.len() {
            actions[count] = action as u8;
            count += 1;
        }
    }
    count
}

/// A desktop command table. Slot numbers are internal to the owner of the
/// table and never persisted. Preserve the existing C layout separately.
pub const SLOTS: usize = ACTION_COUNT;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Plan {
    pub codes: [u32; SLOTS],
    pub active: u32,
    pub paused: u32,
    pub bound_modifiers: u8,
    pub capture: bool,
}

impl Plan {
    pub fn enabled(&self) -> bool { self.capture || self.active != 0 || self.paused != 0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Run(usize),
    Captured(u32),
    Cancel,
}

#[derive(Clone, Copy)]
struct Allowed(u32);

impl Test for Allowed {
    fn at(self, slot: usize) -> bool {
        slot != 0 && slot <= SLOTS && self.0 & (1 << (slot - 1)) != 0
    }
}
#[derive(Clone, Copy)]
struct Bound(u8);
impl Test for Bound {
    fn at(self, hid: usize) -> bool {
        MODIFIERS.contains(&hid) && self.0 & (1 << (hid - FIRST_MODIFIER)) != 0
    }
}

/// Safe entry points for the exact digital + analog engine used by the
/// reference host. Precompute the small observed set when bindings change.
pub struct Live {
    keys: Engine,
    plan: Plan,
    order: [u8; ANALOG_KEYS],
    count: usize,
    observed: [bool; KEY_COUNT],
}

impl Default for Live {
    fn default() -> Self {
        Self {
            keys: Engine {
                digital: [0; KEY_COUNT], analog: [0; KEY_COUNT], route: [0; KEY_COUNT],
                consumed: [0; KEY_COUNT], stale: [0; KEY_COUNT], latched: [0; KEY_COUNT],
                capturing: 0, result: 0, pending_modifier: 0,
            },
            plan: Plan::default(),
            order: [0; ANALOG_KEYS],
            count: 0,
            observed: [false; KEY_COUNT],
        }
    }
}

impl Live {
    pub fn apply(&mut self, plan: Plan, depths: Option<&[f32]>) {
        self.keys.cancel_capture();
        self.keys.result = 0;
        self.plan = plan;
        if plan.capture { self.keys.begin_capture(); }
        self.count = self.keys.analog_keys(&plan.codes, &mut self.order);
        // A modifier and a letter can arrive in the same matrix report.
        self.order[..self.count].sort_unstable_by_key(|hid| *hid < FIRST_MODIFIER as u8);
        self.observed.fill(false);
        for &hid in &self.order[..self.count] {
            self.observed[hid as usize] = true;
        }
        for hid in CAPTURE_FIRST..=CAPTURE_LAST {
            let down = self.observed[hid] && depths.and_then(|d| d.get(hid))
                .is_some_and(|v| v * 1000. >= ANALOG_ON as f32);
            if down { self.keys.analog[hid] = 1; }
            if !self.observed[hid] {
                self.keys.analog[hid] = 0;
                self.keys.latched[hid] = 0;
            }
            if self.keys.pressed(hid) { self.keys.stale[hid] = 1; }
            else { self.keys.stale[hid] = 0; }
        }
    }

    pub fn seed(&mut self, hid: usize) {
        if hid < KEY_COUNT && self.observed[hid] && !self.keys.pressed(hid) {
            self.keys.seed(hid);
        }
    }

    pub fn reset_analog(&mut self) { self.keys.reset_analog(); }

    pub fn capturing(&self) -> bool { self.plan.capture }

    fn result(&mut self, slot: u32) -> Option<Command> {
        match std::mem::take(&mut self.keys.result) {
            CAPTURE_CANCELLED => Some(Command::Cancel),
            0 if slot != 0 => Some(Command::Run(slot as usize - 1)),
            0 => None,
            code => Some(Command::Captured(code)),
        }
    }

    pub fn digital(&mut self, hid: usize, down: bool, paused: bool) -> (bool, Option<Command>) {
        if hid >= KEY_COUNT || !self.observed[hid] && self.keys.route[hid] == 0 {
            return (false, None);
        }
        let allowed = if self.plan.capture { 0 } else if paused { self.plan.paused } else { self.plan.active };
        let (swallow, slot) = self.keys.digital(
            hid, down, &self.plan.codes, Allowed(allowed), Bound(self.plan.bound_modifiers),
        );
        (swallow, self.result(slot))
    }

    pub fn observe(&mut self, depths: &[f32], mut send: impl FnMut(Command)) {
        let allowed = Allowed(if self.plan.capture { 0 } else { self.plan.active });
        for i in 0..self.count {
            let hid = self.order[i] as usize;
            let milli = depths.get(hid).copied().unwrap_or_default() * 1000.;
            let slot = self.keys.analog(hid, milli, &self.plan.codes, allowed, Bound(self.plan.bound_modifiers));
            if let Some(command) = self.result(slot) {
                send(command);
            }
        }
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;
    fn plan(code: u32) -> Plan {
        let mut plan = Plan { active: 1, paused: 1, ..Plan::default() };
        plan.codes[0] = code;
        plan
    }

    #[test]
    fn digital_ctrl_and_analog_w_share_a_press_and_release() {
        for ctrl in [224, 228] {
            let mut keys = Live::default();
            let mut depths = [0.; KEY_COUNT];
            keys.apply(plan(make(26, 2)), Some(&depths));
            assert_eq!(keys.digital(ctrl, true, false), (false, None));
            let mut fired = vec![];
            for value in [0.01, 0.119, 0.120, 0.10, 0.080, 0.6] {
                depths[26] = value;
                keys.observe(&depths, |e| fired.push(e));
            }
            assert_eq!(fired, [Command::Run(0)]);
            for down in [true, true, false] {
                assert_eq!(keys.digital(26, down, false), (true, None));
            }
            depths[26] = 0.060;
            keys.observe(&depths, |e| fired.push(e));
            depths[26] = 0.120;
            keys.observe(&depths, |e| fired.push(e));
            assert_eq!(fired, [Command::Run(0); 2]);
        }
    }

    #[test]
    fn capture_ignores_preheld_keys_and_works_without_a_digital_edge() {
        let mut keys = Live::default();
        let mut depths = [0.; KEY_COUNT];
        depths[4] = 0.5;
        let capture = Plan { capture: true, ..Plan::default() };
        keys.apply(capture, Some(&depths));
        keys.observe(&depths, |_| panic!());
        depths[228] = 0.5;
        depths[26] = 0.3;
        let mut result = vec![];
        keys.observe(&depths, |e| result.push(e));
        assert_eq!(result, [Command::Captured(make(26, 2))]);
        keys.apply(plan(make(26, 2)), Some(&depths));
        keys.observe(&depths, |_| panic!());
        assert_eq!(keys.digital(26, true, false).1, None);
        keys.digital(26, false, false);
        keys.reset_analog();
        keys.apply(capture, None);
        assert_eq!(keys.digital(229, true, false).1, None);
        assert_eq!(keys.digital(229, false, false).1, Some(Command::Captured(229)));
        keys.apply(capture, None);
        assert_eq!(keys.digital(41, true, false).1, Some(Command::Cancel));
    }

    #[test]
    fn resume_latches_until_neutral_and_blocked_modifiers_do_not_steal_a_chord() {
        let mut keys = Live::default();
        let mut p = plan(96);
        p.bound_modifiers = 1 << (225 - FIRST_MODIFIER);
        keys.apply(p, None);
        keys.digital(225, true, false);
        assert_eq!(keys.digital(96, true, true), (true, Some(Command::Run(0))));
        keys.reset_analog();
        assert_eq!(keys.digital(96, false, false), (true, None));
        let mut depths = [0.; KEY_COUNT];
        depths[96] = 0.9;
        keys.observe(&depths, |_| panic!("delayed telemetry re-paused the engine"));
        depths[96] = 0.;
        keys.observe(&depths, |_| panic!());
        assert_eq!(keys.digital(96, true, false), (true, Some(Command::Run(0))));
        keys.apply(Plan::default(), None);
        assert_eq!(keys.digital(96, false, false), (true, None));
        assert_eq!(keys.digital(96, true, false), (false, None));
    }
}
