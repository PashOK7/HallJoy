//! Only the layout editor gets catalog actions. Identity always comes from
//! the concrete file name, never a filtered row number or a model group.
use super::*;
use egui::{Id, Ui};
use halljoy_mapping::{combo_popup::{Row, icons::Icon}, ui_palette};

#[derive(Default)]
pub(super) enum Menu {
    #[default]
    Idle,
    Deleting(String),
    Creating { text: String, focus: bool },
}

impl Menu {
    pub(super) fn item(
        &mut self, ui: &mut Ui, height: f32, selected: bool,
        title: &str, name: &str, deletable: bool,
    ) -> Option<Action> {
        if !deletable {
            return combo_item(ui, height, selected, title).clicked()
                .then(|| Action::Select(name.to_owned()));
        }
        let confirming = matches!(self, Self::Deleting(target) if target == name);
        let id = ui.id().with(("layout-row", name));
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(Id::new(("test-layout-row", name)), id));
        let (_, rect) = ui.allocate_space(Vec2::new(ui.available_width(), height));
        let scale = ui.ctx().pixels_per_point();
        let geometry = Row::layout(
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
        let choose = ui.interact(hit, id, Sense::click());
        choose.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, title));
        let remove = ui.interact(primary, id.with(Icon::Delete), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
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
