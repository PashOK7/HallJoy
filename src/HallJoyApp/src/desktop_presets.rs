use super::*;
use halljoy_mapping::{
    curve_graph::Definition,
    curve_presets::{AUTO_MATCH, resolve},
    gamepad_profile::CurveTarget,
};
use std::{fs, path::Path};

const STATE_FILE: &str = "_preset_state.ini";

struct Preset {
    name: String,
    path: PathBuf,
    curve: Definition,
}

#[derive(Default)]
pub(super) struct CurvePresets {
    entries: Vec<Preset>,
    scope: Option<(Option<u16>, CurveTarget)>,
    selected: Option<String>,
    menu: Menu,
    // Keep translation keys so switching languages updates live feedback.
    status: Option<&'static str>,
}

pub(super) struct PresetApplication {
    pub name: String,
    pub curve: Definition,
    pub enable_override: bool,
}

fn library(store: &Store) -> PathBuf {
    store.root.join("CurvePresets")
}

fn load_preset(path: &Path) -> io::Result<Definition> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(invalid("Curve presets must be regular files."));
    }
    let bytes = crate::profiles::read_profile(path, true)?
        .ok_or_else(|| invalid("Curve preset disappeared."))?;
    ProfileDocument::read_curve_preset(&bytes).map_err(invalid)
}

fn preset_name(path: &Path) -> Option<&str> {
    let name = path.file_stem()?.to_str()?;
    (path.extension()?.eq_ignore_ascii_case("ini")
        && !name.eq_ignore_ascii_case("_preset_state")
        && !name.starts_with('.'))
    .then_some(name)
}

fn available_path(store: &Store, name: &str, except: Option<&Path>) -> io::Result<PathBuf> {
    let name = store::name(name)?;
    let dir = library(store);
    fs::create_dir_all(&dir)?;
    let base = store::fit_stem(name, "")
        .filter(|s| !s.eq_ignore_ascii_case("_preset_state"))
        .ok_or_else(|| invalid("Choose a name that is valid on Windows."))?;
    if let Some(old) = except
        && preset_name(old).is_some_and(|s| s.to_lowercase() == base.to_lowercase())
    {
        return Ok(old.to_owned());
    }
    let mut taken = std::collections::BTreeSet::new();
    for entry in fs::read_dir(&dir)? {
        if let Some(name) = preset_name(&entry?.path()) {
            taken.insert(name.to_lowercase());
        }
    }
    for index in 0..10_000 {
        let candidate = if index == 0 {
            base.clone()
        } else {
            // Only Create suggests a numbered alternative. Rename must
            // report the collision without touching either existing file.
            if except.is_some() {
                return Err(io::Error::new(io::ErrorKind::AlreadyExists,
                    tr("Rename failed: name already exists.").to_owned()));
            }
            store::fit_stem(&base, &format!(" ({index})"))
                .ok_or_else(|| invalid("Rename failed: invalid name."))?
        };
        if !taken.contains(&candidate.to_lowercase()) {
            return Ok(dir.join(format!("{candidate}.ini")));
        }
    }
    Err(invalid("Could not find an available curve preset name."))
}

impl CurvePresets {
    fn refresh(&mut self, store: &Store) -> io::Result<()> {
        let list = match fs::read_dir(library(store)) {
            Ok(list) => list,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.entries.clear();
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        let mut entries = Vec::new();
        for entry in list {
            let path = entry?.path();
            if let Some(name) = preset_name(&path)
                && let Ok(curve) = load_preset(&path)
            {
                entries.push(Preset {
                    name: name.to_owned(),
                    path,
                    curve,
                });
            }
        }
        entries.sort_by_cached_key(|entry| (entry.name.to_lowercase(), entry.name.clone()));
        entries.dedup_by(|a, b| a.name.to_lowercase() == b.name.to_lowercase());
        self.entries = entries;
        Ok(())
    }

    fn set_scope(
        &mut self,
        store: &Store,
        scope: (Option<u16>, CurveTarget),
        curve: &Definition,
    ) -> io::Result<()> {
        if self.scope == Some(scope) {
            return Ok(());
        }
        let initial = self.scope.is_none();
        if initial {
            self.refresh(store)?;
        }
        self.scope = Some(scope);
        self.status = None;
        self.menu = Menu::default();
        self.selected = if initial {
            crate::profiles::read_profile(&library(store).join(STATE_FILE), false)?
                .and_then(|bytes| ProfileDocument::parse(&bytes).ok())
                .and_then(|doc| doc.get("UI", "ActiveName").map(str::to_owned))
        } else {
            None
        };
        if self.row().is_none() {
            let row = resolve(curve, AUTO_MATCH, self.entries.len() as u32, |index| {
                self.entries.get(index as usize).map(|entry| entry.curve)
            })
            .row;
            self.selected = self
                .entries
                .get(row as usize)
                .map(|entry| entry.name.clone());
        }
        Ok(())
    }

    fn row(&self) -> Option<usize> {
        let name = self.selected.as_ref()?.to_lowercase();
        self.entries
            .iter()
            .position(|entry| entry.name.to_lowercase() == name)
    }

    pub(super) fn select(
        &mut self,
        store: &Store,
        scope: (Option<u16>, CurveTarget),
        name: Option<String>,
    ) -> io::Result<()> {
        let mut state = ProfileDocument::default();
        state.set("HallJoyPersistence", "SchemaVersion", 1);
        state.set("HallJoyPersistence", "Kind", "CurveState");
        state.set(
            "UI",
            "ActiveName",
            name.as_deref().unwrap_or_default(),
        );
        store::write(&library(store).join(STATE_FILE), &state.serialize(), true)?;
        self.scope = Some(scope);
        self.selected = name;
        Ok(())
    }

    fn selected_preset(&self) -> Option<&Preset> {
        self.row().and_then(|row| self.entries.get(row))
    }

    fn application(&self, path: &Path, enable_override: bool) -> io::Result<PresetApplication> {
        Ok(PresetApplication {
            name: preset_name(path)
                .ok_or_else(|| invalid("Invalid curve preset path."))?
                .to_owned(),
            curve: load_preset(path)?,
            enable_override,
        })
    }

    fn unchanged(&self, path: &Path) -> io::Result<()> {
        let visible = self.entries.iter().find(|p| p.path == path)
            .ok_or_else(|| invalid("Curve preset disappeared."))?;
        if load_preset(path)? != visible.curve {
            return Err(invalid("Curve preset changed on disk. Reopen the preset list first."));
        }
        Ok(())
    }

    fn save_selected(&mut self, store: &Store, curve: Definition) -> io::Result<()> {
        let preset = self.selected_preset().ok_or_else(|| invalid("Select a curve preset first."))?;
        let path = preset.path.clone();
        let name = preset.name.clone();
        self.unchanged(&path)?;
        store::write(&path, &ProfileDocument::encode_curve_preset(curve), true)?;
        self.refresh(store)?;
        self.select(store, self.scope.unwrap(), Some(name))
    }

    // Publish the new file and active name before retiring any existing
    // file. If the second write fails, roll back only our own new bytes.
    fn publish_selected(&mut self, store: &Store, path: &Path, curve: Definition) -> io::Result<()> {
        let name = preset_name(path).ok_or_else(|| invalid("Invalid curve preset path."))?;
        let bytes = ProfileDocument::encode_curve_preset(curve);
        store::write(path, &bytes, false)?;
        if let Err(e) = self.select(store, self.scope.unwrap(), Some(name.to_owned())) {
            if path.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
                && fs::read(path).is_ok_and(|current| current == bytes)
            {
                fs::remove_file(path)?;
            }
            return Err(e);
        }
        Ok(())
    }

    fn create(&mut self, store: &Store, name: &str, curve: Definition) -> io::Result<()> {
        let path = available_path(store, name, None)?;
        self.publish_selected(store, &path, curve)?;
        self.refresh(store)
    }

    fn rename(
        &mut self,
        store: &Store,
        path: &Path,
        name: &str,
        curve: Definition,
    ) -> io::Result<()> {
        self.unchanged(path)?;
        let new_path = available_path(store, name, Some(path))?;
        if new_path == path {
            return Ok(());
        }
        if self.selected_preset().is_some_and(|entry| entry.path == path) {
            // Renaming the active preset also saves its current edits.
            self.publish_selected(store, &new_path, curve)?;
            if self.unchanged(path).and_then(|_| fs::remove_file(path)).is_err() {
                self.refresh(store)?;
                return Err(invalid("Rename incomplete: new preset saved, but old preset could not be deleted."));
            }
        } else {
            halljoy_mapping::profile_files::move_new(path, &new_path)?;
        }
        self.refresh(store)
    }

    fn delete(&mut self, store: &Store, path: &Path) -> io::Result<()> {
        self.unchanged(path)?;
        let active = self.selected_preset().is_some_and(|entry| entry.path == path);
        if active {
            // A read-only state file must not leave the old selection
            // pointing to a preset we have already removed.
            let previous = self.selected.clone();
            self.select(store, self.scope.unwrap(), None)?;
            if let Err(error) = self.unchanged(path).and_then(|_| fs::remove_file(path)) {
                self.select(store, self.scope.unwrap(), previous)?;
                return Err(error);
            }
        } else {
            fs::remove_file(path)?;
        }
        self.refresh(store)
    }
}

const CONFIRM_MS: u32 = 1600;

struct InlineName {
    path: Option<PathBuf>,
    text: String,
    focus: bool,
}

impl InlineName {
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        typing: &mut Vec<egui::Id>,
    ) -> Option<Command> {
        let id = ui.id().with(("preset-name", &self.path));
        if self.focus {
            use egui::text::{CCursor, CCursorRange};
            let mut state = egui::text_edit::TextEditState::default();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(0),
                CCursor::new(self.text.chars().count()),
            )));
            state.store(ui.ctx(), id);
            ui.memory_mut(|mem| mem.request_focus(id));
            self.focus = false;
        }
        typing.push(id);
        let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let commit = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let response = fields::editor(ui, id, rect, &mut self.text, tr("Preset name"), false);
        if cancel || commit || !response.has_focus() {
            ui.memory_mut(|m| m.surrender_focus(id));
            if cancel || self.text.trim().is_empty() {
                return Some(Command::Cancel);
            }
            return Some(Command::Commit(self.path.clone(), self.text.clone()));
        }
        None
    }
}

enum Command {
    Apply(PathBuf),
    Edit(InlineName),
    Commit(Option<PathBuf>, String),
    Cancel,
    Delete(PathBuf),
}

#[derive(Default)]
struct Menu {
    editing: Option<InlineName>,
    pending: Option<(PathBuf, f64)>,
}

impl Menu {
    fn row(
        &mut self,
        ui: &mut egui::Ui,
        typing: &mut Vec<egui::Id>,
        height: f32,
        entry: Option<&Preset>,
        selected: bool,
    ) -> Option<Command> {
        use halljoy_mapping::{
            combo_popup::{Row, icons::Icon},
            ui_palette,
        };
        let (_, rect) = ui.allocate_space(Vec2::new(ui.available_width(), height));
        let scale = ui.ctx().pixels_per_point();
        let geometry = Row::preset(
            (rect.width() * scale).round() as i32,
            (rect.height() * scale).round() as i32,
            (96. * scale).round() as u32,
            entry.is_none(),
        );
        let area = |bounds| combo_pixels(rect, scale, bounds);
        let path = entry.map(|p| &p.path);
        let inactive = self.editing.is_none();
        let editing = self.editing.as_mut().filter(|e| e.path.as_ref() == path);
        let name = entry.map_or(tr("+ Create New Preset..."), |p| p.name.as_str());
        let id = ui.id().with(("preset-row", path));
        let hot = ui.rect_contains_pointer(rect) && inactive;
        paint_combo_item(
            ui,
            rect,
            area(geometry.text),
            if editing.is_some() { "" } else { name },
            hot,
            selected,
        );
        if let Some(editor) = editing {
            return editor.show(ui, area(geometry.edit), typing);
        }
        if self.editing.is_some() {
            return None;
        }
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-preset-row", name)), id));
        let hit = ui.interact(rect, id, Sense::click());
        hit.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, name)
        });
        if let Some(preset) = entry {
            for (icon, bounds, label) in [
                (Icon::Rename, geometry.secondary, "Rename"),
                (Icon::Delete, geometry.primary, "Delete"),
            ] {
                let button = area(bounds);
                let action = ui
                    .interact(button, id.with(icon), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let color = match (icon, action.hovered(), hot) {
                    (Icon::Delete, true, _) => [255, 80, 80],
                    (Icon::Delete, _, true) => [25; 3],
                    (Icon::Rename, _, true) => [12; 3],
                    _ => ui_palette::MUTED,
                };
                paint_remap_texture(
                    ui.painter(),
                    button,
                    GamepadTexture::ComboAction(icon, ui_palette::colorref(color)),
                );
                if action.clicked() {
                    return Some(if icon == Icon::Delete {
                        Command::Delete(preset.path.clone())
                    } else {
                        Command::Edit(InlineName {
                            path: Some(preset.path.clone()),
                            text: preset.name.clone(),
                            focus: true,
                        })
                    });
                }
                if icon == Icon::Delete
                    && self
                        .pending
                        .as_ref()
                        .is_some_and(|(path, _)| path == &preset.path)
                {
                    egui::Tooltip::for_widget(&action).show(|ui| {
                        widgets::label(ui, tr("Click again to confirm delete"));
                    });
                } else {
                    action.on_hover_text(tr(label));
                }
            }
        }
        hit.clicked().then(|| match entry {
            Some(preset) => Command::Apply(preset.path.clone()),
            None => Command::Edit(InlineName {
                path: None,
                text: String::new(),
                focus: true,
            }),
        })
    }

    fn confirm(&mut self, path: &Path, now: f64, shift: bool) -> bool {
        let elapsed = self
            .pending
            .take()
            .filter(|(p, _)| p == path)
            .map(|(_, at)| ((now - at) * 1000.).round() as u32);
        if halljoy_mapping::curve_presets::halljoy_curve_preset_delete_confirmed(
            shift as u32,
            elapsed.is_some() as u32,
            elapsed.unwrap_or_default(),
            CONFIRM_MS,
        ) != 0
        {
            true
        } else {
            self.pending = Some((path.to_owned(), now));
            false
        }
    }
}

impl CurvePresets {
    fn status_text(&self) -> Option<String> {
        if self.menu.editing.as_ref().is_some_and(|e| e.path.is_none()) {
            return Some(tr("Type a name and press Enter to create a new preset.").to_owned());
        }
        let text = tr(self.status?);
        Some(text.replace("{0}", self.selected.as_deref().unwrap_or_default()))
    }

    pub(super) fn show_status(&self, ui: &mut egui::Ui) {
        if let Some(text) = self.status_text() {
            let rect = widgets::row(ui, 18.);
            paint_caption(ui.painter(), rect, &text, 14., widgets::MUTED, LEFT_CAPTION);
        }
    }

    pub(super) fn finish_apply(&mut self, reverted: bool) {
        self.status = reverted.then_some("Unsaved preset changes discarded.");
    }

    fn controls(
        &mut self,
        ui: &mut egui::Ui,
        typing: &mut Vec<egui::Id>,
        store: &Store,
        curve: Definition,
        face: Rect,
    ) -> io::Result<Option<PresetApplication>> {
        use halljoy_mapping::combo_popup::icons::Icon;
        let selected = self.row();
        let dirty = selected.is_some_and(|row| {
            resolve(&curve, row as i32, self.entries.len() as u32, |index| {
                self.entries.get(index as usize).map(|entry| entry.curve)
            })
            .dirty
                != 0
        });
        let caption = selected.map_or(tr("Custom"), |row| self.entries[row].name.as_str());
        let width = face.width();
        let (anchor, icon) = combo_face_actions(ui, face, "keyboard-curve-preset", caption, dirty);
        let popup = egui::Popup::default_response_id(&anchor);
        if let Some(icon) = icon {
            egui::Popup::close_id(ui.ctx(), popup);
            self.menu = Menu::default();
            self.status = None;
            if icon == Icon::Save {
                self.save_selected(store, curve).map_err(|error| {
                    let text = tr("ERROR: Failed to save preset: {0}")
                        .replace("{0}", self.selected.as_deref().unwrap_or_default());
                    invalid(format!("{text} {}", tr(&error.to_string())))
                })?;
                self.status = Some("Preset saved: {0}");
            } else if let Some(preset) = self.selected_preset() {
                return self.application(&preset.path, false).map(Some);
            }
            return Ok(None);
        }
        if anchor.clicked() && !egui::Popup::is_id_open(ui.ctx(), popup) {
            self.menu = Menu::default();
            self.refresh(store)?;
        }
        let now = ui.input(|i| i.time);
        if self
            .menu
            .pending
            .as_ref()
            .is_some_and(|(_, at)| now - at > CONFIRM_MS as f64 / 1000.)
        {
            self.menu.pending = None;
        }
        let mut command = None;
        let selected = self.row();
        combo_popup(&anchor, width.max(240.), |ui, height| {
            let count = self.entries.len() + 1;
            egui::ScrollArea::vertical()
                .max_height(height * 10.)
                .show_rows(ui, height, count, |ui, visible| {
                    if let Some(edit) = self.menu.editing.as_ref() {
                        let index = match &edit.path {
                            Some(path) => self.entries.iter().position(|p| p.path == *path),
                            None => Some(count - 1),
                        };
                        if !index.is_some_and(|row| visible.contains(&row)) {
                            self.menu.editing = None;
                        }
                    }
                    for index in visible {
                        if let Some(action) = self.menu.row(
                            ui,
                            typing,
                            height,
                            self.entries.get(index),
                            selected == Some(index),
                        ) {
                            command = Some(action);
                        }
                    }
                });
        });
        if !anchor.enabled() || !egui::Popup::is_id_open(ui.ctx(), popup) {
            self.menu = Menu::default();
        }
        let Some(command) = command else {
            return Ok(None);
        };
        ui.ctx().request_repaint();
        self.status = None;
        match command {
            Command::Edit(editor) => {
                self.menu.pending = None;
                self.menu.editing = Some(editor);
                return Ok(None);
            }
            Command::Delete(path) => {
                if !self
                    .menu
                    .confirm(&path, now, ui.input(|i| i.modifiers.shift))
                {
                    ui.ctx()
                        .request_repaint_after(Duration::from_millis(CONFIRM_MS as u64 + 1));
                    return Ok(None);
                }
                self.delete(store, &path).map_err(|error| invalid(format!("{} {}",
                    tr("ERROR: Failed to delete preset."), tr(&error.to_string()))))?;
                self.status = Some("Preset deleted.");
            }
            Command::Apply(path) => {
                self.menu = Menu::default();
                egui::Popup::close_id(ui.ctx(), popup);
                return self.application(&path, true).map(Some);
            }
            Command::Commit(path, name) => {
                let (result, completed) = if let Some(path) = path {
                    let renamed = preset_name(&path).is_some_and(|old| !old.eq_ignore_ascii_case(name.trim()));
                    (self.rename(store, &path, &name, curve), renamed.then_some("Preset renamed."))
                } else {
                    (self.create(store, &name, curve).map_err(|error| invalid(format!("{} {}",
                        tr("ERROR: Failed to create preset."), tr(&error.to_string())))), Some("Preset created."))
                };
                if let Err(e) = result {
                    if let Some(edit) = self.menu.editing.as_mut() {
                        edit.focus = true;
                    }
                    return Err(e);
                }
                self.status = completed;
            }
            Command::Cancel => {}
        }
        self.menu = Menu::default();
        egui::Popup::close_id(ui.ctx(), popup);
        Ok(None)
    }
}

impl App {
    pub(super) fn preset_controls(
        &mut self,
        ui: &mut egui::Ui,
        target: CurveTarget,
        curve: Definition,
        face: Rect,
    ) -> Option<PresetApplication> {
        let result = self
            .curve_presets
            .set_scope(&self.store, (self.key, target), &curve)
            .and_then(|_| {
                self.curve_presets
                    .controls(ui, &mut self.typing, &self.store, curve, face)
            });
        match result {
            Ok(apply) => apply,
            Err(error) => {
                self.result(Err(error));
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_catalog_creates_selects_saves_renames_and_deletes_windows_files() {
        let root =
            std::env::temp_dir().join(format!("halljoy-curve-library-{}", std::process::id()));
        let store = Store::at(root.clone()).unwrap();
        let scope = (None, CurveTarget::Global);
        let curve = ProfileDocument::default().keyboard_curve(None).unwrap();
        let mut library = CurvePresets::default();
        library.set_scope(&store, scope, &curve).unwrap();
        assert!(library.create(&store, "../invalid", curve).is_err());
        library.create(&store, "Soft", curve).unwrap();
        library.create(&store, "soft", curve).unwrap();
        let selected = library.selected_preset().unwrap().path.clone();
        assert_eq!(preset_name(&selected), Some("soft (1)"));
        let mut next = curve;
        next.points[3].y = 0.6;
        library.save_selected(&store, next).unwrap();
        assert!((load_preset(&selected).unwrap().points[3].y - 0.6).abs() < 0.001);
        assert_eq!(
            load_preset(&selected.with_file_name("Soft.ini"))
                .unwrap()
                .points[3]
                .y,
            1.0
        );
        let inactive = selected.with_file_name("Soft.ini");
        let original = fs::read(&inactive).unwrap();
        library.rename(&store, &inactive, "Warm", next).unwrap();
        assert!(!inactive.exists());
        assert_eq!(fs::read(selected.with_file_name("Warm.ini")).unwrap(), original);
        assert_eq!(library.selected_preset().unwrap().path, selected);
        library.rename(&store, &selected, "Gentle", next).unwrap();
        assert!(!selected.exists());
        let mut reopened = CurvePresets::default();
        reopened.set_scope(&store, scope, &next).unwrap();
        let selected = reopened.selected_preset().unwrap().path.clone();
        assert_eq!(preset_name(&selected), Some("Gentle"));
        reopened.delete(&store, &selected).unwrap();
        assert!(reopened.selected_preset().is_none());
        assert_eq!(reopened.entries.len(), 1);
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn preset_conflicts_readonly_state_and_concurrent_changes_preserve_the_originals() {
        let temp = super::super::isolated::Directory::new().unwrap();
        let store = Store::at(temp.path.clone()).unwrap();
        let mut presets = CurvePresets::default();
        let mut curve = ProfileDocument::default().keyboard_curve(None).unwrap();
        presets.set_scope(&store, (None, CurveTarget::Global), &curve).unwrap();
        let long = format!("{}🔹","ё".repeat(78));
        presets.create(&store, &long, curve).unwrap();
        presets.create(&store, &long, curve).unwrap();
        let name = &presets.selected_preset().unwrap().name;
        assert!(name.ends_with(" (1)") && name.encode_utf16().count() == 80);
        presets.create(&store, "Первый", curve).unwrap();
        presets.create(&store, "Мягкий", curve).unwrap();
        let file = presets.selected_preset().unwrap().path.clone();
        curve.points[3].y = 0.6;
        let old = fs::read(&file).unwrap();
        let err = presets.rename(&store, &file, "пЕРВЫЙ", curve).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert!(presets.rename(&store, &file, "МЯГКИЙ", curve).is_ok());
        assert_eq!(fs::read(&file).unwrap(), old);
        assert_eq!(presets.entries.len(), 4);
        let state = library(&store).join(STATE_FILE);
        fs::remove_file(&state).unwrap();
        fs::create_dir(&state).unwrap();
        assert!(presets.rename(&store, &file, "Next", curve).is_err());
        assert!(presets.delete(&store, &file).is_err());
        assert!(!file.with_file_name("Next.ini").exists());
        assert_eq!(presets.selected_preset().unwrap().path, file);
        assert_eq!(fs::read(&file).unwrap(), old);
        fs::remove_dir(&state).unwrap();
        let external = ProfileDocument::encode_curve_preset(curve);
        fs::write(&file, &external).unwrap();
        assert!(presets.delete(&store, &file).is_err());
        assert!(presets.rename(&store, &file, "Changed", curve).is_err());
        assert!(presets.save_selected(&store, curve).is_err());
        assert_eq!(fs::read(&file).unwrap(), external);
    }

    #[test]
    fn delete_confirmation_is_bounded_and_file_specific() {
        let mut menu = Menu::default();
        let a = Path::new("one.ini");
        let b = Path::new("two.ini");
        assert!(!menu.confirm(a, 0., false));
        assert!(!menu.confirm(b, 0.2, false));
        assert!(!menu.confirm(b, 1.81, false));
        assert!(menu.confirm(b, 3.41, false));
        assert!(menu.confirm(a, 4., true));
        assert!(menu.pending.is_none());
    }

    #[test]
    fn preset_popup_handles_pointer_inline_edits_and_embedded_icons() {
        use egui::{Event, Key, Modifiers, PointerButton, RawInput};
        use halljoy_mapping::combo_popup::icons::Icon;
        let root =
            std::env::temp_dir().join(format!("halljoy-preset-actions-{}", std::process::id()));
        let store = Store::at(root.clone()).unwrap();
        let mut library = CurvePresets::default();
        let mut curve = ProfileDocument::default().keyboard_curve(None).unwrap();
        library
            .set_scope(&store, (None, CurveTarget::Global), &curve)
            .unwrap();
        library.create(&store, "Soft", curve).unwrap();
        let ctx = egui::Context::default();
        let frame = |library: &mut CurvePresets, curve: Definition, events| {
            let mut anchor = egui::Id::NULL;
            let mut apply = None;
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(440., 360.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        anchor = ui.id().with("keyboard-curve-preset");
                        let (face, _) = super::super::panels::curve_controls(
                            ui, false, curve.linear, true, |_| {},
                        );
                        if let Some(result) =
                            library.controls(ui, &mut vec![], &store, curve, face).unwrap()
                        {
                            apply = Some(result);
                        }
                    });
                },
            );
            (anchor, apply)
        };
        let click = |library: &mut CurvePresets, curve, at| {
            frame(library, curve, vec![Event::PointerMoved(at)]);
            let event = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(library, curve, vec![event(true)]);
            let result = frame(library, curve, vec![event(false)]).1;
            // read_response returns the previous pass. Let the popup settle
            // after its hidden measurement pass before reading hit rectangles.
            frame(library, curve, vec![]);
            frame(library, curve, vec![]);
            result
        };
        let key = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let (anchor, _) = frame(&mut library, curve, vec![]);
        let center = |id| ctx.read_response(id).unwrap().rect.center();
        let face = center(anchor);
        let popup = egui::Popup::default_response_id(&ctx.read_response(anchor).unwrap());
        let row = |name: &str| {
            ctx.data(|d| {
                d.get_temp::<egui::Id>(egui::Id::new(("test-preset-row", name)))
                    .unwrap()
            })
        };
        curve.points[3].y = 0.6;
        frame(&mut library, curve, vec![]);
        let restore = click(&mut library, curve, center(anchor.with(Icon::Revert))).unwrap();
        assert_eq!(restore.curve.points[3].y, 1.0);
        assert!(!restore.enable_override && !egui::Popup::is_id_open(&ctx, popup));
        library.finish_apply(!restore.enable_override);
        assert_eq!(library.status_text().as_deref(), Some(tr("Unsaved preset changes discarded.")));
        click(&mut library, curve, center(anchor.with(Icon::Save)));
        for index in 0..halljoy_mapping::language::LANGUAGES.len() {
            locale::use_language(index);
            assert_eq!(library.status_text().unwrap(), tr("Preset saved: {0}").replace("{0}", "Soft"));
        }
        locale::use_language(0);
        assert!(!egui::Popup::is_id_open(&ctx, popup));
        assert!(
            (load_preset(&library.selected_preset().unwrap().path)
                .unwrap()
                .points[3]
                .y
                - 0.6)
                .abs()
                < 0.001
        );
        click(&mut library, curve, face);
        assert!(egui::Popup::is_id_open(&ctx, popup));
        let rename = center(row("Soft").with(Icon::Rename));
        assert!(click(&mut library, curve, rename).is_none());
        assert!(library.menu.editing.is_some());
        frame(&mut library, curve, vec![Event::Text("Cancelled".into())]);
        frame(&mut library, curve, vec![key(Key::Escape)]);
        assert_eq!(library.selected.as_deref(), Some("Soft"));
        assert!(!egui::Popup::is_id_open(&ctx, popup));
        click(&mut library, curve, face);
        click(&mut library, curve, center(row("Soft").with(Icon::Rename)));
        frame(&mut library, curve, vec![Event::Text("Gentle".into())]);
        frame(&mut library, curve, vec![key(Key::Enter)]);
        assert_eq!(library.selected.as_deref(), Some("Gentle"));
        assert_eq!(library.status_text().as_deref(), Some(tr("Preset renamed.")));
        click(&mut library, curve, face);
        click(
            &mut library,
            curve,
            center(row(tr("+ Create New Preset..."))),
        );
        assert_eq!(library.status_text().as_deref(), Some(tr("Type a name and press Enter to create a new preset.")));
        frame(&mut library, curve, vec![Event::Text("New".into())]);
        frame(&mut library, curve, vec![key(Key::Enter)]);
        assert_eq!(library.selected.as_deref(), Some("New"));
        assert_eq!(library.status_text().as_deref(), Some(tr("Preset created.")));
        click(&mut library, curve, face);
        let del = center(row("New").with(Icon::Delete));
        click(&mut library, curve, del);
        assert!(egui::Popup::is_id_open(&ctx, popup));
        assert_eq!(library.entries.len(), 2);
        click(&mut library, curve, del);
        assert_eq!(library.entries.len(), 1);
        assert_eq!(library.status_text().as_deref(), Some(tr("Preset deleted.")));
        assert!(library.selected.is_none());
        click(&mut library, curve, face);
        let apply = click(&mut library, curve, center(row("Gentle"))).unwrap();
        assert!(apply.enable_override);
        assert_eq!(apply.name, "Gentle");
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }
}
