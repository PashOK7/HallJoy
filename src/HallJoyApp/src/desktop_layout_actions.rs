//! The editor and overlay share catalog actions. Identity always comes from
//! the concrete file name, never a filtered row number or a model group.
use super::*;
use egui::{Id, Ui};
use halljoy_mapping::{combo_popup::{Row, icons::Icon}, ui_palette};

#[derive(Default)]
pub(in crate::desktop) enum Menu {
    #[default]
    Idle,
    Deleting(String),
    Renaming { target: String, text: String, focus: bool },
    Creating { text: String, focus: bool },
}

impl Menu {
    pub(in crate::desktop) fn rename(
        &mut self, ui: &mut Ui, height: f32, typing: &mut Vec<Id>, catalog: &Catalog,
    ) -> Option<String> {
        let Self::Renaming { target, text, focus } = self else { return None };
        let id = ui.id().with(("rename-layout", target.as_str()));
        let (_, rect) = ui.allocate_space(Vec2::new(ui.available_width(), height));
        let mut input = rect.shrink(2.);
        input.max.x -= height;
        let mut apply = rect;
        apply.min.x = rect.right() - height;
        if std::mem::take(focus) {
            use egui::text::{CCursor, CCursorRange};
            let mut state = egui::text_edit::TextEditState::default();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(0), CCursor::new(text.chars().count()),
            )));
            state.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
        }
        typing.push(id);
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let field = fields::editor(ui, id, input, text, tr("Custom layout name"), false);
        let valid = layout_catalog::rename_target(catalog, target, text);
        let save = ui.interact(apply, id.with("save"), Sense::click()).on_hover_text(tr("Save"));
        let ink = if valid.is_err() { widgets::MUTED } else if save.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            Color32::WHITE
        } else { ACCENT };
        let c = apply.center();
        ui.painter().line(vec![c + Vec2::new(-6., 0.), c + Vec2::new(-2., 4.),
            c + Vec2::new(6., -5.)], Stroke::new(1.8, ink));
        if cancel {
            *self = Self::Idle;
            ui.ctx().request_repaint();
            return None;
        }
        if let Err(error) = valid {
            let (_, bounds) = ui.allocate_space(Vec2::new(ui.available_width(), 22.));
            paint_caption(ui.painter(), bounds.shrink2(Vec2::new(4., 0.)),
                &error.to_string(), 12., Color32::from_rgb(255, 116, 116), FIT_CAPTION);
            if enter || save.clicked() { field.request_focus(); }
        } else if enter || save.clicked() {
            ui.memory_mut(|m| m.surrender_focus(id));
            return Some(text.trim().to_owned());
        }
        None
    }

    pub(in crate::desktop) fn item(
        &mut self, ui: &mut Ui, height: f32, selected: bool,
        title: &str, name: &str, deletable: bool, renamable: bool, preview: impl FnOnce(),
    ) -> Option<Action> {
        if !deletable {
            let item = combo_item(ui, height, selected, title);
            if item.hovered() { preview(); }
            return item.clicked().then(|| Action::Select(name.to_owned()));
        }
        let confirming = matches!(self, Self::Deleting(target) if target == name);
        let id = ui.id().with(("layout-row", name));
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(Id::new(("test-layout-row", name)), id));
        let (_, rect) = ui.allocate_space(Vec2::new(ui.available_width(), height));
        let scale = ui.ctx().pixels_per_point();
        let row = if renamable && !confirming { Row::preset } else { Row::layout };
        let geometry = row(
            (rect.width() * scale).round() as i32, (height * scale).round() as i32,
            (96. * scale).round() as u32, confirming,
        );
        let area = |bounds| combo_pixels(rect, scale, bounds);
        let hot = ui.rect_contains_pointer(rect);
        paint_combo_row(ui, rect, area(geometry.text), title, hot, selected, confirming);
        let primary = area(geometry.primary);
        if confirming {
            // Cancel covers the former trash icon. No timer, double click
            // or modifier can confirm a deletion at the old location.
            for (bounds, label, confirm) in [(primary, "Delete", true), (area(geometry.secondary), "Cancel", false)] {
                let button = ui.interact(bounds, id.with(label), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let shade = match (confirm, button.hovered()) {
                    (true, true) => Color32::from_rgb(204, 70, 76),
                    (true, false) => Color32::from_rgb(155, 48, 57),
                    (false, true) => Color32::from_gray(83),
                    (false, false) => Color32::from_gray(58),
                };
                ui.painter().rect_filled(bounds, 0., shade);
                paint_caption(ui.painter(), bounds, tr(label), 13., Color32::WHITE, FIT_CAPTION);
                if button.clicked() {
                    *self = Self::Idle;
                    return confirm.then(|| Action::Delete(name.to_owned()));
                }
            }
            return None;
        }
        let mut hit = rect;
        hit.max.x = primary.left() - 3.;
        if renamable {
            let pencil = area(geometry.secondary);
            hit.max.x = pencil.left() - 3.;
            let edit = ui.interact(pencil, id.with(Icon::Rename), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tr("Rename"));
            let ink = if edit.hovered() { [255; 3] } else if hot { [12; 3] } else { ui_palette::MUTED };
            paint_remap_texture(ui.painter(), pencil, GamepadTexture::ComboAction(Icon::Rename, ui_palette::colorref(ink)));
            if edit.clicked() {
                *self = Self::Renaming { target: name.to_owned(), text: name.to_owned(), focus: true };
                ui.ctx().request_repaint();
            }
        }
        let choose = ui.interact(hit, id, Sense::click());
        if choose.hovered() { preview(); }
        choose.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, title));
        let remove = ui.interact(primary, id.with(Icon::Delete), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tr("Delete"));
        let ink = if remove.hovered() { [255, 80, 80] } else if hot { [25; 3] } else { ui_palette::MUTED };
        paint_remap_texture(ui.painter(), primary, GamepadTexture::ComboAction(Icon::Delete, ui_palette::colorref(ink)));
        if remove.clicked() {
            *self = Self::Deleting(name.to_owned());
            ui.ctx().request_repaint();
        }
        choose.clicked().then(|| Action::Select(name.to_owned()))
    }

    pub(super) fn create(&mut self, ui: &mut Ui, height: f32, typing: &mut Vec<Id>, brand: &str) -> Option<Action> {
        let Self::Creating { text, focus } = self else {
            let create = combo_item(ui, height, false, tr("+ Create New Layout..."));
            #[cfg(test)]
            ui.data_mut(|data| data.insert_temp(Id::new("test-layout-create"), create.id));
            if create.clicked() {
                *self = Self::Creating { text: String::new(), focus: true };
                ui.ctx().request_repaint();
            }
            return None;
        };
        let id = ui.id().with("new-layout");
        let (_, rect) = ui.allocate_space(Vec2::new(ui.available_width(), height));
        if std::mem::take(focus) {
            egui::text_edit::TextEditState::default().store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
        }
        typing.push(id);
        let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let field = fields::editor(ui, id, rect.shrink(2.), text, tr("Custom layout name"), false);
        if cancel || enter || !field.has_focus() {
            ui.memory_mut(|m| m.surrender_focus(id));
            let name = text.trim();
            let result = (enter && !cancel && !name.is_empty()).then(|| Action::Create {
                name: name.to_owned(),
                brand: if matches!(brand, "" | "All") { "Custom" } else { brand }.to_owned(),
            });
            *self = Self::Idle;
            return result;
        }
        None
    }
}
