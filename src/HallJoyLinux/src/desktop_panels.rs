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
        let pads = if self.document.get("Main", "VirtualGamepadsEnabled") == Some("0") {
            0
        } else { pad_count(&self.document) };
        let status = Status::from_live(&self.live, pads, self.overlay.running());
        match self.support.update(status, open) {
            Ok(Some(path)) => self.result(open_file(&path)),
            Err(e) => self.result(Err(e)),
            Ok(None) => {}
        }
    }

    fn set_global_flag(&mut self, section: &str, key: &str, value: bool) -> io::Result<()> {
        let mut global = self.store.read("Default")?;
        global.set(section, key, u8::from(value));
        self.store.save("Default", &global)?;
        if self.active == "Default" {
            self.document.set(section, key, u8::from(value));
            self.checkpoint.set(section, key, u8::from(value));
        }
        Ok(())
    }

    pub(super) fn block_exception(&mut self, ui: &mut egui::Ui, index: usize, open: bool) {
        let id = ui.make_persistent_id(("keep-unblocked", index));
        let mut fold = egui::containers::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(), id, open);
        fold.set_open(open);
        fold.show_body_unindented(ui, |ui| {
            let (section, key, caption) = match index {
                0 => ("Main", "BlockKeysAllowAltTab", "Keep Alt and Tab unblocked"),
                1 => ("Window", "MidiBlockKeysAllowAltTab", "Keep Alt and Tab unblocked"),
                _ => ("Window", "MouseKeepLeftButton", "Keep left mouse button unblocked"),
            };
            let mut keep = self.keep[index];
            ui.indent(id.with("keep"), |ui| {
                if ui.halljoy_check(&mut keep, tr(caption)).changed() {
                    let result = self.set_global_flag(section, key, keep);
                    if result.is_ok() {
                        self.keep[index] = keep;
                        if index == 0 {
                            let applied = self.engine.set_onboard(self.live.onboard_requested, keep);
                            self.result(applied);
                        }
                        self.filter_dirty = true;
                    }
                    self.result(result);
                }
                self.block_shortcut(ui, index);
            });
        });
    }

    fn set_logging(&mut self, on: bool) -> io::Result<()> {
        let mut global = self.store.read("Default")?;
        global.set("Main", "DiagnosticLogging", u8::from(on));
        self.store.save("Default", &global)?;
        if self.active == "Default" {
            self.document.set("Main", "DiagnosticLogging", u8::from(on));
            self.checkpoint.set("Main", "DiagnosticLogging", u8::from(on));
        }
        self.support.enabled = on;
        Ok(())
    }

    pub(super) fn support_banner(ui: &mut egui::Ui, input_notice: Option<&str>) -> (bool, bool) {
        use halljoy_mapping::{
            support_banner_layout::{DISCORD_INVITE, Kind, Metrics, layout, qr_cells},
            ui_scene,
        };

        const PROMPT: &str = "Want to help add support for your analogue keyboard?";
        let title = if input_notice.is_some() {
            "HallJoy input or output is unavailable"
        } else {
            tr("No supported analogue keyboard detected")
        };
        let details = input_notice.unwrap_or_else(|| tr(PROMPT));
        let join = tr("Join Discord");
        let copy = tr("Copy link");
        let log = tr("Open log");
        let mut open_log = false;
        let title_color = Color32::from_rgb(245, 164, 182);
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
                kind: if input_notice.is_some() {
                    Kind::LogOnly
                } else {
                    Kind::Prompt
                },
                dismissible: true,
                show_close: true,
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
            Color32::from_rgb(51, 30, 35),
            Stroke::new(1.0, Color32::from_rgb(118, 61, 72)),
            egui::StrokeKind::Inside,
        );
        let accent = Rect::from_min_max(
            body.min + Vec2::new(1.0, 13.0),
            pos(body.left() + 4.0, body.bottom() - 13.0),
        );
        painter.rect_filled(accent, 1, Color32::from_rgb(214, 103, 122));
        painter.galley(place(plan.title).min, title_glyphs, title_color);
        painter.galley(place(plan.body).min, body_glyphs, body_color);
        if plan.qr.width() > 0 {
            painter.rect_filled(place(plan.qr), 5, Color32::from_rgb(239, 209, 216));
            for cell in qr_cells(plan.qr) {
                painter.rect_filled(place(cell), 0.0, Color32::from_rgb(73, 31, 43));
            }
        }
        for (bounds, caption) in [(plan.join, join), (plan.copy, copy), (plan.log, log)] {
            if bounds.width() <= 0 {
                continue;
            }
            let rect = place(bounds);
            let response = ui.interact(rect, ui.id().with(caption), Sense::click());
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
                if caption == log {
                    open_log = true;
                } else if caption == join {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(DISCORD_INVITE));
                } else {
                    ui.ctx().copy_text(DISCORD_INVITE.into());
                }
            }
        }
        let close = place(plan.close);
        let hit = ui.interact(close, ui.id().with("dismiss-support"), Sense::click());
        if hit.hovered() { painter.rect_filled(close, 4., Color32::from_white_alpha(22)); }
        for sign in [-1., 1.] {
            let d = Vec2::new(5., sign * 5.);
            painter.line_segment([close.center()-d, close.center()+d], Stroke::new(1.6, body_color));
        }
        (hit.on_hover_text(tr("Close")).clicked(), open_log)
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
        let count = if self.document.get("Main", "VirtualGamepadsEnabled") == Some("0") {
            0
        } else {
            pad_count(&self.document)
        };
        let scale = ui.ctx().pixels_per_point();
        let dpi = (scale * 96.0).round() as u32;
        let pixels = |points: f32| (points * scale).ceil() as i32;
        let width = ui.available_width();
        let font = egui::FontId::proportional(14.0);
        let text = Color32::from_gray(235);
        let help = ui
            .painter()
            .layout(tr(HELP).into(), font.clone(), text, (width - 36.0).max(1.0));
        let add_text = if count < 4 {
            tr("Add Gamepad (%d/%d)").replacen("%d", &count.to_string(), 1).replace("%d", "4")
        } else {
            tr("Max Gamepads (%d/%d)").replace("%d", "4")
        };
        let header = halljoy_remap_header(
            dpi,
            pixels(width),
            true,
            &HeaderMeasurements {
                help_height: pixels(help.size().y),
                gamepad_button: caption_width(ui.painter(), &add_text, 14.0),
                midi_button: caption_width(ui.painter(), tr(if self.midi.is_some() { "MIDI Device (1/1)" } else { "Add MIDI Device" }), 14.),
                block_keys: caption_width(ui.painter(), tr("Block Bound Keys"), 14.),
                midi_title: caption_width(ui.painter(), tr("MIDI device"), 14.),
                midi_preset: caption_width(ui.painter(), tr("Piano preset..."), 14.),
                midi_settings: caption_width(ui.painter(), tr("MIDI settings"), 14.),
                midi_refresh: caption_width(ui.painter(), tr("Refresh"), 14.),
                output_label: caption_width(ui.painter(), tr("Output"), 14.),
                notes_label: caption_width(ui.painter(), tr("Channel"), 14.),
                range_label: caption_width(ui.painter(), tr("Octave"), 14.),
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
            28,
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
        painter.galley(place(layout.rect(Item::Help, 0)).min, help, text);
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
        let label = tr("Block Bound Keys");
        let hit = ui.interact(Rect::from_min_size(link.min, Vec2::new(widgets::measure(ui,label).min(link.width()), link.height())),
            ui.id().with("block-keys-link"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        paint_caption(&painter, link, label, 14., if hit.hovered(){widgets::TEXT}else{ACCENT}, LEFT_CAPTION);
        if hit.clicked() {
            self.tab = Tab::Configuration;
            self.key = None;
            self.focus_block = true;
        }
        self.midi_palette(ui, &layout, place);
        let mut removed = None;
        for pad in 0..count {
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
                Stroke::new(1.0, tint(70.0, 0.36)),
                egui::StrokeKind::Inside,
            );
            let title = place(layout.rect(Item::PadTitle, index));
            painter.text(
                title.left_center(),
                egui::Align2::LEFT_CENTER,
                tr("Gamepad %d").replace("%d", &(pad + 1).to_string()),
                font.clone(),
                text,
            );
            let power = place(layout.rect(Item::PadPower, index));
            let response = ui.interact(power, Id::new(("gamepad-power", pad)), Sense::click());
            painter.rect(
                power,
                5,
                tint(26.0, 0.09),
                Stroke::new(1.0, tint(70.0, 0.0)),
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
                    self.drag = Some(Drag::new(pad, action, 0, area, ui.ctx().pixels_per_point()));
                    ui.ctx().request_repaint();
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
        let prefix = self.key.map(|key| format!("{key}_")).unwrap_or_default();
        let per_key = "KeyDeadzone";
        let key = |field: &str| format!("{prefix}{field}");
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
        if ui
            .halljoy_toggle(&mut inverted, tr("Invert axis (press to release)"))
            .changed()
        {
            curve.invert = u32::from(inverted);
        }
        let raw = self.live.depths.as_ref().map_or(0.0, |depths| {
            self.key.map_or_else(
                || depths.iter().copied().fold(0.0, f32::max),
                |hid| depths.get(usize::from(hid)).copied().unwrap_or(0.0),
            )
        });
        let threshold = self
            .key
            .filter(|_| doc.get(per_key, &key("ButtonUse")) == Some("1"))
            .and_then(|_| doc.get(per_key, &key("ButtonThreshold")))
            .or_else(|| doc.get(global, "ButtonPressThreshold"))
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(100);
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
        curve_weight_hint(ui, graph.weight);
        let curve_changed = if curve != before {
            doc.set_curve_for(target, curve);
            doc.curve_for(target).is_ok_and(|stored| stored != before)
        } else {
            false
        };
        changed |= curve_changed;
        ui.add_space(8.);
        if selection.show_threshold() {
            let mut override_button =
                self.key.is_some() && doc.get(per_key, &key("ButtonUse")) == Some("1");
            if self.key.is_some()
                && ui
                    .halljoy_check(&mut override_button, tr("Override button threshold for this key"))
                    .changed()
            {
                doc.set(per_key, &key("ButtonUse"), u8::from(override_button));
                changed = true;
            }
            if override_button {
                changed |= slider(self,
                    ui,
                    &mut doc,
                    per_key,
                    &key("ButtonThreshold"),
                    "Gamepad button threshold",
                    100,
                );
            } else {
                changed |= slider(self,
                    ui,
                    &mut doc,
                    global,
                    "ButtonPressThreshold",
                    "Gamepad button threshold",
                    100,
                );
            }
        }
        ui.add_space(21.);
        let mut snap = doc.get(global, "SnappyJoystick") == Some("1");
        if ui.halljoy_check(&mut snap, tr("Snap Stick")).changed() {
            doc.set(global, "SnappyJoystick", u8::from(snap));
            changed = true;
        }
        ui.add_space(7.);
        let mut priority = doc.get(global,"LastKeyPriority") == Some("1");
        ui.horizontal_wrapped(|ui| {
            let start = ui.cursor().left();
            let title = tr("Last Key Priority");
            if ui.halljoy_check(&mut priority, title).changed() {
                doc.set(global,"LastKeyPriority",u8::from(priority));
                changed = true;
            }
            let sensitivity = tr("Sensitivity");
            let offset = if title == "Last Key Priority" {194.} else {294.};
            let width = (widgets::measure(ui, sensitivity) + 188.).max(252.);
            if ui.max_rect().width() < offset + width { ui.end_row(); }
            else { ui.add_space((start + offset - ui.cursor().left()).max(0.)); }
            ui.allocate_ui_with_layout(Vec2::new(width.min(ui.available_width()),26.),egui::Layout::top_down(egui::Align::Min), |ui| {
                if !priority { ui.disable(); }
                use halljoy_mapping::configuration_layout::{halljoy_config_sensitivity_to_slider as forward, halljoy_config_slider_to_sensitivity as inverse};
                let old = doc.get(global,"LastKeyPrioritySensitivity").and_then(|v|v.parse::<f32>().ok()).unwrap_or(120.);
                let mut value = forward(old / 1000.);
                self.value_slider(ui,sensitivity,&mut value,1..=100,"%",0,RowKind::Sensitivity,None);
                if value != forward(old / 1000.) {
                    doc.set(global,"LastKeyPrioritySensitivity",(inverse(value)*1000.).round() as u32);
                    changed = true;
                }
            });
        });
        ui.add_space(5.);
        let mut enabled = doc.get("Input", "BlockBoundKeys") == Some("1");
        let block = ui.halljoy_check(&mut enabled, tr("Block Bound Keys"));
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
            ui.painter().rect_stroke(block.rect.expand(3.),4.,Stroke::new(1.5,ACCENT.gamma_multiply(glow)),egui::StrokeKind::Outside);
        }
        if self.live.onboard_available {
            let mut onboard = self.live.onboard_requested;
            if ui.halljoy_check(&mut onboard, tr("K4 HE onboard mode")).changed() {
                let saved = self.set_global_flag("Window", "K4OnboardMode", onboard)
                    .and_then(|_| self.engine.set_onboard(onboard, self.keep[0]));
                if saved.is_ok() && self.active == "Default" {
                    doc.set("Window", "K4OnboardMode", u8::from(onboard));
                }
                self.result(saved);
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
                        Stroke::new(1.0, border),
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
        let (_, reset) = curve_controls(ui, true, definition.linear, true, |mode| {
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
        curve_weight_hint(ui, graph.weight);
    }

    fn mouse_stick_preview(&self, ui: &mut egui::Ui) {
        widgets::stick(ui, self.live.mouse_motion.axes);
    }

    pub(super) fn tester(&mut self, ui: &mut egui::Ui) {
        use halljoy_mapping::{tester_view::halljoy_tester_layout_v1, ui_scene};

        let count = if self.document.get("Main", "VirtualGamepadsEnabled") == Some("0") {
            0
        } else {
            pad_count(&self.document)
        };
        let mut details = self
            .live
            .notice
            .as_deref()
            .unwrap_or(if self.live.depths.is_some() {
                tr("Analog keyboard: connected and visible to HallJoy.")
            } else {
                tr("No supported analogue keyboard detected")
            }).to_owned();
        if self.live.paused { details = tr("Paused").to_owned(); }
        else { crate::platform::diagnostics::append_sources(&mut details); }
        let scale = ui.ctx().pixels_per_point();
        let pixels = |points: f32| (points * scale).round() as i32;
        let width = ui.available_width();
        let dpi = pixels(96.0) as u32;
        let font = egui::FontId::proportional(14.0);
        let text = color32(halljoy_mapping::ui_palette::TEXT);
        let info = ui
            .painter()
            .layout(details.into(), font.clone(), text, (width - 44.0).max(1.0));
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
        painter.galley(place(layout.analog).min + Vec2::new(10.0, 8.0), info, text);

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
                painter.text(
                    at(card.x, top),
                    egui::Align2::LEFT_TOP,
                    caption,
                    font.clone(),
                    text,
                );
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
            "Manual layout; device remapping is ignored."
        } else if self.assigned.is_some() {
            "Automatic layout selected; device key assignments applied."
        } else if self
            .live
            .layout
            .and_then(|name| self.catalog.index(name))
            .is_some()
        {
            "Automatic layout selected. Device remapping is unavailable."
        } else if self.live.depths.is_none() {
            "Searching for a supported keyboard..."
        } else {
            "No matching layout found. Choose a layout manually."
        };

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
        let state = if self.live.paused { "Paused" } else { "Active" };
        let reset_hint = tr("Backs up and resets settings, bindings, profiles, layouts and curve presets.");
        let mut metrics = settings_ui::GlobalMetrics {
            flags: settings_ui::RESET | settings_ui::LOGGING
                | if self.shell.available() { settings_ui::TRAY } else { 0 },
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
            state: width("Active").max(width("Paused")),
            clear: width("Clear").max(width("Cancel")),
            hint: page.wrapped(ui, hint, page.width),
            status_height: page.wrapped(ui, tr(status), page.width),
            ..Default::default()
        };
        let mut plan = settings_ui::Global::default();
        settings_ui::halljoy_global_layout_v1(&metrics, &mut plan);
        metrics.community_height = halljoy_mapping::ui_scene::scale(page.dpi, 26)
            + page.wrapped(
                ui,
                tr("Get help, share feedback and follow updates."),
                plan.text_width,
            );
        settings_ui::halljoy_global_layout_v1(&metrics, &mut plan);
        widgets::community(ui, &page, &plan);
        let heading = page.at(plan.layout).translate(Vec2::new(0., -24.));
        widgets::caption(ui, heading, tr("Layout"));
        if page
            .child(ui, "automatic", plan.automatic)
            .halljoy_check(&mut automatic, tr("Automatic layout"))
            .changed()
        {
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
            let result = std::env::current_exe()
                .and_then(|exe| open_file(&exe.with_file_name("THIRD_PARTY_NOTICES.md")));
            self.result(result);
        }
        if button(plan.pause, pause) {
            self.engine.set_paused(!self.live.paused);
        }
        widgets::ink_label(
            &mut page.child(ui, "pause-state", plan.state),
            tr(state),
            widgets::MUTED,
        );
        widgets::ink_label(
            &mut page.child(ui, "pause-hint", plan.hint),
            hint,
            widgets::MUTED,
        );
        self.pause_controls(ui, &page, &plan);
        if self.shell.available() {
            for (key, area, title, mut value) in [
                ("MinimizeToTray", plan.minimize, "Minimize button: hide to system tray", self.shell.minimize),
                ("CloseToTray", plan.close, "Close button: hide to system tray", self.shell.close),
            ] {
                if page.child(ui, key, area).halljoy_check(&mut value, tr(title)).changed() {
                    let result = self.set_global_flag("Window", key, value);
                    if result.is_ok() {
                        if key == "MinimizeToTray" { self.shell.minimize = value; }
                        else { self.shell.close = value; }
                    }
                    self.result(result);
                }
            }
        }
        let mut start = self.autostart;
        if page
            .child(ui, "startup", plan.start)
            .halljoy_check(&mut start, tr("Start with system"))
            .changed()
        {
            let result = autostart::set(self.store.config_directory(), start);
            if result.is_ok() {
                self.autostart = start;
            }
            self.result(result);
        }

        let mut enabled = self.support.enabled;
        page.child(ui, "diagnostics", plan.logging).horizontal(|ui| {
            if ui.halljoy_check(&mut enabled, tr("Enable logging")).changed() {
                let result = self.set_logging(enabled);
                self.result(result);
            }
            if ui.halljoy_button(tr("Open log")).clicked() { self.update_support(true); }
        });
        self.language_control(ui, page.at(plan.language));
        let button = page.at(plan.reset);
        widgets::caption(ui, Rect::from_min_size(button.min-Vec2::new(0.,25.),
            Vec2::new(ui.available_width(),18.)), tr("Factory reset"));
        widgets::ink_label(&mut page.child(ui,"factory-hint",plan.reset_hint), reset_hint,widgets::MUTED);
        let id = ui.id().with("reset-all-confirm");
        if widgets::button(ui,button,"factory-reset",tr("Reset All Settings"),!self.store.read_only()) {
            ui.data_mut(|d| d.insert_temp(id,true));
        }
        if ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default()) {
            let mut answer = None;
            let response = egui::Modal::new(id).show(ui.ctx(),|ui| {
                ui.set_max_width(360.);
                widgets::label(ui,tr("Reset all HallJoy settings"));
                widgets::label(ui,reset_hint);
                ui.horizontal_wrapped(|ui| {
                    if ui.halljoy_button(tr("Cancel")).clicked() { answer=Some(false); }
                    if ui.halljoy_button(tr("Reset All Settings")).clicked() { answer=Some(true); }
                });
            });
            if answer.is_some() || response.should_close() {
                ui.data_mut(|d| d.remove::<bool>(id));
                if answer==Some(true) {
                    match halljoy_mapping::profile_files::request_reset(&self.store.root) {
                        Ok(()) => {
                            self.shell.exiting = true;
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Err(error) => self.result(Err(error)),
                    }
                }
            }
        }
        ui.add_space(plan.height as f32 / page.pixels);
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
        let mut enabled = self.document.get("Main", "VirtualGamepadsEnabled") != Some("0");
        if ui
            .halljoy_check(&mut enabled, tr("Virtual gamepads"))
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
        let directory = self.store.root.join("layouts");
        let file = directory.join(format!("{name}.ini"));
        layout.save(&file, false)?;
        // A newly sorted preset can precede both the main layout and the
        // editor's source. Preserve their identity even if activation fails.
        let saved = Layout::load(&file)?;
        if saved.keys != layout.keys || saved.name != name {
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

fn open_file(path: &Path) -> io::Result<()> {
    let path = path.canonicalize()?;
    let mut child = std::process::Command::new("xdg-open").arg(path).spawn()?;
    std::thread::Builder::new().name("halljoy-open".into()).spawn(move || {
        let _ = child.wait();
    })?;
    Ok(())
}

fn slider(
    app: &mut App,
    ui: &mut egui::Ui,
    doc: &mut ProfileDocument,
    section: &str,
    field: &str,
    label: &str,
    default: u32,
) -> bool {
    let mut ticks = doc.get(section, field).and_then(|v|v.parse::<i32>().ok())
        .unwrap_or(default as i32).clamp(0,1000);
    let initial = ticks;
    let id = ui.id().with(("threshold", app.key, field));
    let rect = widgets::row(ui, 58.);
    let width = rect.width().min(520.);
    let track = Rect::from_min_size(pos(rect.left(),rect.top()+28.),Vec2::new(width,28.));
    let scale = ui.ctx().pixels_per_point();
    let bounds = halljoy_mapping::ui_scene::Rect::new(0,0,(width*scale).round() as i32,(28.*scale).round() as i32);
    let response = ui.interact(track,id,Sense::click_and_drag());
    if let Some(at) = response.interact_pointer_pos() {
        ticks = halljoy_mapping::page_controls::halljoy_page_slider_value_v1(&bounds,0,1000,((at.x-track.left())*scale).round() as i32);
    }
    fields::paint_track(ui,track,id.with("mask"),bounds,0,1000,ticks);
    let caption = tr("Gamepad button threshold: %.1f%%").replace("%.1f",&format!("{:.1}",ticks as f32/10.)).replace("%%","%");
    let text_area = Rect::from_min_size(rect.min,Vec2::new(rect.width(),22.));
    widgets::caption(ui,text_area,&caption);
    let title = ui.interact(Rect::from_min_size(rect.min,Vec2::new(widgets::measure(ui,&caption).min(width),22.)),id.with("edit"),Sense::click()).on_hover_cursor(CursorIcon::Text);
    let mut exact = None;
    egui::Popup::menu(&title).width(92.).show(|ui|{
        let area = widgets::row(ui,28.);
        exact = fields::edit_number(ui,&mut app.typing,area,id.with(label),initial,0..=1000,1,"%");
        if exact.is_some(){ui.close()}
    });
    if let Some(val) = exact { ticks=val; }
    if ticks!=initial && (response.clicked() || response.drag_stopped() || exact.is_some()) {
        doc.set(section,field,ticks);
        true
    } else { false }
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
        widgets::caption(ui, line, &text);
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
