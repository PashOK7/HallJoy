use super::*;
use halljoy_mapping::page_controls::slider_row::Kind as RowKind;
use egui::Id;
use super::presets::PresetApplication;
use std::path::Path;
use halljoy_mapping::{
    configuration_bindings::{
        Action, halljoy_config_curve_graph_size, resolve as resolve_curve_action,
    },
    curve_graph::{
        Bounds as GraphBounds, Definition, Morph, Point, halljoy_curve_graph_ease,
        halljoy_curve_graph_interpolate,
    },
    curve_history::{reset_curve, set_mode},
    gamepad_profile::CurveTarget,
    mouse_speed::MouseCurve,
};

impl App {
    pub(super) fn field(
        ui: &mut egui::Ui,
        typing: &mut Vec<egui::Id>,
        target: &mut String,
        hint: &str,
    ) {
        let id = ui.id().with(("text-field", hint));
        fields::text_field(ui, typing, id, target, tr(hint), 230.0);
    }

    pub(super) fn update_support(&mut self, open: bool) {
        use crate::platform::diagnostics::Status;
        let pads = pad_count(&self.document);
        if open { self.engine.flush_pad_trace(); }
        let status = Status::from_live(&self.live, pads, self.overlay.running());
        match self.support.update(status, open) {
            Ok(Some(path)) => self.result(open_file(&path)),
            Err(e) => self.result(Err(e)),
            Ok(None) => {}
        }
    }

    // Show the exact text first. The clipboard changes only after Copy.
    fn support_summary(&mut self, ui: &mut egui::Ui) {
        if ui.halljoy_button(tr("Copy summary")).clicked() {
            use crate::platform::diagnostics::Status;
            let status = Status::from_live(&self.live, pad_count(&self.document), self.overlay.running());
            self.support_summary = Some(status.summary());
        }
        let Some(text) = &self.support_summary else { return };
        let mut close = false;
        let prompt = egui::Modal::new(egui::Id::new("support-summary")).show(ui.ctx(), |ui| {
            widgets::label(ui, text);
            ui.add_space(8.);
            ui.horizontal_wrapped(|ui| {
                if widgets::fixed_button(ui, "Copy", 120., 28.) {
                    if !links::copy(ui.ctx(), text) { links::feedback(ui.ctx(), tr("Copy failed")); }
                    close = true;
                }
                close |= widgets::fixed_button(ui, "Cancel", 120., 28.);
            });
        });
        if close || prompt.should_close() { self.support_summary = None; }
    }

    fn set_global_flag(&mut self, section: &str, key: &str, value: bool) -> io::Result<()> {
        self.edit_preferences(|global| global.set(section, key, u8::from(value)))
    }

    pub(super) fn block_exception(&mut self, ui: &mut egui::Ui, index: usize, open: bool) {
        if !open && ui.is_enabled() {
            self.cancel_block_capture(index);
        }
        let now = (ui.input(|i| i.time) * 1000.) as u64;
        let progress = self.block_reveal[index].sample_block(now, open);
        if progress != u8::from(open) as f32 {
            ui.ctx().request_repaint();
        }
        if progress <= 0. { return; }
        let (section, key, caption) = match index {
            0 => ("Main", "BlockKeysAllowAltTab", "Keep Alt and Tab unblocked"),
            1 => ("Window", "MidiBlockKeysAllowAltTab", "Keep Alt and Tab unblocked"),
            _ => ("Window", "MouseKeepLeftButton", "Keep left mouse button unblocked"),
        };
        let page = SettingsPage::new(ui);
        let px = |n| halljoy_mapping::ui_scene::scale(page.dpi, n);
        let label = tr("Toggle shortcut");
        let keep_caption = tr(caption);
        let state = self.block_state(index);
        let max_set = [tr("Set shortcut"), tr("Press shortcut..."), &state.caption]
            .into_iter().map(|text| page.measure(ui, text)).max().unwrap_or(0);
        let max_clear = [tr("Clear"), tr("Cancel")].map(|text| page.measure(ui, text))
            .into_iter().max().unwrap_or(0);
        let width = (page.width - px([24, 16, 22][index])).max(1);
        let keep_height = page.wrapped(ui, keep_caption, (width - px(28)).max(1));
        let hint_height = state.feedback.map_or(0, |text| page.wrapped(ui, text, width));
        let plan = match index {
            0 => halljoy_mapping::configuration_layout::controls::keyboard_shortcut(
                page.dpi, page.width, keep_height, page.measure(ui, keep_caption),
                page.measure(ui, label), max_clear, hint_height,
            ),
            1 => settings_ui::halljoy_midi_shortcut_layout_v1(
                page.dpi, page.width, keep_height, page.wrapped(ui, label, width),
                max_set, max_clear, hint_height,
            ),
            _ => settings_ui::halljoy_mouse_shortcut_layout_v1(
                page.dpi, page.width, keep_height, page.measure(ui, label), page.wrapped(ui, label, width),
                max_set, max_clear, hint_height,
            ),
        };
        let visible = settings_ui::halljoy_section_v1(page.dpi, plan.next, progress);
        let height = visible.height as f32 / page.pixels;
        if height <= 0. { return; }
        let shift = if index == 0 { -(px(8) as f32 * (1. - progress)).round() } else { visible.slide as f32 };
        let start = page.rect.left_top() - Vec2::new(0., ui.spacing().item_spacing.y);
        let bounds = Rect::from_min_size(
            start + Vec2::new(0., shift / page.pixels),
            Vec2::new(ui.available_width(), plan.next as f32 / page.pixels),
        );
        let mut body = ui.new_child(egui::UiBuilder::new().id_salt(("keep-unblocked", index)).max_rect(bounds));
        body.shrink_clip_rect(Rect::from_min_size(start, Vec2::new(bounds.width(), height)));
        if !open {
            body.disable();
            body.set_opacity(ui.opacity());
        }
        let row = SettingsPage::new(&body);
        if index == 0 {
            let at = row.at(plan.keep);
            let x = at.left() - px(16) as f32 / page.pixels;
            body.painter().line_segment([pos(x, at.top()), pos(x, row.at(plan.clear).bottom())],
                Stroke::new(1. / page.pixels, BORDER));
        }
        let mut keep = self.keep[index];
        let mut check = row.child(&mut body, "keep", plan.keep);
        let height = row.at(plan.keep).height();
        check.add_space(((height - 26f32.max(keep_height as f32 / page.pixels)) * 0.5).max(0.));
        if check.halljoy_check(&mut keep, keep_caption).changed() {
            let result = self.apply_preferences(
                |global| global.set(section, key, u8::from(keep)),
                |engine| if index == 0 { engine.keep_alt_tab(keep) } else { Ok(()) },
            );
            if result.is_ok() {
                self.keep[index] = keep;
                self.filter_dirty = true;
            }
            self.result(result);
        }
        if page.measure(ui, label) > plan.label.width() && plan.inline == 0 {
            widgets::label(&mut row.child(&mut body, "shortcut-label", plan.label), label);
        } else {
            widgets::caption(&body, row.at(plan.label), label);
        }
        self.block_buttons(&mut body, index, &state, row.at(plan.set), row.at(plan.clear));
        if let Some(message) = state.feedback {
            widgets::ink_label(&mut row.child(&mut body, "feedback", plan.error), message, widgets::MUTED);
        }
        ui.add_space(visible.height as f32 / page.pixels);
    }

    fn set_logging(&mut self, on: bool) -> io::Result<()> {
        self.set_global_flag("Main", "DiagnosticLogging", on)?;
        self.support.enabled = on;
        Ok(())
    }

    pub(super) fn support_banner(
        ui: &mut egui::Ui,
        input_notice: Option<&str>,
        flags: u64,
        dismissible: bool,
        ready: bool,
    ) -> (bool, bool) {
        use halljoy_mapping::support_advisory::{self, Severity};
        use halljoy_mapping::{
            support_banner_layout::{Kind, Metrics, layout, qr_cells},
            ui_scene,
        };

        const PROMPT: &str = "Want to help add support for your analogue keyboard?";
        let translated;
        let (title, details, kind, severity) = if let Some(message) = input_notice {
            let title = match message {
                crate::platform::waiting::UNSTABLE => "Keyboard communication is unstable",
            crate::platform::waiting::GAMEPAD => "NuPhy: Virtual Gamepad is on",
                crate::platform::waiting::DRIVER => "Razer",
                _ => "HallJoy input or output is unavailable",
            };
            (tr(title), tr(message), Kind::LogOnly, Severity::Review)
        } else if let Some(notice) = support_advisory::notice(flags) {
            translated = tr(notice.title).replace("{0}", tr(notice.model));
            let kind = if flags & (support_advisory::KeyboardBusy | support_advisory::INVENTORY_ONLY) != 0 { Kind::LogOnly } else { Kind::Details };
            (translated.as_str(), tr(notice.details), kind, notice.severity)
        } else {
            (tr("No supported analogue keyboard detected"), tr(PROMPT), Kind::Prompt, Severity::Limited)
        };
        let [fill, outline, stripe, title_color, paper, ink] = severity.palette().map(color32);
        let join = tr("Join Discord");
        let copy = tr("Copy link");
        let log = tr("Open log");
        let body_color = Color32::from_gray(235);
        let title_font = egui::FontId::proportional(24.0);
        let body_font = egui::FontId::proportional(16.0);
        let scale = ui.ctx().pixels_per_point();
        let pixels = |points: f32| (points * scale).ceil() as i32;
        let width = ui.available_width();
        let painter = ui.painter();
        let text_width = |text: &str| {
            pixels(
                painter
                    .layout_no_wrap(text.into(), body_font.clone(), body_color)
                    .size()
                    .x,
            )
        };
        let label = |heading: bool, width: f32| {
            let (text, font, color) = if heading {
                (title, &title_font, title_color)
            } else {
                (details, &body_font, body_color)
            };
            painter.layout(text.into(), font.clone(), color, width)
        };
        let plan = layout(
            &Metrics {
                width: pixels(width),
                dpi: pixels(96.0) as u32,
                kind,
                dismissible,
                show_close: dismissible && ready,
                show_log: true,
                join: caption_width(painter, join, 16.0),
                copy: caption_width(painter, copy, 16.0),
                log: caption_width(painter, log, 16.0),
                mode: 0,
                prompt: text_width(details),
            },
            |heading, width| pixels(label(heading, width as f32 / scale).size().y),
        );
        let title_glyphs = label(true, plan.title.width() as f32 / scale);
        let body_glyphs = label(false, plan.body.width() as f32 / scale);
        // A short window (landscape or the IME is open) can leave too
        // little room for a translated notice plus both tab rows. Keep
        // every action accessible without changing a full-size banner.
        let row = ui.fonts_mut(|f| f.row_height(&egui::FontId::proportional(14.)));
        let room = ui.available_rect_before_wrap().intersect(ui.clip_rect()).height();
        let after_tabs = room - 2. * (row + 8.).max(24.);
        // At phone widths the banner can wrap into more than a dozen lines.
        // Leave half the usable space for controls, up to 180 logical pixels.
        // A tall desktop keeps the original unscrolled banner and tab geometry.
        let controls = (after_tabs * 0.5).clamp(72., 180.);
        let limit = (after_tabs - controls).max(38.);
        let draw = move |ui: &mut egui::Ui| {
            let mut open_log = false;
            let (body, _) =
                ui.allocate_exact_size(Vec2::new(width, plan.height as f32 / scale), Sense::hover());
            let place = |rect: ui_scene::Rect| {
                let at = |x, y| body.min + Vec2::new(x as f32 / scale, y as f32 / scale);
                Rect::from_min_max(at(rect.left, rect.top), at(rect.right, rect.bottom))
            };
            let painter = ui.painter_at(body);
            painter.rect(
                body,
                8,
                fill,
                Stroke::new(1.0_f32, outline),
                egui::StrokeKind::Inside,
            );
            let accent = Rect::from_min_max(
                body.min + Vec2::new(1.0, 13.0),
                pos(body.left() + 4.0, body.bottom() - 13.0),
            );
            painter.rect_filled(accent, 1, stripe);
            painter.galley(place(plan.title).min, title_glyphs, title_color);
            painter.galley(place(plan.body).min, body_glyphs, body_color);
            if plan.qr.width() > 0 {
                // Scanners need the original dark modules on a light field.
                let keep = |shape| { painter.add(themes::original(shape)); };
                keep(egui::Shape::rect_filled(place(plan.qr), 5, paper));
                for cell in qr_cells(plan.qr) {
                    keep(egui::Shape::rect_filled(place(cell), 0.0, ink));
                }
            }
            // Translations may give two buttons the same caption.
            #[derive(Clone, Copy, Hash)]
            enum Action { Join, Copy, Log }
            for (bounds, caption, action) in [
                (plan.join, join, Action::Join),
                (plan.copy, copy, Action::Copy),
                (plan.log, log, Action::Log),
            ] {
                if bounds.width() <= 0 {
                    continue;
                }
                let rect = place(bounds);
                let response = ui.interact(rect, ui.id().with(("support", action)), Sense::click());
                response
                    .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, caption));
                paint_remap_texture(
                    &painter,
                    rect,
                    GamepadTexture::Button {
                        hot: response.hovered(),
                        pressed: response.is_pointer_button_down_on(),
                        enabled: true,
                    },
                );
                paint_caption(&painter, rect, caption, 16.0, body_color, CENTER_CAPTION);
                if response.clicked() {
                    match action {
                        Action::Join => links::invite(ui.ctx()),
                        Action::Copy => links::copy_invite(ui.ctx()),
                        Action::Log => open_log = true,
                    }
                }
            }
            if plan.close.width() <= 0 || !ready || !dismissible {
                return (false, open_log);
            }
            let close = place(plan.close);
            let hit = ui.interact(close, ui.id().with("dismiss-support"), Sense::click());
            hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("Close")));
            if hit.hovered() { painter.rect_filled(close, 4., Color32::from_white_alpha(22)); }
            for sign in [-1., 1.] {
                let d = Vec2::new(5., sign * 5.);
                painter.line_segment([close.center()-d, close.center()+d], Stroke::new(1.6_f32, body_color));
            }
            (hit.on_hover_text(tr("Close")).clicked(), open_log)
        };
        if plan.height as f32 / scale <= limit {
            draw(ui)
        } else {
            egui::ScrollArea::vertical()
                .id_salt(("support", flags, input_notice))
                .min_scrolled_height(0.)
                .max_height(limit)
                .auto_shrink([false, true])
                .show(ui, draw)
                .inner
        }
    }

    pub(super) fn remap(&mut self, ui: &mut egui::Ui) {
        use halljoy_mapping::{
            remap_icons::GAMEPAD_PALETTE,
            remap_layout::{HeaderMeasurements, Item, halljoy_remap_header, halljoy_remap_layout},
            ui_scene,
        };

        const HELP: &str = "Drag a gamepad control or MIDI note onto a keyboard key to bind.\n\
            Shift-drop to add. Ctrl-drop to combine stick or trigger keys.\n\
            Right click a key on the keyboard to unbind.";
        let count = pad_count(&self.document);
        let scale = ui.ctx().pixels_per_point();
        let dpi = (scale * 96.0).round() as u32;
        let pixels = |points: f32| (points * scale).ceil() as i32;
        let width = ui.available_width();
        let text = Color32::from_gray(235);
        let help = lettering::Paragraph::new(ui.painter(),tr(HELP),text,(width - 36.0).max(1.0));
        let titles: [_; 4] = ["1", "2", "3", "4"].map(|number| tr("Gamepad %d").replace("%d", number));
        let measure = |label: &str| caption_width(ui.painter(), label, 14.);
        let add_gamepad = |number: &str| tr("Add Gamepad (%d/%d)").replacen("%d", number, 1).replace("%d", "4");
        let at_capacity = tr("Max Gamepads (%d/%d)").replace("%d", "4");
        let gamepad_button = measure(&at_capacity).max(measure(&add_gamepad("3")));
        let add_text = if count < 4 {
            add_gamepad(&count.to_string())
        } else {
            at_capacity
        };
        let link_caption = tr(if cfg!(target_os = "android") { "Gamepad preview" } else { "Block Bound Keys" });
        let header = halljoy_remap_header(
            dpi,
            pixels(width),
            true,
            &HeaderMeasurements {
                help_height: pixels(help.size().y),
                gamepad_button,
                pad_title: titles.iter().map(|title| measure(title)).max().unwrap_or_default(),
                midi_button: measure(tr("Add MIDI Device")).max(measure(tr("MIDI Device (1/1)"))),
                block_keys: caption_width(ui.painter(), link_caption, 14.),
                midi_title: caption_width(ui.painter(), tr("MIDI device"), 14.),
                midi_preset: caption_width(ui.painter(), tr("Piano preset..."), 14.),
                midi_settings: caption_width(ui.painter(), tr("Touch settings..."), 14.),
                midi_refresh: caption_width(ui.painter(), tr("Refresh ports"), 14.),
                output_label: caption_width(ui.painter(), tr("Output"), 14.),
                notes_label: caption_width(ui.painter(), tr("Notes"), 14.),
                range_label: caption_width(ui.painter(), tr("Range"), 14.),
            },
        );
        let per_pad = GAMEPAD_PALETTE.len() as i32;
        let layout = halljoy_remap_layout(
            dpi,
            pixels(width),
            0,
            43,
            count as i32,
            per_pad,
            count as i32 * per_pad,
            midi::actions(&self.document).count() as i32,
            if self.midi.is_some() { 2 } else { 1 },
            &header,
        );
        let (body, _) = ui.allocate_exact_size(
            Vec2::new(width, layout.content_height as f32 / scale),
            Sense::hover(),
        );
        let place = |rect: ui_scene::Rect| {
            let at = |x, y| body.min + Vec2::new(x as f32 / scale, y as f32 / scale);
            Rect::from_min_max(at(rect.left, rect.top), at(rect.right, rect.bottom))
        };
        let painter = ui.painter_at(body);
        help.paint(&painter,place(layout.rect(Item::Help, 0)).min,text);
        let add = place(layout.rect(Item::AddPad, 0));
        let enabled = count < 4;
        let response = ui.interact(
            add,
            ui.id().with("add-gamepad"),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, add_text.as_str())
        });
        paint_remap_texture(
            &painter,
            add,
            GamepadTexture::Button {
                hot: response.hovered(),
                pressed: response.is_pointer_button_down_on(),
                enabled,
            },
        );
        paint_caption(
            &painter,
            add.shrink(2.0),
            &add_text,
            14.0,
            if enabled {
                text
            } else {
                Color32::from_gray(160)
            },
            CENTER_CAPTION,
        );
        if enabled && response.clicked() {
            let mut doc = self.document.clone();
            let change = remap_scene::halljoy_remap_card_v1(
                count as i32, -1, &self.pad_styles.map(|style| style as i32));
            doc.set("Main", "VirtualGamepads", change.count);
            doc.set("Main", "VirtualGamepadsEnabled", 1);
            let result = self.save(doc);
            if result.is_ok() {
                if count > 0 {
                    self.pad_styles[count] = change.style as usize;
                }
            }
            self.result(result);
        }

        let link = place(layout.rect(Item::BlockKeys, 0));
        let label = link_caption;
        let hit = ui.interact(Rect::from_min_size(link.min, Vec2::new(widgets::measure(ui,label).min(link.width()), link.height())),
            ui.id().with("block-keys-link"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        paint_caption(&painter, link, label, 14., if hit.hovered(){widgets::TEXT}else{ACCENT}, LEFT_CAPTION);
        if hit.clicked() {
            if cfg!(target_os = "android") {
                self.tab = Tab::Tester;
            } else {
                self.tab = Tab::Configuration;
                self.key = None;
                self.focus_block = true;
            }
        }
        self.midi_palette(ui, &layout, place);
        let mut removed = None;
        for (pad, label) in titles.iter().enumerate().take(count) {
            let index = pad as i32;
            let style = self.icon_style(pad);
            let accent = halljoy_mapping::remap_icons::card_accent(style);
            let tint = |base: f32, amount: f32| {
                let [r, g, b] =
                    accent.map(|c| (base + (f32::from(c) - base) * amount).round() as u8);
                Color32::from_rgb(r, g, b)
            };
            let card = place(layout.rect(Item::PadCard, index));
            painter.rect(
                card,
                10,
                tint(26.0, 0.10),
                Stroke::new(1.0_f32, tint(70.0, 0.36)),
                egui::StrokeKind::Inside,
            );
            let title = place(layout.rect(Item::PadTitle, index));
            paint_caption(&painter, title, label, 14., text, LEFT_CAPTION);
            let power = place(layout.rect(Item::PadPower, index));
            let response = ui.interact(power, Id::new(("gamepad-power", pad)), Sense::click());
            painter.rect(
                power,
                5,
                tint(26.0, 0.09),
                Stroke::new(1.0_f32, tint(70.0, 0.0)),
                egui::StrokeKind::Inside,
            );
            paint_remap_power(&painter, power, dpi);
            if response.on_hover_text(tr("Remove gamepad")).clicked() {
                removed = Some(pad);
            }
            for (local, &action) in GAMEPAD_PALETTE.iter().enumerate() {
                let area = place(layout.rect(Item::PadIcon, index * per_pad + local as i32));
                let id = if pad == 0 {
                    Id::new(("gamepad-control", action))
                } else {
                    Id::new(("gamepad-control", pad, action))
                };
                let response = ui.interact(area, id, Sense::drag());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        true,
                        GAMEPAD_ACTIONS[action],
                    )
                });
                if action == 3 && self.hint_source.is_none() && ui.clip_rect().contains_rect(area) {
                    self.hint_source = Some((area.center(), style));
                }
                if let Some(area) = self.palette_area(pad, action, area) {
                    paint_shared_gamepad_icon(
                    &painter,
                    area,
                    action,
                    style,
                    response.is_pointer_button_down_on(),
                    0.135,
                    );
                }
                if response.drag_started_by(egui::PointerButton::Primary) {
                    self.start_palette(ui, Drag::new(pad, action, 0, area, ui.ctx().pixels_per_point()));
                }
                response
                    .on_hover_cursor(CursorIcon::Grab)
                    .on_hover_text(GAMEPAD_ACTIONS[action]);
            }
        }
        if let Some(pad) = removed {
            let mut doc = self.document.clone();
            let result = doc
                .remove_gamepad(pad, count)
                .map_err(invalid)
                .and_then(|_| self.save(doc));
            let change = remap_scene::halljoy_remap_card_v1(
                count as i32, pad as i32, &self.pad_styles.map(|style| style as i32));
            if result.is_ok() && change.compact {
                self.pad_styles.copy_within(pad + 1..count, pad);
            }
            self.result(result);
        }
    }

    pub(super) fn configuration(&mut self, ui: &mut egui::Ui) {
        let mut doc = self.document.clone();
        let mut changed = false;
        let global = "Input";
        let mut customised = self.key.is_some_and(|hid| doc.keyboard_override(hid));
        if let Some(hid) = self.key {
            let toggle = ui.horizontal_wrapped(|ui| {
                let label = self.assigned.as_ref().unwrap_or(&self.catalog.items[self.layout]).keys.iter()
                    .find(|key| key.hid == hid)
                    .map_or_else(|| format!("HID {hid}"), |key| key.label.clone());
                widgets::label(ui, label);
                ui.halljoy_toggle(&mut customised, tr("Override curve settings for this key")).changed()
            }).inner;
            if toggle {
                if let Err(error) = doc.set_keyboard_override(hid, customised) {
                    self.result(Err(invalid(error)));
                    return;
                }
                changed = true;
            }
        }
        let actions: Vec<Action> = self.key.map_or_else(Vec::new, |hid| {
            self.configs
                .iter()
                .take(pad_count(&doc))
                .enumerate()
                .flat_map(|(pad, config)| {
                    ProfileDocument::actions(config, hid).map(move |action| Action {
                        pad: pad as u32,
                        action: action as u32,
                    })
                })
                .collect()
        });
        let preferred = self.curve_action.unwrap_or(Action {
            pad: 0,
            action: u32::MAX,
        });
        let mut separate = self.key.is_some_and(|hid| doc.separate_binding_curves(hid));
        if resolve_curve_action(customised, separate, &actions, preferred).show_toggle()
            && ui
                .halljoy_check(&mut separate, tr("Separate curve for each gamepad action"))
                .changed()
            && let Some(hid) = self.key
        {
            if let Err(error) = doc.set_separate_binding_curves(hid, separate, &actions) {
                self.result(Err(invalid(error)));
                return;
            }
            changed = true;
        }

        let selection = resolve_curve_action(customised, separate, &actions, preferred);
        let firmware = self.live.onboard.and_then(|info| info.firmware);
        if selection.show_toggle() && separate && firmware.is_some_and(|fw| !fw.binding_curves()) {
            widgets::ink_label(ui, tr("Update K4 firmware to use distinct action curves."), widgets::MUTED);
        }
        let active = selection.active(&actions);
        if active.is_some() {
            self.curve_action = active;
        }
        let mut target = match self.key.filter(|_| customised) {
            Some(hid) => active.map_or(CurveTarget::Key(hid), |action| {
                CurveTarget::Binding(hid, action)
            }),
            None => CurveTarget::Global,
        };
        let mut id = target.history_id();
        self.keyboard_curve.select(id);
        let original = match doc.curve_for(target) {
            Ok(curve) => curve,
            Err(error) => {
                self.result(Err(invalid(error)));
                return;
            }
        };
        let mut curve = original;
        let mut inverted = curve.invert != 0;
        let invert = ui.halljoy_toggle(&mut inverted, tr("Invert axis (press to release)"));
        locale::help(ui, invert.rect, "Help.Invert");
        if invert.changed() {
            curve.invert = u32::from(inverted);
        }
        let raw = self.live.depths.as_ref().map_or(0.0, |depths| {
            self.key.map_or_else(
                || depths.iter().copied().fold(0.0, f32::max),
                |hid| depths.get(usize::from(hid)).copied().unwrap_or(0.0),
            )
        });
        let stored = halljoy_mapping::button_threshold_ui::Setting::read(&doc, self.key);
        let threshold = self.threshold.preview(ui, &self.active, self.key, stored);
        let caption = match self.key {
            Some(key) => tr("Key 0x%02X | DZ: %.1f%% | Act: %.1f%% | Min: %.1f%% | Max: %.1f%%")
                .replace("%02X", &format!("{key:02X}")),
            None => tr("Global | DZ: %.1f%% | Act: %.1f%% | Min: %.1f%% | Max: %.1f%%").into(),
        };
        curve_range_label(ui, &curve, &caption);
        let mut siblings = Vec::new();
        if let Some(active) = active
            && let Some(hid) = self.key
        {
            for &action in actions.iter().filter(|&&action| action != active) {
                if let Ok(other) = doc.curve_for(CurveTarget::Binding(hid, action))
                    && !siblings.contains(&other)
                {
                    siblings.push(other);
                }
            }
        }
        let scale = ui.ctx().pixels_per_point();
        let sidebar_count = if separate { actions.len() as u32 } else { 0 };
        let graph_width = halljoy_config_curve_graph_size(
            (scale * 96.0).round() as u32,
            (ui.available_width() * scale).round() as i32,
            sidebar_count,
        )
        .width as f32
            / scale;
        let graph = ui
            .horizontal_top(|ui| {
                let graph = self.keyboard_curve.show(
                    ui,
                    graph_width,
                    curve,
                    GraphInput::Keyboard {
                        raw,
                        threshold: selection.show_threshold().then_some(threshold),
                        siblings: &siblings,
                    },
                );
                if active.is_some() {
                    self.curve_action_sidebar(ui, &actions, active);
                }
                graph
            })
            .inner;
        locale::help(ui, graph.response.rect, "Help.Curve");
        let mut history_step = None;
        graph.response.context_menu(|ui| {
            let available = self.keyboard_history.available(id);
            for (redo, label, mask) in [(false, tr("Undo"), 1), (true, tr("Redo"), 2)] {
                if ui
                    .add_enabled(available & mask != 0, |ui: &mut egui::Ui| ui.halljoy_button(label))
                    .clicked()
                {
                    history_step = Some(redo);
                    ui.close();
                }
            }
        });
        if let Some(draft) = graph.commit {
            curve = draft;
        }
        let mut animate = history_step.is_some() || curve.invert != original.invert;
        let enabled = halljoy_mapping::configuration_layout::toolbar::reset_enabled(&curve);
        // The toolkit already advances the cursor after each widget.
        // Match the native page edges once, even when the preset wraps.
        let spacing = halljoy_mapping::configuration_layout::KeyboardSpacing::from_dpi(
            (scale * 96.).round() as u32,
        );
        let row_gap = ui.spacing().item_spacing.y;
        ui.add_space(spacing.after_graph as f32 / scale - row_gap);
        let (face, reset) = curve_controls(ui, false, curve.linear, enabled, |mode| {
            set_mode(&mut curve, mode);
            animate = true;
        });
        let preset = self.preset_controls(ui, target, curve, face);
        if reset {
            reset_curve(&mut curve);
            animate = true;
        }
        let mut before = original;
        let mut applied_preset = None;
        if let Some(PresetApplication {
            name,
            curve: saved,
            enable_override,
        }) = preset
        {
            if enable_override
                && !customised
                && let Some(hid) = self.key
            {
                if let Err(error) = doc.set_keyboard_override(hid, true) {
                    self.result(Err(invalid(error)));
                    return;
                }
                let active =
                    resolve_curve_action(true, separate, &actions, preferred).active(&actions);
                target = active.map_or(CurveTarget::Key(hid), |action| {
                    CurveTarget::Binding(hid, action)
                });
                id = target.history_id();
                self.keyboard_curve.select(id);
                before = match doc.curve_for(target) {
                    Ok(original) => original,
                    Err(error) => {
                        self.result(Err(invalid(error)));
                        return;
                    }
                };
                changed = true;
            }
            applied_preset = Some(name);
            curve = saved;
            history_step = None;
            animate = true;
        } else if let Some(redo) = history_step
            && let Some(next) = self.keyboard_history.peek(id, redo)
        {
            curve = next;
        }
        ui.add_space(spacing.after_toolbar as f32 / scale - row_gap);
        curve_weight_hint(ui, graph.weight);
        let curve_changed = if curve != before {
            doc.set_curve_for(target, curve);
            doc.curve_for(target).is_ok_and(|stored| stored != before)
        } else {
            false
        };
        changed |= curve_changed;
        ui.add_space(spacing.after_hint as f32 / scale - row_gap);
        if selection.show_threshold() {
            changed |= self.threshold.show(ui, &mut self.typing, &mut doc, &self.active,
                self.key, stored, &curve, firmware.is_some_and(|fw| !fw.thresholds()));
        } else {
            self.threshold.cancel();
        }
        let mut snap = doc.get(global, "SnappyJoystick") == Some("1");
        let snap_box = ui.halljoy_check(&mut snap, tr("Snap Stick"));
        locale::help(ui, snap_box.rect, "Help.Snap");
        if snap_box.changed() {
            doc.set(global, "SnappyJoystick", u8::from(snap));
            changed = true;
        }
        ui.add_space(spacing.between_checks as f32 / scale - row_gap);
        let mut priority = doc.get(global,"LastKeyPriority") == Some("1");
        let page = SettingsPage::new(ui);
        let title = tr("Last Key Priority");
        let sensitivity = tr("Sensitivity");
        let plan = halljoy_mapping::configuration_layout::controls::priority(
            page.dpi, page.width, page.measure(ui, title) + halljoy_mapping::ui_scene::scale(page.dpi, 34),
            page.measure(ui, sensitivity),
        );
        let priority_box = page.child(ui, "priority", plan.priority).halljoy_check(&mut priority, title);
        locale::help(ui, priority_box.rect, "Help.Priority");
        if priority_box.changed() {
            doc.set(global, "LastKeyPriority", u8::from(priority));
            changed = true;
        }
        let mut group = ui.new_child(egui::UiBuilder::new().id_salt("priority-value")
            .max_rect(Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), 0.))));
        use halljoy_mapping::configuration_layout::{
            halljoy_config_sensitivity_to_slider as forward, halljoy_config_slider_to_sensitivity as inverse,
        };
        let old = doc.get(global, "LastKeyPrioritySensitivity").and_then(|v| v.parse::<f32>().ok()).unwrap_or(120.);
        let mut value = forward(old / 1000.);
        self.priority_slider(&mut group, &mut value, plan, priority);
        if value != forward(old / 1000.) {
            doc.set(global, "LastKeyPrioritySensitivity", (inverse(value)*1000.).round() as u32);
            changed = true;
        }
        ui.advance_cursor_after_rect(group.min_rect());
        if !cfg!(target_os = "android") {
            let mut enabled = doc.get("Input", "BlockBoundKeys") == Some("1");
            let block = ui.halljoy_check(&mut enabled, tr("Block Bound Keys"));
            locale::help(ui, block.rect, "Help.Block");
            if block.changed() {
                doc.set("Input", "BlockBoundKeys", u8::from(enabled));
                changed = true;
            }
            self.block_exception(ui, 0, enabled);
            if self.focus_block && ui.is_enabled() {
                let offset = (block.rect.bottom() - ui.clip_rect().bottom() + 26.).max(0.);
                let scroll = &mut self.pages.scroll[Tab::Configuration as usize];
                if offset > 0. { scroll.wheel((offset * ui.ctx().pixels_per_point()).ceil() as i64, ui.input(|i|i.time)); }
                self.focus_block = false;
                ui.ctx().animate_bool_with_time(block.id.with("focus"), true, 0.);
            }
            let glow = ui.ctx().animate_bool_with_time(block.id.with("focus"), false, 1.);
            if glow > 0. {
                ui.painter().rect_stroke(block.rect.expand(3.),4.,Stroke::new(1.5_f32,ACCENT.gamma_multiply(glow)),egui::StrokeKind::Outside);
            }
        }
        if self.live.spark_active {
            let page = SettingsPage::new(ui);
            let mode_label = tr("HE poll mode");
            let rows_label = tr("Rows");
            let plan = halljoy_mapping::configuration_layout::controls::spark(
                page.dpi, page.width, page.measure(ui, mode_label), page.measure(ui, rows_label),
            );
            let poll = halljoy_mapping::sparklink::Polling::from_fields(|key| doc.get("Main", key));
            let modes = ["Safe", "Fast yield", "Max burst"];
            let rows = ["Auto", "1 row", "2 rows", "3 rows", "4 rows", "5 rows", "6 rows", "7 rows", "8 rows"];
            for (key, selected, title, caption, combo, options) in [
                ("SparkPollMode", poll.mode, mode_label, plan.mode_label, plan.mode, modes.as_slice()),
                ("SparkRowLimit", poll.rows, rows_label, plan.rows_label, plan.rows, rows.as_slice()),
            ] {
                widgets::caption(ui, page.at(caption), title);
                let face = page.at(combo);
                let response = combo_face(ui, face, key, tr(options[selected as usize]));
                combo_popup(&response, face.width(), |ui, height| {
                    for (n, &label) in options.iter().enumerate() {
                        let same = n == selected as usize;
                        if combo_item(ui, height, same, tr(label)).clicked() {
                            if !same {
                                doc.set("Main", key, n);
                                changed = true;
                            }
                            ui.close();
                        }
                    }
                });
            }
            ui.add_space(plan.next as f32 / page.pixels);
        }
        if let Some(info) = self.live.onboard {
            ui.add_space(halljoy_mapping::ui_scene::scale(
                (96. * scale).round() as u32, 8) as f32 / scale - row_gap);
            let mut onboard = self.live.onboard_requested;
            let available = !self.live.stopping && matches!(self.live.phase, Phase::Active | Phase::Paused);
            if ui.add_enabled(available, |ui: &mut egui::Ui|
                ui.halljoy_check(&mut onboard, tr("K4 HE onboard mode"))).changed()
            {
                let saved = self.apply_preferences(
                    |global| global.set("Window", "K4OnboardMode", u8::from(onboard)),
                    |engine| engine.change_onboard(onboard),
                );
                if saved.is_ok() && self.active == "Default" {
                    doc.set("Window", "K4OnboardMode", u8::from(onboard));
                }
                self.result(saved);
            }
            if onboard && let Some(message) = info.warning {
                widgets::ink_label(ui, tr(message), Color32::from_rgb(255, 188, 76));
                if !self.live.paused && self.live.notice.is_none() && pad_count(&doc) > 0 {
                    widgets::ink_label(ui, tr("HallJoy is using software gamepad mode."), widgets::MUTED);
                }
            }
        }
        if !ui.is_enabled() { return; }
        let result = if changed { self.save(doc) } else { Ok(()) };
        if result.is_ok() && curve_changed {
            if let Some(redo) = history_step {
                self.keyboard_history.step(id, redo, before);
            } else {
                self.keyboard_history.record(id, false, before, &curve);
            }
            if animate {
                self.keyboard_curve.animate(ui, original);
            }
        }
        if let Some(name) = applied_preset {
            let result = result.and_then(|_| {
                self.curve_presets
                    .select(&self.store, (self.key, target), Some(name))
            });
            self.result(result);
        } else if changed {
            self.result(result);
        }
    }

    fn curve_action_sidebar(
        &mut self,
        ui: &mut egui::Ui,
        actions: &[Action],
        active: Option<Action>,
    ) {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let multiple = pad_count(&self.document) > 1;
            for &action in actions {
                let (bounds, response) =
                    ui.allocate_exact_size(Vec2::new(64.0, 32.0), Sense::click());
                let selected = Some(action) == active;
                if selected || response.hovered() {
                    let border = if selected { ACCENT } else { BORDER };
                    ui.painter().rect(
                        bounds,
                        4.0,
                        PANEL,
                        Stroke::new(1.0_f32, border),
                        egui::StrokeKind::Inside,
                    );
                }
                let pad = action.pad as usize;
                let glyph = action.action as usize;
                let icon_center = if multiple {
                    pos(bounds.left() + 16.0, bounds.center().y)
                } else {
                    bounds.center()
                };
                paint_shared_gamepad_icon(
                    ui.painter(),
                    Rect::from_center_size(icon_center, Vec2::splat(28.0)),
                    glyph,
                    self.icon_style(pad),
                    selected,
                    0.075,
                );
                if multiple {
                    ui.painter().text(
                        pos(bounds.left() + 45.0, bounds.center().y),
                        egui::Align2::CENTER_CENTER,
                        format!("P{}", pad + 1),
                        egui::FontId::proportional(12.0),
                        Color32::from_gray(235),
                    );
                }
                if response
                    .on_hover_text(GAMEPAD_ACTIONS[glyph])
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                    && !selected
                {
                    self.curve_action = Some(action);
                    ui.ctx().request_repaint();
                }
            }
        });
    }

    pub(super) fn mouse_stick_panel(&mut self, ui: &mut egui::Ui) -> bool {
        let saved = self.mouse_stick;
        let mut settings = saved;
        mouse_toggle(ui, 7801, &mut settings.enabled, "Mouse to stick");
        let open = mouse_section(ui, &mut self.mouse_stick_reveal, settings.enabled);
        if !settings.enabled { self.mouse_curve.cancel(); }
        show_section(ui, 1, open, settings.enabled, |ui| {
            let page = SettingsPage::new(ui);
            let options = [tr("Left Stick"), tr("Right Stick")];
            let label = tr("Target stick");
            let plan = settings_ui::halljoy_mouse_target_v1(page.dpi, page.width,
                page.measure(ui, label), options.map(|s| page.measure(ui, s)).into_iter().max().unwrap());
            let face = page.at(plan.combo);
            widgets::caption(ui, page.at(plan.label), label);
            let response = combo_face(ui, face, "mouse-target", options[settings.right_stick as usize]);
            combo_popup(&response, face.width(), |ui, height| {
                for (n, label) in options.into_iter().enumerate() {
                    if combo_item(ui, height, n == settings.right_stick as usize, label).clicked() {
                        settings.right_stick = n == 1;
                        ui.close();
                    }
                }
            });
            ui.add_space(plan.next as f32 / page.pixels);
            let original = (settings.speed.sensitivity * 100.0).round() as u32;
            let mut percent = original;
            let width = ui.available_width().min(520.);
            let mut row = ui.new_child(egui::UiBuilder::new().id_salt("sensitivity")
                .max_rect(Rect::from_min_size(ui.cursor().min, Vec2::new(width, 0.))));
            self.value_slider(&mut row, "Sensitivity", &mut percent, mouse_range(7803), "%", 0,
                              RowKind::Sensitivity, None);
            ui.advance_cursor_after_rect(row.min_rect());
            if percent != original {
                settings.speed.sensitivity = percent as f32 / 100.0;
            }
            self.mouse_response_curve(ui, &mut settings.speed.curve);
            self.value_slider(
                ui, "Mouse smoothing", &mut settings.speed.smoothing_ms, mouse_range(7811), " ms", 0, RowKind::Standard, None,
            );
            mouse_toggle(ui, 7826, &mut settings.speed.hold_position, "Hold stick position");
            if !settings.speed.hold_position {
                self.value_slider(
                    ui, "Return to center", &mut settings.speed.return_ms, mouse_range(7812), " ms", 0, RowKind::Standard, None,
                );
            }
            self.mouse_stick_preview(ui);
        });
        if ui.is_enabled() && settings != saved {
            let mut document = self.document.clone();
            settings.write(&mut document);
            if self.active == "Default" && document.get("Window", "ShowMouseBindings").is_none() {
                // Older profiles infer visibility from Mouse to stick. Keep the two
                // controls independent once this profile is edited.
                document.set("Window", "ShowMouseBindings", u8::from(self.mouse.visible));
            }
            let result = self.save(document);
            self.result(result);
        }
        settings.enabled
    }

    fn mouse_response_curve(&mut self, ui: &mut egui::Ui, curve: &mut MouseCurve) {
        let mut definition = curve.definition();
        let [speed, input, output] = self.live.mouse_motion.graph;
        let page = SettingsPage::new(ui);
        let width = page.width.min(halljoy_mapping::ui_scene::scale(page.dpi, 520));
        let template = tr("DZ: %.1f%% | Full: %.1f%% | Min: %.1f%% | Max: %.1f%%");
        let reserve = template.replace("%.1f%%", "100.0%");
        let units = tr("Speed: %.0f dots/s");
        let plan = settings_ui::halljoy_mouse_header_v1(page.dpi, width,
            page.measure(ui, &reserve), page.measure(ui, &units.replace("%.0f", "9999999")),
            page.wrapped(ui, &reserve, width));
        curve_range_label(&mut page.child(ui, "speed-range", plan.info), &definition, template);
        widgets::caption(ui, page.at(plan.speed), &units.replace("%.0f", &format!("{speed:.0}")));
        ui.add_space(plan.next as f32 / page.pixels);
        let graph =
            self.mouse_curve
                .show(ui, 520.0, definition, GraphInput::Mouse { input, output });
        if let Some(draft) = graph.commit {
            definition = draft;
            *curve = MouseCurve::from_definition(&definition);
        }
        let from = definition;
        let mut changed = false;
        ui.add_space(6.);
        let (_, reset) = curve_controls(ui, true, definition.linear,
            halljoy_mapping::configuration_layout::toolbar::reset_enabled(&definition), |mode| {
            set_mode(&mut definition, mode);
            changed = true;
        });
        if reset {
            reset_curve(&mut definition);
        }
        if changed || reset {
            let result = MouseCurve::from_definition(&definition);
            if result != *curve {
                self.mouse_curve.animate(ui, from);
                *curve = result;
            }
        }
        ui.add_space(4.);
        curve_weight_hint(ui, graph.weight);
        ui.add_space(12.);
    }

    fn mouse_stick_preview(&self, ui: &mut egui::Ui) {
        widgets::stick(ui, self.live.mouse_motion.axes);
    }

    pub(super) fn tester(&mut self, ui: &mut egui::Ui) {
        use halljoy_mapping::{tester_view::halljoy_tester_layout_v1, ui_scene};

        let count = pad_count(&self.document);
        let mut details = self
            .live
            .notice
            .as_deref()
            .map(tr)
            .unwrap_or(if self.live.depths.is_some() {
                tr("Analog keyboard: connected and visible to HallJoy.")
            } else {
                tr("No supported analogue keyboard detected")
            }).to_owned();
        if self.live.paused { details = tr("Paused").to_owned(); }
        else {
            if self.live.link_warning {
                details.push('\n');
                details.push_str(tr("Keyboard communication is unstable"));
            }
            if let Some(status) = self.live.onboard.and_then(|info| info.status) {
                details.push('\n');
                details.push_str(tr(status));
            }
            if let Some(layout) = self.live.layout {
                details.push_str("  ·  ");
                details.push_str(layout.strip_suffix(" - Imported").unwrap_or(layout));
            }
            self.tester.append_sources(&mut details, &self.catalog);
        }
        #[cfg(target_os = "android")]
        {
            details.push('\n');
            details.push_str(tr("Gamepad output is available only in the HallJoy tester on Android."));
        }
        let scale = ui.ctx().pixels_per_point();
        let pixels = |points: f32| (points * scale).round() as i32;
        let width = ui.available_width();
        let dpi = pixels(96.0) as u32;
        let text = color32(halljoy_mapping::ui_palette::TEXT);
        let info = lettering::Paragraph::new(ui.painter(),&details,text,(width - 44.0).max(1.0));
        let layout = halljoy_tester_layout_v1(
            pixels(width),
            pixels(ui.clip_rect().height()),
            dpi,
            count as i32,
            0,
            pixels(16.0 + info.size().y.max(68.0)),
            if self.midi.is_some() {
                let w = pixels(width) - 2 * ui_scene::scale(dpi, 12);
                halljoy_mapping::tester_view::halljoy_tester_midi_v1(
                    &ui_scene::Rect::new(0, 0, w, 0), dpi, self.live.midi.0.notes.count,
                ).height
            } else { 0 },
        );
        let (body, _) = ui.allocate_exact_size(
            Vec2::new(width, layout.content_height as f32 / scale),
            Sense::hover(),
        );
        let at = |x, y| body.min + Vec2::new(x as f32 / scale, y as f32 / scale);
        let place = |rect: ui_scene::Rect| {
            Rect::from_min_max(at(rect.left, rect.top), at(rect.right, rect.bottom))
        };
        let painter = ui.painter_at(body);
        let frame = |bounds| {
            painter.rect(
                place(bounds),
                0.0,
                PANEL,
                Stroke::new(1.0 / scale, BORDER),
                egui::StrokeKind::Inside,
            )
        };
        if self.midi.is_some() {
            super::midi::paint_tester(&painter, layout.midi, dpi, place, self.live.midi, self.live.paused);
        }
        frame(layout.analog);
        info.paint(&painter,place(layout.analog).min + Vec2::new(10.0, 8.0),text);

        for (index, (bounds, pad)) in layout
            .pads
            .into_iter()
            .zip(&self.live.frames)
            .take(count)
            .enumerate()
        {
            use halljoy_mapping::tester_view::{
                halljoy_tester_axis_fill_v1, halljoy_tester_card_v1, halljoy_tester_trigger_fill_v1,
            };

            frame(bounds);
            let card = halljoy_tester_card_v1(&bounds, dpi);
            let buttons = halljoy_mapping::tester_view::button_names(pad.buttons);
            let buttons = if buttons.is_empty() { tr("(none)") } else { &buttons };
            let caption = [
                tr("Gamepad %d").replace("%d", &(index + 1).to_string()),
                format!("LX:{:6}  LY:{:6}", pad.axes[0], pad.axes[1]),
                format!("RX:{:6}  RY:{:6}", pad.axes[2], pad.axes[3]),
                format!("LT:{:3}  RT:{:3}", pad.triggers[0], pad.triggers[1]),
                tr("Buttons: {0}").replace("{0}", buttons),
            ];
            for (top, caption) in card.text_y.into_iter().zip(caption) {
                let bounds=Rect::from_min_size(at(card.x,top),Vec2::new((width-44.).max(1.),16.));
                paint_caption(&painter,bounds,&caption,14.,text,LEFT_CAPTION);
            }
            for (axis, bar) in card.bars.into_iter().enumerate() {
                frame(bar);
                let (fill, color) = if axis < 4 {
                    let mid = (bar.left + bar.right) / 2;
                    painter.vline(
                        at(mid, 0).x,
                        at(0, bar.top + 1).y..=at(0, bar.bottom - 1).y,
                        Stroke::new(1.0 / scale, Color32::from_gray(90)),
                    );
                    (halljoy_tester_axis_fill_v1(&bar, pad.axes[axis]), ACCENT)
                } else {
                    (
                        halljoy_tester_trigger_fill_v1(&bar, pad.triggers[axis - 4]),
                        Color32::from_rgb(120, 210, 140),
                    )
                };
                if fill.width() > 0 {
                    painter.rect_filled(place(fill), 0.0, color);
                }
            }
        }
    }

    pub(super) fn global(&mut self, ui: &mut egui::Ui) {
        let mut automatic = automatic_layout(&self.document);
        let status = if !automatic {
            "Manual layout uses the physical key positions."
        } else if self.assigned.is_some() {
            "Automatic layout follows the keyboard's assignments."
        } else if self
            .live
            .layout
            .and_then(|name| self.catalog.index(name))
            .is_some()
        {
            "Automatic layout uses the physical key positions."
        } else if self.live.depths.is_none() {
            "Searching for a supported keyboard..."
        } else {
            "No matching layout found. Choose a layout manually."
        };

        self.theme_control(ui);
        let page = SettingsPage::new(ui);
        let width = |key| page.measure(ui, tr(key));
        let hint = tr(
            "Pause releases your keyboard so you can use its web configurator without a device-access conflict.",
        );
        let pause = if self.live.paused {
            "Resume HallJoy"
        } else {
            "Pause HallJoy"
        };
        let state = self.live.phase.label();
        let reset_hint = tr("Backs up and resets settings, bindings, profiles, layouts and curve presets.");
        let mut metrics = settings_ui::GlobalMetrics {
            flags: settings_ui::RESET | settings_ui::LOGGING
                | if self.shell.available() { settings_ui::TRAY } else { 0 },
            logging_error: i32::from(self.support.write_error.is_some()),
            reset: width("Reset All Settings"),
            reset_hint: page.wrapped(ui, reset_hint, page.width),
            width: page.width,
            dpi: page.dpi,
            variants: self.layout_picker.has_variants(&self.catalog, self.layout) as i32,
            split: self.pause_split() as i32,
            auto_text: page.wrapped(ui, tr("Automatic layout"), page.width - halljoy_mapping::ui_scene::scale(page.dpi, 28)),
            split_text: page.wrapped(ui, tr("Use separate Pause and Resume keys"), page.width - halljoy_mapping::ui_scene::scale(page.dpi, 28)),
            start_text: page.wrapped(ui, tr("Start with system"), page.width - halljoy_mapping::ui_scene::scale(page.dpi, 28)),
            title: width("HallJoy on Discord"),
            join: width("Join Discord"),
            editor: width("Layout editor"),
            folder: width("Open HallJoy folder"),
            licenses: width("Licenses"),
            pause: width("Resume HallJoy").max(width("Pause HallJoy")),
            state: width("Active").max(width("Paused")).max(width(state)),
            clear: width("Clear").max(width("Cancel")),
            hint: page.wrapped(ui, hint, page.width),
            status_height: page.wrapped(ui, tr(status), page.width),
            ..Default::default()
        };
        let mut plan = settings_ui::Global::default();
        settings_ui::halljoy_global_layout_v1(&metrics, &mut plan);
        let community = widgets::CommunityText::layout(ui, &page, plan.text_width);
        metrics.community_height = (community.height() * page.pixels).ceil() as i32;
        settings_ui::halljoy_global_layout_v1(&metrics, &mut plan);
        widgets::community(ui, &page, &plan, community);
        let heading = page.at(plan.layout).translate(Vec2::new(0., -24.));
        widgets::caption(ui, heading, tr("Layout"));
        let automatic_box = page.child(ui, "automatic", plan.automatic)
            .halljoy_check(&mut automatic, tr("Automatic layout"));
        locale::help(ui, automatic_box.rect, "Help.Layout");
        if automatic_box.changed() {
            let mut doc = self.document.clone();
            doc.set("KeyboardLayout", "Automatic", u8::from(automatic));
            let result = self.save_layout(doc);
            if result.is_ok() {
                self.key = None;
                self.drag = None;
            }
            self.result(result);
        }

        widgets::ink_label(
            &mut page.child(ui, "layout-status", plan.status),
            tr(status),
            widgets::MUTED,
        );
        let mut picker = plan.brand;
        picker.top -= halljoy_mapping::ui_scene::scale(page.dpi, 26);
        picker.right = page.width;
        picker.bottom = plan.model.bottom;
        if let Some(name) = self.layout_picker.show(
            &mut page.child(ui, "picker", picker),
            &mut self.typing,
            &self.catalog,
            Some(self.layout),
            false,
        ) {
            let result = self.layout_choice(&name);
            self.result(result);
        }
        let button = |r, key| widgets::button(ui, page.at(r), key, tr(key), true);
        if button(plan.editor, "Layout editor") {
            self.edit = Some(LayoutEdit::new(self.layout, &self.catalog, false));
        }
        if button(plan.folder, "Open HallJoy folder") {
            let result = open_file(&self.store.root);
            self.result(result);
        }
        if button(plan.licenses, "Licenses") {
            let result=self.licenses.open();
            self.result(result);
        }
        locale::help(ui, page.at(plan.pause), "Help.Pause");
        if !self.live.phase.actionable() {
            widgets::button(ui, page.at(plan.pause), "pause-busy", tr(pause), false);
            widgets::ink_label(&mut page.child(ui, "pause-state", plan.state), tr(state), widgets::MUTED);
        } else if self.live.paused {
            let rect = page.at(plan.pause);
            let response = ui.interact(rect, ui.id().with(pause), Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), tr(pause)));
            let accent = Color32::from_rgb(222, 167, 82);
            let fill = if response.is_pointer_button_down_on() { Color32::from_rgb(68, 49, 28) }
                else if response.hovered() { Color32::from_rgb(88, 65, 35) }
                else { Color32::from_rgb(74, 55, 32) };
            let painter = ui.painter();
            for spread in (1..=6).rev() {
                let alpha = if spread > 3 { 5. } else { 9. };
                painter.rect_filled(rect.expand(spread as f32), 4 + spread, accent.gamma_multiply(alpha / 255.));
            }
            painter.rect_filled(rect, 4., fill);
            painter.rect_stroke(rect, 4., Stroke::new(1.0_f32, accent), egui::StrokeKind::Inside);
            paint_caption(painter, rect, tr(pause), 14., Color32::from_rgb(250, 219, 166), CENTER_CAPTION);
            paint_caption(painter, page.at(plan.state), tr(state), 14., accent, LEFT_CAPTION);
            if response.clicked() { self.engine.set_paused(false); }
        } else {
            if button(plan.pause, pause) { self.engine.set_paused(true); }
            widgets::ink_label(&mut page.child(ui, "pause-state", plan.state), tr(state), widgets::MUTED);
        }
        widgets::ink_label(
            &mut page.child(ui, "pause-hint", plan.hint),
            hint,
            widgets::MUTED,
        );
        self.pause_controls(ui, &page, &plan);
        #[cfg(not(target_os = "android"))]
        if self.shell.available() {
            for (key, area, title, mut value) in [
                ("MinimizeToTray", plan.minimize, "Minimize button: hide to system tray", self.shell.minimize),
                ("CloseToTray", plan.close, "Close button: hide to system tray", self.shell.close),
            ] {
                let tray_box = page.child(ui, key, area).halljoy_check(&mut value, tr(title));
                locale::help(ui, tray_box.rect, "Help.Tray");
                if tray_box.changed() {
                    let result = self.set_global_flag("Window", key, value);
                    if result.is_ok() {
                        if key == "MinimizeToTray" { self.shell.minimize = value; }
                        else { self.shell.close = value; }
                    }
                    self.result(result);
                }
            }
        }
        #[cfg(target_os = "android")]
        if page.child(ui, "android-usb", plan.start).halljoy_button("USB").clicked() {
            self.shell.usb = true;
        }
        #[cfg(not(target_os = "android"))]
        let mut start = self.autostart;
        #[cfg(not(target_os = "android"))]
        if page
            .child(ui, "startup", plan.start)
            .halljoy_check(&mut start, tr("Start with system"))
            .changed()
        {
            let result = autostart::set(self.store.config_directory(), start);
            #[cfg(windows)]
            let result = result.map_err(|e| invalid(tr("Could not change Windows startup (error {0}).")
                .replace("{0}", &e.to_string())));
            if result.is_ok() {
                self.autostart = start;
            }
            self.result(result);
        }

        let mut enabled = self.support.enabled;
        page.child(ui, "diagnostics", plan.logging).horizontal(|ui| {
            let logging = ui.halljoy_check(&mut enabled, tr("Enable logging"));
            locale::help(ui, logging.rect, "Help.Logging");
            if logging.changed() {
                let result = self.set_logging(enabled);
                self.result(result);
            }
            if ui.halljoy_button(tr("Open log")).clicked() { self.update_support(true); }
        });
        if let Some(code) = self.support.write_error {
            let text = tr("Could not write the support log.");
            let label = if code == 0 { text.to_owned() } else { format!("{text} ({code})") };
            widgets::ink_label(&mut page.child(ui, "log-error", plan.error), &label,
                Color32::from_rgb(222, 104, 114));
        }
        self.language_control(ui, page.at(plan.language));
        let button = page.at(plan.reset);
        widgets::caption(ui, Rect::from_min_size(button.min-Vec2::new(0.,25.),
            Vec2::new(ui.available_width(),18.)), tr("Factory reset"));
        widgets::ink_label(&mut page.child(ui,"factory-hint",plan.reset_hint), reset_hint,widgets::MUTED);
        locale::help(ui, button, "Help.Reset");
        self.reset_button(ui, button);
        ui.add_space(plan.height as f32 / page.pixels);
        self.window_actions_control(ui);
        self.support_summary(ui);
        ui.add_space(8.);
        // Keep host-specific import and output controls outside the shared rows.
        ui.horizontal_wrapped(|ui| {
            Self::field(
                ui,
                &mut self.typing,
                &mut self.layout_path,
                "Layout .ini file path",
            );
            if ui.halljoy_button(tr("Import...")).clicked() {
                let result = Layout::load(Path::new(self.layout_path.trim())).and_then(|layout| {
                    let name = layout.name.clone();
                    self.install_layout(&layout, &name, false)
                });
                self.result(result);
            }
        });
        for warning in &self.catalog.warnings {
            widgets::ink_label(ui, warning, Color32::LIGHT_RED);
        }
        let mut enabled = self.document.active_gamepads() != 0;
        if ui
            .halljoy_check(&mut enabled, tr(if cfg!(target_os = "android") { "Gamepad preview" } else { "Virtual gamepads" }))
            .changed()
        {
            let mut doc = self.document.clone();
            doc.set("Main", "VirtualGamepadsEnabled", u8::from(enabled));
            let result = self.save(doc);
            self.result(result);
        }

        ui.add_space(16.);
    }

    pub(super) fn install_layout(&mut self, layout: &Layout, name: &str, overlay: bool) -> io::Result<()> {
        let name = store::name(name)?;
        if self.catalog.index(name).is_some() {
            return Err(invalid("A layout with this name already exists."));
        }
        let directory = self.store.root.join(halljoy_mapping::profile_files::LAYOUTS_DIR);
        let file = directory.join(format!("{name}.ini"));
        layout.save(&file, false)?;
        // A newly sorted preset can precede both the main layout and the
        // editor's source. Preserve their identity even if activation fails.
        let saved = Layout::load(&file)?;
        if saved.options != layout.options || saved.keys != layout.keys || saved.name != name {
            return Err(invalid("Layout verification failed."));
        }
        let index = self.catalog.items.partition_point(|entry| {
            (&entry.brand, &entry.label) < (&saved.brand, &saved.label)
        });
        self.catalog.items.insert(index, saved);
        if self.layout >= index {
            self.layout += 1;
        }
        if let Some(editor) = &mut self.edit {
            editor.on_layout_insert(index);
        }
        self.overlay.invalidate();
        self.layout_picker = Default::default();
        self.overlay.picker = Default::default();
        if overlay {
            self.set_overlay_layout(name)?;
            self.edit = None;
            Ok(())
        } else {
            self.layout_choice(name)
        }
    }

}

#[cfg(target_os = "android")]
use super::shell::open_file;

#[cfg(windows)]
use crate::os::desktop::open_file;

#[cfg(all(unix, not(target_os = "android")))]
fn open_file(path: &Path) -> io::Result<()> {
    let path = path.canonicalize()?;
    #[cfg(target_os = "macos")]
    let command = "/usr/bin/open";
    #[cfg(target_os = "linux")]
    let command = "xdg-open";
    let mut child = std::process::Command::new(command).arg(path).spawn()?;
    std::thread::Builder::new().name("halljoy-open".into()).spawn(move || {
        let _ = child.wait();
    })?;
    Ok(())
}

#[derive(Default)]
pub(super) struct CurveEditor {
    target: u32,
    drag: Option<(u32, Definition, Definition)>,
    morph: Option<(Definition, f64)>,
    siblings: Vec<Definition>,
    sibling_points: Vec<Vec<Point>>,
}

struct PlotEdit {
    response: egui::Response,
    commit: Option<Definition>,
    weight: Option<f32>,
}

enum GraphInput<'a> {
    Keyboard { raw: f32, threshold: Option<u32>, siblings: &'a [Definition] },
    Mouse { input: f32, output: f32 },
}

impl CurveEditor {
    pub(super) fn cancel(&mut self) {
        self.drag = None;
        self.morph = None;
    }

    fn select(&mut self, target: u32) {
        if self.target != target {
            self.cancel();
            self.target = target;
        }
    }

    fn animate(&mut self, ui: &egui::Ui, from: Definition) {
        let now = ui.input(|input| input.time);
        let mut visible = from;
        if let Some((previous, start)) = self.morph {
            let elapsed = ((now - start).max(0.0) * 1000.0) as u32;
            halljoy_curve_graph_interpolate(
                &previous, &from, halljoy_curve_graph_ease(elapsed, 250), &mut visible,
            );
        }
        self.drag = None;
        self.morph = Some((visible, now));
        ui.ctx().request_repaint();
    }

    fn show(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        mut curve: Definition,
        input: GraphInput<'_>,
    ) -> PlotEdit {
        let (outer, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width().min(width), 160.0),
            Sense::click_and_drag(),
        );
        let graph = plot::inner(outer, ui.ctx().pixels_per_point());
        let bounds = GraphBounds::new(graph.left(), graph.top(), graph.width(), graph.height());
        let point = |p: Pos2| Point { x: p.x, y: p.y };
        let keyboard = matches!(input, GraphInput::Keyboard { .. });
        let move_cursor = if keyboard {
            egui::CursorIcon::Move
        } else {
            egui::CursorIcon::Grab
        };
        let focused = ui.is_enabled() && ui.input(|input| input.focused);
        if !focused || self.drag.is_some_and(|(_, original, _)| original != curve) {
            self.drag = None;
        }
        if focused
            && response.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = ui.input(|input| input.pointer.press_origin())
        {
            let handle = curve.hit(bounds, point(origin), 9.0);
            if handle != 0 {
                self.drag = Some((handle, curve, curve));
                self.morph = None;
            }
        }

        let mut commit = None;
        let mut weight = None;
        let adjust = |ui: &mut egui::Ui, curve: &mut Definition, handle| {
            if curve.linear != 0 || handle < 3 {
                return (false, None);
            }
            let delta = ui.input(|input| input.raw_scroll_delta.y);
            let changed =
                delta != 0.0 && curve.adjust_weight(handle, if delta > 0.0 { 120 } else { -120 });
            if delta != 0.0 {
                ui.input_mut(|input| {
                    input.raw_scroll_delta.y = 0.0;
                    input.smooth_scroll_delta.y = 0.0;
                });
            }
            (changed, Some(curve.weights[(handle - 3) as usize]))
        };
        if let Some((handle, original, mut draft)) = self.drag.take() {
            let released = response.drag_stopped_by(egui::PointerButton::Primary);
            if response.dragged_by(egui::PointerButton::Primary) || released {
                if let Some(pointer) = response.interact_pointer_pos() {
                    draft.drag(bounds, point(pointer), handle);
                }
                weight = adjust(ui, &mut draft, handle).1;
                curve = draft;
                ui.ctx().set_cursor_icon(if keyboard {
                    move_cursor
                } else {
                    egui::CursorIcon::Grabbing
                });
                if released {
                    commit = (draft != original).then_some(draft);
                } else {
                    self.drag = Some((handle, original, draft));
                }
            }
        } else if focused && let Some(pointer) = response.hover_pos() {
            let handle = curve.hit(bounds, point(pointer), 9.0);
            if handle != 0 {
                ui.ctx().set_cursor_icon(move_cursor);
                let (changed, hovered_weight) = adjust(ui, &mut curve, handle);
                weight = hovered_weight;
                if changed {
                    self.morph = None;
                    commit = Some(curve);
                }
            }
        }
        let now = ui.input(|input| input.time);
        let morph = self.morph.and_then(|(from, start)| {
            let elapsed = ((now - start).max(0.0) * 1000.0) as u32;
            let fraction = halljoy_curve_graph_ease(elapsed, 250);
            (fraction < 1.0).then_some(Morph {
                from,
                to: curve,
                fraction,
            })
        });
        if morph.is_some() {
            ui.ctx().request_repaint();
        } else {
            self.morph = None;
        }
        let painter = ui.painter().with_clip_rect(outer);
        let plan = curve.plot(bounds, morph.as_ref());
        let mut displayed = curve;
        if let Some(morph) = &morph {
            halljoy_curve_graph_interpolate(&morph.from, &morph.to, morph.fraction, &mut displayed);
        }
        let active = plot::region(graph, &plan, &displayed);
        plot::backdrop(&painter, outer, graph, active);
        if let GraphInput::Keyboard { siblings, .. } = input {
            if self.siblings != siblings {
                self.siblings = siblings.to_vec();
                self.sibling_points = siblings
                    .iter()
                    .map(|curve| {
                        curve
                            .plot(GraphBounds::new(0.0, 0.0, 1.0, 1.0), None)
                            .points()
                            .to_vec()
                    })
                    .collect();
            }
            for points in &self.sibling_points {
                plot::sibling(&painter, graph, points);
            }
        }
        let at = |x: f32, y: f32| pos(
            graph.left() + graph.width() * x, graph.bottom() - graph.height() * y,
        );
        let (marker, strength, threshold) = match input {
            GraphInput::Keyboard { raw, threshold, .. } => (
                (raw > 0.).then(|| at(
                    if displayed.invert == 0 { raw } else { 1. - raw },
                    displayed.keyboard_sample(raw),
                )),
                raw,
                threshold.map(|t| halljoy_mapping::normalize_button_threshold(t as f32 * 0.001)),
            ),
            GraphInput::Mouse { input, output } => (
                (input > 0.).then(|| at(input, output)), input, None,
            ),
        };
        plot::curve(&painter, graph, active, &plan, keyboard, marker, strength);
        let handles = displayed.handles(bounds).map(|p| pos(p.x, p.y));
        plot::foreground(&painter, graph, handles, displayed, keyboard, marker, threshold);
        PlotEdit {
            response,
            commit,
            weight,
        }
    }
}

fn curve_range_label(ui: &mut egui::Ui, curve: &Definition, template: &str) {
    let [start, _, _, end] = curve.points;
    let mut text = template.to_owned();
    for fraction in [start.x, end.x, start.y, end.y] {
        text = text.replacen("%.1f", &format!("{:.1}", fraction * 100.0), 1);
    }
    let text = text.replace("%%", "%");
    // Reserve a single caption line above the plot. Preserve wrapping for
    // long translations instead of clipping the plot into the second line.
    let gap = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.;
    if widgets::measure(ui, &text) <= ui.available_width() {
        let line = widgets::row(ui, 17.);
        let caption = Rect::from_min_size(
            line.min + Vec2::new(0.,2.), Vec2::new(line.width(),20.));
        widgets::caption(ui, caption, &text);
    } else {
        widgets::label(ui, text);
    }
    ui.spacing_mut().item_spacing.y = gap;
}

pub(super) fn curve_controls(
    ui: &mut egui::Ui,
    mouse: bool,
    linear: u32,
    enabled: bool,
    mut on_mode: impl FnMut(u32),
) -> (Rect, bool) {
    use halljoy_mapping::configuration_layout::toolbar::{Toolbar, halljoy_config_mouse_toolbar};
    let scale = ui.ctx().pixels_per_point();
    let dpi = (96. * scale).round() as u32;
    let width = (ui.available_width() * scale).floor() as i32;
    let measure = |name| caption_width(ui.painter(), tr(name), 14.);
    let label = measure("Mode:");
    let mode = measure("Smooth").max(measure("Linear"));
    let bar = if mouse {
        halljoy_config_mouse_toolbar(
            dpi,
            0,
            0,
            width.min((520. * scale).round() as i32),
            label,
            mode,
        )
    } else {
        Toolbar::keyboard(
            dpi,
            width,
            [label, measure("Preset:")],
            [mode, measure("Custom")],
        )
    };
    let (_, area) = ui.allocate_space(Vec2::new(
        ui.available_width(),
        bar.reset.bottom as f32 / scale,
    ));
    let at = |b| combo_pixels(area, scale, b);
    let ink = color32(halljoy_mapping::ui_palette::TEXT);
    paint_caption(
        ui.painter(),
        at(bar.mode_label),
        tr("Mode:"),
        14.,
        ink,
        LEFT_CAPTION,
    );
    if !mouse {
        paint_caption(
            ui.painter(),
            at(bar.preset_label),
            tr("Preset:"),
            14.,
            ink,
            LEFT_CAPTION,
        );
    }
    let id = if mouse {
        "mouse-curve-mode"
    } else {
        "keyboard-curve-mode"
    };
    let face = at(bar.mode);
    let response = combo_face(
        ui,
        face,
        id,
        if linear == 0 {
            tr("Smooth")
        } else {
            tr("Linear")
        },
    );
    combo_popup(&response, face.width().max(138.), |ui, height| {
        for (mode, label) in [(0, tr("Smooth")), (1, tr("Linear"))] {
            if combo_item(ui, height, mode == linear, label).clicked() {
                if mode != linear {
                    on_mode(mode);
                }
                ui.close();
            }
        }
    });
    let reset = at(bar.reset);
    let button = ui
        .interact(
            reset,
            ui.id().with((id, "reset")),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        )
        .on_hover_text(tr("Reset curve"));
    paint_remap_texture(
        ui.painter(),
        reset,
        GamepadTexture::CurveReset {
            dpi,
            mouse,
            hot: enabled && button.hovered(),
            pressed: enabled && button.is_pointer_button_down_on(),
            enabled,
        },
    );
    (at(bar.preset), enabled && button.clicked())
}

fn curve_weight_hint(ui: &mut egui::Ui, weight: Option<f32>) {
    let rect = widgets::row(ui, 20.);
    if let Some(weight) = weight {
        let circle =
            Rect::from_center_size(rect.left_center() + Vec2::new(8., 0.), Vec2::splat(16.));
        ui.painter()
            .circle_filled(circle.center(), 8., Color32::from_rgb(255, 170, 0));
        paint_caption(
            ui.painter(),
            circle,
            "!",
            13.,
            Color32::from_gray(20),
            CENTER_CAPTION,
        );
        let text = tr("Use mouse wheel to change weight (%d%%).")
            .replace("%d", &format!("{:.0}", weight * 100.))
            .replace("%%", "%");
        let label = Rect::from_min_max(rect.min + Vec2::new(24., 0.), rect.max);
        paint_caption(
            ui.painter(),
            label,
            &text,
            14.,
            widgets::MUTED,
            LEFT_CAPTION,
        );
    }
}
