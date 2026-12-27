//! Thumbnail of a layout shown while it is hovered in a picker list.
use super::*;
use crate::layouts::checks;

const WIDTH: f32 = 360.;
/// Tall layouts are scaled down to this height.
const MAX_HEIGHT: f32 = 160.;
/// Room for the key count, the differences and the frame below it.
const DETAILS_HEIGHT: f32 = 80.;
/// Distance from the window edges.
const MARGIN: f32 = 8.;
/// Labels listed for one kind of difference before the list is cut.
const LISTED_KEYS: usize = 8;

fn names<'a>(keys: impl Iterator<Item = &'a Key>) -> Option<String> {
    let labels: Vec<_> = keys.map(|key| key.label.replace('\n', " ")).collect();
    let mut text = labels.iter().take(LISTED_KEYS).map(String::as_str).collect::<Vec<_>>().join("  ");
    if labels.len() > LISTED_KEYS {
        text.push_str(&format!("  +{}", labels.len() - LISTED_KEYS));
    }
    (!labels.is_empty()).then_some(text)
}

/// Show the thumbnail at the window edge that has more room beside the list,
/// so that it covers neither the search field nor the neighbouring rows.
pub(super) fn hover(ui: &egui::Ui, row: Rect, layout: &Layout, active: Option<&Layout>) {
    if !ui.rect_contains_pointer(row) { return; }
    let (screen, list) = (ui.ctx().content_rect().shrink(MARGIN), ui.clip_rect());
    let above = list.top() - screen.top() >= screen.bottom() - list.bottom();
    let (pivot, y) = if above { (egui::Align2::LEFT_TOP, screen.top()) }
        else { (egui::Align2::LEFT_BOTTOM, screen.bottom()) };
    // In a small window the thumbnail must not cover the row and its buttons.
    let size = Vec2::new(WIDTH, MAX_HEIGHT + DETAILS_HEIGHT);
    if pivot.anchor_size(pos(row.left(), y), size).intersects(row) { return; }
    egui::Area::new(egui::Id::new("layout-preview"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .pivot(pivot)
        .fixed_pos(pos(row.left(), y))
        .show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).show(ui, |ui| show(ui, layout, active));
        });
}

fn show(ui: &mut egui::Ui, layout: &Layout, active: Option<&Layout>) {
    ui.set_max_width(WIDTH);
    let size = layout.keys.iter().fold(Vec2::splat(1.), |size, key| {
        let [x, y, w, h] = key.rect;
        size.max(Vec2::new((x + w) as f32, (y + h) as f32))
    });
    let scale = (WIDTH / size.x).min(MAX_HEIGHT / size.y);
    let (area, _) = ui.allocate_exact_size(Vec2::new(WIDTH, size.y * scale), Sense::hover());
    let gap = 1. / ui.ctx().pixels_per_point();
    for key in &layout.keys {
        let added = active.is_some_and(|a| {
            checks::only_in(std::slice::from_ref(key), &a.keys).next().is_some()
        });
        let fill = if added { ACCENT } else { Color32::from_gray(96) };
        for [left, top, right, bottom] in checks::pieces(key) {
            let at = |x: i32, y: i32| area.min + Vec2::new(x as f32, y as f32) * scale;
            let rect = Rect::from_min_max(at(left, top), at(right, bottom) - Vec2::splat(gap));
            ui.painter().rect_filled(rect, 0., fill);
        }
    }
    widgets::label(ui, tr("Keys: {0}").replace("{0}", &layout.keys.len().to_string()));
    let Some(active) = active else { return };
    for (text, keys, other) in [("Added: {0}", layout, active), ("Missing: {0}", active, layout)] {
        if let Some(labels) = names(checks::only_in(&keys.keys, &other.keys)) {
            widgets::label(ui, tr(text).replace("{0}", &labels));
        }
    }
}
