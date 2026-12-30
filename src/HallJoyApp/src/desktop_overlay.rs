use super::overlay_transport::{Config, DataPage, Scene, Server};
use super::*;
use halljoy_mapping::page_controls::slider_row::Kind as RowKind;

const EFFECTS: [&str; 7] = [
    "Smooth response",
    "Glass keys",
    "Bloom",
    "Edge sweep",
    "Micro-scale",
    "Label contrast",
    "Rim lighting",
];
const FONTS: [&str; 13] = [
    "Segoe UI",
    "Bahnschrift Cond.",
    "Arial Black",
    "Impact",
    "Trebuchet",
    "Cascadia Mono",
    "Franklin Gothic",
    "Tahoma",
    "Comic Sans",
    "Yu Gothic",
    "Yu Mincho",
    "MS Gothic",
    "Papyrus/Gabriola",
];

pub(super) struct OverlayPanel {
    pub(super) picker: layout_picker::Picker,
    pending: bool,
    port_draft: Option<String>,
    config: Config,
    server: Option<Server>,
    revision: u64,
    published: Option<(usize, u64)>,
}

impl OverlayPanel {
    pub fn new(doc: &ProfileDocument) -> Self {
        Self {
            picker: Default::default(),
            pending: false,
            port_draft: None,
            config: Config::from_document(doc),
            server: None,
            revision: 0,
            published: None,
        }
    }

    pub(super) fn running(&self) -> bool {
        self.server.as_ref().is_some_and(|s| !s.exited())
    }

    pub(super) fn layout_name(&self) -> &str {
        &self.config.layout
    }

    pub(super) fn follow_main(&mut self) {
        self.config.layout.clear();
        self.invalidate();
    }

    pub fn invalidate(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
}

impl App {
    fn overlay_layout(&self, config: &Config) -> usize {
        self.catalog.index(&config.layout).unwrap_or(self.layout)
    }

    fn overlay_scene(&self, config: &Config, index: usize) -> io::Result<Scene> {
        let layout = self.assigned.as_ref().filter(|_| config.layout.is_empty() && index == self.layout)
            .unwrap_or(&self.catalog.items[index]);
        let page = config.data_page.then(|| {
            let text = |key| locale::plain(tr(key)).into_owned();
            let mut note = Vec::new();
            if config.layout.is_empty() {
                note.push(text("Same as main layout"));
                if automatic_layout(&self.document) { note.push(text("Automatic layout")); }
            }
            let name = if layout.label.is_empty() { &layout.name } else { &layout.label };
            DataPage {
                title: if matches!(layout.brand.as_str(), "" | "Other") || name.starts_with(&layout.brand) { name.clone() }
                    else { format!("{} {name}", layout.brand) },
                note: note.join(" · "),
                depths: [text("Raw press depth"), text("After curves")],
                clear: text("Clear"),
                chatter: text("Key chatter: the key was pressed again right after its release."),
                reset: text("Default view"),
                turn: text("Turn the keyboard"),
                how: text("How to use"),
                help: [
                    text("Drag the background to turn the keyboard. The right mouse button turns it from any place."),
                    text("The wheel moves the view closer or further away."),
                    text("A key that moves without a touch shows its travel here. Calibrate the keyboard or set a deeper actuation point in its own software."),
                ],
            }
        });
        Ok(Scene::new(config.visual, &config.visible(layout), &self.document)?.with_data_page(page))
    }

    pub(super) fn restore_overlay(&mut self) -> io::Result<()> {
        if self.overlay.config.auto_start {
            let config = &self.overlay.config;
            let index = self.overlay_layout(config);
            let scene = self.overlay_scene(config, index)?;
            self.overlay.server = Some(Server::start(
                config.port,
                scene,
                self.engine.overlay_source()?,
            )?);
            self.overlay.published = Some((index, self.overlay.revision));
        }
        Ok(())
    }

    pub(super) fn update_overlay(&mut self) {
        let Some(server) = self.overlay.server.as_ref() else {
            return;
        };
        if server.exited() {
            if let Some(server) = self.overlay.server.take() {
                let result = server.stop();
                self.overlay.published = None;
                self.result(result.and_then(|_| Err(io::Error::other("Input Overlay stopped."))));
            }
            return;
        }
        let config = &self.overlay.config;
        let index = self.overlay_layout(config);
        if self.overlay.published != Some((index, self.overlay.revision)) {
            let result = self
                .overlay_scene(config, index)
                .and_then(|scene| server.replace_scene(scene));
            match result {
                Ok(()) => self.overlay.published = Some((index, self.overlay.revision)),
                Err(error) => {
                    // The client must not keep receiving another layout's key
                    // positions after a failed scene switch. Do not retry per frame.
                    self.overlay.published = None;
                    if let Some(server) = self.overlay.server.take() {
                        let _ = server.stop();
                    }
                    self.result(Err(error));
                }
            }
        }
    }

    pub(super) fn set_overlay_layout(&mut self, name: &str) -> io::Result<()> {
        let mut config = self.overlay.config.clone();
        config.layout = name.to_owned();
        self.save_overlay_config(config)
    }

    pub(super) fn flush_overlay(&mut self) {
        if std::mem::take(&mut self.overlay.pending) {
            let result = self.save_overlay_config(self.overlay.config.clone());
            self.result(result);
        }
    }

    fn save_overlay_config(&mut self, config: Config) -> io::Result<()> {
        self.overlay.pending = false;
        self.edit_preferences(|global| config.write(global))?;
        self.overlay.config = config;
        self.overlay.invalidate();
        Ok(())
    }

    #[cfg(not(target_os = "android"))]
    pub(super) fn tray_overlay(&mut self) -> io::Result<()> {
        self.toggle_overlay(self.overlay.config.clone())
    }

    fn toggle_overlay(&mut self, mut config: Config) -> io::Result<()> {
        if let Some(server) = self.overlay.server.take() {
            config.auto_start = false;
            self.overlay.published = None;
            let stopped = server.stop();
            let saved = self.save_overlay_config(config);
            return stopped.and(saved);
        }
        if let Some(input) = &self.overlay.port_draft {
            config.port = port_value(input)?;
        }
        config.auto_start = true;
        let index = self.overlay_layout(&config);
        let scene = self.overlay_scene(&config, index)?;
        let server = Server::start(config.port, scene, self.engine.overlay_source()?)?;
        self.save_overlay_config(config)?;
        self.overlay.server = Some(server);
        self.overlay.port_draft = None;
        self.overlay.published = Some((index, self.overlay.revision));
        Ok(())
    }

    pub(super) fn overlay_panel(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 0.;
        let mut config = self.overlay.config.clone();
        let running = self.overlay.server.is_some();
        let visible_port = self.overlay.port_draft.as_deref()
            .and_then(|draft| port_value(draft).ok()).filter(|_| !running).unwrap_or(config.port);
        let toggle = overlay_header(ui, running, visible_port);
        let width = ui.available_width();
        section(ui, "Layout", 6.);
        let active = if config.layout.is_empty() {
            None
        } else {
            self.catalog.index(&config.layout)
        };
        if let Some(name) =
            self.overlay
                .picker
                .show(ui, &mut self.typing, &self.catalog, active, true)
        {
            config.layout = name;
        }
        ui.add_space(10.);
        shown_keys(ui, &mut config.shown);
        ui.add_space(10.);
        let editor = tr("Layout editor");
        let (_, area) = ui.allocate_space(Vec2::new(
            width.min(132_f32.max(measure(ui, editor) + 22.)),
            26.,
        ));
        if widgets::button(ui, area, "overlay-editor", editor, true) {
            self.edit = Some(LayoutEdit::new(self.overlay_layout(&config), &self.catalog, true));
        }
        ui.add_space(14.);
        data_page(ui, &mut config.data_page, running, visible_port);
        overlay_options(ui, &mut self.typing, &mut config, running, &mut self.overlay.port_draft);
        section(ui, "Visual effects", 6.);
        let before = self.overlay.config.visual;
        let apply = |kind: Control, old: u32, target: &mut u32| {
            *target = kind.edit(old, *target as i32).unwrap_or(old);
        };
        for (index, label) in EFFECTS.iter().enumerate() {
            let mask = 1u32 << index;
            let mut enabled = config.visual.flags & mask != 0;
            self.value_slider(
                ui,
                label,
                &mut config.visual.strengths[index],
                0..=100,
                "%",
                0,
                RowKind::Effect,
                Some(&mut enabled),
            );
            apply(Control::Strength, before.strengths[index], &mut config.visual.strengths[index]);
            if enabled != (config.visual.flags & mask != 0)
                && let Some(flags) = Control::Effect.edit(config.visual.flags, mask as i32)
            {
                config.visual.flags = flags;
            }
        }
        ui.add_space(14.);
        section(ui, "Label style", 6.);
        let font = FONTS[config.visual.font as usize];
        let (_, face) = ui.allocate_space(Vec2::new(
            width.min(180_f32.max(measure(ui, font) + 34.)),
            26.,
        ));
        choice(ui, face, Control::Font, "overlay-font", &mut config.visual.font, &FONTS);
        ui.add_space(8.);
        self.value_slider(
            ui,
            "Size",
            &mut config.visual.label_size,
            8..=32,
            " px",
            0,
            RowKind::OverlayStyle,
            None,
        );
        self.value_slider(
            ui,
            "Shadow",
            &mut config.visual.shadow,
            0..=100,
            "%",
            0,
            RowKind::OverlayStyle,
            None,
        );
        ui.add_space(2.);
        section(ui, "Label color", 6.);
        overlay_color(
            ui,
            &mut self.typing,
            "label",
            &mut config.visual.label_color,
        );
        self.value_slider(
            ui,
            "Overlay refresh interval",
            &mut config.visual.refresh_ms,
            1..=100,
            " ms",
            0,
            RowKind::OverlayInterval,
            None,
        );
        ui.add_space(8.);
        apply(Control::Size, before.label_size, &mut config.visual.label_size);
        apply(Control::Shadow, before.shadow, &mut config.visual.shadow);
        apply(Control::Interval, before.refresh_ms, &mut config.visual.refresh_ms);
        section(ui, "Indicator color", 6.);
        overlay_color(ui, &mut self.typing, "accent", &mut config.visual.accent);
        ui.add_space(16.);
        if !ui.is_enabled() {
            return;
        }
        let result = if toggle {
            self.toggle_overlay(config)
        } else if config != self.overlay.config {
            if ui.input(|i| i.pointer.primary_down()) {
                self.overlay.config = config;
                self.overlay.invalidate();
                self.overlay.pending = true;
                return;
            }
            self.save_overlay_config(config)
        } else {
            return;
        };
        self.result(result);
    }
}
/// The optional page with the pressed keys and their travel.
fn data_page(ui: &mut egui::Ui, enabled: &mut bool, running: bool, port: u16) {
    ui.halljoy_check(enabled, tr("Show pressed keys and percent at /data"));
    ui.add_space(4.);
    widgets::ink_label(ui, tr("For testing. The page shows every key you press, passwords too. Do not show it on a stream."), MUTED);
    if *enabled {
        ui.add_space(8.);
        let url = format!("http://127.0.0.1:{port}/data");
        ui.add_enabled_ui(running, |ui| {
            if ui.halljoy_button(tr("Open key data")).on_hover_text(&url).clicked() {
                links::open(ui.ctx(), &url, &tr("Input Overlay could not complete the action.\n\n{0}").replace("{0}", &url));
            }
        });
    }
    ui.add_space(14.);
}

// USB HID keyboard usages of the offered key sets.
const WASD: &[u16] = &[0x1A, 0x04, 0x16, 0x07];
const ARROWS: &[u16] = &[0x52, 0x50, 0x51, 0x4F];

fn shown_keys(ui: &mut egui::Ui, shown: &mut Vec<u16>) {
    let sets: [(&str, &[u16]); 3] = [("All", &[]), ("WASD", WASD), ("Arrow keys", ARROWS)];
    let current = sets.iter().find(|(_, keys)| *keys == shown.as_slice()).map_or("Custom", |s| s.0);
    let widest = sets.iter().map(|s| measure(ui, tr(s.0))).fold(measure(ui, tr("Custom")), f32::max);
    let title = row(ui, 20.);
    caption(ui, title, tr("Shown keys"));
    ui.add_space(6.);
    let (_, area) = ui.allocate_space(Vec2::new(ui.available_width().min(180_f32.max(widest + 34.)), 26.));
    let face = combo_face(ui, area, "overlay-shown-keys", tr(current));
    combo_popup(&face, area.width(), |ui, h| {
        for (name, keys) in sets {
            if combo_item(ui, h, current == name, tr(name)).clicked() {
                *shown = keys.to_vec();
                ui.close();
            }
        }
    });
}
fn section(ui: &mut egui::Ui, key: &str, gap: f32) {
    let rect = row(ui, 20.);
    caption(ui, rect, tr(key));
    ui.add_space(gap);
}
fn overlay_header(ui: &mut egui::Ui, running: bool, port: u16) -> bool {
    section(ui, "Input overlay", 14.);
    let status = row(ui, 24.);
    let ink = if running {
        Color32::from_rgb(105, 199, 146)
    } else {
        MUTED
    };
    ui.painter()
        .circle_filled(pos(status.left() + 3.5, status.center().y), 3.5, ink);
    let mut label = status;
    label.min.x += 17.;
    paint_caption(
        ui.painter(),
        label,
        tr(if running {
            "Server running"
        } else {
            "Server stopped"
        }),
        14.,
        ink,
        LEFT_CAPTION,
    );
    ui.add_space(10.);
    let width = ui.available_width();
    let scale = ui.ctx().pixels_per_point();
    let pixels = |w: f32| (w * scale).ceil() as i32;
    let url = format!("http://127.0.0.1:{port}/");
    let actions = halljoy_overlay_actions(
        (96. * scale).round() as u32,
        (width * scale).floor() as i32,
        pixels(measure(ui, tr("Start server")).max(measure(ui, tr("Stop server")))),
        pixels(measure(ui, tr("Open overlay"))),
        pixels(measure(ui, &url)),
        pixels(["Click to copy", "Copied", "Copy failed"]
            .iter().map(|s| measure(ui, tr(s))).fold(0., f32::max)),
    );
    let outer = row(ui, actions.address.bottom as f32 / scale);
    let at = |b| combo_pixels(outer, scale, b);
    let toggle = widgets::button(
        ui,
        at(actions.toggle),
        "overlay-toggle",
        tr(if running {
            "Stop server"
        } else {
            "Start server"
        }),
        true,
    );
    if widgets::button(
        ui,
        at(actions.open),
        "overlay-open",
        tr("Open overlay"),
        running,
    ) {
        links::open(ui.ctx(), &url, &tr("Input Overlay could not complete the action.\n\n{0}").replace("{0}", &url));
    }
    let address = at(actions.address);
    let id = ui.id().with(("overlay-url", port));
    let response = ui
        .interact(address, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let now = ui.input(|i| i.time);
    if response.clicked() {
        let copied = links::copy(ui.ctx(), &url);
        ui.data_mut(|d| d.insert_temp(id, (now + 2.0, copied)));
        ui.ctx().request_repaint_after(Duration::from_millis(2010));
    }
    let copied = ui.data(|d| d.get_temp::<(f64, bool)>(id))
        .filter(|(until, _)| now < *until).map(|(_, ok)| ok);
    let action = tr(match copied {
        None => "Click to copy",
        Some(true) => "Copied",
        Some(false) => "Copy failed",
    });
    let hot = response.hovered();
    ui.painter().rect(
        address,
        4.,
        PANEL,
        Stroke::new(
            1. / ui.ctx().pixels_per_point(),
            if hot { ACCENT } else { BORDER },
        ),
        egui::StrokeKind::Inside,
    );
    let mut text = address.shrink2(Vec2::new(12., 0.));
    let mut copy = text;
    if actions.multiline != 0 {
        text.max.y -= 26.;
        copy.min.y += 26.;
    } else {
        copy.min.x = (copy.right() - measure(ui, action) - 1.).max(text.left());
        text.max.x = copy.left() - 10.;
    }
    caption(ui, text, &url);
    paint_caption(ui.painter(), copy, action, 14.,
        if copied == Some(false) { Color32::LIGHT_RED } else { ACCENT }, LEFT_CAPTION);
    ui.add_space(10.);
    let hint = tr("In OBS, add a Browser Source and paste this URL.");
    let start = ui.cursor().min.y;
    widgets::ink_label(ui, hint, MUTED);
    ui.add_space((start + 40. - ui.cursor().min.y).max(0.) + 14.);
    toggle
}
fn overlay_options(
    ui: &mut egui::Ui,
    typing: &mut Vec<egui::Id>,
    config: &mut Config,
    running: bool,
    port_draft: &mut Option<String>,
) {
    let w = ui.available_width();
    let fill = ["Top to bottom", "Bottom to top"];
    let source = ["After curves", "Raw press depth"];
    let scale = ui.ctx().pixels_per_point();
    let pixels = |w: f32| (w * scale).ceil() as i32;
    let measure_all = |label: &str, items: [&str; 2]| {
        items.iter().map(|s| pixels(measure(ui, tr(s))) + (34. * scale).round() as i32)
            .fold(pixels(measure(ui, tr(label))), i32::max)
    };
    let fields = halljoy_overlay_fields(
        (96. * scale).round() as u32,
        (w * scale).floor() as i32,
        pixels(measure(ui, tr("Port"))),
        measure_all("Fill direction", fill),
        measure_all("Depth display", source),
    );
    let r = row(ui, fields.height as f32 / scale);
    for (i, key) in ["Port", "Fill direction", "Depth display"]
        .iter()
        .enumerate()
    {
        caption(ui, combo_pixels(r, scale, fields.labels[i]), tr(key));
        let rect = combo_pixels(r, scale, fields.controls[i]);
        match i {
            0 => {
                let id = ui.id().with("overlay-port");
                let mut input = port_draft.clone().unwrap_or_else(|| config.port.to_string());
                let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect));
                if running {
                    child.disable();
                } else if ui.is_enabled() {
                    typing.push(id);
                }
                let response = fields::overlay_input(&mut child, id, rect, &mut input, Field::Port);
                let (escape, enter) = ui.input(|i| {
                    (
                        i.key_pressed(egui::Key::Escape),
                        i.key_pressed(egui::Key::Enter),
                    )
                });
                if running || !ui.is_enabled() {
                    continue;
                }
                if response.changed() && let Ok(port) = port_value(&input) {
                    config.port = port;
                }
                if escape && (response.has_focus() || response.lost_focus()) {
                    *port_draft = None;
                    ui.memory_mut(|m| m.surrender_focus(id));
                } else if response.lost_focus() || (enter && response.has_focus()) {
                    match port_value(&input) {
                        Ok(port) => {
                            config.port = port;
                            *port_draft = None;
                            ui.memory_mut(|m| m.surrender_focus(id));
                        }
                        Err(_) => {
                            // A click can move focus on press and activate Start
                            // on release. Keep this draft through both frames.
                            *port_draft = Some(input);
                            if enter {
                                response.request_focus();
                            }
                        }
                    }
                    ui.ctx().request_repaint();
                } else if response.has_focus() {
                    *port_draft = Some(input);
                }
            }
            1 => choice(ui, rect, Control::Direction, "overlay-fill", &mut config.visual.top_down, &fill),
            _ => choice(
                ui,
                rect,
                Control::Depth,
                "overlay-depth",
                &mut config.visual.raw_depth,
                &source,
            ),
        }
    }
    ui.add_space(14.);
}
use halljoy_mapping::overlay_palette::{
    editor::{
        Control, Field, Hsv, halljoy_overlay_actions, halljoy_overlay_color_row, halljoy_overlay_drag,
        halljoy_overlay_fields, halljoy_overlay_regions,
    },
    halljoy_overlay_palette_draw_v1,
};
use widgets::{MUTED, caption, measure, row};

#[derive(Clone, Default)]
struct ColorEdit {
    hsv: Option<Hsv>,
    hue_drag: Option<bool>,
    draft: Option<String>,
}
fn hex_value(input: &str) -> Option<u32> {
    Field::Hex.value(input.trim())
}

fn port_value(input: &str) -> io::Result<u16> {
    Field::Port.value(input.trim()).map(|n| n as u16)
        .ok_or_else(|| invalid(tr("Enter a port from 1 to 65535 before starting.")))
}

#[test]
fn overlay_port_never_falls_back_to_an_old_port() {
    for s in ["", "+5", "0", "99999", "65536", "123456", "0x12"] {
        assert!(port_value(s).is_err());
    }
    assert_eq!(port_value(" 65535 ").unwrap(), 65535);
}

fn palette_image(
    ui: &egui::Ui,
    id: egui::Id,
    b: halljoy_mapping::ui_scene::Rect,
    dest: Rect,
    bucket: i32,
) {
    if !dest.is_positive() || !ui.is_rect_visible(dest) {
        return;
    }
    let (w, h) = (b.width() as usize, b.height() as usize);
    if w==0||h==0||w.saturating_mul(h)>16777216 {
        return;
    }
    type Entry = ([usize; 2], i32, images::Image);
    let cached = ui.data(|d| d.get_temp::<Entry>(id));
    let texture = if let Some((_, _, texture)) =
        cached.filter(|(size, hue, _)| *size == [w, h] && *hue == bucket)
    {
        texture
    } else {
        let mut buffer = vec![0u32; w * h];
        // The FFI fills exactly width * height pixels without retaining the slice.
        if unsafe {
            halljoy_overlay_palette_draw_v1(
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                w as u32,
                h as u32,
                bucket,
            )
        } == 0
        {
            return;
        }
        let pixels = buffer.iter().map(|value| paint_rgb(*value)).collect();
        let image = egui::ColorImage::new([w, h], pixels);
        let tex = images::Image::load(ui.ctx(),
            "HallJoy overlay palette",
            image,
            egui::TextureOptions::NEAREST,
        );
        ui.data_mut(|d| d.insert_temp(id, ([w, h], bucket, tex.clone())));
        tex
    };
    let p = ui.painter();
    texture.view().paint(p,dest,Color32::WHITE);
    p.rect_stroke(
        dest,
        0.,
        Stroke::new(1. / ui.ctx().pixels_per_point(), BORDER),
        egui::StrokeKind::Middle,
    );
}
fn paint_rgb(rgb: u32) -> Color32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

fn overlay_color(ui: &mut egui::Ui, typing: &mut Vec<egui::Id>, key: &str, rgb: &mut u32) {
    let id = ui.id().with(("overlay-color", key));
    let mut state = ui
        .data_mut(|d| d.remove_temp::<ColorEdit>(id))
        .unwrap_or_default();
    let scale = ui.ctx().pixels_per_point();
    let px = 1. / scale;
    let layout = halljoy_overlay_color_row(
        (96. * scale).round() as u32,
        0,
        0,
        (ui.available_width() * scale).floor() as i32,
    );
    let area = row(
        ui,
        (layout.next as f32 * px - ui.spacing().item_spacing.y).max(0.),
    );
    let at = |b| combo_pixels(area, scale, b);
    let bounds = halljoy_overlay_regions(&layout.palette);
    let face = at(layout.palette);
    let mut hsv = state
        .hsv
        .filter(|c| c.rgb() == *rgb)
        .unwrap_or_else(|| Hsv::from_rgb(*rgb));
    let action = ui
        .interact(face, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::Crosshair);
    let (origin, at_pointer, down, released) = ui.input(|i| {
        (
            i.pointer.press_origin(),
            i.pointer.interact_pos(),
            i.pointer.primary_down(),
            i.pointer.primary_released(),
        )
    });
    let local = |v: Vec2| [(v.x * scale).floor() as i32, (v.y * scale).floor() as i32];
    if ui.is_enabled()
        && (action.is_pointer_button_down_on()
            || action.clicked()
            || action.drag_stopped_by(egui::PointerButton::Primary))
        && (down || released)
        && let Some(point) = at_pointer
    {
        let hue = *state
            .hue_drag
            .get_or_insert_with(|| local(origin.unwrap_or(point) - area.min)[0] >= bounds.hue.left);
        let [x, y] = local(point - area.min);
        *rgb = halljoy_overlay_drag(&bounds, &mut hsv, x, y, u32::from(hue));
        state.draft = None;
    }
    if !down {
        state.hue_drag = None;
    }
    let field = id.with("hex");
    let mut text = state
        .draft
        .take()
        .unwrap_or_else(|| format!("#{:06X}", *rgb));
    if ui.is_enabled() {
        typing.push(field);
    }
    let input = fields::overlay_input(ui, field, at(layout.hex), &mut text, Field::Hex);
    let (cancel, commit) = ui.input(|i| {
        (
            i.key_pressed(egui::Key::Escape),
            i.key_pressed(egui::Key::Enter),
        )
    });
    if ui.is_enabled()
        && (input.changed() || (!cancel && (input.lost_focus() || (commit && input.has_focus()))))
        && let Some(value) = hex_value(&text)
        && value != *rgb
    {
        *rgb = value;
        hsv = Hsv::from_rgb(value);
    }
    if ui.is_enabled() && commit && !cancel && (input.has_focus() || input.lost_focus()) && hex_value(&text).is_none() {
        state.draft = Some(text);
        input.request_focus();
    } else if input.has_focus() {
        if cancel || commit {
            ui.memory_mut(|m| m.surrender_focus(field));
            ui.ctx().request_repaint();
        } else {
            state.draft = Some(text);
        }
    }
    state.hsv = Some(hsv);
    ui.data_mut(|d| d.insert_temp(id, state));
    if !ui.is_rect_visible(area) {
        return;
    }
    caption(ui, at(layout.label), tr("HEX"));
    let painter = ui.painter();
    let preview = at(layout.preview).shrink(2. * px);
    painter.add(themes::original(egui::Shape::rect_filled(preview, 2., paint_rgb(*rgb))));
    painter.rect_stroke(preview, 2., Stroke::new(px, BORDER), egui::StrokeKind::Inside);
    palette_image(
        ui,
        id.with("sv"),
        bounds.sv,
        at(bounds.sv),
        hsv.hue.round() as i32,
    );
    palette_image(ui, id.with("hue"), bounds.hue, at(bounds.hue), -1);
    let [[x, y], [_, h]] = hsv.markers(bounds);
    let marker = area.min + Vec2::new(x as f32, y as f32) * px;
    let hue_y = area.top() + h as f32 * px;
    let bar = at(bounds.hue);
    for (color, weight, length, stroke) in
        [(Color32::BLACK, 3., 2., 3.), (Color32::WHITE, 1.6, 1., 2.)]
    {
        painter.circle_stroke(marker, 5. * px, Stroke::new(weight * px, color));
        painter.line_segment(
            [
                pos(bar.left() - length * px, hue_y),
                pos(bar.right() + length * px, hue_y),
            ],
            Stroke::new(stroke * px, color),
        );
    }
}

fn choice(ui: &mut egui::Ui, area: Rect, control: Control, id: &str, value: &mut u32, labels: &[&str]) {
    let selected = if matches!(control, Control::Direction) { 1 - *value } else { *value };
    let response = combo_face(ui, area, id, tr(labels[selected as usize]));
    combo_popup(&response, area.width(), |ui, h| {
        for (n, title) in labels.iter().enumerate() {
            if combo_item(ui, h, n as u32 == selected, tr(title)).clicked() {
                if let Some(new_value) = control.edit(*value, n as i32) {
                    *value = new_value;
                }
                ui.close();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput};
    #[test]
    fn invalid_port_survives_focus_loss_until_the_user_corrects_it() {
        let ctx = egui::Context::default();
        let mut config = Config::from_document(&ProfileDocument::default());
        let original = config.port;
        let mut draft = Some("65536".to_owned());
        let draw = |draft: &mut Option<String>, config: &mut Config, focus: bool| {
            let _ = ctx.run(RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let id = ui.id().with("overlay-port");
                    ui.memory_mut(|m| if focus { m.request_focus(id) } else { m.surrender_focus(id) });
                    overlay_options(ui, &mut Vec::new(), config, false, draft);
                });
            });
        };
        draw(&mut draft, &mut config, true);
        draw(&mut draft, &mut config, false);
        draw(&mut draft, &mut config, false);
        assert_eq!(draft.as_deref(), Some("65536"));
        assert_eq!(config.port, original);
        draft = Some("12345".to_owned());
        draw(&mut draft, &mut config, true);
        draw(&mut draft, &mut config, false);
        assert_eq!(config.port, 12345);
        assert!(draft.is_none());
    }
    #[test]
    fn palette_hit_test_locks_drag_axis_and_caches_textures() {
        let ctx = egui::Context::default();
        let mut color = 0xffffff;
        let frame = |rgb: &mut u32, events: Vec<Event>| {
            let mut anchor = egui::Id::NULL;
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700., 340.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        anchor = ui.id().with(("overlay-color", "label"));
                        overlay_color(ui, &mut vec![], "label", rgb);
                    });
                },
            );
            (anchor, out.textures_delta.set.len())
        };
        let (id, uploads) = frame(&mut color, vec![]);
        assert!(uploads >= 2);
        assert_eq!(frame(&mut color, vec![]).1, 0);
        let palette = ctx.read_response(id).unwrap().rect;
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let green = pos(palette.right() - 6., palette.top() + 32.);
        frame(
            &mut color,
            vec![Event::PointerMoved(green), press(green, true)],
        );
        assert_eq!(color, 0x00ff00);
        let blue = pos(palette.left() + 3., palette.top() + 63.);
        frame(&mut color, vec![Event::PointerMoved(blue)]);
        frame(&mut color, vec![press(blue, false)]);
        assert_eq!(color, 0x0000ff);
        let black = pos(palette.center().x, palette.bottom() - 2.);
        frame(
            &mut color,
            vec![Event::PointerMoved(black), press(black, true)],
        );
        frame(&mut color, vec![press(black, false)]);
        assert_eq!(color, 0);
        assert_eq!(hex_value(" #00ddA1 "), Some(0xdda1));
        for bad in ["-11111", "00zz00", "ff334455", "#ccc", ""] {
            assert_eq!(hex_value(bad), None);
        }
    }
}
