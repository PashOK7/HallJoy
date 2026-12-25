//! One command owner for real analog reports and the host's digital shortcut
//! path. The hot path contains slot numbers only. No UI, filesystem, device
//! calls or text allocations while holding the command lock.
use super::*;
use halljoy_mapping::input_shortcuts::{Command, Live, Plan};
use std::collections::VecDeque;
use std::sync::{MutexGuard, OnceLock, mpsc};

const CAPACITY: usize = 32;

struct State {
    keys: Live,
    commands: VecDeque<(bool, Command)>,
}
impl Default for State {
    fn default() -> Self {
        Self { keys: Live::default(), commands: VecDeque::with_capacity(CAPACITY) }
    }
}

#[derive(Default)]
pub(super) struct Commands {
    inner: Mutex<State>,
    enabled: AtomicBool,
    pub(super) wake: OnceLock<mpsc::SyncSender<()>>,
    #[cfg(windows)]
    pub(super) installed: AtomicBool,
}

impl Commands {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(super) fn enabled(&self) -> bool {
        self.enabled.load(std::sync::atomic::Ordering::Acquire)
    }

    pub(super) fn configure(&self, plan: Plan, baseline: Option<&Depths>) {
        let mut state = self.lock();
        state.commands.clear();
        state.keys.apply(plan, baseline.map(|d| d.as_slice()));
        self.enabled.store(plan.enabled(), std::sync::atomic::Ordering::Release);
    }

    pub(super) fn notify(&self) {
        if let Some(wake) = self.wake.get() { let _ = wake.try_send(()); }
    }

    pub(super) fn observe(&self, depths: Option<&Depths>) {
        if !self.enabled() { return; }
        let mut state = self.lock();
        let State { keys, commands } = &mut *state;
        // Preserve the analog edge during teardown. The same press may
        // still reach the digital hook while its reader is being cancelled.
        if PAUSE.load(Relaxed) { return; }
        let Some(depths) = depths else {
            keys.reset_analog();
            return;
        };
        let before = commands.len();
        keys.observe(depths, |event| {
            if commands.len() < CAPACITY { commands.push_back((false, event)); }
        });
        let changed = before != commands.len();
        drop(state);
        if changed { self.notify(); }
    }

    #[cfg(windows)]
    pub(super) fn seed(&self, hid: u16) { self.lock().keys.seed(hid as usize); }

    #[cfg(windows)]
    pub(super) fn digital(&self, hid: u16, down: bool, focused: bool) -> (bool, bool) {
        let paused = PAUSE.load(Relaxed);
        let mut s = self.lock();
        if s.keys.capturing() && !focused && down { return (false, false); }
        let (swallow, action) = s.keys.digital(hid as usize, down, paused);
        if let Some(action) = action && s.commands.len() < CAPACITY {
            s.commands.push_back((paused, action));
            (swallow, true)
        } else {
            (swallow, false)
        }
    }

    pub(super) fn pop(&self) -> Option<Command> {
        if !self.enabled() { return None; }
        let mut s = self.lock();
        let now = PAUSE.load(Relaxed);
        while let Some((paused, event)) = s.commands.pop_front() {
            if paused == now { return Some(event); }
        }
        None
    }

    pub(super) fn transition(&self) {
        let mut s = self.lock();
        s.commands.clear();
    }

    pub(super) fn released(&self) {
        self.lock().keys.reset_analog();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn one_press_survives_teardown_without_a_second_command() {
        let bus = Commands::default();
        let mut plan = Plan { active: 1, paused: 1, ..Default::default() };
        plan.codes[0] = 26;
        let mut d = [0.; halljoy_mapping::KEY_COUNT];
        bus.configure(plan, Some(&d));
        d[26] = 0.25;
        bus.observe(Some(&d));
        assert_eq!(bus.pop(), Some(Command::Run(0)));
        bus.transition();
        assert_eq!(bus.digital(26, true, false), (true, false));
        bus.released();
        assert_eq!(bus.digital(26, false, false), (true, false));
        assert_eq!(bus.pop(), None);
        assert_eq!(bus.digital(26, true, false), (true, true));
        assert_eq!(bus.pop(), Some(Command::Run(0)));
    }

    #[test]
    fn short_analog_commands_wake_even_a_hidden_window_and_never_replay_after_edits() {
        let bus = Commands::default();
        let mut plan = Plan { active: 1, ..Default::default() };
        plan.codes[0] = 26;
        let (tx, rx) = mpsc::sync_channel(1);
        bus.wake.set(tx).unwrap();
        let mut d = [0.; halljoy_mapping::KEY_COUNT];
        bus.configure(plan, Some(&d));
        for n in [0.2, 0.1, 0.9, 0., 0.4, 0.] {
            d[26] = n;
            bus.observe(Some(&d));
        }
        rx.try_recv().unwrap();
        assert_eq!(bus.pop(), Some(Command::Run(0)));
        assert_eq!(bus.pop(), Some(Command::Run(0)));
        assert_eq!(bus.pop(), None);
        d[26] = 0.5;
        bus.observe(Some(&d));
        bus.configure(Plan::default(), Some(&d));
        assert_eq!(bus.pop(), None);
        bus.configure(plan, Some(&d));
        bus.observe(Some(&d));
        assert_eq!(bus.pop(), None);
    }
}
