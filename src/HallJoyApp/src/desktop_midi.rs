//! Desktop and mobile MIDI engine, palette geometry and INI keys.
#[cfg(not(target_os = "android"))]
#[path = "desktop_midi_checks.rs"]
mod checks;
#[cfg(not(target_os = "android"))]
pub(crate) use checks::verify;
use super::*;
use halljoy_mapping::{
    midi_palette::{Binding, Palette as Actions, DEFAULT_HINT},
    remap_layout::{Item, Layout as Palette},
    ui_scene,
};

fn number(doc: &ProfileDocument, key: &str, default: u32) -> u32 {
    doc.get("Midi", key)
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}
fn octave(doc: &ProfileDocument) -> i32 {
    doc.get("Midi", "Octave")
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(4)
        .clamp(-1, 9)
}
pub(super) fn actions(doc: &ProfileDocument) -> Actions {
    Actions::new(octave(doc), number(doc, "Channel", 0).min(15))
        .expect("validated MIDI range and channel")
}

fn put(doc: &mut ProfileDocument, hid: u16, code: u16, shift: u16, ctrl: u16) {
    doc.set("Midi", "ControlBindings", 1);
    for (field, val) in [
        ("K", if code <= 2048 { code } else { 0 }),
        ("ControlK", if code > 2048 { code } else { 0 }),
        ("ShiftK", shift),
        ("CtrlK", ctrl),
    ] {
        let name = format!("{field}{hid}");
        if val != 0 || doc.get("Midi", &name).is_some() {
            doc.set("Midi", &name, val)
        }
    }
}
pub(super) fn apply_drop(doc: &mut ProfileDocument, source: u16, target: u16,
    code: u16, copy: bool, append: bool) -> bool {
    let binding = |hid| {
        let n = number(doc, &format!("K{hid}"), 0);
        if (1..=2048).contains(&n) { n as u16 }
        else { number(doc, &format!("ControlK{hid}"), 0) as u16 }
    };
    let edit = halljoy_mapping::remap_edit::halljoy_remap_midi_v1(
        source, target, code, binding(source), binding(target), copy, append,
    );
    if edit.write_source { put(doc, source, edit.source, 0, 0); }
    if edit.write_target { put(doc, target, edit.target, 0, 0); }
    edit.write_source || edit.write_target
}

fn preset(doc: &mut ProfileDocument, virtual_piano: bool) {
    let piano = halljoy_mapping::remap_scene::halljoy_remap_piano_v1(
        number(doc, "Channel", 0).min(15) as i32, octave(doc), virtual_piano,
    );
    doc.set("Midi", "QwertyLayers", u8::from(virtual_piano));
    for hid in 1..halljoy_mapping::KEY_COUNT as u16 {
        let base = piano.base.get(hid as usize).copied().unwrap_or_default();
        if (4..=39).contains(&hid) {
            let slot = (hid - 4) as usize;
            put(doc, hid, base, piano.shift[slot], piano.control[slot]);
        } else if base != 0 || doc.get("Midi", &format!("K{hid}")).is_some()
            || doc.get("Midi", &format!("ControlK{hid}")).is_some() {
            put(doc, hid, base, 0, 0);
        }
    }
}

fn name(code: u16) -> String {
    Binding::from_code(code).map(Binding::label).unwrap_or_default()
}

fn tester_text(pattern: &str, values: &[&dyn std::fmt::Display]) -> String {
    let mut line = tr(pattern).to_owned();
    for (i, value) in values.iter().enumerate() {
        line = line.replace(&format!("{{{i}}}"), &value.to_string());
    }
    line
}

fn last_note(packed: u32) -> String {
    let code = (packed & 4095) as u16;
    if !(1..=2048).contains(&code) {
        return tr("No note").into();
    }
    tester_text("{0} (#{1}, channel {2}), velocity {3}", &[
        &name(code), &((code - 1) % 128), &((code - 1) / 128 + 1), &(packed >> 12),
    ])
}

pub(super) fn paint_tester(
    painter: &egui::Painter,
    bounds: ui_scene::Rect,
    dpi: u32,
    place: impl Fn(ui_scene::Rect) -> Rect,
    live: (halljoy_mapping::midi_desktop::Meter, u8),
    paused: bool,
) {
    use halljoy_mapping::tester_view::{halljoy_tester_midi_v1, halljoy_tester_trigger_fill_v1};
    let (meter, state) = live;
    let card = place(bounds);
    if !painter.clip_rect().intersects(card) { return; }
    let view = halljoy_tester_midi_v1(&bounds, dpi, meter.notes.count);
    let border = Stroke::new(1.0 / painter.ctx().pixels_per_point(), BORDER);
    painter.rect(card, 8.0, PANEL, border, egui::StrokeKind::Inside);
    let caption = |bounds, text: &str, muted| {
        let color = if muted { widgets::MUTED } else { widgets::TEXT };
        paint_caption(painter, place(bounds), text, 14., color, LEFT_CAPTION);
    };
    let status = tr(crate::platform::midi::status_text(state, paused));
    let out = meter.output;
    let line = |index: usize, text: &str| caption(view.lines[index], text, !matches!(index, 0 | 2..=4));
    line(0, tr("MIDI Tester"));
    line(1, status);
    line(2, &tester_text("Active notes: {0} computed, {1} sent. Messages sent: {2}",
        &[&meter.notes.count, &out.active, &out.messages]));
    line(3, &tester_text("Last computed: {0}", &[&last_note(meter.last_generated)]));
    line(4, &tester_text("Last sent: {0}", &[&last_note(out.last_sent)]));
    line(5, &tester_text("Send errors: {0}, queue resets: {1}",
        &[&out.errors, &(out.overflows + out.expired)]));
    if meter.quality >= 3 {
        line(6, &tester_text("Velocity {0}", &[&meter.velocity]));
    } else {
        let quality = tr(match meter.quality {
            1 => "captured motion",
            2 => "snapshot motion",
            _ => "no attack",
        });
        line(6, &tester_text("Touch: {0}, speed {1} travels/s, interval {2} ms",
            &[&quality, &format!("{:.6}", f64::from(meter.speed) / 1000.),
              &format!("{:.6}", meter.interval_us as f64 / 1000.)]));
    }
    // Voice exhaustion is distinct from a device-reported history reset.
    line(7, &tester_text("Input history: {0} samples, {1} loss resets, {2} invalid",
        &[&meter.samples, &"—", &meter.invalid]));
    line(8, &tester_text("MIDI queue: peak {0} ms, expired {1}, pressure updates merged {2}",
        &[&out.peak_ms, &out.expired, &out.merged]));
    let notes = meter.notes.visible();
    for (row, note) in view.rows.iter().zip(notes) {
        let delivery = tr(if note.sent != 0 { "sent" } else { "monitor / pending" });
        caption(row.label, &tester_text("{0}, ch. {1}, {2}",
            &[&name(note.address+1), &(note.address/128+1), &delivery]), false);
        for (bar, value) in [(row.velocity, note.velocity_fill), (row.pressure, note.pressure_fill)] {
            if bar.width() < 3 { continue; }
            painter.rect(place(bar), 0.0, PANEL, border, egui::StrokeKind::Inside);
            let fill = halljoy_tester_trigger_fill_v1(&bar, value);
            if fill.width() > 0 {
                painter.rect_filled(place(fill), 0.0, Color32::from_rgb(120,210,140));
            }
        }
        caption(row.values, &tester_text("Velocity {0}, depth / aftertouch {1}",
            &[&note.velocity, &note.pressure]), true);
    }
    if notes.is_empty() {
        caption(view.footer, tr("Press a bound key to test notes, velocity and depth."), true);
    } else if meter.notes.count > notes.len() as u32 {
        caption(view.footer, &tester_text("Additional held notes: {0}",
            &[&(meter.notes.count - notes.len() as u32)]), true);
    }
}

pub(super) fn badge(p: &egui::Painter, r: Rect, code: u16, pressed: bool, padding: f32) {
    if let Some(binding) = Binding::from_code(code) {
        paint_shared_gamepad_icon(p, r, binding.action(), 0, pressed, padding);
    }
}

fn palette_option(key: &str, value: i32) -> String {
    if key == "Octave" {
        let start = Actions::new(value, 0).and_then(|a| a.binding(0))
            .map(Binding::label).unwrap_or_default();
        tr("{0} and above").replace("{0}", &start)
    } else {
        tr("Channel {0}").replace("{0}", &(value + 1).to_string())
    }
}

fn choice(ui: &mut egui::Ui, rect: Rect, key: &str, doc: &mut ProfileDocument) -> bool {
    let (min, max, selected) = if key == "Octave" {
        (-1, 9, octave(doc))
    } else {
        (0, 15, number(doc, key, 0).min(15) as i32)
    };
    let text = palette_option(key, selected);
    let response = combo_face(ui, rect, key, &text);
    let mut changed = false;
    let width = (widgets::measure(ui, &text) + 52.).max(138.);
    combo_popup(&response, width, |ui, h| {
        egui::ScrollArea::vertical()
            .max_height(240.)
            .show(ui, |ui| {
                for n in min..=max {
                    if combo_item(ui, h, n == selected, &palette_option(key, n)).clicked() {
                        doc.set("Midi", key, n);
                        changed = true;
                        ui.close();
                    }
                }
            });
    });
    changed
}
fn settings_card() -> egui::Frame {
    Frame::new()
        .fill(color32(halljoy_mapping::ui_palette::CONTROL))
        .stroke(Stroke::new(1., BORDER))
        .corner_radius(10.)
        .inner_margin(egui::Margin::symmetric(13, 5))
}

use halljoy_mapping::midi_desktop::{CurveEditor, Meter};

fn speed_text(milli: u32) -> String {
    let fraction = milli % 1000;
    if fraction == 0 { return (milli / 1000).to_string(); }
    let text = format!("{}.{fraction:03}", milli / 1000);
    text.trim_end_matches('0').to_owned()
}

// Windows only shows the last attack. A sparse attack uses the end of
// the curve. There is no measured speed to show or clamp to the axis.
fn attack_display(meter: &Meter, end: u32, axis: u32) -> (String, Option<u32>) {
    if meter.quality == 0 { return (String::new(), None); }
    let sparse = meter.quality >= 3;
    let speed = if sparse { end } else { meter.speed };
    let shown = (speed <= axis).then_some(speed);
    let mut text = if sparse {
        tester_text("Velocity {0}", &[&meter.velocity])
    } else {
        tester_text("{0} travels/s, velocity {1}", &[&speed_text(speed), &meter.velocity])
    };
    if shown.is_none() && !sparse { text.push_str(tr(" · Off scale")); }
    (text, shown)
}

// Clip in the speed domain before creating any screen coordinates. A
// 0.001 limit and a 1,000,000 endpoint are both valid in a saved profile.
fn clipped_end(x: [u32; 2], y: [u32; 2], axis: u32) -> Option<(f32, f32)> {
    if x[0] >= axis || x[1] <= x[0] { return None; }
    let last = x[1].min(axis);
    let t = f64::from(last - x[0]) / f64::from(x[1] - x[0]);
    let level = f64::from(y[0]) + t * (f64::from(y[1]) - f64::from(y[0]));
    Some((last as f32 / axis as f32, (level / 1000.) as f32))
}

// Match the original upper start and lower release handles even when
// both thresholds fall on the same display pixel.
fn start_handle(bar: Rect, pointer: egui::Pos2, attack: u32, release: u32, scale: f32) -> bool {
    let pixel = |v: f32| (v * scale).round() as i32;
    let dist = |v: u32| pixel(pointer.x).abs_diff(pixel(bar.left() + bar.width() * v as f32 / 1000.));
    let (a, b) = (dist(attack), dist(release));
    a < b || (a == b && pointer.y < bar.center().y)
}

fn nearest_point(pointer: egui::Pos2, selected: usize, points: impl Iterator<Item = egui::Pos2>) -> Option<usize> {
    let mut best = 12. * 12.;
    let mut closest = None;
    for (i, point) in points.enumerate() {
        let distance = pointer.distance_sq(point);
        if distance < best || (distance == best && i == selected) {
            closest = Some(i);
            best = distance;
        }
    }
    closest
}

fn field_help(index: usize) -> &'static str {
    if index == 2 { "Enter an axis limit greater than zero." }
    else { "Enter a value within the neighbouring points." }
}
use halljoy_mapping::midi_settings::{
    DEFAULT_AXIS, DEFAULT_LEVEL, DEFAULT_SPEED, halljoy_midi_limits_v1,
    halljoy_midi_point_v1, move_threshold,
};

impl App {
    pub(super) fn midi_palette(
        &mut self,
        ui: &mut egui::Ui,
        layout: &Palette,
        place: impl Fn(ui_scene::Rect) -> Rect,
    ) {
        let rect = |item| place(layout.rect(item, 0));
        let active = self.midi.is_some();
        let label = if active {
            "MIDI Device (1/1)"
        } else {
            "Add MIDI Device"
        };
        if widgets::button(ui, rect(Item::AddMidi), "add-midi", tr(label), !active) {
            let mut doc = self.document.clone();
            doc.set("Midi", "Enabled", 1);
            if doc.get("Midi", "TouchVersion").is_none() {
                let curve = CurveEditor::load(&doc);
                if !curve.legacy {
                    CurveEditor::save_points(&mut doc, curve.speed, curve.level);
                }
            }
            let result = self.save(doc);
            self.result(result);
        }
        if !active {
            return;
        }
        let p = ui.painter().clone();
        p.rect(
            rect(Item::MidiCard),
            10,
            Color32::from_rgb(37, 34, 42),
            Stroke::new(1., Color32::from_rgb(94, 83, 115)),
            egui::StrokeKind::Inside,
        );
        let mut doc = self.document.clone();
        let mut changed = false;
        for (item, text) in [
            (Item::MidiTitle, "MIDI device"),
            (Item::MidiPortLabel, "Output"),
            (Item::MidiChannelLabel, "Notes"),
            (Item::MidiOctaveLabel, "Range"),
        ] {
            widgets::caption(ui, rect(item), tr(text))
        }
        let power = rect(Item::MidiPower);
        paint_remap_power(
            &p,
            power,
            (ui.ctx().pixels_per_point() * 96.).round() as u32,
        );
        if ui
            .interact(power, ui.id().with("remove-midi"), Sense::click())
            .on_hover_text(tr("Delete"))
            .clicked()
        {
            doc.set("Midi", "Enabled", 0);
            changed = true;
        }
        let presets = combo_face(
            ui,
            rect(Item::MidiPreset),
            "midi-piano",
            tr("Piano preset..."),
        );
        combo_popup(&presets, 240., |ui, h| {
            for (label, virtual_piano) in [
                ("Chromatic piano", false),
                ("Virtual Piano (88 notes)", true),
            ] {
                if combo_item(ui, h, false, tr(label)).clicked() {
                    self.midi_confirm = Some(virtual_piano);
                    ui.close();
                }
            }
        });
        if let Some(virtual_piano) = self.midi_confirm.filter(|_| ui.is_enabled()) {
            let dialog = egui::Modal::new(egui::Id::new("replace-midi-preset")).show(ui.ctx(), |ui| {
                ui.set_max_width((ui.ctx().content_rect().width() - 52.).clamp(150., 360.));
                widgets::label(ui, tr("Piano preset"));
                ui.add_space(6.);
                widgets::label(ui, if virtual_piano {tr("Replace the MIDI note bindings with Virtual Piano on the selected channel?\nShift plays black keys. Ctrl reaches the lowest and highest notes. Ctrl+J plays C8.")}else{tr("Replace this MIDI device's note bindings with the QWERTY piano preset?\nThe selected channel and range will be used. Gamepad bindings are kept.")});
                ui.add_space(8.);
                ui.horizontal_wrapped(|ui| {
                    if ui.halljoy_button(tr("Save")).clicked() {
                        preset(&mut doc, virtual_piano);
                        changed = true;
                        self.midi_confirm = None;
                    }
                    if ui.halljoy_button(tr("Cancel")).clicked() { ui.close(); }
                });
            });
            if dialog.should_close() { self.midi_confirm = None; }
        }
        if widgets::button(
            ui,
            rect(Item::MidiSettings),
            "midi-settings",
            tr("Touch settings..."),
            true,
        ) {
            self.tab = Tab::Midi;
        }
        use crate::platform::midi::{VIRTUAL, status_text};
        let status = tr(status_text(self.live.midi.1, self.live.paused));
        widgets::caption(ui, rect(Item::MidiStatus), status);
        let target = MidiDestination::load(&doc);
        let monitor = tr("Monitor only (no output)");
        let ports = &self.live.midi_ports;
        let label = match &target {
            MidiDestination::Virtual => VIRTUAL,
            MidiDestination::Monitor => monitor,
            MidiDestination::Named(id) => ports.iter().find(|p| p.id == *id)
                .map_or_else(|| tr("Port missing or ambiguous. Reconnect it or select another."), |p| &p.label),
        };
        let face = combo_face(ui, rect(Item::MidiPort), "midi-port", label).on_hover_text(label);
        combo_popup(&face, 242., |ui, h| {
            egui::ScrollArea::vertical().max_height(h * 9.).show(ui, |ui| {
                for (value, label) in [
                    (MidiDestination::Monitor, monitor),
                    (MidiDestination::Virtual, VIRTUAL),
                ] {
                    if label.is_empty() { continue; }
                    if combo_item(ui, h, value == target, label).clicked() {
                        value.save(&mut doc);
                        changed |= value != target;
                        ui.close();
                    }
                }
                for port in ports.iter() {
                    let selected = matches!(&target, MidiDestination::Named(id) if *id == port.id);
                    if port.ambiguous {
                        let label = tr("{0} (ambiguous)").replace("{0}", &port.label);
                        ui.add_enabled_ui(false, |ui| {
                            combo_item(ui, h, selected, &label).on_disabled_hover_text(&label);
                        });
                    } else if combo_item(ui, h, selected, &port.label).on_hover_text(&port.label).clicked() {
                        MidiDestination::Named(port.id.clone()).save(&mut doc);
                        changed |= !selected;
                        ui.close();
                    }
                }
            });
        });
        if widgets::button(
            ui,
            rect(Item::MidiRefresh),
            "midi-refresh",
            tr("Refresh ports"),
            true,
        ) {
            let result = self.engine.set_midi(self.midi.clone(), target, true);
            self.result(result);
        }
        changed |= choice(ui, rect(Item::MidiChannel), "Channel", &mut doc);
        changed |= choice(ui, rect(Item::MidiOctave), "Octave", &mut doc);
        // Keep this frame's hit boxes and MIDI actions synchronized. A
        // change to Channel or Range replaces both on the next frame.
        let palette = actions(&self.document);
        let mut hint = DEFAULT_HINT;
        for i in 0..palette.count() {
            let Some(binding) = palette.binding(i) else { continue };
            let r = place(layout.rect(Item::MidiIcon, i as i32));
            if !ui.is_rect_visible(r) { continue; }
            let action = binding.action();
            if let Some(area) = self.palette_area(0, action, r) {
                badge(&p, area, binding.code(), false, 0.135);
            }
            let hit = ui
                .interact(r, ui.id().with(("midi-note", binding.code())), Sense::drag())
                .on_hover_cursor(CursorIcon::Grab);
            hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), binding.label()));
            if hit.hovered() { hint = binding.hint(); }
            if hit.drag_started_by(egui::PointerButton::Primary) {
                self.start_palette(ui, Drag::new(0, action, 0, r, ui.ctx().pixels_per_point()));
            }
        }
        paint_caption(&p, rect(Item::MidiFooter), tr(hint), 14., widgets::MUTED, LEFT_CAPTION);
        if changed && ui.is_enabled() {
            let result = self.save(doc);
            self.result(result)
        }
    }
    pub(super) fn midi_settings(&mut self, ui: &mut egui::Ui) {
        if self.midi.is_none() {
            return;
        }
        let mut doc = self.midi_draft.as_ref().unwrap_or(&self.document).clone();
        let mut changed = false;
        let original_curve = CurveEditor::load(&doc);
        let mut axis_ticks = original_curve.axis;
        let mut xs = original_curve.speed;
        let mut ys = original_curve.level;
        let mut reset_curve = false;
        let meter = self.live.midi.0;
        ui.set_max_width(ui.available_width().min(930.));
        ui.spacing_mut().item_spacing.y = 0.;
        let reset = tr("Reset curve");
        let title = tr("MIDI velocity curve");
        let w = ui.available_width();
        let reset_w = (widgets::measure(ui, reset) + 16.).max(94.).min(w);
        let stacked = widgets::measure(ui, title) + reset_w + 8. > w;
        let row = widgets::row(ui, if stacked { 62. } else { 28. });
        let reset_rect =
            Rect::from_min_size(row.max - Vec2::new(reset_w, 28.), Vec2::new(reset_w, 28.));
        widgets::caption(
            ui,
            Rect::from_min_size(
                row.min,
                Vec2::new(if stacked { w } else { w - reset_w - 8. }, 28.),
            ),
            title,
        );
        if widgets::button(ui, reset_rect, "reset-midi-curve", reset, true) {
            xs = DEFAULT_SPEED;
            ys = DEFAULT_LEVEL;
            axis_ticks = DEFAULT_AXIS;
            reset_curve = true;
            changed = true;
        }
        let (speed, marker) = attack_display(&meter, xs[4], axis_ticks);
        ui.add_space(9.);
        let violet = Color32::from_rgb(180, 151, 240);
        settings_card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let label = tr("Velocity / Speed (key travels/s)");
            // Reserve the result line as Windows does. Playing a note must
            // never move the graph or the fields under the pointer.
            let row = widgets::row(ui, 44.);
            let mut title = row;
            title.max.y = title.top() + 22.;
            paint_caption(
                ui.painter(),
                title,
                label,
                14.,
                widgets::MUTED,
                LEFT_CAPTION,
            );
            let mut meter_rect = row;
            meter_rect.min.x = (row.right() - widgets::measure(ui, &speed) - 2.).max(row.left());
            meter_rect.min.y = row.bottom() - 22.;
            paint_caption(
                ui.painter(),
                meter_rect,
                &speed,
                14.,
                widgets::MUTED,
                LEFT_CAPTION,
            );
            ui.add_space(4.);
            let row = widgets::row(ui, 235.);
            let graph = Rect::from_min_max(
                pos(row.left() + 32., row.top()),
                pos(row.right() - 10., row.top() + 209.),
            );
            let p = ui.painter();
            p.rect_filled(graph, 0, Color32::from_gray(26));
            let at = |x: f32, y: f32| {
                pos(
                    graph.left() + x * graph.width(),
                    graph.bottom() - y * graph.height(),
                )
            };
            for i in 0..=4 {
                let f = i as f32 / 4.;
                p.line_segment([at(f, 0.), at(f, 1.)], Stroke::new(1., BORDER));
                p.line_segment([at(0., f), at(1., f)], Stroke::new(1., BORDER));
                paint_caption(
                    p,
                    Rect::from_center_size(at(f, 0.) + Vec2::new(0., 10.), Vec2::new(56., 18.)),
                    &speed_text(axis_ticks * i / 4),
                    12.,
                    widgets::MUTED,
                    CENTER_CAPTION,
                );
                paint_caption(
                    p,
                    Rect::from_center_size(at(0., f) - Vec2::new(14., 0.), Vec2::new(28., 18.)),
                    &format!("{:.0}", 127. * f),
                    12.,
                    widgets::MUTED,
                    CENTER_CAPTION,
                );
            }
            let point = |i: usize| at(xs[i] as f32 / axis_ticks as f32, ys[i] as f32 / 1000.);
            let plot = p.with_clip_rect(graph.intersect(ui.clip_rect()));
            for i in 1..5 {
                let Some((x, y)) = clipped_end(
                    [xs[i - 1], xs[i]], [ys[i - 1], ys[i]], axis_ticks,
                ) else { break; };
                let (a, b) = (point(i - 1), at(x, y));
                plot.add(egui::Shape::convex_polygon(
                    vec![a, b, pos(b.x, graph.bottom()), pos(a.x, graph.bottom())],
                    Color32::from_rgba_unmultiplied(180, 151, 240, 26),
                    Stroke::NONE,
                ));
                plot.line_segment([a, b], Stroke::new(2., violet));
            }
            if let Some(speed) = marker {
                let live = at(speed as f32 / axis_ticks as f32, meter.velocity as f32 / 127.);
                if live.y < graph.bottom() {
                    p.extend(egui::Shape::dashed_line(
                        &[pos(live.x, graph.bottom()), live],
                        Stroke::new(1., ACCENT.gamma_multiply(0.47)), 3., 2.,
                    ));
                }
                p.circle_filled(live, 3., ACCENT);
            }
            let mut drag = None;
            for i in 0..5 {
                if xs[i] > axis_ticks {
                    continue;
                }
                let at = point(i);
                p.circle(
                    at,
                    if self.midi_point == i { 6. } else { 4.5 },
                    violet,
                    Stroke::new(1., Color32::BLACK),
                );
            }
            // One target avoids widget ordering deciding which nearby point wins.
            let origin = ui.input(|input| input.pointer.press_origin().or(input.pointer.hover_pos()));
            let near = origin.and_then(|pointer| nearest_point(pointer, self.midi_point,
                (0..5).take_while(|&i| xs[i] <= axis_ticks).map(point)));
            let hit = ui.interact(graph.expand(12.), ui.id().with("velocity-points"), Sense::click_and_drag());
            if let Some(i) = near {
                hit.clone().on_hover_cursor(CursorIcon::Move);
                if hit.clicked() || hit.drag_started() {
                    self.midi_point = i;
                }
            }
            let handle = ui.id().with("velocity-target");
            if hit.drag_started() {
                ui.data_mut(|d| d.insert_temp(handle, near));
                if let Some(i) = near {
                    let id = ui.id().with(("velocity-origin", i));
                    ui.data_mut(|d| d.insert_temp(id, (xs[i], ys[i], origin.unwrap_or_else(|| point(i)))));
                }
            }
            if (hit.dragged() || hit.drag_stopped())
                && let Some(i) = ui.data(|d| d.get_temp::<Option<usize>>(handle)).flatten()
            {
                self.midi_point = i;
                drag = hit.interact_pointer_pos();
            }
            let i = self.midi_point;
            let min = if i == 0 { 0 } else { xs[i - 1] + 1 };
            let max = if i == 4 { 1_000_000_000 } else { xs[i + 1] - 1 };
            let low = if i == 0 { 0 } else { ys[i - 1] };
            let high = if i == 4 { 1000 } else { ys[i + 1] };
            let edit = move |speed, level, clamp| halljoy_midi_point_v1(
                i as u32, speed, level, xs[i.saturating_sub(1)], xs[(i+1).min(4)],
                low as i32, high as i32, clamp,
            );
            if let Some(cursor) = drag {
                let id = ui.id().with(("velocity-origin", i));
                let base = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || (xs[i], ys[i], cursor)));
                let origin = base.2;
                let dx = (f64::from(cursor.x - origin.x) * f64::from(axis_ticks)
                    / f64::from(graph.width().max(1.))).round() as i64;
                let dy = (1000. * (origin.y - cursor.y) / graph.height().max(1.)).round() as i32;
                let updated = edit(
                    (i64::from(base.0) + dx).clamp(0, i64::from(axis_ticks)) as u32,
                    (base.1 as i32).saturating_add(dy), 1,
                );
                if updated.level >= 0 {
                    xs[i] = updated.speed;
                    ys[i] = updated.level as u32;
                    changed = true;
                }
            }
            let labels = [tr("Point speed"), tr("Point velocity"), tr("X-axis limit")];
            let stacked = labels
                .iter()
                .map(|l| widgets::measure(ui, l).max(56.))
                .fold(0., f32::max)
                * 3.
                + 16.
                > ui.available_width();
            let area = widgets::row(ui, if stacked { 166. } else { 50. });
            let width = if stacked {
                area.width()
            } else {
                (area.width() - 16.) / 3.
            };
            let limits = [
                (xs[i], min, max, 3),
                (
                    (ys[i] * 127 + 500) / 1000,
                    (low * 127 + 500) / 1000,
                    (high * 127 + 500) / 1000,
                    0,
                ),
                (axis_ticks, 1, 1_000_000_000, 3),
            ];
            let feedback_id = ui.id().with(("velocity-help", &self.active));
            let mut feedback = ui.data(|d| d.get_temp::<usize>(feedback_id));
            if changed || ui.input(|input| input.pointer.any_pressed()) { feedback = None; }
            let mut editing = false;
            for (index, (current, min, max, digits)) in limits.into_iter().enumerate() {
                let origin = area.min
                    + if stacked {
                        Vec2::new(0., 58. * index as f32)
                    } else {
                        Vec2::new((width + 8.) * index as f32, 0.)
                    };
                paint_caption(
                    ui.painter(),
                    Rect::from_min_size(origin, Vec2::new(width, 17.)),
                    labels[index],
                    14.,
                    widgets::MUTED,
                    LEFT_CAPTION,
                );
                let field = Rect::from_min_size(origin + Vec2::new(0., 20.), Vec2::new(width, 30.));
                let result = fields::numeric_input(
                    ui,
                    &mut self.typing,
                    field,
                    ui.id()
                        .with(("velocity-field", index, if index == 2 { 0 } else { i })),
                    current as i32,
                    min as i32..=max as i32,
                    digits,
                    None,
                );
                use fields::NumberEdit;
                match result {
                    NumberEdit::Idle => {}
                    NumberEdit::Editing => editing = true,
                    NumberEdit::Invalid => feedback = Some(index),
                    NumberEdit::Applied(value) => {
                        let value = value as u32;
                        feedback = None;
                        if index == 2 {
                            axis_ticks = value;
                            changed = true;
                        } else {
                            let speed = if index == 0 { value } else { xs[i] };
                            let level = if index == 1 { (value * 1000 + 63) / 127 } else { ys[i] };
                            let point = edit(speed, level as i32, 0);
                            if point.level >= 0 {
                                xs[i] = point.speed;
                                ys[i] = point.level as u32;
                                changed = true;
                            } else {
                                feedback = Some(index);
                            }
                        }
                    }
                }
            }
            if ui.is_enabled() {
                ui.data_mut(|d| {
                    if let Some(index) = feedback { d.insert_temp(feedback_id, index); }
                    else { d.remove::<usize>(feedback_id); }
                });
            }
            ui.add_space(14.);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(5.);
                for (j, text) in ["Start", "2", "3", "4", "End"].into_iter().enumerate() {
                    let label = tr(text);
                    let width = if j == 0 || j == 4 {
                        (widgets::measure(ui, label) + 16.).max(56.)
                    } else {
                        32.
                    };
                    let (_, r) = ui.allocate_space(Vec2::new(width, 27.));
                    if widgets::button(ui, r, text, label, true) {
                        self.midi_point = j
                    }
                    if j == self.midi_point {
                        ui.painter().line_segment(
                            [
                                r.left_bottom() + Vec2::new(4., -1.),
                                r.right_bottom() - Vec2::new(4., 1.),
                            ],
                            Stroke::new(2., violet),
                        );
                    }
                }
            });
            ui.add_space(8.);
            let offscreen = axis_ticks < xs[4];
            let helper = match feedback {
                Some(index) => field_help(index),
                None if editing => "Enter to apply, Esc to cancel",
                None if offscreen => "Points off-screen",
                None => "Silent before Start, capped at End velocity",
            };
            if offscreen {
                ui.horizontal_wrapped(|ui| {
                    widgets::ink_label(ui, tr(helper), widgets::MUTED);
                    if ui.halljoy_button(tr("Show full curve")).clicked() {
                        axis_ticks = xs[4];
                        changed = true;
                    }
                });
            } else {
                widgets::ink_label(ui, tr(helper), widgets::MUTED);
            }
            ui.add_space(12.);
            if axis_ticks != original_curve.axis {
                doc.set("Midi", "VelocityAxisMaximum", axis_ticks);
            }
            if reset_curve || xs != original_curve.speed || ys != original_curve.level {
                CurveEditor::save_points(&mut doc, xs, ys);
            }
        });
        let legacy = original_curve.legacy && doc.get("Midi", "TouchVersion") != Some("2");
        ui.add_space(13.);
        settings_card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let title = widgets::row(ui, 28.);
            widgets::caption(ui, title, tr("When a note starts and stops"));
            widgets::ink_label(
                ui,
                tr("Drag the markers. Lift past blue to play the note again."),
                widgets::MUTED,
            );
            ui.add_space(14.);
            let original = original_curve.thresholds;
            let (mut attack, mut release, mut noise) = original;
            let depth = self.live.depths.as_ref().map_or(0., |depths| {
                self.midi.as_ref().unwrap().deepest(depths)
            });
            let bar = widgets::row(ui, 28.).shrink2(Vec2::new(4., 0.));
            let id = ui.id().with("midi-travel");
            let hit = ui
                .interact(bar.expand2(Vec2::new(12., 14.)), id, Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::ResizeHorizontal);
            if let Some(cursor) = hit.interact_pointer_pos() {
                let to_tick = |x: f32| {
                    ((x - bar.left()) / bar.width() * 1000.)
                        .round()
                        .clamp(0., 1000.) as u32
                };
                let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(cursor);
                let scale = ui.ctx().pixels_per_point();
                let start = ui.data_mut(|d| {
                    *d.get_temp_mut_or_insert_with(id, || start_handle(bar, origin, attack, release, scale))
                });
                (attack, release) =
                    move_threshold(start, to_tick(cursor.x), attack, release, noise, legacy);
            }
            if !ui.input(|i| i.pointer.primary_down()) {
                ui.data_mut(|d| d.remove::<bool>(id));
            }
            let p = ui.painter();
            p.rect_filled(bar, 0, color32(halljoy_mapping::ui_palette::PANEL));
            p.rect_filled(
                Rect::from_min_size(bar.min, Vec2::new(bar.width() * depth, bar.height())),
                0,
                violet.gamma_multiply(0.41),
            );
            let hot = ui.data(|d| d.get_temp::<bool>(id)).or_else(|| {
                hit.hover_pos().map(|at| start_handle(bar, at, attack, release, ui.ctx().pixels_per_point()))
            });
            for (start, v, color, y) in [(false, release, ACCENT, bar.bottom() + 4.),
                                         (true, attack, violet, bar.top() - 4.)] {
                let x = bar.left() + bar.width() * v as f32 / 1000.;
                p.line_segment(
                    [pos(x, bar.top() - 6.), pos(x, bar.bottom() + 6.)],
                    Stroke::new(2., color),
                );
                fields::slider_handle(ui, id.with(start), pos(x, y), 5., color, hot == Some(start));
            }
            ui.add_space(12.);
            // The two editable percentages share a translated line. Keep the
            // actual depth read-only and preserve placeholder order in every locale.
            let caption = tr("Start {0}, stop {1}, deepest bound key {2}")
                .replace("{2}", &format!("{:.1}%", depth * 100.));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                let mut tail = caption.as_str();
                while let Some(offset) = tail.find('{') {
                    let (prefix, rest) = tail.split_at(offset);
                    if !prefix.is_empty() { widgets::ink_label(ui, prefix, widgets::MUTED); }
                    let j = if rest.starts_with("{0}") { 0 } else if rest.starts_with("{1}") { 1 } else { tail = rest; break; };
                    let v = if j == 0 { attack } else { release };
                    let limits = halljoy_midi_limits_v1(j, attack, release, noise, legacy.into());
                    let value = format!("{:.1}%", v as f32 / 10.);
                    let width = widgets::measure(ui, &value).max(44.) + 4.;
                    let (_, rect) = ui.allocate_space(Vec2::new(width, 24.));
                    if let Some(next) = fields::caption_number(ui, &mut self.typing, rect, id.with(j),
                        &value, v as i32, limits.min as i32..=limits.max as i32, 1)
                    {
                        (attack, release) = move_threshold(j == 0, next as u32, attack, release, noise, legacy);
                    }
                    tail = &rest[3..];
                }
                if !tail.is_empty() { widgets::ink_label(ui, tail, widgets::MUTED); }
            });
            ui.add_space(8.);
            let filter_max = halljoy_midi_limits_v1(2, attack, release, noise, legacy.into()).max as i32;
            let track_area = widgets::row(ui, 49.);
            let track = Rect::from_min_max(
                pos(track_area.left(), track_area.top() + 23.),
                track_area.max,
            );
            let scale = ui.ctx().pixels_per_point();
            let bounds = ui_scene::Rect::new(
                0,
                0,
                (track.width() * scale).round() as i32,
                (track.height() * scale).round() as i32,
            );
            let filter = ui.interact(track, id.with("noise"), Sense::click_and_drag());
            if let Some(at) = filter.interact_pointer_pos() {
                noise = halljoy_mapping::page_controls::halljoy_page_slider_value_v1(
                    &bounds,
                    0,
                    filter_max,
                    ((at.x - track.left()) * scale).round() as i32,
                ) as u32;
            }
            fields::paint_track(ui, &filter, bounds, 0, filter_max, noise as i32);
            let caption = Rect::from_min_size(track_area.min, Vec2::new(track_area.width(), 23.));
            let label = tr("Motion filter: {0}").replace("{0}", &format!("{:.1}%", noise as f32 / 10.));
            if let Some(n) = fields::caption_number(ui, &mut self.typing, caption, id.with("filter-number"),
                &label, noise as i32, 0..=filter_max, 1)
            {
                noise = n as u32;
            }
            if (attack, release, noise) != original {
                for (key, value) in [
                    ("AttackMilli", attack),
                    ("ReleaseMilli", release),
                    ("NoiseMilli", noise),
                ] {
                    doc.set("Midi", key, value)
                }
                changed = true;
            }
            ui.add_space(6.);
        });
        ui.add_space(12.);
        settings_card().show(ui,|ui|{
            ui.set_min_width(ui.available_width());
            let mut pressure=number(&doc,"DepthPressure",1)!=0;
            if ui.halljoy_check(&mut pressure,tr("Send polyphonic aftertouch")).changed(){
                doc.set("Midi","DepthPressure",u8::from(pressure));changed=true;
            }
            ui.add_space(4.);
            widgets::ink_label(ui,tr("Key depth sends aftertouch for each held note. Only sounds that use polyphonic aftertouch will respond."),widgets::MUTED);
            if !cfg!(target_os = "android") {
                ui.add_space(8.);
                let mut enabled = doc.get("Midi", "BlockBoundKeys") == Some("1");
                if ui.halljoy_check(&mut enabled, tr("Block Bound Keys")).changed() {
                    doc.set("Midi", "BlockBoundKeys", u8::from(enabled));
                    changed = true;
                }
                self.block_exception(ui, 1, enabled);
            }
        });
        ui.add_space(16.);
        if changed && ui.is_enabled() {
            if ui.input(|i| i.pointer.primary_down()) {
                self.midi_draft = Some(doc);
            } else {
                let result = self.save(doc);
                self.result(result)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nearby_points_prefer_distance_then_current_selection() {
        let nearest = |x, selected| nearest_point(egui::pos2(x, 0.), selected,
            [0., 4., 8.].into_iter().map(|x| egui::pos2(x, 0.)));
        assert_eq!(nearest(1., 2), Some(0));
        assert_eq!(nearest(2., 1), Some(1));
        assert_eq!(nearest(2., 0), Some(0));
        assert_eq!(nearest(21., 0), None);
    }

    #[test]
    fn both_travel_handles_are_reachable_at_one_pixel() {
        let bar = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(100., 28.));
        for dpi in [1., 1.25, 1.5, 2.] {
            assert!(start_handle(bar, egui::pos2(20., -4.), 201, 200, dpi));
            assert!(!start_handle(bar, egui::pos2(20., 32.), 201, 200, dpi));
            assert!(start_handle(bar, egui::pos2(49., 32.), 500, 200, dpi));
            assert!(!start_handle(bar, egui::pos2(21., -4.), 500, 200, dpi));
        }
    }

    #[test]
    fn travel_markers_cannot_cross_the_filter_gap() {
        assert_eq!(move_threshold(true, 0, 200, 50, 2, false), (53, 50));
        assert_eq!(move_threshold(false, 1000, 200, 50, 2, false), (200, 197));
        assert_eq!(move_threshold(true, 0, 200, 50, 2, true), (100, 50));
        assert_eq!(move_threshold(false, 1000, 1, 0, 0, false), (1, 0));
    }
    #[test]
    fn shared_midi_glyphs_keep_the_note_and_pedal_colors_at_each_scale() {
        use halljoy_mapping::remap_icons::GamepadIcon;
        // The guest intentionally has no system font. This also verifies
        // the embedded face used on a minimal Linux installation.
        let font = gamepad_icon_font().expect("embedded icon typeface");
        for (binding, text, base) in [
            (1, "C-1", [178, 150, 240]),
            (62, "C#4", [178, 150, 240]),
            (2048, "G9", [178, 150, 240]),
            (2049, "Shift", [158, 194, 240]),
            (2050, "Ctrl", [158, 194, 240]),
            (2066, "CC64", [158, 194, 240]),
        ] {
            let item = Binding::from_code(binding).unwrap();
            assert_eq!(item.label(), text);
            let icon = GamepadIcon::from_action(item.action()).unwrap();
            for side in [24, 43, 64, 86] {
                for (active, pad) in [(false, 0.135), (true, 0.075)] {
                    let image = icon.rasterize(side, side, 0, active, pad, Some(&font)).unwrap();
                    assert_eq!(image.pixel(0, 0).unwrap().alpha(), 0);
                    let expected = base.map(|c| if active { c + 15 } else { c });
                    assert!(image.pixels().iter().any(|c| c.alpha() == 255
                        && [c.red(), c.green(), c.blue()] == expected));
                    if side >= 43 {
                        assert!(image.pixels().iter().any(|c| c.alpha() == 255 && c.red() < 65));
                    }
                }
            }
        }
        assert!(GamepadIcon::from_action(MIDI_BASE + 2066).is_none());
    }

    #[test]
    fn negative_octave_and_highest_range() {
        let mut d = ProfileDocument::default();
        for (oct, base) in [(-2, 0), (-1, 0), (0, 12), (4, 60), (9, 120), (10, 120)] {
            d.set("Midi", "Octave", oct);
            let palette = actions(&d);
            assert_eq!(palette.binding(0).unwrap().code() - 1, base);
            assert_eq!(palette.count(), ((128 - base) as usize).min(25) + 3);
        }
    }
    #[test]
    fn piano_covers_all_notes_and_moves_controls() {
        let mut d = ProfileDocument::default();
        d.set("Midi", "Channel", 2);
        d.set("Midi", "K123", 61);
        d.set("Midi", "DepthPressure", 0);
        d.set("Window", "Language", "ru");
        assert!(d.drop_binding(0, 1, 0, 4, false, false).unwrap());
        let mut expected = d.clone();
        preset(&mut d, true);
        assert_eq!(number(&d, "K123", 1), 0);
        assert_eq!(number(&d, "DepthPressure", 1), 0);
        let mut actual = d.clone();
        actual.remove_section("Midi");
        expected.remove_section("Midi");
        assert_eq!(actual.serialize(), expected.serialize());
        let mut notes = std::collections::BTreeSet::new();
        for hid in 4..=39 {
            for prefix in ["K", "ShiftK", "CtrlK"] {
                let c = number(&d, &format!("{prefix}{hid}"), 0);
                if (257..=384).contains(&c) {
                    notes.insert(c - 257);
                }
            }
        }
        assert_eq!(notes, (21..=108).collect());
        assert!(apply_drop(&mut d, 44, 4, 2053, false, false));
        assert_eq!(number(&d, "ControlK4", 0), 2053);
        assert_eq!(number(&d, "K44", 0), 328);
        preset(&mut d, false);
        assert_eq!(number(&d, "K29", 0), 317);
        assert_eq!(number(&d, "ControlK4", 0), 0);
    }
}

#[test]
fn midi_palette_labels_cover_all_channels_and_octaves() {
    for channel in 0..16 {
        let label = palette_option("Channel", channel);
        assert!(label.contains(&(channel + 1).to_string()));
        assert_ne!(label, (channel + 1).to_string());
    }
    for octave in -1..=9 {
        assert!(palette_option("Octave", octave).contains(&format!("C{octave}")));
    }
}

#[test]
fn midi_curve_attack_reports_off_scale_without_inventing_a_speed() {
    assert_eq!(attack_display(&Meter::default(), 70000, 70000), (String::new(), None));
    for quality in [1, 2] {
        let meter = Meter { quality, speed: 10125, velocity: 56, ..Default::default() };
        let (text, marker) = attack_display(&meter, 70000, 10125);
        assert!(text.contains("10.125") && text.contains("56"));
        assert_eq!(marker, Some(10125));
        let (text, marker) = attack_display(&meter, 70000, 10124);
        assert!(text.ends_with(tr(" · Off scale")));
        assert_eq!(marker, None);
    }
    for quality in [3, 4] {
        let meter = Meter { quality, speed: 17, velocity: 112, ..Default::default() };
        let expected = tester_text("Velocity {0}", &[&112]);
        assert_eq!(attack_display(&meter, 48000, 70000), (expected.clone(), Some(48000)));
        assert_eq!(attack_display(&meter, 48000, 47000), (expected, None));
    }
}

#[test]
fn midi_curve_zoom_keeps_every_segment_inside_the_plot() {
    assert_eq!(speed_text(0), "0");
    assert_eq!(speed_text(1_000_000_000), "1000000");
    assert_eq!(speed_text(2_340), "2.34");
    assert_eq!(speed_text(1), "0.001");
    assert_eq!(clipped_end([10, 20], [100, 300], 15), Some((1., 0.2)));
    assert_eq!(clipped_end([10, 20], [100, 300], 10), None);
    assert_eq!(clipped_end([0, 0], [100, 300], 0), None);
    let extreme = clipped_end([0, 1_000_000_000], [0, 1000], 1).unwrap();
    assert_eq!(extreme.0, 1.);
    assert!(extreme.1 > 0. && extreme.1 < 0.000001);
}
