//! Bind only explicitly configured shortcuts. No keyboard polling or key history.
#[cfg(target_os = "linux")]
#[path = "../../HallJoyLinux/src/desktop_portal.rs"]
mod portal;
use super::*;
use halljoy_mapping::settings_pages as settings;
pub(in crate::desktop) struct ShortcutState {
    pub caption: String,
    pub clear: &'static str,
    pub waiting: bool,
    pub has_binding: bool,
    pub feedback: Option<&'static str>,
}

const PAUSE: [&str; 3] = ["Toggle", "Pause", "Resume"];
const BLOCK: [(&str, &str, Tab); 3] = [
    ("Main", "BlockKeysShortcut", Tab::Configuration),
    ("Window", "MidiBlockKeysShortcut", Tab::Midi),
    ("Window", "MouseBlockShortcut", Tab::Mouse),
];
fn block_key(action: &str) -> Option<(&'static str, &'static str, Tab)> {
    BLOCK.into_iter().find(|&(_, name, _)| name == action)
}
use std::collections::BTreeMap;
#[cfg_attr(target_os = "linux", path = "../../HallJoyLinux/src/desktop_x11_shortcuts.rs")]
#[cfg_attr(target_os = "macos", path = "../../HallJoyMac/src/shortcuts.rs")]
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod native;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use native::Registered;

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Bindings {
    pub(super) keys: BTreeMap<String, String>,
    pub(super) split: bool,
    pub(super) notify: bool,
    window_pause: bool,
}
impl Bindings {
    pub(super) fn read(doc: &ProfileDocument) -> io::Result<Self> {
        let get = |key: &str| doc.get("LinuxShortcuts", key).unwrap_or_default();
        let mut keys = BTreeMap::new();
        let count = get("Count").parse::<usize>().unwrap_or(0);
        if count > 1024 {
            return Err(invalid("Invalid shortcut count"));
        }
        for i in 0..count {
            let action = get(&format!("Action{i}"));
            let shortcut = get(&format!("Key{i}"));
            if action.is_empty()
                || (parse(shortcut).is_none() && settings::shortcut_code(shortcut).is_none())
                || keys.values().any(|k| k == shortcut)
                || keys
                    .insert(action.to_owned(), shortcut.to_owned())
                    .is_some()
            {
                return Err(invalid("Invalid shortcut"));
            }
        }
        Ok(Self {
            keys,
            split: get("Split") == "1",
            notify: get("Notify") == "1",
            window_pause: false,
        })
    }
    pub(super) fn write(&self, doc: &mut ProfileDocument) {
        let old = doc
            .get("LinuxShortcuts", "Count")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or_default()
            .min(1024);
        doc.set("LinuxShortcuts", "Count", self.keys.len());
        doc.set("LinuxShortcuts", "Split", u8::from(self.split));
        doc.set("LinuxShortcuts", "Notify", u8::from(self.notify));
        for (i, (action, key)) in self.keys.iter().enumerate() {
            doc.set("LinuxShortcuts", &format!("Action{i}"), action);
            doc.set("LinuxShortcuts", &format!("Key{i}"), key);
        }
        for i in self.keys.len()..old {
            doc.set("LinuxShortcuts", &format!("Action{i}"), "");
            doc.set("LinuxShortcuts", &format!("Key{i}"), "");
        }
    }
    pub(super) fn restore_pause(&mut self, doc: &ProfileDocument) {
        for (section, action, _) in BLOCK {
            self.keys.remove(action);
            if let Some(text) = doc.get(section, action)
                .and_then(|raw| raw.parse().ok()).and_then(settings::shortcut_text) {
                self.keys.insert(action.to_owned(), text);
            }
        }
        let Some(pause) = settings::Pause::read(doc) else {
            return;
        };
        self.window_pause = true;
        self.split = pause.split != 0;
        for action in PAUSE {
            self.keys.remove(action);
        }
        for (action, code) in PAUSE.into_iter().zip(pause.keys) {
            if let Some(key) = settings::shortcut_text(code) {
                self.keys.insert(action.to_owned(), key);
            }
        }
    }
    fn pause(&self) -> settings::Pause {
        settings::Pause {
            keys: PAUSE.map(|a| {
                self.keys
                    .get(a)
                    .and_then(|k| settings::shortcut_code(k))
                    .unwrap_or_default()
            }),
            split: self.split as u32,
        }
    }
    // Keep old Linux-only shortcuts until the user edits them. Once [Window]
    // owns pause, never echo it into a second file on profile changes.
    pub(super) fn for_catalog(&self) -> std::borrow::Cow<'_, Self> {
        if !self.window_pause && !self.keys.keys().any(|a| block_key(a).is_some()) {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut catalog = self.clone();
        catalog.keys.retain(|a, _| block_key(a).is_none());
        if self.window_pause {
            catalog.window_pause = false;
            catalog.split = false;
            for action in PAUSE {
                catalog.keys.remove(action);
            }
        }
        std::borrow::Cow::Owned(catalog)
    }
    fn conflict(&self, action: &str) -> bool {
        self.keys
            .get(action)
            .is_some_and(|key| self.keys.iter().any(|(a, k)| a != action && key == k))
    }
    fn active(&self, action: &str) -> bool {
        if cfg!(target_os = "android") && (block_key(action).is_some() || action == "Auto") {
            return false;
        }
        if (PAUSE.contains(&action) || block_key(action).is_some()) && self.conflict(action) {
            return false;
        }
        match action {
            "Toggle" => !self.split,
            "Pause" | "Resume" => self.split,
            _ => true,
        }
    }
}
fn parse(s: &str) -> Option<(u16, u32)> {
    let mut mods = 0;
    let mut parts = s.split('+').peekable();
    while let Some(k) = parts.next() {
        if parts.peek().is_some() {
            mods |= match k {
                "Ctrl" => 4,
                "Shift" => 1,
                "Alt" => 8,
                "Win" => 64,
                _ => return None,
            };
            continue;
        }
        let sym = match k {
            "Backspace" => 0xff08,
            "Tab" => 0xff09,
            "ArrowLeft" => 0xff51,
            "ArrowUp" => 0xff52,
            "ArrowRight" => 0xff53,
            "ArrowDown" => 0xff54,
            "PageUp" => 0xff55,
            "PageDown" => 0xff56,
            "Space" => 32,
            "Enter" => 0xff0d,
            "Home" => 0xff50,
            "End" => 0xff57,
            "Insert" => 0xff63,
            "Delete" => 0xffff,
            s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => {
                u32::from(s.as_bytes()[0].to_ascii_lowercase())
            }
            s => {
                0xffbd
                    + s.strip_prefix('F')?
                        .parse::<u32>()
                        .ok()
                        .filter(|n| (1..=24).contains(n))?
            }
        };
        if mods & 76 == 0 && !(0xffbe..=0xffd5).contains(&sym) {
            return None;
        }
        return Some((mods, sym));
    }
    None
}
/// A chord this application can store. Order of modifiers does not matter.
pub(in crate::desktop) fn valid_chord(text: &str) -> bool {
    parse(text).is_some()
}
pub(in crate::desktop) fn same_chord(a: &str, b: &str) -> bool {
    parse(a).is_some_and(|a| parse(b) == Some(a))
}
impl super::Automatic {
    /// Includes commands that are inactive now: they can become active later.
    pub(in crate::desktop) fn uses_chord(&self, chord: &str) -> bool {
        self.rules.shortcuts.keys.values().any(|key| same_chord(key, chord))
    }
    pub(in crate::desktop) fn capturing(&self) -> bool {
        self.shortcuts.capture.is_some()
    }
}
pub(in crate::desktop) fn chord(key: egui::Key, mods: egui::Modifiers) -> Option<String> {
    let mut text = String::new();
    if mods.ctrl {
        text.push_str("Ctrl+")
    }
    if mods.alt {
        text.push_str("Alt+")
    }
    if mods.shift {
        text.push_str("Shift+")
    }
    if mods.mac_cmd {
        text.push_str("Win+");
    }
    text.push_str(key.name());
    parse(&text).map(|_| text)
}
// Distinct submitted actions, not raw input, cross the UI boundary.
#[derive(Default)]
struct Hardware {
    bindings: Option<Bindings>,
    capture: Option<String>,
    actions: Vec<String>,
    modifiers: u8,
    enabled: bool,
    midi: bool,
    #[cfg(windows)]
    installed: bool,
}

impl App {
    // Reconcile after drawing: the very click that arms capture, opens a text
    // field or cancels an edit must invalidate any events for the previous plan.
    pub(in crate::desktop) fn sync_commands(&mut self, ctx: &egui::Context) {
        use halljoy_mapping::input_shortcuts::{Plan, SLOTS};
        if self.automatic.rules.shortcuts.keys.is_empty()
            && self.automatic.shortcuts.capture.is_none()
            && !self.automatic.shortcuts.hardware.enabled
        { return; }
        let blocked = self.secondary_dialog() || self.edit.is_some()
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer().is_some() || self.typing.iter().any(|id| m.has_focus(*id)));
        let bindings = &self.automatic.rules.shortcuts;
        let runtime = &mut self.automatic.shortcuts;
        if blocked || !ctx.input(|i| i.focused) { runtime.capture = None; }
        let current = &mut runtime.hardware;
        #[cfg(windows)]
        { current.installed = self.engine.global_commands(); }
        let enabled = !blocked && (!bindings.keys.is_empty() || runtime.capture.is_some());
        if !enabled && !current.enabled { return; }
        let midi = self.midi.is_some();
        let mut modifiers = current.modifiers;
        if self.filter_dirty || !current.enabled || current.bindings.as_ref() != Some(bindings) {
            modifiers = 0;
            let pads = &self.action_indexes[..pad_count(&self.document)];
            for m in 0..8 {
                if pads.iter().any(|index| index.mask(224 + m) != 0) { modifiers |= 1 << m; }
            }
        }
        if current.enabled == enabled && current.modifiers == modifiers && current.midi == midi
            && current.capture == runtime.capture && current.bindings.as_ref() == Some(bindings)
        { return; }
        let mut plan = Plan { bound_modifiers: modifiers, capture: runtime.capture.is_some(), ..Default::default() };
        current.actions.clear();
        if enabled && !plan.capture {
            for (action, text) in &bindings.keys {
                let Some(code) = settings::shortcut_code(text) else { continue };
                if !bindings.active(action) || bindings.conflict(action)
                    || action == "MidiBlockKeysShortcut" && !midi
                    || !matches!(action.as_str(), "Next" | "Auto" | "Toggle" | "Pause" | "Resume")
                        && block_key(action).is_none() && !action.starts_with("Profile/")
                { continue; }
                let index = current.actions.len();
                if index == SLOTS { break; }
                plan.codes[index] = code;
                if action != "Resume" { plan.active |= 1 << index; }
                if matches!(action.as_str(), "Resume" | "Toggle") { plan.paused |= 1 << index; }
                current.actions.push(action.clone());
            }
        }
        current.enabled = enabled;
        current.capture = runtime.capture.clone();
        current.bindings = Some(bindings.clone());
        current.modifiers = modifiers;
        current.midi = midi;
        if let Err(e) = self.engine.set_commands(plan) { self.result(Err(e)); }
    }
}

#[derive(Default)]
pub(in crate::desktop) struct Runtime {
    pub(super) capture: Option<String>,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    registered: Option<Registered>,
    #[cfg(target_os = "linux")]
    portal: Option<portal::Portal>,
    configured: Option<Bindings>,
    hardware: Hardware,
    last: Option<(String, bool, Instant)>,
    pub(super) toast: Option<(Instant, String)>,
}
impl Runtime {
    fn confirmed(&self, action: &str) -> Option<String> {
        #[cfg(target_os = "linux")]
        if let Some(portal) = &self.portal {
            return portal.label(action);
        }
        let _ = action;
        None
    }

    fn via_portal(&self) -> bool {
        #[cfg(target_os = "linux")]
        if self.portal.is_some() {
            return true;
        }
        false
    }

    fn poll(&self) -> Option<String> {
        #[cfg(target_os = "linux")]
        if let Some(portal) = &self.portal {
            return portal.poll();
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        { self.registered.as_ref().and_then(Registered::poll) }
        #[cfg(any(windows, target_os = "android"))]
        { None }
    }

    fn global(&self, action: &str) -> bool {
        #[cfg(windows)]
        if self.hardware.installed && self.hardware.actions.iter().any(|a| a == action) { return true; }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if self.registered.as_ref().is_some_and(|r| r.active(action)) { return true; }
        self.confirmed(action).is_some()
    }

    // Only coalesce two reports of the same chord from different sources,
    // such as a portal activation and an egui key press in the focused app.
    fn accept(&mut self, action: &str, global: bool, now: Instant) -> bool {
        if self.last.as_ref().is_some_and(|(previous, origin, when)| {
            previous == action && *origin != global
                && now.saturating_duration_since(*when) < Duration::from_millis(210)
        }) {
            self.last = None;
            return false;
        }
        self.last = Some((action.to_owned(), global, now));
        true
    }
}

impl App {
    pub(in crate::desktop) fn shortcuts(&mut self, ctx: &egui::Context, typing: bool) {
        let bindings = &self.automatic.rules.shortcuts;
        let runtime = &mut self.automatic.shortcuts;
        if runtime.capture.is_some() {
            // Let the editor see previously registered chords too.
            if !runtime.via_portal() && runtime.configured.take().is_some() {
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                if let Some(keys) = &mut runtime.registered { keys.apply(&Bindings::default()); }
            }
            runtime.last = None;
        } else if runtime.configured.as_ref() != Some(bindings) {
            #[cfg(target_os = "linux")]
            if crate::native_wayland() {
                runtime.registered = None;
                runtime.portal = (!bindings.keys.is_empty())
                    .then(|| portal::Portal::open(bindings, ctx)).flatten();
            }
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            if !crate::native_wayland() {
                #[cfg(target_os = "linux")]
                { runtime.portal = None; }
                if runtime.registered.is_none() && !bindings.keys.is_empty() {
                    runtime.registered = Registered::new(ctx);
                }
                if let Some(keys) = &mut runtime.registered { keys.apply(bindings); }
            }
            runtime.last = None;
            runtime.configured = Some(bindings.clone());
        }
        use halljoy_mapping::input_shortcuts::Command;
        let hardware = self.engine.pop_command();
        if hardware.is_some() { ctx.request_repaint(); }
        let global = if hardware.is_none() { runtime.poll() } else { None };
        let from_global = global.is_some();
        if from_global {
            // A burst may have queued multiple activations in one frame.
            ctx.request_repaint();
        }
        let same_page = runtime.capture.as_deref().is_none_or(|action| {
            self.tab
                == if let Some((_, _, page)) = block_key(action) {
                    page
                } else if PAUSE.contains(&action) {
                    Tab::Global
                } else {
                    Tab::Profiles
                }
        });
        if !settings::halljoy_capture_allowed_v1(
            runtime.capture.is_none() || ctx.input(|i| i.focused),
            typing || self.edit.is_some(),
            egui::Popup::is_any_open(ctx) || ctx.memory(|m| m.top_modal_layer().is_some()),
            same_page,
        ) {
            runtime.capture = None;
            return;
        }
        let pressed = ctx.input(|i| {
            i.events.iter().find_map(|e| {
                if let egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat: false,
                    ..
                } = e
                {
                    Some((*key, *modifiers))
                } else {
                    None
                }
            })
        });
        if let Some(action) = runtime.capture.clone() {
            if !ctx.input(|i| i.focused) || hardware == Some(Command::Cancel)
                || pressed.is_some_and(|(key, _)| key == egui::Key::Escape)
            {
                runtime.capture = None;
                return;
            }
            let captured = if let Some(Command::Captured(code)) = hardware {
                settings::shortcut_text(code)
            } else {
                // A local keyboard can still be used without the OS event source.
                pressed.and_then(|(key, mods)| chord(key, mods))
            };
            if let Some(chord) = captured {
                let mut rules = self.automatic.rules.clone();
                if rules
                    .shortcuts
                    .keys
                    .iter()
                    .any(|(a, k)| a != &action && (k == &chord
                        || settings::shortcut_code(k).is_some_and(|c| Some(c) == settings::shortcut_code(&chord))))
                {
                    // Re-arm the detector after rejecting a captured chord.
                    runtime.hardware.capture = None;
                    self.notice = Some((
                        true,
                        tr("This shortcut is already used by another command.").to_owned(),
                    ));
                    return;
                }
                let pause = PAUSE.contains(&action.as_str());
                let block = block_key(&action);
                if (pause || block.is_some()) && settings::shortcut_code(&chord).is_none() {
                    return;
                }
                if action.starts_with("Profile/")
                    && !rules.shortcuts.keys.contains_key(&action)
                    && rules
                        .shortcuts
                        .keys
                        .keys()
                        .filter(|k| k.starts_with("Profile/"))
                        .count()
                        >= profile_catalog::MAX_KEYS
                {
                    runtime.capture = None;
                    self.result(Err(invalid(tr(
                        "At most 12 profiles can have their own shortcut.",
                    ))));
                    return;
                }
                rules.shortcuts.keys.insert(action, chord);
                runtime.capture = None;
                let result = if let Some((section, key, _)) = block {
                    self.commit_block(section, key, rules.shortcuts)
                } else if pause {
                    self.commit_pause(rules.shortcuts)
                } else {
                    self.automatic.commit(&self.store, rules)
                };
                self.result(result);
            }
            return;
        }
        let local = pressed.and_then(|(key, mods)| chord(key, mods));
        let action = global.or_else(|| {
            if let Some(Command::Run(index)) = hardware {
                return runtime.hardware.actions.get(index).cloned();
            }
            #[cfg(windows)]
            if self.engine.global_commands() { return None; }
            let key = local?;
            if let Some((action, _)) = bindings
                .keys
                .iter()
                .find(|(a, k)| bindings.active(a) && **k == key)
            {
                return Some(action.clone());
            }
            None
        });
        let Some(action) = action else { return };
        if !bindings.active(&action) || bindings.conflict(&action) { return; }
        if self.live.paused && !matches!(action.as_str(), "Toggle" | "Resume") { return; }
        if !runtime.accept(&action, from_global, Instant::now()) { return; }
        match action.as_str() {
            "Toggle" => self.engine.set_paused(!self.live.paused),
            "Pause" => self.engine.set_paused(true),
            "Resume" => self.engine.set_paused(false),
            #[cfg(not(target_os = "android"))]
            "Auto" => self.auto_action(true),
            "BlockKeysShortcut" => self.flip_block("Input", "BlockBoundKeys"),
            "MidiBlockKeysShortcut" if self.midi.is_some() => self.flip_block("Midi", "BlockBoundKeys"),
            "MouseBlockShortcut" => self.flip_block("Input", "BlockBoundMouseButtons"),
            _ => {
                let selected = if action == "Next" {
                    let n = self
                        .names
                        .iter()
                        .position(|v| v == &self.active)
                        .unwrap_or(0);
                    self.names.get((n + 1) % self.names.len().max(1)).cloned()
                } else {
                    action
                        .strip_prefix("Profile/")
                        .filter(|name| self.names.iter().any(|n| n == name))
                        .map(str::to_owned)
                };
                if let Some(profile) = selected {
                    let result = self.activate(profile);
                    if result.is_ok() {
                        self.automatic.manual()
                    }
                    self.result(result);
                }
            }
        }
    }
    fn shortcut_state(&self, action: &str) -> ShortcutState {
        let bound = self.automatic.rules.shortcuts.keys.get(action);
        let has_binding = bound.is_some();
        let confirmed = self.automatic.shortcuts.confirmed(action);
        let waiting = self.automatic.shortcuts.capture.as_deref() == Some(action);
        let shortcut = if waiting {
            tr("Press shortcut...")
        } else {
            confirmed.as_deref().or_else(|| bound.map(String::as_str))
                .unwrap_or_else(|| tr("Set shortcut"))
        };
        let clear_label = if waiting { tr("Cancel") } else { tr("Clear") };
        let feedback = if waiting {
            Some(tr(if cfg!(windows) { "Press keys... (Esc cancels)" } else { "Ctrl / Alt + key, F1–F24 · Esc" }))
        } else if has_binding && !self.automatic.shortcuts.global(action) {
            Some(tr("Shortcut active only in HallJoy"))
        } else {
            None
        };
        ShortcutState {
            caption: shortcut.to_owned(), clear: clear_label, waiting, has_binding, feedback,
        }
    }

    pub(in crate::desktop) fn block_state(&self, index: usize) -> ShortcutState {
        self.shortcut_state(BLOCK[index].1)
    }

    pub(in crate::desktop) fn cancel_block_capture(&mut self, index: usize) {
        if self.automatic.shortcuts.capture.as_deref() == Some(BLOCK[index].1) {
            self.automatic.shortcuts.capture = None;
        }
    }

    pub(in crate::desktop) fn block_buttons(
        &mut self, ui: &mut egui::Ui, index: usize, state: &ShortcutState, set: Rect, clear: Rect,
    ) {
        self.shortcut_buttons(ui, BLOCK[index].1, state, set, clear);
    }

    fn shortcut_buttons(
        &mut self, ui: &mut egui::Ui, action: &str, state: &ShortcutState, set: Rect, clear: Rect,
    ) {
        let (waiting, has_binding) = (state.waiting, state.has_binding);
        let shortcut = &state.caption;
        let clear_label = state.clear;
        if widgets::button(ui, set, action, shortcut, true) {
            self.automatic.shortcuts.capture = (!waiting).then(|| action.to_owned());
        }
        if widgets::button(
            ui,
            clear,
            &format!("clear-{action}"),
            clear_label,
            waiting || has_binding,
        ) {
            if waiting {
                self.automatic.shortcuts.capture = None;
                return;
            }
            let mut rules = self.automatic.rules.clone();
            rules.shortcuts.keys.remove(action);
            self.automatic.shortcuts.capture = None;
            let result = if let Some((section, key, _)) = block_key(action) {
                self.commit_block(section, key, rules.shortcuts)
            } else {
                self.automatic.commit(&self.store, rules)
            };
            self.result(result);
        }
    }

    pub(in crate::desktop) fn shortcut_row(
        &mut self,
        ui: &mut egui::Ui,
        action: &str,
        label: &str,
    ) {
        let state = self.shortcut_state(action);
        let clear_label = state.clear;
        let text = if !label.is_empty() { tr(label) } else { "" };
        let page = SettingsPage::new(ui);
        let pair = halljoy_mapping::profiles_page::halljoy_profiles_pair_v1(
            page.dpi,
            page.width,
            page.measure(ui, text),
            page.measure(ui, clear_label),
            0,
        );
        ui.add_space(pair.height as f32 / page.pixels);
        if !text.is_empty() {
            widgets::caption(ui, page.at(pair.label), text)
        }
        let clear = page.at(pair.clear);
        let set = page.at(pair.field);
        self.shortcut_buttons(ui, action, &state, set, clear);
        if let Some(message) = state.feedback {
            widgets::ink_label(ui, message, widgets::MUTED);
        }
    }
    #[cfg(test)]
    pub(in crate::desktop) fn arm_block_test(&mut self, index: usize) {
        self.automatic.shortcuts.capture = Some(BLOCK[index].1.to_owned());
    }
    #[cfg(test)]
    pub(in crate::desktop) fn arm_pause_test(&mut self) {
        self.automatic.shortcuts.capture = Some(PAUSE[0].to_owned());
    }
    #[cfg(test)]
    pub(in crate::desktop) fn pause_test_capturing(&self) -> bool {
        self.automatic.shortcuts.capture.is_some()
    }
    pub(in crate::desktop) fn pause_split(&self) -> bool {
        self.automatic.rules.shortcuts.split
    }

    fn flip_block(&mut self, section: &str, key: &str) {
        let mut doc = self.document.clone();
        doc.set(section, key, u8::from(self.document.get(section, key) != Some("1")));
        let result = self.save(doc);
        self.result(result);
    }

    fn commit_block(&mut self, section: &str, key: &str, bindings: Bindings) -> io::Result<()> {
        let code = bindings.keys.get(key).and_then(|v| settings::shortcut_code(v)).unwrap_or(0);
        self.edit_preferences(|global| global.set(section, key, code))?;
        self.automatic.rules.shortcuts = bindings;
        Ok(())
    }

    fn commit_pause(&mut self, mut bindings: Bindings) -> io::Result<()> {
        let pause = bindings.pause();
        self.edit_preferences(|global| pause.write(global))?;
        bindings.window_pause = true;
        self.automatic.rules.shortcuts = bindings;
        Ok(())
    }
    pub(in crate::desktop) fn pause_controls(
        &mut self,
        ui: &mut egui::Ui,
        page: &SettingsPage,
        plan: &settings::Global,
    ) {
        let bind = &self.automatic.rules.shortcuts;
        let mut split = bind.split;
        let previous = PAUSE
            .iter()
            .position(|a| Some(*a) == self.automatic.shortcuts.capture.as_deref())
            .map_or(-1, |i| i as i32);
        let mut request = None;
        if page
            .child(ui, "pause-split", plan.split)
            .halljoy_check(&mut split, tr("Use separate Pause and Resume keys"))
            .changed()
        {
            request = Some(6);
        }
        for (i, action) in PAUSE.into_iter().enumerate() {
            if plan.keys[i].bottom == 0 {
                continue;
            }
            let confirmed = self.automatic.shortcuts.confirmed(action);
            let key = confirmed.as_ref().or_else(|| bind.keys.get(action));
            let waiting = previous == i as i32;
            let name = tr(["Pause / Resume: ", "Pause: ", "Resume: "][i]);
            let value = if waiting {
                tr("Press shortcut...")
            } else {
                key.map(String::as_str)
                    .unwrap_or_else(|| tr("Set shortcut"))
            };
            if widgets::button(
                ui,
                page.at(plan.keys[i]),
                action,
                &if bind.conflict(action) && !waiting {
                    tr("{0} (unavailable)").replace("{0}", &format!("{name}{value}"))
                } else if key.is_some() && !waiting && !self.automatic.shortcuts.global(action) {
                    format!("{name}{value} · {}", tr("Shortcut active only in HallJoy"))
                } else {
                    format!("{name}{value}")
                },
                true,
            ) {
                request = Some(i as i32);
            }
            if widgets::button(
                ui,
                page.at(plan.clear[i]),
                &format!("clear-{action}"),
                tr(if waiting { "Cancel" } else { "Clear" }),
                waiting || key.is_some(),
            ) {
                request = Some(i as i32 + 3);
            }
        }
        let Some(request) = request else { return };
        let edit = settings::halljoy_pause_edit_v1(previous, request, bind.split);
        self.automatic.shortcuts.capture = PAUSE.get(edit.capture as usize).map(|s| s.to_string());
        if edit.split != bind.split || edit.clear >= 0 {
            let mut next = bind.clone();
            next.split = edit.split;
            if let Some(a) = PAUSE.get(edit.clear as usize) {
                next.keys.remove(*a);
            }
            let result = self.commit_pause(next);
            self.result(result);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fast_commands_remain_distinct_and_only_cross_source_echoes_are_ignored() {
        let mut keys = Runtime::default();
        let now = Instant::now();
        assert!(keys.accept("Pause", true, now));
        assert!(keys.accept("Resume", true, now));
        assert!(keys.accept("Toggle", false, now));
        assert!(!keys.accept("Toggle", true, now));
        assert!(keys.accept("Toggle", false, now));
        assert!(keys.accept("Toggle", false, now));
        assert!(keys.accept("Toggle", true, now + Duration::from_millis(400)));
    }

    #[test]
    fn global_pause_roundtrip_keeps_profile_actions_and_clears_legacy() {
        let mut b = Bindings::default();
        let mut doc = ProfileDocument::default();
        b.keys.insert("Next".into(), "F8".into());
        b.keys.insert("Toggle".into(), "Ctrl+P".into());
        b.restore_pause(&doc);
        assert_eq!(b.pause().keys[0], 0x213);
        b.pause().write(&mut doc);
        b.keys.remove("Toggle");
        b.restore_pause(&doc);
        assert_eq!(b.keys["Toggle"], "Ctrl+P");
        doc.set("Window", "PauseShortcutToggle", 0);
        b.restore_pause(&doc);
        assert!(!b.keys.contains_key("Toggle"));
        assert_eq!(b.keys["Next"], "F8");
    }
    #[test]
    fn profile_edits_never_copy_or_override_window_pause() {
        let mut b = Bindings::default();
        b.keys.insert("Profile/Old".into(), "F8".into());
        b.keys.insert("Toggle".into(), "F9".into());
        assert_eq!(b.for_catalog().keys["Toggle"], "F9");
        let mut doc = ProfileDocument::default();
        settings::Pause {
            keys: [65, 0, 0],
            split: 0,
        }
        .write(&mut doc);
        b.restore_pause(&doc);
        assert!(b.conflict("Toggle"));
        assert!(!b.active("Toggle") && b.active("Profile/Old"));
        b.for_catalog().write(&mut doc);
        let mut loaded = Bindings::read(&doc).unwrap();
        assert_eq!(loaded.keys.len(), 1);
        loaded.restore_pause(&doc);
        assert!(b == loaded);
    }
    #[test]
    fn shortcuts_are_explicit_and_survive_save() {
        assert_eq!(parse("Q"), None);
        assert_eq!(parse("Shift+A"), None);
        assert_eq!(parse("Ctrl+P"), Some((4, 112)));
        assert_eq!(parse("F24"), Some((0, 0xffd5)));
        let mut doc = ProfileDocument::default();
        let mut b = Bindings::default();
        b.keys.insert("Profile/Test".into(), "Ctrl+Alt+V".into());
        b.write(&mut doc);
        assert!(Bindings::read(&doc).unwrap() == b);
        b.keys.clear();
        b.write(&mut doc);
        assert!(Bindings::read(&doc).unwrap().keys.is_empty());
    }
}


#[test]
fn blocking_shortcuts_stay_global_even_without_pause_preferences() {
    let mut global = ProfileDocument::parse(b"[Main]\n").unwrap();
    let mut bindings = Bindings::default();
    for ((section, action, _), chord) in BLOCK.into_iter().zip(["Ctrl+K", "Ctrl+J", "Ctrl+M"]) {
        global.set(section, action, settings::shortcut_code(chord).unwrap());
    }
    bindings.restore_pause(&global);
    assert_eq!(bindings.keys.len(), 3);
    assert_eq!(bindings.keys["MouseBlockShortcut"], "Ctrl+M");
    assert!(bindings.for_catalog().keys.is_empty());
    global.set("Window", "MouseBlockShortcut", 0);
    bindings.restore_pause(&global);
    assert_eq!(bindings.keys.len(), 2);
    bindings.keys.insert("Next".into(), "Ctrl+J".into());
    assert!(!bindings.active("MidiBlockKeysShortcut"));
}
