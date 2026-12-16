//! Desktop adapter for shared slider rows and exact numeric edits.
use super::*;
use egui::{Id, Ui};
use halljoy_mapping::{
    page_controls::{
        PaintPlan, halljoy_page_slider_plan_v1, halljoy_page_slider_value_v1, parse_slider_number,
        slider_row::{Kind, SliderRow},
    },
    ui_palette, ui_scene,
};

#[derive(Clone, Default)]
struct Draft {
    text: String,
    original: i32,
    frame: u64,
}

fn number(ticks: i32, decimals: u32) -> String {
    if decimals == 0 {
        return ticks.to_string();
    }
    let scale = 10_i32.pow(decimals);
    format!(
        "{}.{:0width$}",
        ticks / scale,
        ticks % scale,
        width = decimals as usize
    )
}

// The host handles IME, cursor navigation and the clipboard. The frame uses
// the same rasterizer as Windows, including when a number is being edited.
pub(super) fn editor(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    text: &mut String,
    hint: &str,
    centered: bool,
) -> egui::Response {
    let focused = ui.memory(|m| m.has_focus(id));
    if ui.is_rect_visible(rect) {
        paint_remap_texture(ui.painter(), rect, GamepadTexture::Field { focused });
    }
    let inner = rect.shrink2(Vec2::new(5.0_f32.min(rect.width() * 0.2), 1.0));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(ui.clip_rect().intersect(inner));
    // Keep the text widget for pointer selection and IME. Idle fields share
    // caption metrics with the other desktops, including translated hints.
    let idle = !focused;
    if idle {
        let (label, ink) = if text.is_empty() { (hint, widgets::MUTED) }
                           else { (text.as_str(), widgets::TEXT) };
        paint_caption(ui.painter(), inner, label, 14., ink,
                      if centered { CENTER_CAPTION } else { LEFT_CAPTION });
        child.set_opacity(0.);
    }
    let response = egui::TextEdit::singleline(text)
        .id(id)
        .frame(false)
        .margin(0)
        .font(egui::FontId::proportional(14.0))
        .hint_text(hint)
        .text_color(color32(ui_palette::TEXT))
        .horizontal_align(if centered {
            egui::Align::Center
        } else {
            egui::Align::Min
        })
        .vertical_align(egui::Align::Center)
        .min_size(inner.size())
        .desired_width(inner.width())
        .show(&mut child)
        .response;
    if focused != response.has_focus() {
        ui.ctx().request_repaint();
    }
    response
}

pub(super) fn text_field(
    ui: &mut Ui,
    typing: &mut Vec<Id>,
    id: Id,
    text: &mut String,
    hint: &str,
    width: f32,
) -> egui::Response {
    let width = width.min(ui.max_rect().width().max(1.0));
    let (_, rect) = ui.allocate_space(Vec2::new(width, 28.0));
    let response = editor(ui, id, rect, text, hint, false);
    if ui.is_enabled() {
        typing.push(response.id);
    }
    response
}

// Use one ID for the chip and its editor so focus cannot land on a hidden widget.
// Keep typing local until Enter or blur. Never carry a draft across a hidden page.
pub(super) fn edit_number(
    ui: &mut Ui,
    typing: &mut Vec<Id>,
    rect: Rect,
    id: Id,
    current: i32,
    range: std::ops::RangeInclusive<i32>,
    decimals: u32,
    suffix: &str,
) -> Option<i32> {
    numeric_input(ui,typing,rect,id,current,range,decimals,Some(suffix))
}

// Midi fields and slider bubbles share selection, commit and validation.
pub(super) fn numeric_input(
    ui: &mut Ui,
    typing: &mut Vec<Id>,
    rect: Rect,
    id: Id,
    current: i32,
    range: std::ops::RangeInclusive<i32>,
    decimals: u32,
    chip: Option<&str>,
) -> Option<i32> {
    let frame = ui.ctx().cumulative_frame_nr();
    let draft = ui.data_mut(|d| d.remove_temp::<Draft>(id));
    let enabled = ui.is_enabled();
    if enabled {
        typing.push(id);
    }
    if let Some(mut pending) = draft {
        if !enabled || pending.original != current || frame > pending.frame + 1 {
            ui.memory_mut(|m| m.surrender_focus(id));
        } else {
            let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            let field = editor(ui, id, rect, &mut pending.text, "", chip.is_some());
            if escape || enter || !field.has_focus() {
                ui.memory_mut(|m| m.surrender_focus(id));
                ui.ctx().request_repaint();
                if !escape {
                    return parse_slider_number(
                        &pending.text,
                        decimals,
                        *range.start(),
                        *range.end(),
                    )
                    .filter(|&v| v != current);
                }
            } else {
                pending.frame = frame;
                ui.data_mut(|d| d.insert_temp(id, pending));
            }
            return None;
        }
    }

    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::Text);
    if enabled && response.clicked_by(egui::PointerButton::Primary) {
        use egui::text::{CCursor, CCursorRange};
        let text = number(current, decimals);
        let mut state = egui::text_edit::TextEditState::default();
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(0),
            CCursor::new(text.len()),
        )));
        state.store(ui.ctx(), id);
        ui.data_mut(|d| {
            d.insert_temp(
                id,
                Draft {
                    text,
                    original: current,
                    frame,
                },
            )
        });
        response.request_focus();
        ui.ctx().request_repaint();
    }
    if ui.is_rect_visible(rect) {
        let digits = number(current, decimals);
        let Some(suffix) = chip else {
            paint_remap_texture(ui.painter(), rect, GamepadTexture::Field { focused: false });
            widgets::caption(ui, rect.shrink2(Vec2::new(5., 0.)), &digits);
            return None;
        };
        let text = match suffix {
            " ms" => tr("%d ms").replace("%d", &digits),
            "%/s" => tr("%d%%/s").replace("%d", &digits).replace("%%", "%"),
            _ => digits + suffix,
        };
        let enabled = widgets::paint_enabled(ui);
        paint_remap_texture(ui.painter(), rect, GamepadTexture::Chip { enabled });
        let ink = if enabled {
            ui_palette::TEXT
        } else {
            ui_palette::MUTED
        };
        paint_caption(
            ui.painter(),
            rect,
            &text,
            14.0,
            color32(ink),
            CENTER_CAPTION,
        );
    }
    None
}

pub(super) fn integer(
    ui: &mut Ui,
    typing: &mut Vec<Id>,
    id: Id,
    value: &mut i32,
    range: std::ops::RangeInclusive<i32>,
) {
    let (_, rect) = ui.allocate_space(Vec2::new(74.0, 28.0));
    if let Some(new) = edit_number(ui, typing, rect, id, *value, range, 0, "") {
        *value = new;
    }
}

pub(super) fn paint_track(ui: &Ui, rect: Rect, id: Id, bounds: ui_scene::Rect, lo: i32, hi: i32, ticks: i32) {
    if !ui.is_rect_visible(rect) || bounds.width() < 1 {
        return;
    }
    type Track = ([i32; 5], egui::TextureHandle);
    let key = [bounds.right, bounds.bottom, lo, hi, ticks];
    let cached = ui
        .data(|d| d.get_temp::<Track>(id))
        .filter(|entry| entry.0 == key);
    let texture = if let Some((_, texture)) = cached {
        texture
    } else {
        let mut plan = PaintPlan::default();
        halljoy_page_slider_plan_v1(
            &bounds,
            ui_palette::colorref(ui_palette::ACCENT),
            ui_palette::colorref(ui_palette::BORDER),
            lo,
            hi,
            ticks,
            &mut plan,
        );
        let Some(pixels) = plan.rasterize(bounds) else {
            return;
        };
        let image = egui::ColorImage::from_rgba_premultiplied(
            [bounds.right as usize, bounds.bottom as usize],
            pixels.data(),
        );
        let handle = ui
            .ctx()
            .load_texture("HallJoy slider", image, egui::TextureOptions::LINEAR);
        ui.data_mut(|d| d.insert_temp(id, (key, handle.clone())));
        handle
    };
    ui.painter().image(
        texture.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, pos(1.0, 1.0)),
        Color32::WHITE,
    );
}

impl App {
    pub(super) fn value_slider<T: egui::emath::Numeric>(
        &mut self,
        ui: &mut Ui,
        label: &str,
        value: &mut T,
        range: std::ops::RangeInclusive<T>,
        unit: &str,
        decimals: u32,
        kind: Kind,
        mut checked: Option<&mut bool>,
    ) {
        let scale = 10_f64.powi(decimals as i32);
        let ticks = |v: T| (v.to_f64() * scale).round() as i32;
        let (lo, hi) = (ticks(*range.start()), ticks(*range.end()));
        let pixels = ui.ctx().pixels_per_point();
        let px = |n: f32| (n * pixels).round() as i32;
        let dpi = px(96.0) as u32;
        let caption = tr(label);
        let width = px(ui.available_width());
        let measured = if kind == Kind::OverlayStyle {
            caption_width(ui.painter(), tr("Size"), 14.0)
                .max(caption_width(ui.painter(), tr("Shadow"), 14.0))
        } else { caption_width(ui.painter(), caption, 14.0) };
        let layout = |wrapped| SliderRow::layout([0, 0], width, dpi, [measured, wrapped], kind);
        let mut row = layout(0);
        let ink = color32(ui_palette::TEXT);
        let inset = if kind == Kind::Effect { 28.0 } else { 0.0 };
        let available = (row.label.width() as f32 / pixels - inset).max(1.0);
        let wrap = if row.stacked && measured > px(available) {
            let text = ui.painter().layout(
                caption.into(),
                egui::FontId::proportional(14.0),
                ink,
                available,
            );
            row = layout(px(text.size().y.ceil()));
            Some(text)
        } else {
            None
        };
        let bottom = row.next_y as f32 / pixels - ui.spacing().item_spacing.y;
        let (_, area) = ui.allocate_space(Vec2::new(ui.available_width(), bottom.max(1.0)));
        let convert = |r: ui_scene::Rect| {
            Rect::from_min_size(
                area.min + Vec2::new(r.left as f32, r.top as f32) / pixels,
                Vec2::new(r.width() as f32, r.height() as f32) / pixels,
            )
        };
        let label_rect = convert(row.label);
        let id = ui.id().with(("slider", &self.active, self.key, label));
        if let Some(flag) = checked.as_deref_mut() {
            if ui
                .interact(label_rect, id.with("check"), Sense::click())
                .clicked()
            {
                *flag = !*flag;
            }
            if ui.is_rect_visible(label_rect) {
                let icon = Rect::from_center_size(
                    pos(label_rect.left() + 12.0, label_rect.center().y),
                    Vec2::splat(24.0),
                );
                paint_remap_texture(
                    ui.painter(),
                    icon,
                    GamepadTexture::Check {
                        dpi,
                        checked: *flag,
                        enabled: widgets::paint_enabled(ui),
                    },
                );
            }
        }
        let label_rect = Rect::from_min_max(label_rect.min + Vec2::new(inset, 0.0), label_rect.max);
        if let Some(text) = wrap {
            ui.painter().galley(label_rect.min, text, ink);
        } else {
            paint_caption(ui.painter(), label_rect, caption, 14.0, ink, LEFT_CAPTION);
        }
        let rect = convert(row.slider);
        let bounds = ui_scene::Rect::new(0, 0, row.slider.width(), row.slider.height());
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(area));
        if checked.is_some_and(|flag| !*flag) {
            child.disable();
        }
        let response = child.interact(rect, id.with("track"), Sense::click_and_drag());
        let mut shown = ticks(*value);
        if child.is_enabled()
            && (response.clicked() || response.dragged() || response.drag_stopped())
            && let Some(at) = response.interact_pointer_pos()
        {
            shown = halljoy_page_slider_value_v1(&bounds, lo, hi, px(at.x - rect.left()));
            if response.clicked() || response.drag_stopped() {
                *value = T::from_f64(f64::from(shown) / scale);
            }
        }
        paint_track(&child, rect, id.with("texture"), bounds, lo, hi, shown);
        if let Some(next) = edit_number(
            &mut child,
            &mut self.typing,
            convert(row.value),
            id.with("value"),
            shown,
            lo..=hi,
            decimals,
            unit,
        ) {
            *value = T::from_f64(f64::from(next) / scale);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, PointerButton, RawInput};

    fn frame(ctx: &egui::Context, value: &mut i32, events: Vec<Event>, enabled: bool) {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(340., 200.))),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if !enabled {
                        ui.disable();
                    }
                    let rect = Rect::from_min_size(pos(20., 20.), Vec2::new(74., 28.));
                    if let Some(next) = edit_number(
                        ui,
                        &mut vec![],
                        rect,
                        Id::new("edited"),
                        *value,
                        0..=1000,
                        1,
                        "%",
                    ) {
                        *value = next;
                    }
                });
            },
        );
    }

    fn click(ctx: &egui::Context, value: &mut i32, at: Pos2) {
        frame(ctx, value, vec![Event::PointerMoved(at)], true);
        for pressed in [true, false] {
            frame(
                ctx,
                value,
                vec![Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
                true,
            );
        }
    }

    fn key_event(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn exact_value_commits_on_blur_and_enter_but_not_escape() {
        for (finish, expected) in [
            (None, 432),
            (Some(Key::Enter), 432),
            (Some(Key::Escape), 123),
        ] {
            let ctx = egui::Context::default();
            let mut value = 123;
            frame(&ctx, &mut value, vec![], true);
            click(&ctx, &mut value, pos(40., 30.));
            frame(&ctx, &mut value, vec![Event::Text("43,2".into())], true);
            assert_eq!(value, 123);
            if let Some(key) = finish {
                frame(&ctx, &mut value, vec![key_event(key)], true);
            } else {
                click(&ctx, &mut value, pos(160., 110.));
            }
            assert_eq!(value, expected, "{finish:?}");
        }
    }

    #[test]
    fn stale_numeric_edit_cannot_overwrite_external_or_disabled_value() {
        for mode in ["disabled", "hidden", "changed"] {
            let ctx = egui::Context::default();
            let mut value = 123;
            frame(&ctx, &mut value, vec![], true);
            click(&ctx, &mut value, pos(40., 30.));
            frame(&ctx, &mut value, vec![Event::Text("99".into())], true);
            assert!(
                ctx.data(|d| d.get_temp::<Draft>(Id::new("edited")))
                    .is_some()
            );
            match mode {
                "changed" => value = 500,
                "hidden" => {
                    let _ = ctx.run(Default::default(), |_| {});
                }
                _ => frame(&ctx, &mut value, vec![], false),
            }
            let expected = value;
            frame(&ctx, &mut value, vec![key_event(Key::Enter)], true);
            assert_eq!(value, expected, "{mode}");
            assert!(
                ctx.data(|d| d.get_temp::<Draft>(Id::new("edited")))
                    .is_none()
            );
        }
    }
}
