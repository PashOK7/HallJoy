//! Desktop adapter for shared slider rows and exact numeric edits.
use super::*;
use egui::{Id, Ui};

#[path = "desktop_field_menu.rs"]
mod menu;
pub(super) use menu::overlay as overlay_input;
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
    // Keep one layout for idle, focus, selection, caret and composition.
    if focused && ui.is_enabled() {
        menu::protect_cut(ui, id, text);
    }
    // egui places a caret on *any* pointer press. Opening a menu on a
    // selection should leave that selection available for Copy and Cut.
    let preserve = focused && ui.is_enabled() && ui.input(|i|
        i.pointer.button_pressed(egui::PointerButton::Secondary)
            && i.pointer.interact_pos().is_some_and(|p| inner.contains(p)));
    let before = preserve.then(|| egui::text_edit::TextEditState::load(ui.ctx(), id))
        .flatten().and_then(|s| s.cursor.char_range()).filter(|r| !r.is_empty());
    let mut response = egui::TextEdit::singleline(text)
        .id(id)
        .frame(false)
        .margin(0)
        .font(lettering::font())
        .hint_text(egui::RichText::new(hint).font(lettering::font()).color(widgets::MUTED))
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
    if let Some(selected) = before
        && let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), id)
    {
        state.cursor.set_char_range(Some(selected));
        state.store(ui.ctx(), id);
    }
    menu::show(&mut response, text);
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
    numeric_input(ui,typing,rect,id,current,range,decimals,Some((suffix, true))).value()
}

fn start_number(ui: &Ui, id: Id, current: i32, decimals: u32, frame: u64) {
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
}

// The button threshold has its value in the caption, without a separate
// chip. Open the same numeric editor immediately on a caption click.
pub(super) fn caption_number(
    ui: &mut Ui, typing: &mut Vec<Id>, rect: Rect, id: Id, caption: &str,
    current: i32, range: std::ops::RangeInclusive<i32>, decimals: u32,
) -> Option<i32> {
    if ui.data(|d| d.get_temp::<Draft>(id).is_some()) {
        let field = Rect::from_min_size(rect.min, Vec2::new(rect.width().min(110.), 24.));
        return numeric_input(ui, typing, field, id, current, range, decimals, None).value();
    }
    let width = widgets::measure(ui, caption);
    if width > rect.width() {
        let mut area = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect));
        widgets::label(&mut area, caption);
    } else {
        widgets::caption(ui, rect, caption);
    }
    let hit = Rect::from_min_size(rect.min, Vec2::new(width.min(rect.width()), rect.height()));
    let response = ui.interact(hit, id, Sense::click()).on_hover_cursor(CursorIcon::Text);
    if ui.is_enabled() && response.clicked_by(egui::PointerButton::Primary) {
        start_number(ui, id, current, decimals, ui.ctx().cumulative_frame_nr());
        typing.push(id);
        response.request_focus();
        ui.ctx().request_repaint();
    }
    None
}

// MIDI fields and slider bubbles share selection, commit and validation.
// Keep rejection distinct from no edit. Only the MIDI card has a feedback row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum NumberEdit {
    Idle,
    Editing,
    Invalid,
    Applied(i32),
}
impl NumberEdit {
    fn value(self) -> Option<i32> {
        if let Self::Applied(value) = self { Some(value) } else { None }
    }
}
pub(super) fn numeric_input(
    ui: &mut Ui,
    typing: &mut Vec<Id>,
    rect: Rect,
    id: Id,
    current: i32,
    range: std::ops::RangeInclusive<i32>,
    decimals: u32,
    chip: Option<(&str, bool)>,
) -> NumberEdit {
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
                    return match parse_slider_number(
                        &pending.text, decimals, *range.start(), *range.end(),
                    ) {
                        Some(value) if value != current => NumberEdit::Applied(value),
                        Some(_) => NumberEdit::Idle,
                        None => NumberEdit::Invalid,
                    };
                }
            } else {
                pending.frame = frame;
                ui.data_mut(|d| d.insert_temp(id, pending));
                return NumberEdit::Editing;
            }
            return NumberEdit::Idle;
        }
    }

    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::Text);
    let editing = enabled && response.clicked_by(egui::PointerButton::Primary);
    let status = if editing { NumberEdit::Editing } else { NumberEdit::Idle };
    if editing {
        start_number(ui, id, current, decimals, frame);
        response.request_focus();
        ui.ctx().request_repaint();
    }
    if ui.is_rect_visible(rect) {
        let digits = number(current, decimals);
        let Some((suffix, active)) = chip else {
            paint_remap_texture(ui.painter(), rect, GamepadTexture::Field { focused: false });
            widgets::caption(ui, rect.shrink2(Vec2::new(5., 0.)), &digits);
            return status;
        };
        let text = match suffix {
            " ms" => tr("%d ms").replace("%d", &digits),
            "%/s" => tr("%d%%/s").replace("%d", &digits).replace("%%", "%"),
            _ => digits + suffix,
        };
        let enabled = active && widgets::paint_enabled(ui);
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
    status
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

/// All slider handles use the DKS release handle's timing and proportions.
/// Only the lightweight circle shapes change while the pointer is stationary.
pub(super) fn slider_handle(ui: &Ui, id: Id, at: Pos2, radius: f32, ink: Color32, hot: bool) {
    let glow = if ui.is_enabled() {
        ui.ctx().animate_bool_with_time(id.with("slider-glow"), hot, 0.12)
    } else { 0. };
    let p = ui.painter();
    if glow > 0. {
        p.circle_filled(at, radius + 3. * glow, ink.gamma_multiply(0.20 * glow));
    }
    p.circle(at, radius, Color32::from_gray(235),
        Stroke::new(1.5 / ui.ctx().pixels_per_point(), Color32::from_black_alpha(220)));
    p.circle_filled(at, radius * (0.36 + 0.1 * glow), ink);
}

pub(super) fn paint_track(ui: &Ui, response: &egui::Response, bounds: ui_scene::Rect, lo: i32, hi: i32, ticks: i32) {
    let rect = response.rect;
    if !ui.is_rect_visible(rect) || bounds.width() < 1 { return; }
    let id = response.id.with("rail");
    type Track = ([i32; 5], images::Image, [f32; 3]);
    let key = [bounds.right, bounds.bottom, lo, hi, ticks];
    let cached = ui
        .data(|d| d.get_temp::<Track>(id))
        .filter(|entry| entry.0 == key);
    let (_, texture, [x, y, radius]) = if let Some(track) = cached {
        track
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
        let Some((pixels, knob)) = plan.slider_rail(bounds) else {
            return;
        };
        let image = egui::ColorImage::from_rgba_premultiplied(
            [bounds.right as usize, bounds.bottom as usize],
            pixels.data(),
        );
        let handle = images::Image::load(ui.ctx(),"HallJoy slider",image,egui::TextureOptions::LINEAR);
        let track = (key, handle, knob);
        ui.data_mut(|d| d.insert_temp(id, track.clone()));
        track
    };
    texture.view().paint(ui.painter(), rect, Color32::WHITE);
    let scale = ui.ctx().pixels_per_point();
    slider_handle(ui, response.id, rect.min + Vec2::new(x, y) / scale, radius / scale,
        ACCENT, response.hovered() || response.is_pointer_button_down_on());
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
        checked: Option<&mut bool>,
    ) {
        self.value_slider_row(ui, label, value, range, unit, decimals, kind, checked, None);
    }

    pub(super) fn priority_slider(
        &mut self,
        ui: &mut Ui,
        value: &mut i32,
        plan: halljoy_mapping::configuration_layout::controls::PriorityLayout,
        active: bool,
    ) {
        let row = SliderRow {
            label: plan.label, slider: plan.slider, value: plan.chip, stacked: false,
            next_y: plan.chip.bottom + ui_scene::scale((ui.ctx().pixels_per_point() * 96.).round() as u32, 10),
        };
        self.value_slider_row(ui, "Sensitivity", value, 1..=100, "%", 0, Kind::Sensitivity, None, Some((row, active)));
    }

    fn value_slider_row<T: egui::emath::Numeric>(
        &mut self,
        ui: &mut Ui,
        label: &str,
        value: &mut T,
        range: std::ops::RangeInclusive<T>,
        unit: &str,
        decimals: u32,
        kind: Kind,
        mut checked: Option<&mut bool>,
        custom: Option<(SliderRow, bool)>,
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
        // The native priority slider remains editable while the rule is
        // off. Mute the caption and value, keeping the track at full contrast.
        let (mut row, active) = custom.unwrap_or_else(|| (layout(0), true));
        let ink = if active { widgets::TEXT } else { widgets::MUTED };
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
        paint_track(&child, &response, bounds, lo, hi, shown);
        if let Some(next) = numeric_input(
            &mut child,
            &mut self.typing,
            convert(row.value),
            id.with("value"),
            shown,
            lo..=hi,
            decimals,
            Some((unit, active)),
        ).value() {
            *value = T::from_f64(f64::from(next) / scale);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, PointerButton, RawInput};

    #[test]
    fn slider_dot_stays_visible_and_only_the_active_handle_glows() {
        let ctx = egui::Context::default();
        let sample = |time: f64, hot: bool, enabled: bool| {
            let out = ctx.run(RawInput { time: Some(time), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if !enabled { ui.disable(); }
                    for (i, ink) in [ACCENT, threshold::RED].into_iter().enumerate() {
                        slider_handle(ui, Id::new(i), pos(30. + i as f32 * 40., 30.), 7., ink, i == 0 && hot);
                    }
                });
            });
            let mut dots = [0.; 2];
            let mut halos = 0;
            for shape in out.shapes {
                if let egui::Shape::Circle(c) = shape.shape {
                    if c.radius > 7. { halos += 1; }
                    if c.radius < 7. {
                        dots[usize::from(c.center.x > 50.)] = c.radius;
                    }
                }
            }
            (dots, halos)
        };
        let idle = sample(0., false, true);
        assert!(idle.0[0] > 0. && idle.0[0] == idle.0[1] && idle.1 == 0);
        let first = sample(0.01, true, true);
        for i in 2..16 { sample(i as f64 * 0.01, true, true); }
        let active = sample(0.16, true, true);
        assert!(idle.0[0] < first.0[0] && first.0[0] < active.0[0]);
        assert_eq!(active.0[1], idle.0[1]);
        assert_eq!(active.1, 1);
        assert_eq!(sample(0.17, true, false), idle);
        for i in 18..34 { sample(i as f64 * 0.01, false, true); }
        assert_eq!(sample(0.34, false, true), idle);
    }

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
    fn midi_number_feedback_distinguishes_invalid_submit_from_cancel() {
        for (text, key, expected) in [
            ("-2", Key::Enter, NumberEdit::Invalid),
            ("0", Key::Enter, NumberEdit::Invalid),
            ("1.0001", Key::Enter, NumberEdit::Invalid),
            ("1000000.001", Key::Enter, NumberEdit::Invalid),
            ("1000000", Key::Enter, NumberEdit::Applied(1_000_000_000)),
            ("0,001", Key::Enter, NumberEdit::Applied(1)),
            ("71.2", Key::Escape, NumberEdit::Idle),
        ] {
            let ctx = egui::Context::default();
            let step = |events: Vec<Event>| {
                let mut status = NumberEdit::Idle;
                let _ = ctx.run(RawInput { events, ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        status = numeric_input(
                            ui, &mut vec![], Rect::from_min_size(pos(20.,20.), Vec2::new(150.,28.)),
                            Id::new("axis"), 70000, 1..=1_000_000_000, 3, None,
                        );
                    });
                });
                status
            };
            let at = pos(40., 30.);
            step(vec![Event::PointerMoved(at)]);
            for pressed in [true, false] {
                step(vec![Event::PointerButton {
                    pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
                }]);
            }
            assert_eq!(step(vec![Event::Text(text.into())]), NumberEdit::Editing);
            assert_eq!(step(vec![key_event(key)]), expected, "{text}");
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
