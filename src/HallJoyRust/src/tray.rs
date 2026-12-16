#[repr(C)]
#[derive(Default)]
pub struct State {
    hidden: u8,
    installed: u8,
    maximized: u8,
    paused: u8,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Modify,
    Add,
    Delete,
    Show,
    RestoreMinimized,
    ShowNormal,
    ShowMaximized,
}

impl State {
    pub fn hidden(&self) -> bool { self.hidden != 0 }
    pub fn installed(&self) -> bool { self.installed != 0 }

    pub fn icon_added(&mut self, added: bool) {
        self.installed = u8::from(added);
    }

    pub fn hide(&mut self, maximized: bool) {
        if self.installed != 0 {
            self.maximized = u8::from(maximized);
            self.hidden = 1;
        }
    }

    pub fn restore(&mut self, minimized: bool) -> Action {
        let was_hidden = self.hidden != 0;
        self.hidden = 0;
        if was_hidden {
            if self.maximized != 0 {
                Action::ShowMaximized
            } else {
                Action::ShowNormal
            }
        } else if minimized {
            Action::RestoreMinimized
        } else {
            Action::Show
        }
    }

    pub fn pause(&mut self, paused: bool) -> Action {
        let paused = u8::from(paused);
        if paused == self.paused {
            return Action::None;
        }
        self.paused = paused;
        if self.installed != 0 {
            Action::Modify
        } else {
            Action::None
        }
    }

    pub fn shell_restarted(&mut self) -> Action {
        self.installed = 0;
        if self.hidden != 0 {
            Action::Add
        } else {
            Action::None
        }
    }

    pub fn remove(&mut self) -> Action {
        let was_installed = self.installed != 0;
        self.installed = 0;
        if was_installed {
            Action::Delete
        } else {
            Action::None
        }
    }
}

/// Win32 operations can synchronously re-enter the window procedure. Return a
/// command first and let the caller perform the operation after this borrow ends.
#[unsafe(no_mangle)]
extern "C" fn halljoy_tray_event_v1(state: &mut State, event: u32, value: bool) -> u32 {
    let action = match event {
        1 => {
            state.icon_added(value);
            Action::None
        }
        2 => {
            state.hide(value);
            Action::None
        }
        3 => state.restore(value),
        4 => state.pause(value),
        5 => state.shell_restarted(),
        6 => state.remove(),
        _ => Action::None,
    };
    action as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hide_requires_an_icon_and_restore_preserves_maximize() {
        let mut state = State::default();
        state.icon_added(false);
        state.hide(true);
        assert_eq!(state.hidden, 0);
        state.icon_added(true);
        state.hide(true);
        assert_eq!(state.hidden, 1);
        assert_eq!(state.restore(false), Action::ShowMaximized);
        assert_eq!(state.hidden, 0);
        assert_eq!(state.remove(), Action::Delete);
        assert_eq!(state.remove(), Action::None);
        assert_eq!(state.restore(true), Action::RestoreMinimized);
    }

    #[test]
    fn restart_reinstalls_hidden_icon_and_keeps_pause_state() {
        let mut state = State::default();
        assert_eq!(state.pause(true), Action::None);
        state.icon_added(true);
        state.hide(false);
        assert_eq!(state.shell_restarted(), Action::Add);
        state.icon_added(true);
        assert_eq!(state.pause(true), Action::None);
        assert_eq!(state.pause(false), Action::Modify);
        assert_eq!(state.shell_restarted(), Action::Add);
        state.icon_added(false);
        assert_eq!(state.restore(false), Action::ShowNormal);
        assert_eq!(state.remove(), Action::None);
    }
}
