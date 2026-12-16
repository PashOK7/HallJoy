#[path = "desktop_shortcuts.rs"]
mod shortcuts;
use super::focus_x11::{Watch, Window};
use super::*;
use crate::profiles::read_profile;
use halljoy_mapping::game_profiles::{Selection, Tracker, best_match};
use std::time::Instant;

use halljoy_mapping::{
    profile_catalog::{self, Catalog, Rule},
    profiles_page as page,
};

#[derive(Clone, Default)]
struct Rules {
    shortcuts: shortcuts::Bindings,
    enabled: bool,
    follow: bool,
    games: Vec<Rule>,
}

impl Rules {
    fn parse(doc: &ProfileDocument) -> io::Result<Self> {
        let catalog = Catalog::read(doc)?;
        let mut shortcuts = shortcuts::Bindings::read(doc)?;
        if doc.get("Profiles", "Notify").is_some() {
            shortcuts.notify = catalog.notify;
        }
        for (field, action, code) in [
            ("NextShortcut", "Next", catalog.next),
            ("AutoShortcut", "Auto", catalog.automatic),
        ] {
            if doc.get("Profiles", field).is_some() {
                shortcuts.keys.remove(action);
                if let Some(text) = settings_ui::shortcut_text(code) {
                    shortcuts.keys.insert(action.into(), text);
                }
            }
        }
        for (name, key) in catalog.keys {
            let text =
                settings_ui::shortcut_text(key).ok_or_else(|| invalid("Invalid shortcut"))?;
            shortcuts.keys.insert(format!("Profile/{name}"), text);
        }
        Ok(Self {
            shortcuts,
            enabled: catalog.enabled,
            follow: catalog.follow,
            games: catalog.games,
        })
    }

    fn add(&mut self, rule: Rule) -> io::Result<()> {
        if !rule.valid() || self.games.len() >= profile_catalog::MAX_RULES {
            return Err(invalid(tr(
                "Choose the game's executable (not its launcher)",
            )));
        }
        if self.games.iter().any(|g| g.same_target(&rule)) {
            return Err(invalid(tr(
                "Another rule already uses this program and title.",
            )));
        }
        self.games.push(rule);
        Ok(())
    }

    fn write(&self, doc: &mut ProfileDocument) -> io::Result<()> {
        let mut legacy = self.shortcuts.for_catalog().into_owned();
        let mut catalog = Catalog {
            enabled: self.enabled,
            follow: self.follow,
            notify: legacy.notify,
            games: self.games.clone(),
            ..Catalog::default()
        };
        // Store portable bindings only once. Retain the old Linux-only overflow
        // and pause keys until explicitly edited by their respective controls.
        for (action, key) in &self.shortcuts.keys {
            let Some(code) = settings_ui::shortcut_code(key) else {
                continue;
            };
            match action.as_str() {
                "Next" => catalog.next = code,
                "Auto" => catalog.automatic = code,
                _ => {
                    let Some(name) = action.strip_prefix("Profile/") else {
                        continue;
                    };
                    if catalog.keys.len() >= profile_catalog::MAX_KEYS
                        || !profile_catalog::stem(name)
                    {
                        continue;
                    }
                    catalog.keys.push((name.into(), code));
                }
            }
            legacy.keys.remove(action);
        }
        doc.remove_section("LinuxShortcuts");
        if !legacy.keys.is_empty() || legacy.split {
            legacy.write(doc)
        }
        catalog.write(doc)
    }

    fn choice(&self, state: &mut Tracker, focus: &Window, exited: u32) -> Option<String> {
        if exited != 0 && state.tracked() == exited && focus.pid == 0 {
            *state = Tracker::default();
            return Some("Default".into());
        }
        let matched = best_match(
            &focus.path,
            &focus.title,
            self.games
                .iter()
                .map(|r| (r.exe.as_str(), r.title.as_str())),
        );
        match state.update(
            focus.pid,
            focus.pid == std::process::id(),
            matched,
            !self.follow,
            exited,
        ) {
            Selection::Default => Some("Default".into()),
            Selection::Keep => None,
            Selection::Match(index) => Some(self.games[index].profile.clone()),
        }
    }
}

#[derive(Default)]
pub(super) struct Automatic {
    original: Option<Vec<u8>>,
    rules: Rules,
    tracker: Tracker,
    watch: Option<Watch>,
    unavailable: bool,
    invalid: bool,
    focus: Window,
    checked: Option<Instant>,
    exe: String,
    title: String,
    undo: Option<Rules>,
    recent: Vec<String>,
    recovery: Option<(String, PathBuf, Vec<Rule>, Option<String>)>,
    pub(super) shortcuts: shortcuts::Runtime,
}

impl Automatic {
    pub fn load(store: &Store) -> Self {
        let mut result = Self::default();
        match read_profile(&store.root.join("GameProfiles.ini"), false) {
            Ok(Some(bytes)) => match ProfileDocument::parse(&bytes)
                .map_err(invalid)
                .and_then(|doc| Rules::parse(&doc))
            {
                Ok(rules) => {
                    result.rules = rules;
                    result.original = Some(bytes);
                }
                Err(_) => result.invalid = true,
            },
            Err(_) => result.invalid = true,
            Ok(None) => {}
        }
        result
    }

    pub(super) fn restore_pause(&mut self, global: &ProfileDocument) {
        self.rules.shortcuts.restore_pause(global);
    }

    fn verify_catalog(&self, store: &Store) -> io::Result<()> {
        store.writable()?;
        if self.invalid
            || read_profile(&store.root.join("GameProfiles.ini"), false)? != self.original
        {
            return Err(invalid(tr("This profile could not be read.")));
        }
        Ok(())
    }

    fn commit(&mut self, store: &Store, rules: Rules) -> io::Result<()> {
        self.verify_catalog(store)?;
        let path = store.root.join("GameProfiles.ini");
        let mut doc = ProfileDocument::parse(self.original.as_deref().unwrap_or_default())
            .map_err(invalid)?;
        rules.write(&mut doc)?;
        let bytes = doc.serialize();
        let checked = ProfileDocument::parse(&bytes).map_err(invalid)?;
        let verified = Rules::parse(&checked)?;
        if verified.shortcuts != *rules.shortcuts.for_catalog()
            || verified.games != rules.games
            || verified.enabled != rules.enabled
            || verified.follow != rules.follow
        {
            return Err(invalid(tr("This profile could not be read.")));
        }
        store::write(&path, &bytes, self.original.is_some())?;
        self.original = Some(bytes);
        self.undo = Some(std::mem::replace(&mut self.rules, rules));
        self.reset();
        Ok(())
    }

    fn reset(&mut self) {
        self.tracker = Tracker::default();
        self.watch = None;
        self.unavailable = false;
        self.focus = Window::default();
        self.checked = None;
    }

    pub fn manual(&mut self) {
        if self.rules.enabled {
            self.tracker.manual_selection();
        }
    }

    pub fn label(&self) -> &'static str {
        if !self.rules.enabled || self.unavailable {
            tr("Auto off")
        } else if self.tracker.editing() {
            tr("Auto edit")
        } else {
            tr("Auto")
        }
    }

    fn poll(&mut self, ctx: &egui::Context) -> Option<String> {
        if self.unavailable || !self.rules.enabled {
            return None;
        }
        if self.watch.is_none() {
            self.watch = Watch::start(ctx.clone()).ok();
        }
        let Some(watch) = &self.watch else {
            self.unavailable = true;
            return None;
        };
        let mut changed = false;
        loop {
            match watch.events.try_recv() {
                Ok(view) => {
                    if view.pid != std::process::id() && !view.path.is_empty() {
                        self.recent.retain(|p| p != &view.path);
                        self.recent.insert(0, view.path.clone());
                        self.recent.truncate(12);
                    }
                    self.focus = view;
                    changed = true;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.watch = None;
                    self.unavailable = true;
                    return None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
            }
        }
        if self.rules.games.is_empty() {
            return None;
        }
        let pid = self.tracker.tracked();
        let mut exited = 0;
        if pid != 0
            && self
                .checked
                .is_none_or(|stamp| stamp.elapsed() >= Duration::from_millis(300))
        {
            self.checked = Some(Instant::now());
            if !std::path::Path::new(&format!("/proc/{pid}")).exists() {
                exited = pid;
                if self.focus.pid == pid {
                    self.focus = Window::default();
                }
            }
        }
        let choice = if changed || exited != 0 {
            self.rules.choice(&mut self.tracker, &self.focus, exited)
        } else {
            None
        };
        if self.tracker.tracked() != 0 {
            ctx.request_repaint_after(Duration::from_millis(310));
        }
        choice
    }
}

impl App {
    pub(super) fn profile_notification(&mut self) {
        if self.automatic.rules.shortcuts.notify {
            self.automatic.shortcuts.toast = Some(Instant::now());
        }
    }

    pub(super) fn show_notification(&mut self, context: &egui::Context) {
        if self
            .automatic
            .shortcuts
            .toast
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            egui::Area::new(egui::Id::new("active-profile-toast"))
                .anchor(egui::Align2::RIGHT_BOTTOM, [-16., -16.])
                .interactable(false)
                .order(egui::Order::Foreground)
                .show(context, |ui| {
                    Frame::new()
                        .fill(PANEL)
                        .stroke(Stroke::new(1., BORDER))
                        .corner_radius(6)
                        .inner_margin(10)
                        .show(ui, |ui| {
                            widgets::label(ui, format!("{}{}", tr("Active: "), self.active));
                        });
                });
        }
    }
    pub(super) fn follow_focus(&mut self, ctx: &egui::Context) {
        if self.store.read_only() {
            return;
        }
        let previous = self.automatic.tracker.clone();
        if let Some(name) = self.automatic.poll(ctx).filter(|n| n != &self.active) {
            let result = self.activate(name);
            if result.is_err() {
                self.automatic.tracker = previous;
            }
            self.result(result);
        }
    }

    pub(super) fn toggle_auto(&mut self) {
        self.auto_action(false);
    }

    pub(super) fn auto_action(&mut self, resume: bool) {
        let action = page::halljoy_profiles_mode_v1(
            self.automatic.rules.enabled,
            self.automatic.tracker.editing(),
            resume,
        );
        if action == 2 {
            self.automatic.reset();
        } else {
            let mut rules = self.automatic.rules.clone();
            rules.enabled = action == 1;
            let result = self.automatic.commit(&self.store, rules);
            self.result(result);
        }
    }

    fn game_controls(&mut self, ui: &mut egui::Ui, selected: &str) {
        if self.automatic.invalid {
            widgets::label(ui, tr("This profile could not be read."));
            return;
        }
        if self.automatic.unavailable {
            widgets::label(
                ui,
                tr(
                    "Foreground window tracking is unavailable. Manual profile selection still works.",
                ),
            );
        }
        if selected != "Default" {
            self.game_rules(ui, selected);
            ui.add_space(18.);
        }
        widgets::label(
            ui,
            tr("Profile shortcut (Auto resumes when a game gains focus)"),
        );
        ui.add_space(6.);
        self.shortcut_row(ui, &format!("Profile/{selected}"), "");
        ui.add_space(27.);
        widgets::label(ui, tr("Automatic switching"));
        ui.add_space(6.);
        let mut rules = self.automatic.rules.clone();
        let mut changed = ui
            .halljoy_check(
                &mut rules.enabled,
                tr("Select the profile of the game in focus"),
            )
            .changed();
        ui.add_space(9.);
        let caption = tr("When a game loses focus:");
        let choices = [
            tr("Keep its profile while it runs"),
            tr("Switch to Default"),
        ];
        let p = SettingsPage::new(ui);
        let pair = page::halljoy_profiles_pair_v1(
            p.dpi,
            p.width,
            p.measure(ui, caption),
            -1,
            choices
                .iter()
                .map(|name| p.measure(ui, name))
                .max()
                .unwrap_or_default(),
        );
        ui.add_space(pair.height as f32 / p.pixels);
        widgets::caption(ui, p.at(pair.label), caption);
        let rect = p.at(pair.field);
        let width = rect.width();
        let face = combo_face(ui, rect, "game-focus", choices[rules.follow as usize]);
        combo_popup(&face, width, |ui, height| {
            for (n, name) in choices.into_iter().enumerate() {
                if combo_item(ui, height, rules.follow as usize == n, name).clicked() {
                    changed |= rules.follow != (n == 1);
                    rules.follow = n == 1;
                    ui.close();
                }
            }
        });
        ui.add_space(9.);
        changed |= ui
            .halljoy_check(
                &mut rules.shortcuts.notify,
                tr("Show a notification when the profile changes"),
            )
            .changed();
        if changed {
            let result = self.automatic.commit(&self.store, rules.clone());
            self.result(result);
            if self.automatic.rules.shortcuts != rules.shortcuts {
                return;
            }
        }
        ui.add_space(12.);
        self.shortcut_row(ui, "Next", "Next profile:");
        ui.add_space(8.);
        self.shortcut_row(ui, "Auto", "Return to automatic:");
    }

    fn game_rules(&mut self, ui: &mut egui::Ui, selected: &str) {
        widgets::label(ui, tr("Games"));
        widgets::ink_label(
            ui,
            tr("This profile is selected automatically while one of these programs is in focus."),
            widgets::MUTED,
        );
        ui.add_space(8.);
        let mut remove = None;
        let mut empty = true;
        for (i, game) in self
            .automatic
            .rules
            .games
            .iter()
            .enumerate()
            .filter(|(_, r)| r.profile == selected)
        {
            empty = false;
            let label = if game.title.is_empty() {
                tr("Match title...")
            } else {
                tr("Edit title...")
            };
            let p = SettingsPage::new(ui);
            let plan = page::halljoy_profiles_rule_v1(p.dpi, p.width, p.measure(ui, label));
            ui.add_space(plan.next as f32 / p.pixels);
            if !ui.is_rect_visible(p.at(plan.row)) {
                continue;
            }
            ui.painter().rect(
                p.at(plan.row),
                5.,
                PANEL,
                Stroke::new(1. / p.pixels, BORDER),
                egui::StrokeKind::Inside,
            );
            let icon = p.at(plan.icon);
            ui.painter().rect_stroke(
                icon.shrink(4.),
                3.,
                Stroke::new(1.5, widgets::MUTED),
                egui::StrokeKind::Inside,
            );
            ui.painter().hline(
                icon.shrink(4.).x_range(),
                icon.top() + 10.,
                Stroke::new(1.5, widgets::MUTED),
            );
            let mut first = p.at(plan.text);
            if !game.title.is_empty() {
                let mut second = first;
                first.max.y = first.center().y;
                second.min.y = first.max.y;
                let title = tr("Window title contains “{0}”").replace("{0}", &game.title);
                paint_caption(
                    ui.painter(),
                    second,
                    &title,
                    14.,
                    widgets::MUTED,
                    LEFT_CAPTION,
                );
            }
            widgets::caption(ui, first, &game.exe);
            if widgets::button(ui, p.at(plan.title), &format!("title-{i}"), label, true) {
                self.browser.rule = Some(game.clone());
                self.automatic.exe = game.exe.clone();
                self.automatic.title = game.title.clone();
                self.browser.browse = true;
            }
            if widgets::button(ui, p.at(plan.remove), &format!("remove-{i}"), "×", true) {
                remove = Some(i)
            }
        }
        if empty {
            widgets::ink_label(
                ui,
                tr(
                    "No games yet. Start the game, then use \"Add running app\" or a suggestion below.",
                ),
                widgets::MUTED,
            );
            ui.add_space(8.);
        }
        if let Some(i) = remove {
            let mut rules = self.automatic.rules.clone();
            rules.games.remove(i);
            let result = self.automatic.commit(&self.store, rules);
            self.result(result);
            self.browser.browse = false;
            return;
        }
        let mut add = None;
        match buttons(ui, &[tr("Add running app..."), tr("Browse for EXE...")], 8) {
            Some(0) => {
                self.browser.rule = None;
                self.browser.running = Some(focus_x11::running(ui.ctx().clone()));
                self.browser.apps.clear();
                self.browser.browse = false;
            }
            Some(1) => {
                self.browser.running = None;
                self.browser.browse = true;
                self.browser.picker = Some(FilePicker::new(ui.ctx(), Pick::Program, None));
                self.browser.rule = None;
                self.automatic.exe.clear();
                self.automatic.title.clear();
            }
            _ => {}
        }
        ui.add_space(10.);
        if let Some(receiver) = &self.browser.running {
            if let Ok(apps) = receiver.try_recv() {
                self.browser.apps = apps
            }
            let response = egui::Modal::new(egui::Id::new("running-apps")).show(ui.ctx(), |ui| {
                ui.set_max_width(480.);
                if self.browser.apps.is_empty() {
                    widgets::label(ui, tr("No accessible applications are running"))
                }
                egui::ScrollArea::vertical()
                    .max_height(280.)
                    .show(ui, |ui| {
                        for path in &self.browser.apps {
                            if ui.halljoy_button(path.as_str()).clicked() {
                                add = Some(path.clone());
                            }
                        }
                    });
                ui.halljoy_button(tr("Cancel")).clicked()
            });
            if response.inner || response.should_close() || add.is_some() {
                self.browser.running = None
            }
        }
        let choices = self.automatic.recent.iter().filter(|exe| {
            !self.browser.browse
                && best_match(
                    exe,
                    "",
                    self.automatic
                        .rules
                        .games
                        .iter()
                        .map(|g| (g.exe.as_str(), g.title.as_str())),
                )
                .is_none()
        });
        ui.horizontal_wrapped(|ui| {
            for path in choices.take(4) {
                let leaf = path.rsplit('/').next().unwrap_or(path);
                if ui.halljoy_button(format!("+  {leaf}")).clicked() {
                    add = Some(path.clone())
                }
            }
        });
        if self.browser.browse {
            ui.horizontal_wrapped(|ui| {
                if self.browser.rule.is_none() {
                    Self::field(
                        ui,
                        &mut self.typing,
                        &mut self.automatic.exe,
                        "Choose the game's executable (not its launcher)",
                    );
                }
                Self::field(
                    ui,
                    &mut self.typing,
                    &mut self.automatic.title,
                    "Match title...",
                );
                if ui.halljoy_button(tr("Save")).clicked() {
                    add = Some(self.automatic.exe.trim().into())
                }
                if ui.halljoy_button(tr("Cancel")).clicked() {
                    self.browser.browse = false;
                    self.browser.rule = None;
                }
            });
        }
        if let Some(path) = add {
            let mut rules = self.automatic.rules.clone();
            let mut game = Rule {
                exe: if self.browser.browse {
                    path.clone()
                } else {
                    path.rsplit('/').next().unwrap_or(&path).to_owned()
                },
                path,
                profile: selected.into(),
                title: String::new(),
            };
            if self.browser.browse {
                if let Some(old) = &self.browser.rule {
                    let Some(i) = rules.games.iter().position(|g| g == old) else {
                        return;
                    };
                    game = rules.games.remove(i);
                }
                game.title = self.automatic.title.trim().into();
            }
            let result = rules
                .add(game)
                .and_then(|_| self.automatic.commit(&self.store, rules));
            if result.is_ok() {
                self.browser.browse = false;
                self.browser.rule = None;
            }
            self.result(result);
        }
    }

    pub(super) fn remove_named_profile(&mut self, selected: &str) -> io::Result<()> {
        self.automatic.verify_catalog(&self.store)?;
        let name = selected.to_owned();
        let path = self.store.backup(&name)?;
        let old = self.automatic.rules.clone();
        let mut next = old.clone();
        let shortcut = next.shortcuts.keys.remove(&format!("Profile/{name}"));
        next.games.retain(|g| g.profile != name);
        if self.active == name {
            self.activate("Default".into())?;
        }
        if next.games != old.games || shortcut.is_some() {
            self.automatic.commit(&self.store, next)?;
        }
        if let Err(error) = self.store.delete(&name) {
            if old.games != self.automatic.rules.games || shortcut.is_some() {
                self.automatic.commit(&self.store, old)?;
            }
            return Err(error);
        }
        let games = old
            .games
            .into_iter()
            .filter(|g| g.profile == name)
            .collect();
        self.automatic.undo = None;
        self.automatic.recovery = Some((name, path, games, shortcut));
        self.names = self.store.names()?;
        Ok(())
    }

    pub(super) fn restore_profile(&mut self) -> io::Result<()> {
        if self.edited {
            let restored = self.document.restore_gameplay(&self.checkpoint);
            self.save(restored)?;
            self.edited = false;
            self.keyboard_history = Default::default();
            self.mouse_curve = Default::default();
            self.keyboard_curve = Default::default();
            self.curve_presets = Default::default();
            self.curve_action = None;
            self.edit = None;
            return Ok(());
        }
        if let Some(mut undo) = self.automatic.undo.clone() {
            // Profile undo must not undo newer application-wide pause settings.
            undo.shortcuts.restore_pause(&self.store.read("Default")?);
            self.automatic.commit(&self.store, undo)?;
            self.automatic.undo = None;
            return Ok(());
        }
        let Some((name, path, games, shortcut)) = self.automatic.recovery.clone() else {
            return Ok(());
        };
        let doc = Store::import(Some(&path), None, true, false)?;
        let mut rules = self.automatic.rules.clone();
        for game in &games {
            rules.add(game.clone())?;
        }
        if let Some(key) = shortcut.as_ref() {
            if rules.shortcuts.keys.values().any(|k| k == key) {
                return Err(invalid(tr(
                    "This shortcut is already used by another command.",
                )));
            }
            rules
                .shortcuts
                .keys
                .insert(format!("Profile/{name}"), key.clone());
        }
        self.store.create(&name, &doc)?;
        if (!games.is_empty() || shortcut.is_some())
            && let Err(error) = self.automatic.commit(&self.store, rules)
        {
            self.store.delete(&name)?;
            return Err(error);
        }
        self.automatic.undo = None;
        self.automatic.recovery = None;
        self.names = self.store.names()?;
        self.activate(name)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Edit {
    Create,
    Duplicate,
    Import,
    Export,
    Rename,
    Delete,
}
impl Edit {
    fn label(self) -> &'static str {
        tr(match self {
            Self::Create => "+ New profile",
            Self::Duplicate => "Duplicate",
            Self::Import => "Import...",
            Self::Export => "Export...",
            Self::Rename => "Rename",
            Self::Delete => "Delete",
        })
    }
}
#[derive(Default)]
pub(super) struct Browser {
    rule: Option<Rule>,
    browse: bool,
    copy_active: bool,
    picker: Option<FilePicker>,
    running: Option<std::sync::mpsc::Receiver<Vec<String>>>,
    apps: Vec<String>,
    selected: Option<String>,
    edit: Option<Edit>,
    name: String,
    path: String,
}
fn buttons(ui: &mut egui::Ui, labels: &[&str], flags: u32) -> Option<usize> {
    let p = SettingsPage::new(ui);
    let mut measured = [0; 5];
    for (width, label) in measured.iter_mut().zip(labels) {
        *width = p.measure(ui, label)
    }
    let plan =
        page::halljoy_profiles_buttons_v1(p.dpi, p.width, &measured, labels.len() as u32, flags);
    ui.add_space(plan.bottom as f32 / p.pixels);
    let mut clicked = None;
    for (i, label) in labels.iter().enumerate() {
        if widgets::button(
            ui,
            p.at(plan.button[i]),
            label,
            label,
            plan.enabled & (1 << i) != 0,
        ) {
            clicked = Some(i)
        }
    }
    clicked
}

#[derive(Copy, Clone, PartialEq)]
enum Pick {
    Program,
    Import,
    Export,
}

struct FilePicker {
    kind: Pick,
    dir: PathBuf,
    items: Vec<(bool, String)>,
    pending: std::sync::mpsc::Receiver<io::Result<Vec<(bool, String)>>>,
    error: Option<String>,
}

impl FilePicker {
    fn new(ctx: &egui::Context, kind: Pick, dir: Option<PathBuf>) -> Self {
        let dir = dir
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("/"));
        let (tx, pending) = std::sync::mpsc::channel();
        let folder = dir.clone();
        let context = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| -> io::Result<_> {
                let mut entries = Vec::new();
                for entry in std::fs::read_dir(folder)?.flatten() {
                    let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                        continue;
                    };
                    let Ok(metadata) = entry.path().metadata() else {
                        continue;
                    };
                    if !metadata.is_dir()
                        && (!metadata.is_file()
                            || kind != Pick::Program
                                && ![".ini", ".hjprofile"]
                                    .iter()
                                    .any(|e| name.to_ascii_lowercase().ends_with(e)))
                    {
                        continue;
                    }
                    entries.push((!metadata.is_dir(), name));
                }
                entries.sort();
                Ok(entries)
            })();
            let _ = tx.send(result);
            context.request_repaint();
        });
        Self {
            kind,
            dir,
            items: vec![],
            pending,
            error: None,
        }
    }

    fn show(&mut self, ctx: &egui::Context, filename: &str) -> Option<Option<PathBuf>> {
        if let Ok(result) = self.pending.try_recv() {
            match result {
                Ok(items) => self.items = items,
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        let mut enter = None;
        let mut select = None;
        let modal = egui::Modal::new(egui::Id::new("profile-file-browser")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 70.).clamp(240., 520.));
            widgets::label(ui, self.dir.display().to_string());
            if ui.halljoy_button("..").clicked() {
                enter = self.dir.parent().map(PathBuf::from)
            }
            if let Some(error) = &self.error {
                widgets::ink_label(ui, error, widgets::MUTED);
            }
            egui::ScrollArea::vertical()
                .id_salt(&self.dir)
                .max_height((ctx.content_rect().height() - 190.).clamp(90., 330.))
                .show_rows(ui, 30., self.items.len(), |ui, range| {
                    for i in range {
                        let (file, name) = &self.items[i];
                        let title = if *file {
                            name.clone()
                        } else {
                            format!("{name}/")
                        };
                        let row = widgets::row(ui, 30.);
                        if widgets::button(ui, row, name, &title, true) {
                            if *file {
                                select = Some(Some(self.dir.join(name)))
                            } else {
                                enter = Some(self.dir.join(name))
                            }
                        }
                    }
                });
            ui.horizontal_wrapped(|ui| {
                if ui.halljoy_button(tr("Cancel")).clicked() {
                    select = Some(None)
                }
                if self.kind == Pick::Export && ui.halljoy_button(tr("Save")).clicked() {
                    select = Some(Some(self.dir.join(format!("{filename}.hjprofile"))));
                }
            });
        });
        if modal.should_close() {
            return Some(None);
        }
        if let Some(dir) = enter {
            *self = Self::new(ctx, self.kind, Some(dir))
        }
        select
    }
}

impl Browser {
    fn begin(&mut self, mode: Edit, profile: &str) {
        self.edit = Some(mode);
        self.copy_active = false;
        self.name = if mode == Edit::Rename {
            profile.to_owned()
        } else {
            String::new()
        };
        self.path.clear();
    }
}
impl App {
    fn profile_detail(&self, name: &str) -> String {
        if name == "Default" {
            return tr("When no game is in focus").to_owned();
        }
        match self
            .automatic
            .rules
            .games
            .iter()
            .filter(|g| g.profile == name)
            .count()
        {
            0 => tr("No games").to_owned(),
            1 => tr("1 game").to_owned(),
            n => format!("{n}{}", tr(" games")),
        }
    }
    fn cards(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        widgets::ink_label(ui, tr("Profiles"), widgets::MUTED);
        ui.add_space(6.);
        for name in &self.names {
            let active = name == &self.active;
            let mut detail = self.profile_detail(name);
            if active {
                detail.insert_str(0, tr("Active  |  "));
            }
            let available = (width - 32.).max(1.);
            let wrapped = (widgets::measure(ui, &detail) > available).then(|| {
                ui.painter().layout(
                    detail.clone(),
                    egui::FontId::proportional(14.),
                    widgets::MUTED,
                    available,
                )
            });
            let height = wrapped
                .as_ref()
                .map_or(52., |g| (g.size().y + 32.).max(52.));
            let bounds = widgets::row(ui, height);
            let id = ui.id().with(("profile-card", name));
            #[cfg(test)]
            ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-profile-card", name)), id));
            let response = ui.interact(bounds, id, Sense::click());
            if response.clicked() && self.browser.selected.as_ref() != Some(name) {
                self.automatic.shortcuts.capture = None;
                self.browser = Browser {
                    selected: Some(name.clone()),
                    ..Default::default()
                };
            }
            if ui.is_rect_visible(bounds) {
                let selected = self.browser.selected.as_ref() == Some(name);
                let fill = if selected {
                    Color32::from_rgb(46, 46, 50)
                } else if response.hovered() {
                    Color32::from_rgb(40, 40, 42)
                } else {
                    PANEL
                };
                ui.painter().rect(
                    bounds,
                    6.,
                    fill,
                    Stroke::new(
                        1. / ui.ctx().pixels_per_point(),
                        if selected { ACCENT } else { BORDER },
                    ),
                    egui::StrokeKind::Inside,
                );
                if active {
                    ui.painter().circle_filled(
                        bounds.left_center() + Vec2::new(14., 0.),
                        4.,
                        ACCENT,
                    );
                }
                let first = Rect::from_min_size(
                    bounds.min + Vec2::new(26., 7.),
                    Vec2::new(width - 36., 20.),
                );
                widgets::caption(ui, first, name);
                let detail_rect =
                    Rect::from_min_size(first.min + Vec2::new(0., 20.), Vec2::new(available, 20.));
                if let Some(lines) = wrapped {
                    ui.painter().galley(detail_rect.min, lines, widgets::MUTED);
                } else {
                    paint_caption(
                        ui.painter(),
                        detail_rect,
                        &detail,
                        14.,
                        widgets::MUTED,
                        LEFT_CAPTION,
                    );
                }
            }
            ui.add_space(6.);
        }
        ui.add_space(4.);
        let actions = [Edit::Create, Edit::Import];
        if let Some(i) = buttons(ui, &actions.map(|a| a.label()), 0) {
            self.browser.begin(actions[i], "");
        }
    }
    fn profile_details(&mut self, ui: &mut egui::Ui) {
        let selected = self
            .browser
            .selected
            .clone()
            .unwrap_or_else(|| self.active.clone());
        if let Some(picker) = &mut self.browser.picker
            && let Some(result) = picker.show(ui.ctx(), &selected)
        {
            if let Some(path) = result {
                let text = path.to_string_lossy().into_owned();
                if picker.kind == Pick::Program {
                    self.automatic.exe = text
                } else {
                    self.browser.path = text
                }
            }
            self.browser.picker = None;
        }
        let active = selected == self.active;
        let default = selected == "Default";
        let title = widgets::row(ui, 26.);
        widgets::caption(ui, title, &selected);
        let active_default;
        let subtitle = if default && active {
            active_default = format!(
                "{}{}",
                tr("Active. "),
                tr("Used when no assigned game is in focus.")
            );
            active_default.as_str()
        } else if default {
            tr("Used when no assigned game is in focus.")
        } else if active {
            tr("Active profile. Edits in Remap and Configuration are saved automatically.")
        } else {
            tr("Not active. Activate it to edit its bindings and curves.")
        };
        widgets::ink_label(ui, subtitle, widgets::MUTED);
        ui.add_space(10.);
        let actions = [Edit::Duplicate, Edit::Rename, Edit::Export, Edit::Delete];
        let labels = [
            if active { tr("Active") } else { tr("Activate") },
            Edit::Duplicate.label(),
            Edit::Rename.label(),
            Edit::Export.label(),
            Edit::Delete.label(),
        ];
        let action = buttons(ui, &labels, active as u32 | ((default as u32) << 1));
        if let Some(i @ 1..) = action {
            self.browser.begin(actions[i - 1], &selected);
        }
        let activate = action == Some(0);
        if activate {
            let result = self.activate(selected.clone());
            if result.is_ok() {
                self.automatic.manual();
            }
            self.result(result);
        }
        ui.add_space(12.);
        if let Some(action) = self.browser.edit {
            if action == Edit::Create {
                ui.halljoy_check(
                    &mut self.browser.copy_active,
                    tr("Copy of the active profile"),
                );
                if !self.browser.copy_active {
                    widgets::ink_label(ui, tr("Factory defaults"), widgets::MUTED);
                }
            }
            if !matches!(action, Edit::Delete | Edit::Export) {
                Self::field(ui, &mut self.typing, &mut self.browser.name, "Profile name");
            }
            if matches!(action, Edit::Export | Edit::Import) {
                Self::field(
                    ui,
                    &mut self.typing,
                    &mut self.browser.path,
                    "Profile .ini file path",
                );
                if ui.halljoy_button("…").clicked() {
                    let kind = if action == Edit::Export {
                        Pick::Export
                    } else {
                        Pick::Import
                    };
                    self.browser.picker = Some(FilePicker::new(ui.ctx(), kind, None));
                }
            }
            if action == Edit::Delete {
                widgets::label(
                    ui,
                    tr("Delete profile “{0}” and its game assignments? A recovery copy is kept.")
                        .replace("{0}", &selected),
                );
            }
            ui.horizontal_wrapped(|ui| {
                if ui.halljoy_button(action.label()).clicked() {
                    self.notice = None;
                    match self.profile_action(action, &selected) {
                        Ok(()) => self.browser.edit = None,
                        Err(e) => self.result(Err(e)),
                    }
                }
                if ui.halljoy_button(tr("Cancel")).clicked() {
                    self.browser.edit = None;
                }
            });
        }
        ui.add_space(14.);
        if self.names.contains(&selected) {
            self.game_controls(ui, &selected);
        }
    }
    pub(super) fn profiles(&mut self, ui: &mut egui::Ui) {
        if self
            .browser
            .selected
            .as_ref()
            .is_none_or(|name| !self.names.contains(name))
        {
            self.browser = Browser {
                selected: Some(self.active.clone()),
                ..Default::default()
            };
        }
        ui.spacing_mut().item_spacing = Vec2::new(8., 0.);
        let status = format!(
            "{}{}   |   {}",
            tr("Active: "),
            self.active,
            if !self.automatic.rules.enabled {
                tr("Automatic switching is off")
            } else {
                self.automatic.label()
            }
        );
        let return_auto = self.automatic.tracker.editing();
        let has_undo =
            self.edited || self.automatic.recovery.is_some() || self.automatic.undo.is_some();
        let p = SettingsPage::new(ui);
        let plan = page::halljoy_profiles_header_v1(
            p.dpi,
            p.width,
            p.measure(ui, &status),
            if return_auto {
                p.measure(ui, tr("Return to automatic"))
            } else {
                -1
            },
            p.measure(ui, tr("Undo edits")),
        );
        ui.add_space(plan.top as f32 / p.pixels);
        ui.painter().rect(
            p.at(plan.bar),
            6.,
            PANEL,
            Stroke::new(1. / p.pixels, BORDER),
            egui::StrokeKind::Inside,
        );
        widgets::caption(ui, p.at(plan.status), &status);
        if return_auto
            && widgets::button(
                ui,
                p.at(plan.resume),
                "return-auto",
                tr("Return to automatic"),
                true,
            )
        {
            self.toggle_auto();
        }
        if widgets::button(
            ui,
            p.at(plan.undo),
            "undo-profile",
            tr("Undo edits"),
            has_undo,
        ) {
            let result = self.restore_profile();
            self.result(result);
        }
        if plan.right > 0 {
            let left = plan.left as f32 / p.pixels;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = (plan.right - plan.left) as f32 / p.pixels;
                ui.allocate_ui_with_layout(
                    Vec2::new(left, 0.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.;
                        self.cards(ui);
                    },
                );
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.;
                    self.profile_details(ui);
                });
            });
        } else {
            self.cards(ui);
            ui.add_space(24.);
            self.profile_details(ui);
        }
        ui.add_space(16.);
    }
    fn profile_action(&mut self, edit: Edit, profile: &str) -> io::Result<()> {
        let path = std::path::Path::new(self.browser.path.trim());
        let mut doc = match edit {
            Edit::Delete if profile != self.active && profile != "Default" => {
                return self.remove_named_profile(profile);
            }
            Edit::Delete => return Err(invalid("Cannot delete the active or default profile.")),
            Edit::Export => {
                self.automatic.verify_catalog(&self.store)?;
                let bytes = profile_catalog::export(
                    self.store.read(profile)?,
                    profile,
                    &self.automatic.rules.games,
                )?;
                store::write(path, &bytes, false)?;
                self.notice = Some((false, tr("Profile exported").into()));
                return Ok(());
            }
            Edit::Rename => return self.rename_profile(profile),
            Edit::Import => {
                self.automatic.verify_catalog(&self.store)?;
                let bytes = read_profile(path, true)?.ok_or_else(|| invalid("Missing profile"))?;
                if bytes.len() > 1024 * 1024
                    || (path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("hjprofile"))
                        && !GamepadProfile::embeds_bindings(&bytes).map_err(invalid)?)
                {
                    return Err(invalid(tr("This file is not a valid HallJoy profile.")));
                }
                if ProfileDocument::parse(&bytes)
                    .map_err(invalid)?
                    .serialize()
                    .len()
                    <= 2
                {
                    return Err(invalid(tr("This file is not a valid HallJoy profile.")));
                }
                ProfileDocument::profile(&bytes, None).map_err(invalid)?
            }
            Edit::Duplicate => self.store.read(profile)?,
            Edit::Create if self.browser.copy_active => self.document.clone(),
            Edit::Create => ProfileDocument::default(),
        };
        let mut name = self.browser.name.trim().to_owned();
        let before = self.automatic.rules.clone();
        let mut next = before.clone();
        if edit == Edit::Import {
            if name.is_empty() {
                let base = doc
                    .get("HallJoyExport", "Name")
                    .filter(|p| profile_catalog::stem(p))
                    .or_else(|| {
                        path.file_stem()
                            .and_then(|v| v.to_str())
                            .filter(|p| profile_catalog::stem(p))
                    })
                    .unwrap_or("Imported profile");
                name = base.into();
                let names = self.store.names()?;
                for n in 2.. {
                    if !names
                        .iter()
                        .any(|other| other.to_lowercase() == name.to_lowercase())
                    {
                        break;
                    }
                    let mut short = base.to_owned();
                    let suffix = format!(" {n}");
                    while short.encode_utf16().count() + suffix.len() > 80 {
                        short.pop();
                    }
                    name = format!("{short}{suffix}");
                }
            }
            let mut skipped = 0;
            for rule in profile_catalog::imported(&mut doc, &name)? {
                if next.games.len() >= profile_catalog::MAX_RULES
                    || next.games.iter().any(|r| r.same_target(&rule))
                {
                    skipped += 1;
                } else {
                    next.add(rule)?;
                }
            }
            if skipped != 0 {
                self.notice = Some((
                    false,
                    tr("Games skipped because another profile already uses them: {0}.")
                        .replace("{0}", &skipped.to_string()),
                ));
            }
        } else {
            profile_catalog::strip_global(&mut doc);
        }
        let name = self.store.create(&name, &doc)?;
        let changed = before.games != next.games;
        if changed && let Err(error) = self.automatic.commit(&self.store, next) {
            self.store.delete(&name)?;
            return Err(error);
        }
        // A newly imported/duplicated profile is only selected for browsing.
        self.names = self.store.names()?;
        self.browser.selected = Some(name);
        Ok(())
    }
    fn rename_profile(&mut self, old: &str) -> io::Result<()> {
        self.automatic.verify_catalog(&self.store)?;
        if old == "Default" {
            return Err(invalid(tr("This profile could not be read.")));
        }
        let name = store::name(&self.browser.name)?.to_owned();
        if old == name {
            return Ok(());
        }
        let before = self.store.read(old)?;
        self.store.backup(old)?;
        self.store.create(&name, &before)?;
        let previous = self.automatic.rules.clone();
        let mut renamed = previous.clone();
        for rule in &mut renamed.games {
            if rule.profile == old {
                rule.profile = name.clone();
            }
        }
        if let Some(key) = renamed.shortcuts.keys.remove(&format!("Profile/{old}")) {
            renamed
                .shortcuts
                .keys
                .insert(format!("Profile/{name}"), key);
        }
        let changed = previous.games != renamed.games || previous.shortcuts != renamed.shortcuts;
        let active = old == self.active;
        let mut updated = false;
        let mut switched = false;
        let result = (|| -> io::Result<()> {
            if changed {
                self.automatic.commit(&self.store, renamed)?;
                updated = true;
            }
            if active {
                self.store.select(&name)?;
                switched = true;
            }
            if self.store.read(old)?.bundle().map_err(invalid)?
                != before.bundle().map_err(invalid)?
            {
                return Err(invalid("Profile changed while renaming."));
            }
            self.store.delete(old)
        })();
        if let Err(error) = result {
            if switched {
                self.store.select(old)?;
            }
            if updated {
                self.automatic.commit(&self.store, previous)?;
            }
            if self.store.read(&name)?.bundle().map_err(invalid)?
                == before.bundle().map_err(invalid)?
            {
                self.store.delete(&name)?;
            }
            return Err(error);
        }
        if active {
            self.active = name.clone();
        }
        self.automatic.undo = None;
        self.browser.selected = Some(name);
        self.names = self.store.names()?;
        Ok(())
    }
}

#[cfg(test)]
impl App {
    pub(super) fn check_profile_browsing(&mut self, profile: &str) {
        let ctx = egui::Context::default();
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 720.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.profiles(ui));
                },
            );
        };
        self.names = self.store.names().unwrap();
        frame(self, vec![]);
        let id = ctx
            .data(|d| d.get_temp::<egui::Id>(egui::Id::new(("test-profile-card", "Default"))))
            .unwrap();
        let pos = ctx.read_response(id).unwrap().rect.center();
        for pressed in [true, false] {
            frame(
                self,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert_eq!(self.browser.selected.as_deref(), Some("Default"));
        assert_eq!(self.active, profile);
        assert!(self.profile_action(Edit::Delete, profile).is_err());
        let before = self.store.read(profile).unwrap().bundle().unwrap();
        self.browser.begin(Edit::Rename, profile);
        self.browser.name = "Discarded".into();
        self.browser.edit = None;
        frame(self, vec![]);
        assert!(self.store.read("Discarded").is_err());
        assert_eq!(self.active, profile);
        self.browser.name = "Renamed".into();
        let original = self.automatic.original.take().unwrap();
        assert!(self.rename_profile(profile).is_err());
        assert!(self.remove_named_profile(profile).is_err());
        assert!(self.store.read("Renamed").is_err());
        self.automatic.original = Some(original);
        self.rename_profile(profile).unwrap();
        assert_eq!(self.active, "Renamed");
        assert!(
            self.automatic
                .rules
                .games
                .iter()
                .any(|g| g.profile == "Renamed")
        );
        self.browser.name = profile.to_owned();
        self.rename_profile("Renamed").unwrap();
        assert_eq!(self.active, profile);
        assert_eq!(self.store.read(profile).unwrap().bundle().unwrap(), before);
        let path = self.store.root.join("transfer.hjprofile");
        self.browser.path = path.to_string_lossy().into_owned();
        self.profile_action(Edit::Export, profile).unwrap();
        assert!(self.profile_action(Edit::Export, profile).is_err());
        let exported = ProfileDocument::parse(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(exported.get("HallJoyExport", "RuleCount"), Some("1"));
        assert_eq!(exported.get("HallJoyExport", "Name"), Some(profile));
        assert_eq!(exported.get("Window", "Language"), None);
        self.browser.name.clear();
        self.profile_action(Edit::Import, profile).unwrap();
        assert_eq!(self.active, profile);
        let imported = self.browser.selected.clone().unwrap();
        assert_ne!(imported, profile);
        assert!(
            self.store
                .read(&imported)
                .unwrap()
                .get("HallJoyExport", "Name")
                .is_none()
        );
        assert_eq!(self.automatic.rules.games.len(), 1);
        self.store.delete(&imported).unwrap();
        self.names = self.store.names().unwrap();
        self.browser = Browser::default();
        let checkpoint = self.checkpoint.clone();
        self.checkpoint = self.document.clone();
        let mut modified = self.document.clone();
        modified.set("Input", "DeadzoneLow", 237);
        self.save(modified).unwrap();
        self.restore_profile().unwrap();
        assert_eq!(self.document.bundle().unwrap(), before);
        self.checkpoint = checkpoint;
        assert!(
            self.automatic
                .rules
                .games
                .iter()
                .any(|g| g.profile == profile)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_shortcuts_and_alt_tab_round_trip() {
        let mut doc = ProfileDocument::default();
        for (k, v) in [
            ("Version", 2),
            ("Count", 1),
            ("Automatic", 1),
            ("FocusLoss", 1),
            ("Notify", 1),
            ("NextShortcut", 0x23a),
            ("AutoShortcut", 0x23b),
            ("ShortcutCount", 1),
        ] {
            doc.set("Profiles", k, v)
        }
        doc.set("Shortcut0", "Profile", "Ралли");
        doc.set("Shortcut0", "Shortcut", 0x23c);
        doc.set("Game0", "Exe", "rally");
        doc.set("Game0", "Title", "Race");
        doc.set("Game0", "Profile", "Ралли");
        let mut rules = Rules::parse(&doc).unwrap();
        assert_eq!(rules.shortcuts.keys["Next"], "Ctrl+F1");
        assert_eq!(rules.shortcuts.keys["Profile/Ралли"], "Ctrl+F3");
        assert!(rules.shortcuts.notify);
        let mut tracker = Tracker::default();
        let game = Window {
            pid: 41,
            path: "/games/rally".into(),
            title: "Race 1".into(),
        };
        let work = Window {
            pid: 42,
            path: "/opt/work".into(),
            title: "Notes".into(),
        };
        assert_eq!(
            rules.choice(&mut tracker, &game, 0).as_deref(),
            Some("Ралли")
        );
        assert_eq!(
            rules.choice(&mut tracker, &work, 0).as_deref(),
            Some("Default")
        );
        rules.follow = false;
        assert_eq!(
            rules.choice(&mut tracker, &game, 0).as_deref(),
            Some("Ралли")
        );
        assert_eq!(rules.choice(&mut tracker, &work, 0), None);
        rules.write(&mut doc).unwrap();
        assert_eq!(doc.get("LinuxShortcuts", "Count"), None);
        let catalog = Catalog::read(&ProfileDocument::parse(&doc.serialize()).unwrap()).unwrap();
        assert_eq!(catalog.keys, vec![("Ралли".into(), 0x23c)]);
        assert_eq!(catalog.automatic, 0x23b);
    }
    #[test]
    fn automatic_catalog_reopens_and_preserves_external_changes() {
        let root = std::env::temp_dir().join(format!("halljoy-focus-test-{}", std::process::id()));
        let store = Store::at(root.clone()).unwrap();
        let mut auto = Automatic::load(&store);
        let mut rules = Rules {
            enabled: true,
            ..Default::default()
        };
        let rule = Rule {
            exe: "game".into(),
            title: "Тест".into(),
            profile: "Игра".into(),
            path: "".into(),
        };
        rules.add(rule.clone()).unwrap();
        assert!(rules.add(rule.clone()).is_err());
        assert!(
            rules
                .add(Rule {
                    exe: "x\n[Profiles]".into(),
                    ..rule.clone()
                })
                .is_err()
        );
        auto.commit(&store, rules).unwrap();
        let mut reopened = Automatic::load(&store);
        assert_eq!(reopened.rules.games, vec![rule]);
        let focus = Window {
            pid: 7,
            path: "/opt/game".into(),
            title: "Тест 1".into(),
        };
        assert_eq!(
            reopened
                .rules
                .choice(&mut reopened.tracker, &focus, 0)
                .as_deref(),
            Some("Игра")
        );
        assert_eq!(
            reopened
                .rules
                .choice(&mut reopened.tracker, &Window::default(), 7)
                .as_deref(),
            Some("Default")
        );
        assert_eq!(reopened.tracker.tracked(), 0);
        let path = root.join("GameProfiles.ini");
        store::write(&path, b"external", true).unwrap();
        assert!(auto.commit(&store, Rules::default()).is_err());
        assert!(Automatic::load(&store).invalid);
        assert_eq!(std::fs::read(path).unwrap(), b"external");
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }
}
