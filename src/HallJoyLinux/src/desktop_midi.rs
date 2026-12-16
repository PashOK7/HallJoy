//! Linux front end for the shared MIDI engine, palette geometry and INI keys.
use super::*;
use halljoy_mapping::{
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
fn note_base(doc: &ProfileDocument) -> u16 {
    ((octave(doc) + 1) * 12) as u16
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
    match code {
        2049 => "Shift".into(),
        2050 => "Ctrl".into(),
        2051.. => "CC64".into(),
        0 => String::new(),
        _ => {
            let note = (code - 1) % 128;
            format!(
                "{}{}",
                [
                    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"
                ][usize::from(note % 12)],
                (note / 12) as i32 - 1
            )
        }
    }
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
    let status = if paused {
        tr("MIDI output paused")
    } else {
        match state {
            1 => tr("MIDI output connected"),
            2 => tr("Monitor only (no output)"),
            _ => "…",
        }
    };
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
    // Snapshot input has no independent hardware history/loss counter.
    line(7, &tester_text("Input history: {0} samples, {1} loss resets, {2} invalid",
        &[&meter.samples, &"—", &"—"]));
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

pub(super) fn badge(p: &egui::Painter, r: Rect, code: u16) {
    let box_rect = r.shrink(r.width() * 0.10);
    p.rect(
        box_rect,
        box_rect.width() * 0.24,
        Color32::from_rgb(180, 151, 240),
        Stroke::new(1., Color32::from_rgb(116, 94, 164)),
        egui::StrokeKind::Inside,
    );
    paint_caption(
        p,
        box_rect,
        &name(code),
        (r.width() * if code > 2048 { 0.27 } else { 0.33 }).min(13.),
        Color32::from_gray(25),
        CENTER_CAPTION,
    );
}

fn choice(ui: &mut egui::Ui, rect: Rect, key: &str, doc: &mut ProfileDocument, first: i32) -> bool {
    let (min, max, selected) = if key == "Octave" {
        (-1, 9, octave(doc))
    } else {
        (0, 15, number(doc, key, 0).min(15) as i32)
    };
    let response = combo_face(ui, rect, key, &(selected + first).to_string());
    let mut changed = false;
    combo_popup(&response, 90., |ui, h| {
        egui::ScrollArea::vertical()
            .max_height(240.)
            .show(ui, |ui| {
                for n in min..=max {
                    if combo_item(ui, h, n == selected, &(n + first).to_string()).clicked() {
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

use halljoy_mapping::midi_desktop::CurveEditor;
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
            (Item::MidiFooter, "Drag MIDI actions onto the keyboard."),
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
            egui::Modal::new(egui::Id::new("replace-midi-preset")).show(ui.ctx(), |ui| {
                ui.set_max_width(360.);
                widgets::label(ui, if virtual_piano {tr("Replace the MIDI note bindings with Virtual Piano on the selected channel?\nShift plays black keys. Ctrl reaches the lowest and highest notes. Ctrl+J plays C8.")}else{tr("Replace this MIDI device's note bindings with the QWERTY piano preset?\nThe selected channel and range will be used. Gamepad bindings are kept.")});
                ui.horizontal(|ui| {
                    if ui.halljoy_button(tr("Save")).clicked() {
                        preset(&mut doc, virtual_piano);
                        changed = true;
                        self.midi_confirm = None;
                    }
                    if ui.halljoy_button(tr("Cancel")).clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        self.midi_confirm = None;
                    }
                });
            });
        }
        if widgets::button(
            ui,
            rect(Item::MidiSettings),
            "midi-settings",
            tr("MIDI settings"),
            true,
        ) {
            self.tab = Tab::Midi;
        }
        let status = if self.live.paused {
            "MIDI output paused"
        } else {
            match self.live.midi.1 {
                1 => "MIDI output connected",
                2 => "Monitor only (no output)",
                _ => "…",
            }
        };
        widgets::caption(ui, rect(Item::MidiStatus), tr(status));
        widgets::caption(ui, rect(Item::MidiPort), "HallJoy (ALSA)");
        if widgets::button(
            ui,
            rect(Item::MidiRefresh),
            "midi-refresh",
            tr("Refresh ports"),
            true,
        ) {
            let result = self.engine.set_midi(self.midi.clone(), true);
            self.result(result);
        }
        changed |= choice(ui, rect(Item::MidiChannel), "Channel", &mut doc, 1);
        changed |= choice(ui, rect(Item::MidiOctave), "Octave", &mut doc, 0);
        let channel = number(&doc, "Channel", 0).min(15) as u16;
        let base = note_base(&doc);
        for i in 0..28 {
            let code = match i {
                25 => 2049,
                26 => 2050,
                27 => 2051 + channel,
                _ if base + i < 128 => 1 + channel * 128 + base + i,
                _ => continue,
            };
            let r = place(layout.rect(Item::MidiIcon, i.into()));
            if !ui.is_rect_visible(r) {
                continue;
            }
            let action = MIDI_BASE + usize::from(code - 1);
            if let Some(area) = self.palette_area(0, action, r) {
                badge(&p, area, code);
            }
            let hit = ui
                .interact(r, ui.id().with(("midi-note", i)), Sense::drag())
                .on_hover_cursor(CursorIcon::Grab);
            if hit.drag_started_by(egui::PointerButton::Primary) {
                self.drag = Some(Drag::new(0, action, 0, r, ui.ctx().pixels_per_point()));
                ui.ctx().request_repaint();
            }
        }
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
        let speed = tr("{0} travels/s, velocity {1}")
            .replace("{0}", &format!("{:.3}", meter.speed as f32 / 1000.))
            .replace("{1}", &meter.velocity.to_string());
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
        let axis = axis_ticks as f32 / 1000.;
        ui.add_space(9.);
        let violet = Color32::from_rgb(180, 151, 240);
        settings_card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let label = tr("Velocity / Speed (key travels/s)");
            let separate = widgets::measure(ui, label) + widgets::measure(ui, &speed) + 10.
                > ui.available_width();
            let row = widgets::row(ui, if separate { 44. } else { 22. });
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
            ui.add_space(26.);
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
                    format!("{:.3}", axis * f)
                        .trim_end_matches('0')
                        .trim_end_matches('.'),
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
            let point = |i: usize| at(xs[i] as f32 / (1000. * axis), ys[i] as f32 / 1000.);
            let plot = p.with_clip_rect(graph.intersect(ui.clip_rect()));
            for i in 1..5 {
                let (a, b) = (point(i - 1), point(i));
                plot.add(egui::Shape::convex_polygon(
                    vec![a, b, pos(b.x, graph.bottom()), pos(a.x, graph.bottom())],
                    Color32::from_rgba_unmultiplied(180, 151, 240, 26),
                    Stroke::NONE,
                ));
                plot.line_segment([a, b], Stroke::new(2., violet));
            }
            if meter.velocity > 0 {
                let live = at(
                    (meter.speed as f32 / (1000. * axis)).min(1.),
                    meter.velocity as f32 / 127.,
                );
                p.line_segment([pos(live.x, graph.bottom()), live], Stroke::new(1., ACCENT));
                p.circle_filled(live, 4., ACCENT);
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
                let hit = ui
                    .interact(
                        Rect::from_center_size(at, Vec2::splat(18.)),
                        ui.id().with(("velocity", i)),
                        Sense::click_and_drag(),
                    )
                    .on_hover_cursor(CursorIcon::Move);
                if hit.clicked() || hit.dragged() {
                    self.midi_point = i;
                }
                if hit.drag_started() {
                    let id = ui.id().with(("velocity-origin", i));
                    let origin = ui.input(|input| input.pointer.press_origin()).unwrap_or(at);
                    ui.data_mut(|d| d.insert_temp(id, (xs[i], ys[i], origin)));
                }
                if hit.dragged() || hit.drag_stopped() {
                    drag = hit.interact_pointer_pos()
                }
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
                if let Some(value) = fields::numeric_input(
                    ui,
                    &mut self.typing,
                    field,
                    ui.id()
                        .with(("velocity-field", index, if index == 2 { 0 } else { i })),
                    current as i32,
                    min as i32..=max as i32,
                    digits,
                    None,
                ) {
                    let value = value as u32;
                    if value != current {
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
                            }
                        }
                    }
                }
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
            if offscreen {
                ui.horizontal_wrapped(|ui| {
                    widgets::ink_label(ui, tr("Points off-screen"), widgets::MUTED);
                    if ui.halljoy_button(tr("Show full curve")).clicked() {
                        axis_ticks = xs[4];
                        changed = true;
                    }
                });
            } else {
                widgets::ink_label(
                    ui,
                    tr("Silent before Start, capped at End velocity"),
                    widgets::MUTED,
                );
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
                .interact(bar.expand(6.), id, Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::ResizeHorizontal);
            if let Some(cursor) = hit.interact_pointer_pos() {
                let to_tick = |x: f32| {
                    ((x - bar.left()) / bar.width() * 1000.)
                        .round()
                        .clamp(0., 1000.) as u32
                };
                let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(cursor);
                let start = ui.data_mut(|d| {
                    *d.get_temp_mut_or_insert_with(id, || to_tick(origin.x) * 2 >= attack + release)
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
            for (v, color) in [(release, ACCENT), (attack, violet)] {
                let x = bar.left() + bar.width() * v as f32 / 1000.;
                p.line_segment(
                    [pos(x, bar.top()), pos(x, bar.bottom())],
                    Stroke::new(2., color),
                );
                p.circle_filled(pos(x, bar.center().y), 5., color);
            }
            ui.add_space(12.);
            let text = tr("Start {0}, stop {1}, deepest bound key {2}")
                .replace("{0}", &format!("{:.1}%", attack as f32 / 10.))
                .replace("{1}", &format!("{:.1}%", release as f32 / 10.))
                .replace("{2}", &format!("{:.1}%", depth * 100.));
            let line = widgets::row(ui, 22.);
            paint_caption(ui.painter(), line, &text, 14., widgets::MUTED, LEFT_CAPTION);
            let exact = ui
                .interact(line, id.with("exact"), Sense::click())
                .on_hover_cursor(CursorIcon::Text);
            egui::Popup::menu(&exact).width(206.).show(|ui| {
                let start = halljoy_midi_limits_v1(0, attack, release, noise, legacy.into());
                let stop = halljoy_midi_limits_v1(1, attack, release, noise, legacy.into());
                for (j, (label, v, lo, hi)) in [
                    (tr("Start"), attack, start.min, start.max),
                    (tr("End"), release, stop.min, stop.max),
                ]
                .into_iter()
                .enumerate()
                {
                    let r = widgets::row(ui, 28.);
                    widgets::caption(ui, r, label);
                    let f = Rect::from_min_size(r.max - Vec2::new(96., 28.), Vec2::new(96., 28.));
                    if let Some(value) = fields::edit_number(
                        ui,
                        &mut self.typing,
                        f,
                        id.with(j),
                        v as i32,
                        lo as i32..=hi as i32,
                        1,
                        "%",
                    ) {
                        (attack, release) =
                            move_threshold(j == 0, value as u32, attack, release, noise, legacy);
                        ui.close();
                    }
                }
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
            if let Some(at) = ui
                .interact(track, id.with("noise"), Sense::click_and_drag())
                .interact_pointer_pos()
            {
                noise = halljoy_mapping::page_controls::halljoy_page_slider_value_v1(
                    &bounds,
                    0,
                    filter_max,
                    ((at.x - track.left()) * scale).round() as i32,
                ) as u32;
            }
            fields::paint_track(
                ui,
                track,
                id.with("track"),
                bounds,
                0,
                filter_max,
                noise as i32,
            );
            let caption = Rect::from_min_size(track_area.min, Vec2::new(track_area.width(), 23.));
            widgets::caption(
                ui,
                caption,
                &tr("Motion filter: {0}").replace("{0}", &format!("{:.1}%", noise as f32 / 10.)),
            );
            let exact = ui
                .interact(caption, id.with("filter-edit"), Sense::click())
                .on_hover_cursor(CursorIcon::Text);
            egui::Popup::menu(&exact).width(98.).show(|ui| {
                let r = widgets::row(ui, 28.);
                if let Some(n) = fields::edit_number(
                    ui,
                    &mut self.typing,
                    r,
                    id.with("filter-number"),
                    noise as i32,
                    0..=filter_max,
                    1,
                    "%",
                ) {
                    noise = n as u32;
                    ui.close();
                }
            });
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
            ui.add_space(8.);
            let mut enabled = doc.get("Midi", "BlockBoundKeys") == Some("1");
            if ui.halljoy_check(&mut enabled, tr("Block Bound Keys")).changed() {
                doc.set("Midi", "BlockBoundKeys", u8::from(enabled));
                changed = true;
            }
            self.block_exception(ui, 1, enabled);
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
    fn travel_markers_cannot_cross_the_filter_gap() {
        assert_eq!(move_threshold(true, 0, 200, 50, 2, false), (53, 50));
        assert_eq!(move_threshold(false, 1000, 200, 50, 2, false), (200, 197));
        assert_eq!(move_threshold(true, 0, 200, 50, 2, true), (100, 50));
        assert_eq!(move_threshold(false, 1000, 1, 0, 0, false), (1, 0));
    }
    #[test]
    fn negative_octave_and_highest_range() {
        let mut d = ProfileDocument::default();
        for (oct, base) in [(-2, 0), (-1, 0), (0, 12), (4, 60), (9, 120), (10, 120)] {
            d.set("Midi", "Octave", oct);
            assert_eq!(note_base(&d), base)
        }
    }
    #[test]
    fn piano_covers_all_notes_and_moves_controls() {
        let mut d = ProfileDocument::default();
        d.set("Midi", "Channel", 2);
        preset(&mut d, true);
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
