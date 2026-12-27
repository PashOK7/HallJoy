//! Optional shortcuts of the focused window: hold one key or press two chords.
//! They run only named interface actions, are off by default, and never reach
//! the operating system, the global shortcuts or a game.
use super::{*, games::shortcuts};

const SECTION: &str = "WindowActionsV1";
/// Hold time in milliseconds.
const HOLD_MS: u64 = 450;
/// Longest pause between the two chords, in milliseconds.
const SEQUENCE_MS: u64 = 750;
/// Accepted range of both times in settings, in milliseconds.
const TIME_MS: std::ops::RangeInclusive<u64> = 100..=5000;

#[derive(Clone, Debug, PartialEq)]
struct Rules {
    hold: String,
    hold_ms: u64,
    steps: [String; 2],
    gap_ms: u64,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            hold: "F8".into(), hold_ms: HOLD_MS,
            steps: ["Ctrl+K".into(), "Ctrl+T".into()], gap_ms: SEQUENCE_MS,
        }
    }
}

impl Rules {
    /// Damaged or ambiguous values use the documented defaults as one set.
    fn read(doc: &ProfileDocument) -> Self {
        let base = Self::default();
        let text = |key, value: &str| doc.get(SECTION, key).unwrap_or(value).trim().to_owned();
        let time = |key, value| doc.get(SECTION, key).and_then(|s| s.trim().parse().ok())
            .filter(|n| TIME_MS.contains(n)).unwrap_or(value);
        let sequence = text("Sequence1", &base.steps.join(","));
        let steps: Vec<_> = sequence.split(',').map(|s| s.trim().to_owned()).collect();
        let Ok(steps) = <[String; 2]>::try_from(steps) else { return base; };
        let rules = Self {
            hold: text("Hold1", &base.hold), hold_ms: time("Hold1Ms", base.hold_ms),
            steps, gap_ms: time("Sequence1TimeoutMs", base.gap_ms),
        };
        let valid = rules.chords().all(shortcuts::valid_chord) && !shortcuts::same_chord(&rules.hold, &rules.steps[0]);
        if valid { rules } else { base }
    }

    fn chords(&self) -> impl Iterator<Item = &str> {
        std::iter::once(&*self.hold).chain(self.steps.iter().map(|s| &**s))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    OpenTester,
    NextTheme,
}

enum Input<'a> {
    Down(&'a str),
    /// Key without modifiers: they may be released first.
    Up(&'a str),
}

#[derive(Default)]
struct Progress {
    held: Option<u64>,
    fired: bool,
    first_step: Option<u64>,
}

impl Progress {
    fn event(&mut self, rules: &Rules, now: u64, input: Input) -> Option<Action> {
        match input {
            Input::Up(key) => {
                if rules.hold.rsplit('+').next() == Some(key) {
                    self.held = None;
                    self.fired = false;
                }
                None
            }
            Input::Down(chord) => {
                let started = self.first_step.take().filter(|at| now.saturating_sub(*at) < rules.gap_ms);
                if started.is_some() {
                    self.held = None;
                    return shortcuts::same_chord(chord, &rules.steps[1]).then_some(Action::NextTheme);
                }
                if shortcuts::same_chord(chord, &rules.hold) {
                    if self.held.is_none() { self.held = Some(now); }
                } else {
                    self.held = None;
                    if shortcuts::same_chord(chord, &rules.steps[0]) { self.first_step = Some(now); }
                }
                None
            }
        }
    }

    /// Call after the events of a frame, so that a release wins over the timer.
    fn elapsed(&mut self, rules: &Rules, now: u64) -> Option<Action> {
        let due = !self.fired && self.held.is_some_and(|at| now.saturating_sub(at) >= rules.hold_ms);
        self.fired |= due;
        due.then_some(Action::OpenTester)
    }
}

#[derive(Default)]
pub(super) struct WindowActions {
    enabled: bool,
    rules: Rules,
    progress: Progress,
}

impl WindowActions {
    pub(super) fn read(global: &ProfileDocument) -> Self {
        Self {
            enabled: global.get(SECTION, "Enabled") == Some("1"),
            rules: Rules::read(global),
            progress: Progress::default(),
        }
    }
}

impl App {
    fn window_actions_conflict(&self) -> bool {
        self.actions.rules.chords().any(|chord| self.automatic.uses_chord(chord))
    }

    pub(super) fn window_actions(&mut self, ctx: &egui::Context, busy: bool) {
        if !self.actions.enabled { return; }
        let allowed = !busy && self.edit.is_none() && !self.automatic.capturing()
            && ctx.input(|i| i.focused && !i.key_pressed(egui::Key::Escape))
            && !egui::Popup::is_any_open(ctx) && ctx.memory(|m| m.top_modal_layer().is_none())
            && !self.window_actions_conflict();
        if !allowed {
            self.actions.progress = Progress::default();
            return;
        }
        let WindowActions { rules, progress, .. } = &mut self.actions;
        let mut actions = Vec::new();
        ctx.input(|i| {
            let now = (i.time * 1000.) as u64;
            for event in &i.events {
                let egui::Event::Key { key, modifiers, pressed, repeat, .. } = event else { continue };
                if *repeat { continue; }
                let chord = shortcuts::chord(*key, *modifiers);
                let input = if *pressed { Input::Down(chord.as_deref().unwrap_or("")) } else { Input::Up(key.name()) };
                actions.extend(progress.event(rules, now, input));
            }
            actions.extend(progress.elapsed(rules, now));
        });
        if progress.held.is_some() && !progress.fired { ctx.request_repaint(); }
        for action in actions {
            let result = match action {
                Action::OpenTester => { self.tab = Tab::Tester; Ok(()) }
                Action::NextTheme => self.change_theme((self.theme.saved + 1) % halljoy_mapping::ui_themes::THEMES.len()),
            };
            self.result(result);
            ctx.request_repaint();
        }
    }

    pub(super) fn window_actions_control(&mut self, ui: &mut egui::Ui) {
        let rules = &self.actions.rules;
        let label = tr("Window shortcuts: hold {0} for the tester, {1} then {2} for the next theme")
            .replace("{0}", &rules.hold).replace("{1}", &rules.steps[0]).replace("{2}", &rules.steps[1]);
        let mut enabled = self.actions.enabled;
        if ui.halljoy_check(&mut enabled, &label).changed() {
            let result = if enabled && self.window_actions_conflict() {
                Err(invalid(tr("This shortcut is already used by another command.")))
            } else {
                self.edit_preferences(|global| global.set(SECTION, "Enabled", u8::from(enabled)))
            };
            if result.is_ok() {
                self.actions.enabled = enabled;
                self.actions.progress = Progress::default();
            }
            self.result(result);
        }
        ui.add_space(8.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_fires_once_after_its_time_and_a_release_wins() {
        let rules = Rules::default();
        let mut p = Progress::default();
        assert_eq!(p.event(&rules, 10, Input::Down("F8")), None);
        assert_eq!(p.elapsed(&rules, 459), None);
        assert_eq!(p.elapsed(&rules, 460), Some(Action::OpenTester));
        assert_eq!(p.elapsed(&rules, 5000), None);
        p.event(&rules, 5001, Input::Up("F8"));
        p.event(&rules, 6000, Input::Down("F8"));
        p.event(&rules, 6450, Input::Up("F8"));
        assert_eq!(p.elapsed(&rules, 6450), None);
        // Another key cancels the hold.
        p.event(&rules, 7000, Input::Down("F8"));
        p.event(&rules, 7100, Input::Down(""));
        assert_eq!(p.elapsed(&rules, 8000), None);
    }

    #[test]
    fn sequence_needs_the_second_chord_in_time() {
        let rules = Rules::default();
        for (delay, chord, expected) in [
            (0, "Ctrl+T", Some(Action::NextTheme)), (749, "Ctrl+T", Some(Action::NextTheme)),
            (750, "Ctrl+T", None), (10, "Ctrl+P", None), (10, "", None),
        ] {
            let mut p = Progress::default();
            assert_eq!(p.event(&rules, 100, Input::Down("Ctrl+K")), None);
            assert_eq!(p.event(&rules, 100 + delay, Input::Down(chord)), expected, "{delay} {chord}");
            assert_eq!(p.event(&rules, 900 + delay, Input::Down("Ctrl+T")), None);
        }
    }

    #[test]
    fn settings_are_off_by_default_and_reject_ambiguous_chords() {
        let mut doc = ProfileDocument::default();
        assert!(!WindowActions::read(&doc).enabled);
        assert_eq!(Rules::read(&doc), Rules::default());
        doc.set(SECTION, "Hold1", "F9");
        doc.set(SECTION, "Hold1Ms", "700");
        doc.set(SECTION, "Sequence1", "Ctrl+J, Ctrl+L");
        doc.set(SECTION, "Sequence1TimeoutMs", "1");
        let rules = Rules::read(&doc);
        assert_eq!((rules.hold.as_str(), rules.hold_ms, rules.gap_ms), ("F9", 700, SEQUENCE_MS));
        assert_eq!(rules.steps, ["Ctrl+J", "Ctrl+L"]);
        for (key, value) in [("Hold1", "Ctrl+J"), ("Hold1", "a"), ("Sequence1", "Ctrl+J"), ("Sequence1", "Ctrl+J,Q")] {
            let mut damaged = doc.clone();
            damaged.set(SECTION, key, value);
            assert_eq!(Rules::read(&damaged), Rules::default(), "{key}={value}");
        }
    }
}
