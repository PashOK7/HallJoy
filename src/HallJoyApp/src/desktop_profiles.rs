#[path = "desktop_shortcuts.rs"]
mod shortcuts;
#[cfg(not(target_os = "android"))]
#[path = "desktop_dialogs.rs"]
mod dialogs;
#[cfg(not(target_os = "android"))]
pub(super) use dialogs::FileDialog;
#[cfg(not(target_os = "android"))]
use super::focus_host::{Watch, Window};
use super::*;
use crate::profiles::read_profile;
#[cfg(not(target_os = "android"))]
use halljoy_mapping::game_profiles::{Selection, best_match};
use halljoy_mapping::game_profiles::Tracker;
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
    fn card(&self, name: &str) -> (String, Option<&Rule>) {
        let mut games = self.games.iter().filter(|game| game.profile == name);
        let first = games.next();
        let detail = if name == "Default" {
            tr("When no game is in focus").to_owned()
        } else {
            locale::game_count(usize::from(first.is_some()) + games.count())
        };
        (detail, first)
    }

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
        if !rule.valid() {
            return Err(invalid(tr("This game rule is not valid.")));
        }
        if self.games.len() >= profile_catalog::MAX_RULES {
            return Err(invalid(tr("Too many game assignments.")));
        }
        if let Some(other) = self.games.iter().find(|g| g.same_target(&rule)) {
            let message = tr("{0} is already assigned to “{1}”. Remove it there first.")
                .replace("{1}", &other.profile).replace("{0}", leaf_name(&rule.exe));
            return Err(invalid(message));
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

    #[cfg(not(target_os = "android"))]
    fn choice(&self, state: &mut Tracker, focus: &Window, exited: u32) -> Option<String> {
        let own = focus.pid == std::process::id();
        if exited != 0 && state.tracked() == exited && !own && (focus.pid == 0 || focus.path.is_empty()) {
            *state = Tracker::default();
            return Some("Default".into());
        }
        match state.update_window(
            focus,
            own,
            self.games.iter().map(|r| (r.exe.as_str(), r.title.as_str())),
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
    #[cfg(not(target_os = "android"))]
    watch: Option<Watch>,
    unavailable: bool,
    invalid: bool,
    #[cfg(not(target_os = "android"))]
    focus: Window,
    #[cfg(not(target_os = "android"))]
    checked: Option<Instant>,
    #[cfg(not(target_os = "android"))]
    exe: String,
    #[cfg(not(target_os = "android"))]
    title: String,
    undo: Option<Rules>,
    #[cfg(not(target_os = "android"))]
    recent: Vec<String>,
    recovery: Option<(String, PathBuf, Vec<Rule>, Option<String>)>,
    pub(super) shortcuts: shortcuts::Runtime,
}

impl Automatic {
    #[cfg(not(target_os = "android"))]
    fn icon_path<'a>(&'a self, game: &'a Rule) -> &'a str {
        if !game.path.is_empty() {
            return &game.path;
        }
        let exe = game.exe.to_lowercase();
        self.recent.iter()
            .find(|path| leaf_name(path).to_lowercase() == exe)
            .unwrap_or(&game.exe)
    }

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
        let mode_changed = self.rules.enabled != rules.enabled;
        let targets_changed = self.rules.games != rules.games || self.rules.follow != rules.follow;
        self.undo = Some(std::mem::replace(&mut self.rules, rules));
        // Notification and shortcut edits do not change the game or end Auto edit.
        if mode_changed {
            self.reset();
        } else if targets_changed {
            if !self.tracker.editing() {
                self.tracker = Tracker::default();
            }
            self.reset_watch();
        }
        Ok(())
    }

    fn reset(&mut self) {
        self.tracker = Tracker::default();
        self.reset_watch();
    }

    fn reset_watch(&mut self) {
        #[cfg(not(target_os = "android"))]
        {
            self.watch = None;
            self.unavailable = false;
            self.focus = Window::default();
            self.checked = None;
        }
    }

    pub fn manual(&mut self) {
        if !cfg!(target_os = "android") && self.rules.enabled {
            self.tracker.manual_selection();
        }
    }

    fn manual_shortcut(&mut self) {
        #[cfg(not(target_os = "android"))]
        if self.rules.enabled {
            if self.focus.pid == std::process::id() {
                self.manual();
            } else {
                self.tracker.manual_selection_at(&self.focus);
            }
        }
    }

    #[cfg(not(target_os = "android"))]
    pub(super) fn badge(&self, compact: bool) -> (&'static str, Color32) {
        if !self.rules.enabled || self.unavailable {
            (tr(if compact { "Off" } else { "Auto off" }), Color32::from_gray(170))
        } else if self.tracker.editing() {
            (tr(if compact { "Auto" } else { "Auto edit" }), Color32::from_rgb(214, 150, 62))
        } else {
            (tr("Auto"), ACCENT)
        }
    }

    pub(super) fn description(&self) -> &'static str {
        tr(if cfg!(target_os = "android") || !self.rules.enabled || self.unavailable {
            "Automatic switching is off"
        } else if self.tracker.editing() {
            "Automatic: editing this profile until a game gains focus"
        } else {
            "Automatic: follows the game in focus"
        })
    }

    #[cfg(not(target_os = "android"))]
    fn poll(&mut self, ctx: &egui::Context) -> Option<String> {
        if self.unavailable || !self.rules.enabled {
            return None;
        }
        if self.watch.is_none() {
            self.watch = Watch::start(ctx.clone(),
                self.rules.games.iter().any(|rule| !rule.title.is_empty()),
            ).ok();
        }
        let Some(watch) = &self.watch else {
            self.unavailable = true;
            return None;
        };
        let Some(changes) = watch.events.take() else {
            self.watch = None;
            self.unavailable = true;
            return None;
        };
        let changed = !changes.is_empty();
        for view in changes {
            if view.pid != std::process::id() && !view.path.is_empty() {
                self.recent.retain(|p| p != &view.path);
                self.recent.insert(0, view.path.clone());
                self.recent.truncate(super::focus_events::RECENT);
            }
            self.focus = view;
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
            #[cfg(any(target_os = "linux", windows))]
            let gone = watch.gone(pid);
            #[cfg(target_os = "macos")]
            // Signal zero checks liveness without delivering a signal.
            let gone = i32::try_from(pid).is_ok_and(|pid| pid>0 && unsafe {
                libc::kill(pid, 0) != 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
            });
            if gone {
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

fn profile_menu_row(
    ui: &mut egui::Ui, height: f32, selected: bool, label: &str, detail: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(
        egui::WidgetType::SelectableLabel, ui.is_enabled(), selected, format!("{label} {detail}"),
    ));
    let mut left = rect.shrink2(Vec2::new(9., 0.));
    let mut right = left;
    let width = caption_width(ui.painter(), detail, 13.) as f32 / ui.ctx().pixels_per_point();
    right.min.x = (right.right() - width).max(right.left());
    left.max.x = right.left() - 12.;
    paint_combo_item(ui, rect, left, label, response.hovered(), selected);
    paint_caption(ui.painter(), right, detail, 13., widgets::MUTED, LEFT_CAPTION);
    response
}

impl App {
    pub(super) fn profile_menu(
        &mut self, button: &egui::Response, icon: bool,
    ) -> Option<String> {
        let mut selected = None;
        if !button.clicked() && !egui::Popup::is_id_open(&button.ctx, egui::Popup::default_response_id(button)) {
            return None;
        }
        let mut min_width = 130.0f32;
        // Only the two-button icon selector had the additional commands.
        // Leave the full and compact dropdowns as a list plus Manage.
        let commands = icon && !cfg!(target_os = "android");
        let enabled = self.automatic.rules.enabled;
        let editing = enabled && self.automatic.tracker.editing();
        let switching = tr("Automatic switching");
        let detail = tr(if enabled { "on" } else { "off" });
        let resume = tr("Return to automatic");
        let manage = tr("Manage profiles...");
        if commands {
            let painter = button.ctx.layer_painter(button.layer_id);
            let measure = |s: &str| caption_width(&painter, s, 13.) as f32 / button.ctx.pixels_per_point();
            min_width = (measure(switching) + measure(detail) + 52.)
                .max(measure(resume) + 28.).max(measure(manage) + 28.)
                .min((button.ctx.content_rect().width() - 12.).max(130.));
        }
        combo_popup(button, min_width, |ui, row_height| {
            let actions = if commands { 2 + i32::from(editing) } else { 1 };
            let room = (ui.available_height() - 20. - row_height * actions as f32)
                .clamp(row_height, row_height * 12.);
            egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
                for name in &self.names {
                    let active = name == &self.active;
                    let response = if commands && active {
                        profile_menu_row(ui, row_height, true, name, tr("Active"))
                    } else {
                        combo_item(ui, row_height, active, name)
                    };
                    if response.clicked() {
                        selected = Some(name.clone());
                        ui.close();
                    }
                }
            });
            if commands {
                ui.separator();
                if profile_menu_row(ui, row_height, false, switching, detail).clicked() {
                    // This is an explicit on/off switch even in Auto edit.
                    // Clicking the separate mode button would just end the hold.
                    let mut rules = self.automatic.rules.clone();
                    rules.enabled = !enabled;
                    let result = self.automatic.commit(&self.store, rules);
                    self.result(result);
                    ui.close();
                }
                if editing && combo_item(ui, row_height, false, resume).clicked() {
                    self.automatic.reset();
                    ui.close();
                }
            }
            if combo_item(ui, row_height, false, manage).clicked() {
                self.tab = Tab::Profiles;
                ui.close();
            }
        });
        selected
    }

    pub(super) fn profile_notification(&mut self) {
        if self.automatic.rules.shortcuts.notify {
            self.profile_message(tr("HallJoy profile: {0}").replace("{0}", &self.active));
        }
    }

    fn profile_message(&mut self, text: String) {
        #[cfg(not(target_os = "android"))]
        if self.shell.profile_notice(&text) {
            self.automatic.shortcuts.toast = None;
            return;
        }
        self.profile_toast(text);
    }

    pub(super) fn profile_toast(&mut self, text: String) {
        self.automatic.shortcuts.toast = Some((Instant::now(), text));
    }

    pub(super) fn show_notification(&mut self, context: &egui::Context) {
        if let Some((start, text)) = &self.automatic.shortcuts.toast {
            let remaining = Duration::from_millis(1800).saturating_sub(start.elapsed());
            if remaining.is_zero() {
                self.automatic.shortcuts.toast = None;
                return;
            }
            context.request_repaint_after(remaining);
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
                            widgets::label(ui, text);
                        });
                });
        }
    }
    #[cfg(not(target_os = "android"))]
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
            let failed = result.is_err();
            self.result(result);
            if failed { return; }
        }
        if resume && self.automatic.rules.shortcuts.notify {
            self.profile_message(tr("HallJoy profiles: automatic").into());
        }
    }

    #[cfg(target_os = "android")]
    fn game_controls(&mut self, ui: &mut egui::Ui, selected: &str) {
        if self.automatic.invalid {
            widgets::label(ui, tr("This profile could not be read."));
            return;
        }
        // Keep shortcut profiles accessible without asking Android for
        // access to other apps or an Accessibility service.
        widgets::label(ui, tr("Shortcut active only in HallJoy"));
        ui.add_space(6.);
        self.shortcut_row(ui, &format!("Profile/{selected}"), "");
        ui.add_space(12.);
        self.shortcut_row(ui, "Next", "Next profile:");
        ui.add_space(12.);
        let mut rules = self.automatic.rules.clone();
        if ui.halljoy_check(&mut rules.shortcuts.notify,
            tr("Show a notification when the profile changes")).changed() {
            let result = self.automatic.commit(&self.store, rules);
            self.result(result);
        }
    }

    #[cfg(not(target_os = "android"))]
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

    #[cfg(not(target_os = "android"))]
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
            let path = self.automatic.icon_path(game);
            paint_app_icon(ui, icon, path, &mut self.browser.icons);
            let mut first = p.at(plan.text);
            let mut second = first;
            first.max.y = first.center().y;
            second.min.y = first.max.y;
            let (name, detail) = rule_caption(game);
            widgets::caption(ui, first, name);
            paint_caption(ui.painter(), second, &detail, 14., widgets::MUTED, LEFT_CAPTION);
            // Preserve a readable full path when narrow windows elide it.
            ui.interact(p.at(plan.text), ui.id().with(("rule-caption", i)), Sense::hover())
                .on_hover_text(format!("{name}\n{detail}"));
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
        let open = format!("{}…", tr("Open"));
        match buttons(ui, &[tr("Add running app..."), &open], 8) {
            Some(0) => {
                self.browser.rule = None;
                self.browser.running = Some(focus_host::running(ui.ctx().clone()));
                self.browser.apps = None;
                self.browser.browse = false;
            }
            Some(1) => {
                self.browser.running = None;
                self.browser.browse = false;
                self.pick_native(ui.ctx(), Pick::Program, selected);
                self.browser.rule = None;
                self.automatic.exe.clear();
                self.automatic.title.clear();
            }
            _ => {}
        }
        ui.add_space(10.);
        if let Some(receiver) = &self.browser.running {
            if self.browser.apps.is_none() {
                self.browser.apps = match receiver.try_recv() {
                    Ok(apps) => Some(apps),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Vec::new()),
                    Err(std::sync::mpsc::TryRecvError::Empty) => None,
                };
            }
            let response = egui::Modal::new(egui::Id::new("running-apps")).show(ui.ctx(), |ui| {
                let screen = ui.ctx().content_rect();
                ui.set_max_width((screen.width() - 52.).clamp(150., 480.));
                prepare_list_surface(ui, screen.height());
                widgets::label(ui, tr("Add running app..."));
                ui.add_space(6.);
                match self.browser.apps.as_deref() {
                    None => { ui.spinner(); }
                    Some([]) => widgets::label(ui, tr("No accessible applications are running")),
                    Some(apps) => {
                        let _list = egui::ScrollArea::vertical()
                            .max_height((ui.ctx().content_rect().height() - 120.).clamp(64., 280.))
                            .show_rows(ui, 46., apps.len(), |ui, range| {
                                for i in range {
                                    let app = &apps[i];
                                    let row = widgets::row(ui, 46.);
                                    let hit = ui.interact(row, ui.id().with(("app-path", i)), Sense::click());
                                    if hit.hovered() {
                                        ui.painter().rect_filled(row, 4., PANEL);
                                    }
                                    let icon = Rect::from_center_size(
                                        pos(row.left()+21., row.center().y), Vec2::splat(30.));
                                    paint_app_icon(ui, icon, &app.path,
                                        &mut self.browser.icons);
                                    let name = leaf_name(&app.path);
                                    let (heading, detail) = if app.title.is_empty() {
                                        (name, app.path.as_str())
                                    } else {
                                        (app.title.as_str(), name)
                                    };
                                    let mut label = row.shrink2(Vec2::new(4., 3.));
                                    label.min.x += 40.;
                                    label.max.y = row.center().y;
                                    widgets::caption(ui, label, heading);
                                    paint_caption(ui.painter(), label.translate(Vec2::new(0., label.height())),
                                        detail, 14., widgets::MUTED, LEFT_CAPTION);
                                    if hit.on_hover_text(&app.path).clicked() {
                                        add = Some(app.path.clone());
                                    }
                                }
                            });
                        #[cfg(test)]
                        ui.data_mut(|d| d.insert_temp(egui::Id::new("test-running-list"),
                            (_list.inner_rect, _list.state.offset.y)));
                    }
                }
                ui.add_space(6.);
                ui.halljoy_button(tr("Cancel")).clicked()
            });
            if response.inner || response.should_close() || add.is_some() {
                self.browser.running = None;
                self.browser.apps = None;
            }
        }
        let mut choices = self.automatic.recent.iter().filter(|exe| {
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
        }).take(4).peekable();
        if choices.peek().is_some() {
            ui.add_space(8.);
            widgets::ink_label(ui, tr("Recently in focus (click to add):"), widgets::MUTED);
            ui.add_space(4.);
            ui.horizontal_wrapped(|ui| {
                for path in choices {
                    let leaf = leaf_name(path);
                    if ui.halljoy_button(format!("+  {leaf}")).on_hover_text(path).clicked() {
                        add = Some(path.clone())
                    }
                }
            });
        }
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
            let (old, title) = if self.browser.browse {
                (self.browser.rule.clone(), self.automatic.title.trim().to_owned())
            } else {
                (None, String::new())
            };
            let result = self.assign_game(selected, path, old.as_ref(), &title);
            if result.is_ok() {
                self.browser.browse = false;
                self.browser.rule = None;
            }
            self.result(result);
        }
    }

    #[cfg(not(target_os = "android"))]
    fn assign_game(&mut self, selected: &str, path: String, old: Option<&Rule>, title: &str) -> io::Result<()> {
        let mut rules = self.automatic.rules.clone();
        let mut game = Rule {
            exe: leaf_name(&path).to_owned(),
            path,
            profile: selected.into(),
            title: String::new(),
        };
        if let Some(old) = old {
            // Editing a title must keep an existing path-specific rule.
            let i = rules.games.iter().position(|g| g == old && g.profile == selected)
                .ok_or_else(|| invalid(tr("Games")))?;
            game = rules.games.remove(i);
        }
        game.title = title.into();
        if old.is_none() && rules.games.iter().any(|g| g.profile == selected && g.same_target(&game)) {
            return Ok(());
        }
        rules.add(game)?;
        self.automatic.commit(&self.store, rules)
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
#[cfg(not(target_os = "android"))]
fn paint_app_icon(ui: &egui::Ui, rect: Rect, path: &str, icons: &mut host::AppIcons) {
    if !ui.is_rect_visible(rect) { return; }
    let texture = icons.lookup(ui.ctx(), path);
    let id = ui.id().with(("app-icon", path));
    let opacity = ui.ctx().animate_bool_with_time(id, texture.is_some(), 0.14);
    if opacity < 1. || texture.is_none() {
        let letter = leaf_name(path).chars().next().unwrap_or('?').to_uppercase().to_string();
        let mut painter = ui.painter().clone();
        if texture.is_some() {
            painter.multiply_opacity(1. - opacity);
        }
        painter.rect_filled(rect.shrink(1.), 4., BACKGROUND);
        paint_caption(&painter, rect, &letter, 16., widgets::MUTED, FIT_CAPTION);
    }
    if let Some(texture) = texture {
        ui.painter().image(texture, rect, Rect::from_min_max(pos(0.,0.),pos(1.,1.)),
            Color32::WHITE.gamma_multiply(opacity));
    }
}

fn leaf_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().filter(|s| !s.is_empty()).unwrap_or(path)
}

#[cfg(not(target_os = "android"))]
fn rule_caption(game: &Rule) -> (&str, String) {
    let name = leaf_name(&game.exe);
    let mut detail = if game.title.is_empty() {
        tr("Any window").to_owned()
    } else {
        tr("Window title contains “{0}”").replace("{0}", &game.title)
    };
    // Only the matcher is authoritative. A historical path stored for
    // locating the icon must not make a filename rule look path-specific.
    if name != game.exe {
        detail.push_str("  |  ");
        detail.push_str(&game.exe);
    }
    (name, detail)
}

#[derive(Default)]
pub(super) struct Browser {
    confirm_undo: bool,
    #[cfg(not(target_os = "android"))]
    rule: Option<Rule>,
    #[cfg(not(target_os = "android"))]
    browse: bool,
    copy_active: bool,
    #[cfg(target_os = "macos")]
    picker: Option<FilePicker>,
    #[cfg(not(target_os = "android"))]
    running: Option<std::sync::mpsc::Receiver<Vec<Window>>>,
    #[cfg(not(target_os = "android"))]
    apps: Option<Vec<Window>>,
    #[cfg(not(target_os = "android"))]
    icons: host::AppIcons,
    selected: Option<String>,
    edit: Option<Edit>,
    rename_focus: bool,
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

#[cfg(not(target_os = "android"))]
#[derive(Copy, Clone, PartialEq)]
enum Pick {
    Program,
    Import,
    Export,
}

#[cfg(target_os = "macos")]
struct FilePicker {
    kind: Pick,
    dir: PathBuf,
    items: Vec<(bool, String)>,
    pending: std::sync::mpsc::Receiver<io::Result<Vec<(bool, String)>>>,
    error: Option<String>,
}

#[cfg(target_os = "macos")]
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
            prepare_list_surface(ui, ctx.content_rect().height());
            widgets::label(ui, tr(match self.kind {
                Pick::Program => "Choose the game's executable (not its launcher)",
                Pick::Import => "Import profile",
                Pick::Export => "Export profile",
            }));
            widgets::ink_label(ui, self.dir.display().to_string(), widgets::MUTED);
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
    fn select(&mut self, name: &str) {
        // Reset the editor, but keep the list's textures and pending requests.
        *self = Self {
            selected: Some(name.to_owned()),
            #[cfg(not(target_os = "android"))]
            icons: std::mem::take(&mut self.icons),
            ..Default::default()
        };
    }

    pub(super) fn leave(&mut self) {
        self.confirm_undo = false;
        self.edit = None;
        self.rename_focus = false;
        #[cfg(not(target_os = "android"))]
        {
            self.running = None;
            self.apps = None;
        }
        #[cfg(target_os = "macos")]
        { self.picker = None; }
    }

    pub(super) fn modal(&self) -> bool {
        #[cfg(not(target_os = "android"))]
        if self.running.is_some() { return true; }
        #[cfg(target_os = "macos")]
        if self.picker.is_some() { return true; }
        self.confirm_undo || self.edit == Some(Edit::Delete)
    }

    pub(super) fn busy(&self) -> bool {
        self.modal() || self.edit.is_some()
    }

    fn begin(&mut self, mode: Edit, profile: &str) {
        self.edit = Some(mode);
        self.rename_focus = mode == Edit::Rename;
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
    fn cards(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        widgets::ink_label(ui, tr("Profiles"), widgets::MUTED);
        ui.add_space(6.);
        for name in &self.names {
            let active = name == &self.active;
            let (mut detail, game) = self.automatic.rules.card(name);
            const ICON: f32 = 28.;
            let inset = if cfg!(not(target_os = "android")) && game.is_some() {
                ICON + 9.
            } else {
                0.
            };
            if active {
                detail.insert_str(0, tr("Active  |  "));
            }
            let available = (width - 32. - inset).max(1.);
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
                self.browser.select(name);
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
                #[cfg(not(target_os = "android"))]
                if let Some(game) = game {
                    let center = bounds.left_center() + Vec2::new(26. + ICON / 2., 0.);
                    let rect = Rect::from_center_size(center, Vec2::splat(ICON));
                    let path = self.automatic.icon_path(game);
                    paint_app_icon(ui, rect, path, &mut self.browser.icons);
                }
                let first = Rect::from_min_size(
                    bounds.min + Vec2::new(26. + inset, 7.),
                    Vec2::new((width - 36. - inset).max(1.), 20.),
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
        let pressed = buttons(ui, &actions.map(|a| a.label()), 0);
        if pressed == Some(1) { self.begin_profile_edit(ui.ctx(), Edit::Import, ""); }
        let id = ui.id().with(Edit::Create.label());
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("test-create-profile"), id));
        if let Some(response) = ui.ctx().read_response(id) {
            let mut choice = None;
            let width = (widgets::measure(ui, tr("Copy of the active profile")) + 34.)
                .max(220.).min(ui.ctx().content_rect().width().max(1.));
            combo_popup(&response, width, |ui, height| {
                for (active, label, detail) in [
                    (true, tr("Copy of the active profile"), self.active.as_str()),
                    (false, tr("Factory defaults"), tr("empty bindings")),
                ] {
                    let (rect, reply) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), height.max(24.) * 1.8), Sense::click());
                    #[cfg(test)]
                    ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-create-mode", active)), reply.id));
                    if reply.hovered() {
                        ui.painter().rect_filled(rect, 0., Color32::from_gray(57));
                    }
                    reply.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label));
                    let area = rect.shrink2(Vec2::new(10., 3.));
                    let mut top = area;
                    top.max.y = area.center().y;
                    let mut bottom = area;
                    bottom.min.y = top.max.y;
                    paint_caption(ui.painter(), top, label, 14., widgets::TEXT, LEFT_CAPTION);
                    paint_caption(ui.painter(), bottom, detail, 14., widgets::MUTED, LEFT_CAPTION);
                    if reply.clicked() { choice = Some(active); ui.close(); }
                }
            });
            if let Some(copy_active) = choice { self.make_profile(None, copy_active); }
        }
    }

    fn make_profile(&mut self, source: Option<&str>, copy_active: bool) {
        let mode = if source.is_some() { Edit::Duplicate } else { Edit::Create };
        let result = self.store.unique_name(source.unwrap_or("New profile"),
            if source.is_some() { " copy" } else { "" }).and_then(|name| {
            self.browser.name = name.clone();
            self.browser.copy_active = copy_active;
            self.profile_action(mode, source.unwrap_or(""))?;
            // Creation is already committed. Esc cancels only the rename.
            self.browser.begin(Edit::Rename, &name);
            Ok(())
        });
        self.result(result);
    }

    fn profile_title(&mut self, ui: &mut egui::Ui, selected: &str, title: Rect) {
        if self.browser.edit != Some(Edit::Rename) {
            widgets::caption(ui, title, selected);
            return;
        }
        let id = egui::Id::new(("rename-profile", selected));
        let focus = ui.is_enabled() && std::mem::take(&mut self.browser.rename_focus);
        let cancel = ui.is_enabled() && ui.input(|i| i.key_pressed(egui::Key::Escape));
        let submit = ui.is_enabled() && ui.memory(|m| m.has_focus(id))
            && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let reply = fields::editor(ui, id, title, &mut self.browser.name, tr("Profile name"), false);
        if !ui.is_enabled() { return; }
        self.typing.push(id);
        if focus {
            use egui::text::{CCursor, CCursorRange};
            let mut state = egui::text_edit::TextEditState::default();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(0), CCursor::new(self.browser.name.chars().count()),
            )));
            state.store(ui.ctx(), id);
            // The release that closed the menu is outside the title.
            // Request focus after TextEdit has processed that pointer event.
            reply.request_focus();
            reply.scroll_to_me(None);
            ui.ctx().request_repaint();
        }
        if cancel || submit || (!focus && reply.lost_focus()) {
            self.browser.edit = None;
            reply.surrender_focus();
            if !cancel && !self.browser.name.trim().is_empty() {
                let result = self.rename_profile(selected);
                if result.is_err() { self.browser.rename_focus = true; self.browser.edit = Some(Edit::Rename); }
                self.result(result);
            }
            ui.ctx().request_repaint();
        }
    }

    fn confirm_profile_delete(&mut self, ctx: &egui::Context, selected: &str) {
        let dialog = egui::Modal::new(egui::Id::new("delete-profile")).show(ctx, |ui| {
            ui.set_max_width((ui.ctx().content_rect().width() - 52.).clamp(150., 420.));
            widgets::label(ui, tr("Delete profile “{0}” and its game assignments? A recovery copy is kept.")
                .replace("{0}", selected));
            ui.add_space(12.);
            ui.horizontal_wrapped(|ui| {
                if ui.halljoy_button(tr("Cancel")).clicked() { ui.close(); }
                let remove = ui.halljoy_button(tr("Delete"));
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-confirm-delete"), remove.id));
                remove.clicked()
            }).inner
        });
        if dialog.inner {
            let result = self.profile_action(Edit::Delete, selected);
            self.browser.edit = None;
            self.result(result);
        } else if dialog.should_close() { self.browser.edit = None; }
    }

    fn begin_profile_edit(&mut self, _ctx: &egui::Context, mode: Edit, profile: &str) {
        #[cfg(not(target_os = "android"))]
        if matches!(mode, Edit::Import | Edit::Export) {
            let kind = if mode == Edit::Export { Pick::Export } else { Pick::Import };
            self.pick_native(_ctx, kind, profile);
            return;
        }
        if mode == Edit::Duplicate {
            self.make_profile(Some(profile), false);
        } else {
            self.browser.begin(mode, profile);
        }
        _ctx.request_repaint();
    }

    fn profile_details(&mut self, ui: &mut egui::Ui) {
        let selected = self
            .browser
            .selected
            .clone()
            .unwrap_or_else(|| self.active.clone());
        #[cfg(target_os = "macos")]
        if let Some(picker) = &mut self.browser.picker
            && let Some(result) = picker.show(ui.ctx(), &selected)
        {
            if let Some(path) = result {
                let text = path.to_string_lossy().into_owned();
                match picker.kind {
                    Pick::Program => self.automatic.exe = text,
                    _ => self.browser.path = text,
                }
            }
            self.browser.picker = None;
        }
        let active = selected == self.active;
        let default = selected == "Default";
        let title = widgets::row(ui, 26.);
        self.profile_title(ui, &selected, title);
        if self.browser.selected.as_deref() != Some(&selected) { return; }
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
            self.begin_profile_edit(ui.ctx(), actions[i - 1], &selected);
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
        if self.browser.edit == Some(Edit::Delete) {
            self.confirm_profile_delete(ui.ctx(), &selected);
        }
        if let Some(action @ (Edit::Import | Edit::Export)) = self.browser.edit {
            if !matches!(action, Edit::Delete | Edit::Export) {
                Self::field(ui, &mut self.typing, &mut self.browser.name, "Profile name");
            }
            #[cfg(not(target_os = "android"))]
            {
                Self::field(
                    ui,
                    &mut self.typing,
                    &mut self.browser.path,
                    "Profile .ini file path",
                );
                #[cfg(target_os = "macos")]
                if ui.halljoy_button("…").clicked() {
                    let kind = if action == Edit::Export {
                        Pick::Export
                    } else {
                        Pick::Import
                    };
                    self.browser.picker = Some(FilePicker::new(ui.ctx(), kind, None));
                }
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
        #[cfg(target_os = "android")]
        if self.shell.document.is_some() {
            ui.spinner();
            return;
        }
        if self
            .browser
            .selected
            .as_ref()
            .is_none_or(|name| !self.names.contains(name))
        {
            self.browser.select(&self.active);
        }
        ui.spacing_mut().item_spacing = Vec2::new(8., 0.);
        let status = format!(
            "{}{}   |   {}",
            tr("Active: "),
            self.active,
            self.automatic.description()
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
            if self.edited {
                self.browser.confirm_undo = true;
            } else {
                // Undo a rule change or restore a deleted profile. Neither
                // action discards the active profile's current bindings.
                let result = self.restore_profile();
                self.result(result);
            }
        }
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-open-undo"), ui.id().with("undo-profile")));
        if self.browser.confirm_undo && ui.is_enabled() {
            if self.edited {
                let dialog = egui::Modal::new(egui::Id::new("confirm-undo-profile")).show(ui.ctx(), |ui| {
                    ui.set_max_width((ui.ctx().content_rect().width() - 52.).clamp(150., 380.));
                    widgets::label(ui, &self.active);
                    widgets::label(ui, tr("Undo all edits made since this profile was activated?"));
                    ui.horizontal_wrapped(|ui| {
                        if ui.halljoy_button(tr("Cancel")).clicked() { ui.close(); }
                        let undo = ui.halljoy_button(tr("Undo edits"));
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-confirm-undo"), undo.id));
                        undo.clicked()
                    }).inner
                });
                if dialog.inner {
                    self.browser.confirm_undo = false;
                    let result = self.restore_profile();
                    self.result(result);
                } else if dialog.should_close() {
                    self.browser.confirm_undo = false;
                }
            } else {
                self.browser.confirm_undo = false;
            }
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
    #[cfg(target_os = "android")]
    pub(super) fn save_log_as(&mut self, _: &egui::Context, bytes: Vec<u8>) {
        if self.shell.document.is_some() {
            return self.result(Err(io::ErrorKind::WouldBlock.into()));
        }
        match crate::documents::Picker::save_log(bytes) {
            Ok(picker) => self.shell.document = Some(picker),
            Err(e) => self.result(Err(e)),
        }
    }

    #[cfg(target_os = "android")]
    pub(super) fn document_events(&mut self, ctx: &egui::Context) {
        use crate::documents::Outcome;
        let Some(picker) = &mut self.shell.document else { return };
        let log = picker.log;
        let outcome = picker.poll(ctx);
        if matches!(outcome, Ok(None)) { return; }
        self.shell.document = None;
        let result = match outcome {
            Ok(Some(Outcome::Imported { name, data })) => {
                self.commit_profile(Edit::Import, "", Some((name, data)))
            }
            Ok(Some(Outcome::Exported)) => {
                self.notice = Some((false, tr(if log { "Log saved" } else { "Profile exported" }).into()));
                Ok(())
            }
            Ok(_) => Ok(()),
            Err(error) => Err(error),
        };
        if let Err(error) = result { self.result(Err(error)); }
        ctx.request_repaint();
    }

    fn export_data(&self, profile: &str) -> io::Result<Vec<u8>> {
        self.automatic.verify_catalog(&self.store)?;
        profile_catalog::export(self.store.read(profile)?, profile, &self.automatic.rules.games)
    }

    fn profile_action(&mut self, edit: Edit, profile: &str) -> io::Result<()> {
        #[cfg(target_os = "android")]
        if edit == Edit::Import {
            self.automatic.verify_catalog(&self.store)?;
            self.shell.document = Some(crate::documents::Picker::new(None)?);
            return Ok(());
        }
        self.commit_profile(edit, profile, None)
    }

    fn commit_profile(&mut self, edit: Edit, profile: &str,
        incoming: Option<(String, Vec<u8>)>) -> io::Result<()> {
        // A system picker supplies display metadata and bounded bytes.
        // Never interpret that name as a path for filesystem I/O.
        let (filename, input) = incoming.map_or((None, None), |(name, bytes)| (Some(name), Some(bytes)));
        let path = std::path::Path::new(filename.as_deref().unwrap_or_else(|| self.browser.path.trim()));
        let mut doc = match edit {
            Edit::Delete if profile != self.active && profile != "Default" => {
                return self.remove_named_profile(profile);
            }
            Edit::Delete => return Err(invalid("Cannot delete the active or default profile.")),
            Edit::Export => {
                let bytes = self.export_data(profile)?;
                #[cfg(target_os = "android")]
                { self.shell.document = Some(crate::documents::Picker::new(Some((profile, bytes)))?); }
                #[cfg(not(target_os = "android"))]
                {
                    store::write(path, &bytes, false)?;
                    self.notice = Some((false, tr("Profile exported").into()));
                }
                return Ok(());
            }
            Edit::Rename => return self.rename_profile(profile),
            Edit::Import => {
                self.automatic.verify_catalog(&self.store)?;
                let bytes = match input {
                    Some(bytes) => bytes,
                    #[cfg(not(target_os = "android"))]
                    None => read_profile(path, true)?.ok_or_else(|| invalid("Missing profile"))?,
                    #[cfg(target_os = "android")]
                    None => return Err(invalid("Missing profile")),
                };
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
        let mut next = self.automatic.rules.clone();
        let previous_count = next.games.len();
        let mut conflicts = 0usize;
        let mut full = false;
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
                name = self.store.unique_name(base, "")?;
            }
            for rule in profile_catalog::imported(&mut doc, &name)? {
                if next.games.iter().any(|r| r.same_target(&rule)) {
                    conflicts += 1;
                } else if next.games.len() >= profile_catalog::MAX_RULES {
                    full = true;
                } else {
                    next.add(rule)?;
                }
            }
        } else {
            profile_catalog::strip_global(&mut doc);
        }
        let name = self.store.create(&name, &doc)?;
        let added = next.games.len() - previous_count;
        if added != 0 && let Err(error) = self.automatic.commit(&self.store, next) {
            self.store.delete(&name)?;
            return Err(error);
        }
        // A newly imported/duplicated profile is only selected for browsing.
        self.names = self.store.names()?;
        if edit == Edit::Import {
            // Include the actual unique name. No success text may survive a
            // rejected file, failed association update or rollback.
            let mut message = tr("Imported profile “{0}”.").replace("{0}", &name);
            if added > 0 {
                message.push(' ');
                message.push_str(&tr("Games assigned: {0}.").replace("{0}", &added.to_string()));
            }
            if conflicts > 0 {
                message.push(' ');
                message.push_str(&tr("Games skipped because another profile already uses them: {0}.")
                    .replace("{0}", &conflicts.to_string()));
            }
            if full {
                message.push(' ');
                message.push_str(tr("Too many game assignments."));
            }
            self.notice = Some((false, message));
        }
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
        let click = |app: &mut App, name: &str| {
            frame(app, vec![]);
            frame(app, vec![]);
            let id = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new(name))).unwrap();
            let pos = ctx.read_response(id).unwrap().rect.center();
            for pressed in [true, false] {
                frame(app, vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos, pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: Default::default(),
                    },
                ]);
            }
        };
        let key = |key| egui::Event::Key { key, physical_key: None, pressed: true,
            repeat: false, modifiers: Default::default() };
        let prior = self.store.read(profile).unwrap().bundle().unwrap();
        click(self, "test-create-profile");
        frame(self, vec![]);
        frame(self, vec![]);
        let mode = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new(("test-create-mode", false)))).unwrap();
        let pos = ctx.read_response(mode).unwrap().rect.center();
        for pressed in [true, false] {
            frame(self, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                pos, pressed, button: egui::PointerButton::Primary, modifiers: Default::default(),
            }]);
        }
        assert!(self.browser.edit == Some(Edit::Rename));
        assert_eq!(self.browser.selected.as_deref(), Some("New profile"));
        assert_eq!(self.store.unique_name("New profile", "").unwrap(), "New profile 2");
        assert!(self.store.unique_name(&"😀".repeat(40), " copy").unwrap().encode_utf16().count() <= 80);
        frame(self, vec![]);
        assert!(ctx.memory(|m| m.has_focus(egui::Id::new(("rename-profile", "New profile")))),
            "missing rename focus (current {:?}, edit={}, needs_focus={})",
            ctx.memory(|m| m.focused()), self.browser.edit.is_some(), self.browser.rename_focus);
        frame(self, vec![egui::Event::Text("Первый".into())]);
        assert_eq!(self.browser.name, "Первый");
        frame(self, vec![key(egui::Key::Enter)]);
        assert_eq!(self.browser.selected.as_deref(), Some("Первый"), "{:?}", self.notice);
        self.begin_profile_edit(&ctx, Edit::Duplicate, "Первый");
        frame(self, vec![]);
        frame(self, vec![egui::Event::Text("Cancelled".into()), key(egui::Key::Escape)]);
        assert!(self.browser.edit.is_none());
        assert_eq!(self.browser.selected.as_deref(), Some("Первый copy"));
        self.begin_profile_edit(&ctx, Edit::Delete, "Первый copy");
        frame(self, vec![]);
        frame(self, vec![]);
        frame(self, vec![key(egui::Key::Escape)]);
        assert!(self.browser.edit.is_none());
        assert!(self.store.read("Первый copy").is_ok());
        assert_eq!(self.store.read(profile).unwrap().bundle().unwrap(), prior);
        assert_eq!(self.active, profile);
        self.store.delete("Первый copy").unwrap();
        self.store.delete("Первый").unwrap();
        self.names = self.store.names().unwrap();
        self.browser = Browser { selected: Some("Default".into()), ..Default::default() };

        // Undo affects the active profile, even with a different browser selection.
        let original = self.document.clone();
        let checkpoint = std::mem::replace(&mut self.checkpoint, original.clone());
        let edited = self.edited;
        let mut modified = original.clone();
        modified.set("Midi", "Enabled", 1);
        modified.set("Midi", "K41", 61);
        self.save(modified).unwrap();
        let after = self.store.read(profile).unwrap().bundle().unwrap();
        click(self, "test-open-undo");
        assert!(self.browser.confirm_undo);
        frame(self, vec![]);
        frame(self, vec![]);
        frame(self, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true,
            repeat: false, modifiers: Default::default(),
        }]);
        assert!(!self.browser.confirm_undo && self.edited);
        assert_eq!(self.store.read(profile).unwrap().bundle().unwrap(), after);
        click(self, "test-open-undo");
        assert!(self.browser.confirm_undo);
        click(self, "test-confirm-undo");
        assert!(!self.browser.confirm_undo && !self.edited);
        assert_eq!(self.active, profile);
        assert_eq!(self.browser.selected.as_deref(), Some("Default"));
        self.checkpoint = checkpoint;
        self.edited = edited;
        let before = self.store.read(profile).unwrap().bundle().unwrap();
        assert_ne!(before, after);
        assert_eq!(before, original.bundle().unwrap());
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

    #[cfg(not(target_os = "android"))]
    #[test]
    fn profile_card_follows_the_first_assignment_and_uses_the_rule_icon() {
        let mut auto = Automatic::default();
        let rule = |profile: &str, exe: &str, path: &str| Rule {
            profile: profile.into(), exe: exe.into(), path: path.into(), ..Default::default()
        };
        auto.rules.games = vec![
            rule("Other", "other.exe", ""),
            rule("Road", "race.exe", "/games/race.exe"),
            rule("Road", "city.exe", ""),
        ];
        auto.recent = vec!["/other/race.exe".into(), "/apps/City.exe".into()];
        let card = |auto: &Automatic, name| {
            let (detail, game) = auto.rules.card(name);
            (detail, game.map(|rule| auto.icon_path(rule).to_owned()))
        };
        assert_eq!(card(&auto, "Other").1.as_deref(), Some("other.exe"));
        assert_eq!(card(&auto, "Road"), (locale::game_count(2), Some("/games/race.exe".into())));
        auto.rules.games.remove(1);
        assert_eq!(card(&auto, "Road"), (locale::game_count(1), Some("/apps/City.exe".into())));
        auto.rules.games.pop();
        assert_eq!(card(&auto, "Road"), (locale::game_count(0), None));
        assert_eq!(card(&auto, "Default"), (tr("When no game is in focus").to_owned(), None));
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn import_reports_the_final_name_only_after_commit_and_counts_assignments() {
        let temp = isolated::Directory::new().unwrap();
        let mut app = temp.window().unwrap();
        let source = |exe: &str| Rule {
            exe: exe.into(), profile: "Road".into(), ..Default::default()
        };
        let games = [source("City.exe"), source("Track.exe")];
        let bytes = profile_catalog::export(app.document.clone(), "Road", &games).unwrap();
        let mut initial = app.automatic.rules.clone();
        initial.add(Rule { profile: app.active.clone(), ..source("city.exe") }).unwrap();
        app.automatic.commit(&app.store, initial).unwrap();
        // Exercise the data passed in from the native picker, not just parsing.
        for duplicate in [false, true] {
            app.notice = None;
            app.commit_profile(Edit::Import, "", Some(("Road.hjprofile".into(), bytes.clone()))).unwrap();
            let selected = app.browser.selected.as_deref().unwrap();
            assert_eq!(selected != "Road", duplicate);
            let mut expected = tr("Imported profile “{0}”.").replace("{0}", selected);
            if !duplicate {
                expected += " ";
                expected += &tr("Games assigned: {0}.").replace("{0}", "1");
            }
            expected += " ";
            expected += &tr("Games skipped because another profile already uses them: {0}.")
                .replace("{0}", if duplicate { "2" } else { "1" });
            assert_eq!(app.notice, Some((false, expected)));
            assert_eq!(app.active, "Default");
            assert_eq!(app.automatic.rules.games.len(), 2);
            assert_eq!(app.automatic.rules.games[1].profile, "Road");
        }
        app.notice = None;
        app.browser.name = "Road".into();
        assert!(app.commit_profile(Edit::Import, "", Some(("Road.hjprofile".into(), bytes))).is_err());
        assert!(app.notice.is_none());
    }

    #[test]
    fn capacity_and_invalid_rules_have_separate_messages() {
        let mut rules = Rules::default();
        assert_eq!(rules.add(Rule::default()).unwrap_err().to_string(), tr("This game rule is not valid."));
        rules.games.resize(profile_catalog::MAX_RULES, Rule::default());
        let valid = Rule { exe: "game.exe".into(), profile: "Race".into(), ..Default::default() };
        assert_eq!(rules.add(valid).unwrap_err().to_string(), tr("Too many game assignments."));
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn small_profile_selector_keeps_menu_commands_and_compact_mode_button() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let temp = isolated::Directory::new().unwrap();
        let mut app = temp.window().unwrap();
        app.automatic.rules.enabled = false;
        assert_eq!(app.automatic.badge(true).0, tr("Off"));
        app.automatic.rules.enabled = true;
        app.automatic.manual();
        let full = app.automatic.badge(false);
        assert_eq!(full.0, tr("Auto edit"));
        assert_eq!(app.automatic.badge(true), (tr("Auto"), full.1));
        let ctx = egui::Context::default();
        let frame = |app: &mut App, extra: f32, events| {
            let mut out = None;
            let _ = ctx.run(RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(2048., 480.))),
                events, ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let tabs: i32 = app.order().iter().map(|(_, title)|
                        caption_width(ui.painter(), tr(title), 14.) + 12).sum();
                    let area = Rect::from_min_size(ui.min_rect().min, Vec2::new(tabs as f32 + extra, 48.));
                    let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(area));
                    app.navigation(&mut bar);
                    let button = ctx.read_response(bar.id().with("active-profile")).unwrap();
                    let mode = ctx.read_response(bar.id().with("profile-automatic")).unwrap();
                    let id = egui::Popup::default_response_id(&button);
                    out = Some((button.rect, mode.rect, id));
                });
            });
            out.unwrap()
        };
        let click = |app: &mut App, at| {
            for pressed in [true, false] {
                frame(app, 85., vec![Event::PointerMoved(at), Event::PointerButton {
                    pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
                }]);
            }
        };
        let open = |app: &mut App, count| {
            let (button, mode, popup) = frame(app, 85., vec![]);
            assert_eq!(button.height(), button.width());
            assert!(button.right() < mode.left());
            click(app, button.center());
            for _ in 0..3 { frame(app, 85., vec![]); }
            assert!(egui::Popup::is_id_open(&ctx, popup));
            let bounds = ctx.memory(|m| m.area_rect(popup)).unwrap();
            assert!(bounds.height() >= count as f32 * button.height(),
                "{count} menu rows expected, got {bounds:?}");
            let row = bounds.height() / count as f32;
            (pos(bounds.center().x, bounds.top() + 1.5 * row),
             pos(bounds.center().x, bounds.top() + 2.5 * row))
        };
        // One active profile, the explicit switch, return from Auto edit and Manage.
        assert_eq!(app.names.len(), 1);
        let (_, resume) = open(&mut app, 4);
        click(&mut app, resume);
        assert!(app.automatic.rules.enabled && !app.automatic.tracker.editing());
        assert!(!app.store.root.join("GameProfiles.ini").exists());
        app.automatic.manual();
        let (toggle, _) = open(&mut app, 4);
        click(&mut app, toggle);
        assert!(!app.automatic.rules.enabled && !app.automatic.tracker.editing());
        assert!(!Automatic::load(&app.store).rules.enabled);
        let (toggle, _) = open(&mut app, 3);
        click(&mut app, toggle);
        assert!(Automatic::load(&app.store).rules.enabled);
        let (combo, mode, _) = frame(&mut app, 148., vec![]);
        assert!(mode.width() >= 56. && combo.width() > 36. && combo.right() < mode.left());
        let (_, full, _) = frame(&mut app, 310., vec![]);
        assert!(full.width() >= 74.);
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn running_app_wheel_scrolls_only_the_modal_even_at_the_edges() {
        use egui::{Event, Modifiers, MouseWheelUnit, RawInput};
        let temp = isolated::Directory::new().unwrap();
        let mut app = temp.window().unwrap();
        app.tab = Tab::Profiles;
        app.names.push("Race".into());
        app.browser.selected = Some("Race".into());
        let (send, receive) = std::sync::mpsc::channel();
        send.send((0..32).map(|i| Window {
            pid: i + 1, title: format!("Window {i}"), path: String::new(),
        }).collect()).unwrap();
        app.browser.running = Some(receive);
        let ctx = egui::Context::default();
        let mut now = 0.0;
        let mut frame = |app: &mut App, events| {
            now += 1. / 60.;
            let _ = ctx.run(RawInput {
                time: Some(now), events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(845., 315.))),
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.viewport(ui));
            });
            let list = ctx.data(|d| d.get_temp::<(Rect, f32)>(egui::Id::new("test-running-list"))).unwrap();
            (list, app.pages.scroll[Tab::Profiles as usize].offset(now))
        };
        let wheel = |delta| Event::MouseWheel {
            unit: MouseWheelUnit::Line, delta: egui::vec2(0., delta), modifiers: Modifiers::NONE,
        };
        for _ in 0..4 { frame(&mut app, vec![]); }
        let ((rect, initial), start) = frame(&mut app, vec![]);
        let center = rect.center();
        frame(&mut app, vec![Event::PointerMoved(center)]);
        frame(&mut app, vec![wheel(-2.)]);
        let ((_, inside), outside) = frame(&mut app, vec![]);
        assert!(inside > initial, "the running list must still scroll");
        assert_eq!(outside, start, "Profiles moved through Add running app");
        assert!(!app.pages.scroll[Tab::Profiles as usize].moving());
        for delta in [-32., -32., 24., 24.] {
            frame(&mut app, vec![wheel(delta)]);
            for _ in 0..8 {
                assert_eq!(frame(&mut app, vec![]).1, start);
            }
        }
        let upper = frame(&mut app, vec![]).0.1;
        assert!(upper < inside);
        frame(&mut app, vec![Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE,
        }, wheel(-2.)]);
        assert!(app.browser.running.is_none());
        for _ in 0..4 { assert_eq!(frame(&mut app, vec![]).1, start); }
        frame(&mut app, vec![wheel(-2.)]);
        let visible = frame(&mut app, vec![]).1;
        assert!(visible > start, "Profiles resumes after close");
        assert!(app.pages.scroll[Tab::Profiles as usize].moving());

        // Reopen while the outer 120 ms wheel animation is still running.
        // Neither the loading spinner nor an empty list may pass input on.
        let (send, receive) = std::sync::mpsc::channel();
        app.browser.running = Some(receive);
        assert!(app.browser.busy());
        let background = pos(20., center.y);
        assert_eq!(frame(&mut app, vec![Event::PointerMoved(background), wheel(-2.)]).1, visible);
        assert!(!app.pages.scroll[Tab::Profiles as usize].moving());
        send.send(Vec::new()).unwrap();
        for _ in 0..4 {
            assert_eq!(frame(&mut app, vec![Event::PointerMoved(center), wheel(-4.)]).1, visible);
        }
        // A short status message must not cap the next list to the old modal height.
        app.browser.leave();
        let (send, receive) = std::sync::mpsc::channel();
        app.browser.running = Some(receive);
        frame(&mut app, vec![]);
        send.send((0..12).map(|i| Window {
            pid: i + 1, title: format!("Window {i}"), path: String::new(),
        }).collect()).unwrap();
        for _ in 0..3 {
            assert_eq!(frame(&mut app, vec![]).0.0.height(), 315. - 120.);
        }
        app.browser.leave();
        assert!(!app.browser.busy() && app.browser.apps.is_none());
        app.browser.edit = Some(Edit::Rename);
        assert!(app.browser.busy() && !app.browser.modal(), "inline editing leaves page scrolling enabled");
    }

    fn focused_game() -> Automatic {
        let mut auto = Automatic::default();
        auto.rules.enabled = true;
        auto.rules.follow = true;
        auto.focus = Window { pid: 41, path: "/games/Emu".into(), title: "Race 1".into() };
        for name in ["Race", "Flight"] {
            auto.rules.add(Rule {
                profile: name.into(),
                exe: "emu".into(),
                title: name.into(),
                ..Default::default()
            }).unwrap();
        }
        auto
    }

    #[test]
    fn unreadable_foreground_does_not_replace_the_game_profile() {
        let mut auto = focused_game();
        assert_eq!(auto.rules.choice(&mut auto.tracker, &auto.focus, 0).as_deref(), Some("Race"));
        let blocked = Window { pid: 51, ..Default::default() };
        assert_eq!(auto.rules.choice(&mut auto.tracker, &blocked, 0), None);
        assert_eq!(auto.tracker.tracked(), 41);
        assert_eq!(auto.rules.choice(&mut auto.tracker, &blocked, 41).as_deref(), Some("Default"));
        assert_eq!(auto.tracker.tracked(), 0);
    }

    #[test]
    fn manual_shortcut_survives_title_noise_but_not_a_different_game() {
        let mut auto = focused_game();
        let mut noisy = auto.focus.clone();
        noisy.path = "/games/EMU".into();
        noisy.title = "Race 1 - 72 fps".into();
        auto.manual_shortcut();
        assert!(auto.tracker.editing());
        assert_eq!(auto.rules.choice(&mut auto.tracker, &noisy, 0), None);
        assert!(auto.tracker.editing());
        let mut other = noisy.clone();
        other.title = "Flight sim".into();
        assert_eq!(auto.rules.choice(&mut auto.tracker, &other, 0).as_deref(), Some("Flight"));
        assert!(!auto.tracker.editing());

        auto.manual_shortcut();
        let outside = Window { pid: 99, path: "/work".into(), title: "Work".into() };
        assert_eq!(auto.rules.choice(&mut auto.tracker, &outside, 0), None);
        assert_eq!(auto.rules.choice(&mut auto.tracker, &noisy, 0).as_deref(), Some("Race"));
        auto.manual_shortcut();
        noisy.pid += 1;
        assert_eq!(auto.rules.choice(&mut auto.tracker, &noisy, 0).as_deref(), Some("Race"));

        // A click originates inside HallJoy even if the foreground event is pending.
        auto.manual();
        assert_eq!(auto.rules.choice(&mut auto.tracker, &auto.focus, 0).as_deref(), Some("Race"));
    }

    #[test]
    fn changing_notifications_does_not_release_a_manual_profile_or_forget_an_active_game() {
        let temp = super::super::isolated::Directory::new().unwrap();
        let store = Store::at(temp.path.clone()).unwrap();
        let mut auto = focused_game();
        auto.manual();
        let mut rules = auto.rules.clone();
        rules.shortcuts.notify = true;
        auto.commit(&store, rules.clone()).unwrap();
        assert!(auto.tracker.editing());
        auto.reset();
        auto.focus = focused_game().focus;
        assert_eq!(auto.rules.choice(&mut auto.tracker, &auto.focus, 0).as_deref(), Some("Race"));
        rules.shortcuts.notify = false;
        auto.commit(&store, rules).unwrap();
        assert_eq!(auto.tracker.tracked(), 41);
    }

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

#[test]
fn game_captions_describe_the_match_not_the_icon_source() {
    let mut game = Rule {
        exe: "example".into(),
        profile: "Race".into(),
        title: String::new(),
        path: "/old/game/example".into(),
    };
    assert_eq!(rule_caption(&game), ("example", tr("Any window").to_owned()));
    for full in ["/games/race/example", r"C:\Games\Race\example"] {
        game.exe = full.into();
        game.title = "My Race".into();
        let (name, detail) = rule_caption(&game);
        assert_eq!(name, "example");
        assert!(detail.contains(&game.title) && detail.ends_with(full));
        assert!(!detail.contains("/old/game"));
    }
}
