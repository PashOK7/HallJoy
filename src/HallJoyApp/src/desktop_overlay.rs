use super::overlay_transport::{Config, Scene, Server};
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LayoutSource<'a> {
    Custom(&'a str),
    Main,
    Game(&'a str),
    Keyboard,
}

#[derive(Debug, PartialEq, Eq)]
enum LayoutEditAction {
    Rename(String, String),
    Delete(String),
}

impl<'a> LayoutSource<'a> {
    fn choices(catalog: &'a Catalog) -> impl Iterator<Item = Self> {
        let mut custom: Vec<_> = catalog.items.iter().filter(|l| layout_catalog::custom(l))
            .map(|l| l.name.as_str()).collect();
        custom.sort_by(|a, b| layout_picker::natural(a, b));
        std::iter::once(Self::Main)
            .chain(crate::layouts::GAME_LAYOUTS.into_iter().map(Self::Game))
            .chain(custom.into_iter().map(Self::Custom))
            .chain(std::iter::once(Self::Keyboard))
    }

    fn from_name(catalog: &'a Catalog, name: &str) -> Self {
        if name.is_empty() {
            return Self::Main;
        }
        if let Some(i) = catalog.index(name) && layout_catalog::custom(&catalog.items[i]) {
            return Self::Custom(&catalog.items[i].name);
        }
        crate::layouts::GAME_LAYOUTS.into_iter()
            .find(|id| id.eq_ignore_ascii_case(name))
            .map_or(Self::Keyboard, Self::Game)
    }

    fn caption(self) -> &'a str {
        match self {
            Self::Main => tr("Same as main layout"),
            Self::Game("WASD Only") => tr("WASD only"),
            Self::Game("Arrows Only") => tr("Arrow keys only"),
            Self::Game(keys) | Self::Custom(keys) => keys,
            Self::Keyboard => tr("Use another keyboard"),
        }
    }
}

pub(super) struct OverlayPanel {
    choosing_keyboard: bool,
    layout_menu: layout_picker::Menu,
    keyboard_reveal: settings_ui::PresentedReveal,
    outgoing_model: Option<String>,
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
            choosing_keyboard: false,
            layout_menu: Default::default(),
            keyboard_reveal: Default::default(),
            outgoing_model: None,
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
        self.choosing_keyboard = false;
        self.config.layout.clear();
        self.invalidate();
    }

    pub(super) fn renamed(&mut self, name: &str) {
        self.config.layout = name.to_owned();
        self.choosing_keyboard = false;
    }

    fn choose(&mut self, catalog: &Catalog, layout: &mut String, choice: LayoutSource<'_>) {
        // Browsing another keyboard is a draft. Keep streaming the current
        // layout until a concrete model is chosen.
        self.choosing_keyboard = choice == LayoutSource::Keyboard;
        if self.choosing_keyboard { return; }
        if LayoutSource::from_name(catalog, layout) == LayoutSource::Keyboard {
            self.outgoing_model = Some(std::mem::take(layout));
        }
        layout.clear();
        if let LayoutSource::Game(name) | LayoutSource::Custom(name) = choice {
            layout.push_str(name);
        }
    }

    fn layout_controls(
        &mut self, ui: &mut egui::Ui, typing: &mut Vec<egui::Id>, catalog: &Catalog,
        main: &Layout, layout: &mut String,
    ) -> Option<LayoutEditAction> {
        let mut edit = None;
        let saved = LayoutSource::from_name(catalog, layout);
        let mut selected = if self.choosing_keyboard { LayoutSource::Keyboard } else { saved };
        let width = 270_f32.max(measure(ui, selected.caption()) + 38.)
            .max(measure(ui, tr("Use another keyboard")) + 38.).min(410.);
        let (_, area) = ui.allocate_space(Vec2::new(width.min(ui.available_width()), 26.));
        let face = combo_face(ui, area, "overlay-layout", selected.caption());
        let mut visible = false;
        combo_popup(&face, width.max(320.), |ui, h| {
            visible = true;
            if face.clicked() { self.layout_menu = Default::default(); }
            let mut hovered = None;
            let height = layout_picker::preview::list_height(ui, ui.available_height().min(h * 10.));
            egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                for item in LayoutSource::choices(catalog) {
                    if let LayoutSource::Custom(name) = item {
                        use layout_picker::{Action, Menu};
                        if matches!(&self.layout_menu, Menu::Renaming { target, .. } if target == name) {
                            if let Some(new) = self.layout_menu.rename(ui, h, typing, catalog) {
                                edit = Some(LayoutEditAction::Rename(name.to_owned(), new));
                                ui.close();
                                break;
                            }
                            continue;
                        }
                        let action = self.layout_menu.item(ui, h, item == selected, name, name,
                            true, true, || hovered = catalog.index(name).map(|i| &catalog.items[i]));
                        match action {
                            Some(Action::Select(_)) => {
                                self.choose(catalog, layout, item);
                                selected = item;
                            }
                            Some(Action::Delete(old)) => edit = Some(LayoutEditAction::Delete(old)),
                            _ => continue,
                        }
                        ui.close();
                        break;
                    }
                    if let LayoutSource::Game(name) = item && catalog.index(name).is_none() {
                        continue; // Removed in the layout editor for this session.
                    }
                    let row = combo_item(ui, h, item == selected, item.caption());
                    #[cfg(test)]
                    ui.data_mut(|d| d.insert_temp(egui::Id::new(("overlay-option", item.caption())), row.rect));
                    if row.hovered() && !row.clicked() {
                        hovered = match item {
                            LayoutSource::Main => Some(main),
                            LayoutSource::Game(name) => catalog.index(name).map(|i| &catalog.items[i]),
                            LayoutSource::Custom(_) | LayoutSource::Keyboard => None,
                        };
                    }
                    if row.clicked() {
                        if selected != item {
                            self.choose(catalog, layout, item);
                            selected = item;
                        }
                        ui.close();
                    }
                }
            });
            if edit.is_none() { layout_picker::preview::show(ui, hovered); }
        });
        if !visible || edit.is_some() { self.layout_menu = Default::default(); }
        let keyboard = selected == LayoutSource::Keyboard;
        let open = section_progress(ui, &mut self.keyboard_reveal, keyboard);
        if keyboard || open == 0. {
            self.outgoing_model = None;
        }
        show_section(ui, "overlay-keyboard", open, keyboard, |ui| {
            ui.set_opacity(ui.opacity() * open);
            ui.add_space(10.);
            let active = if keyboard {
                if saved == LayoutSource::Keyboard { catalog.index(layout) } else { None }
            } else {
                self.outgoing_model.as_deref().and_then(|name| catalog.index(name))
            };
            if let Some(name) = self.picker.show(ui, typing, catalog, active, true) {
                *layout = name;
                self.choosing_keyboard = false;
            }
        });
        edit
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
        Scene::new(config.visual, layout, &self.document)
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
        self.overlay.choosing_keyboard = false;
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
        let main = self.assigned.as_ref().unwrap_or(&self.catalog.items[self.layout]);
        if let Some(edit) = self.overlay.layout_controls(ui, &mut self.typing, &self.catalog, main, &mut config.layout) {
            let result = match edit {
                LayoutEditAction::Rename(old, new) => self.rename_custom_layout(&old, &new),
                LayoutEditAction::Delete(old) => self.delete_layout(&old).map(|_| ()),
            };
            self.result(result);
            config.layout.clone_from(&self.overlay.config.layout);
        }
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
    painter.rect(
        at(layout.preview).shrink(2. * px),
        2.,
        paint_rgb(*rgb),
        Stroke::new(px, BORDER),
        egui::StrokeKind::Inside,
    );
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
    #[cfg(not(target_os = "android"))]
    #[test]
    fn overlay_legacy_q1_override_stays_with_keychron_and_a_named_copy_remains_custom() {
        let temp = isolated::Directory::new().unwrap();
        let mut app = temp.window().unwrap();
        let dir = app.store.root.join(halljoy_mapping::profile_files::LAYOUTS_DIR);
        let old = "Keychron Q1 HE ANSI - Imported";
        let combined = "Keychron Q1 HE + Q1 HE 8K ANSI";
        let path = dir.join(format!("{old}.ini"));
        let mut original = app.catalog.items[app.catalog.index(combined).unwrap()].clone();
        original.options.gap = 6;
        let mut doc = ProfileDocument::parse(&original.encode().unwrap()).unwrap();
        doc.remove("LayoutPreset", "Brand");
        let bytes = doc.serialize();
        store::write(&path, &bytes, false).unwrap();
        app.catalog = Catalog::load(&dir).unwrap();
        let index = app.catalog.index(old).unwrap();
        let legacy = &app.catalog.items[index];
        assert_ne!(Some(index), app.catalog.index(combined));
        assert_eq!(legacy.options.gap, 6);
        assert_eq!(legacy.brand, "Keychron");
        assert_eq!(legacy.label, "Keychron Q1 HE ANSI");
        assert_eq!(LayoutSource::from_name(&app.catalog, old), LayoutSource::Keyboard);
        assert!(!LayoutSource::choices(&app.catalog).any(|l| l == LayoutSource::Custom(old)));
        assert!(app.rename_custom_layout(old, "Moved").is_err());
        assert_eq!(Layout::file_bytes(&path).unwrap(), bytes);
        let copy = "My Q1 - Imported";
        app.insert_layout(&original, copy).unwrap();
        assert_eq!(LayoutSource::from_name(&app.catalog, copy), LayoutSource::Custom(copy));
        assert!(app.rename_custom_layout(copy, old).is_err());
        app.rename_custom_layout(copy, "My Q1").unwrap();
        app.delete_layout("My Q1").unwrap();
        assert_eq!(Layout::file_bytes(&path).unwrap(), bytes);
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn overlay_custom_rows_preview_rename_confirm_delete_and_scroll_in_place() {
        use egui::{Id, Key};
        use halljoy_mapping::combo_popup::icons::Icon;
        let temp = isolated::Directory::new().unwrap();
        let mut app = temp.window().unwrap();
        let source = app.catalog.items[app.catalog.index("WASD Only").unwrap()].clone();
        for n in 1..=15 { app.insert_layout(&source, &format!("WASD Only{n}")).unwrap(); }
        let catalog = &app.catalog;
        let name = "WASD Only1";
        let choices: Vec<_> = LayoutSource::choices(catalog).collect();
        assert_eq!(choices[7], LayoutSource::Custom(name));
        assert_eq!(choices.last(), Some(&LayoutSource::Keyboard));
        assert_eq!(choices[choices.len()-2], LayoutSource::Custom("WASD Only15"));
        assert_eq!(LayoutSource::from_name(catalog, name), LayoutSource::Custom(name));
        let ctx = egui::Context::default();
        let mut panel = OverlayPanel::new(&ProfileDocument::default());
        let mut layout = name.to_owned();
        let mut frame = |events| {
            let mut action = None;
            let _ = ctx.run(RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(356., 550.))),
                events, ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if let Some(a) = panel.layout_controls(ui, &mut vec![], catalog, &source, &mut layout) {
                        action = Some(a);
                    }
                });
            });
            assert_eq!(layout, name);
            assert!(!panel.choosing_keyboard);
            action
        };
        let row = |name| ctx.data(|d| d.get_temp::<Id>(Id::new(("test-layout-row", name)))).unwrap();
        let center = |id| ctx.read_response(id).unwrap().rect.center();
        let click = |frame: &mut dyn FnMut(Vec<Event>) -> Option<LayoutEditAction>, at| {
            frame(vec![Event::PointerMoved(at)]);
            let event = |pressed| Event::PointerButton {
                pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            };
            frame(vec![event(true)]);
            let result = frame(vec![event(false)]);
            frame(vec![]);
            frame(vec![]);
            result
        };
        let enter = || Event::Key {
            key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE,
        };
        frame(vec![]);
        let face = pos(48., 21.);
        click(&mut frame, face);
        let id = row(name);
        frame(vec![Event::PointerMoved(center(id))]);
        assert_eq!(ctx.data(|d| d.get_temp::<String>(Id::new("test-layout-preview"))).as_deref(), Some(name));
        click(&mut frame, center(id.with(Icon::Rename)));
        frame(vec![Event::Text("wasd only".into())]);
        assert_eq!(frame(vec![enter()]), None);
        frame(vec![Event::Text("100".into())]);
        assert_eq!(frame(vec![enter()]), Some(LayoutEditAction::Rename(name.into(), "wasd only100".into())));
        frame(vec![]);
        click(&mut frame, face);
        click(&mut frame, center(id.with(Icon::Delete)));
        assert_eq!(click(&mut frame, center(id.with("Delete"))), Some(LayoutEditAction::Delete(name.into())));
        click(&mut frame, face);
        let last = row("WASD Only15");
        let before = center(last);
        frame(vec![Event::PointerMoved(center(id)), Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line, delta: Vec2::new(0., -26.), modifiers: Modifiers::NONE,
        }]);
        for _ in 0..30 { frame(vec![]); }
        assert!(center(last).y < before.y - 100.);
    }

    #[test]
    fn overlay_picker_reveals_only_for_another_keyboard_and_retracts_for_arrows() {
        let catalog = Catalog { items: Catalog::stock().collect(), warnings: vec![] };
        for width in [340., 820.] {
            let ctx = egui::Context::default();
            let mut panel = OverlayPanel::new(&ProfileDocument::default());
            let mut layout = String::new();
            let mut frame = |events: Vec<Event>| {
                let mut top = Pos2::ZERO;
                let mut height = 0.;
                let _ = ctx.run(RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 580.))),
                    events, ..Default::default()
                }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        let origin = ui.cursor().top();
                        top = ui.cursor().min + Vec2::new(40., 13.);
                        panel.layout_controls(ui, &mut vec![], &catalog, &catalog.items[0], &mut layout);
                        height = ui.cursor().top() - origin;
                    });
                });
                (top, height, layout.clone())
            };
            let (top, closed, _) = frame(vec![]);
            let click = |frame: &mut dyn FnMut(Vec<Event>) -> (Pos2, f32, String), at| {
                frame(vec![Event::PointerMoved(at)]);
                for pressed in [true, false] {
                    frame(vec![Event::PointerButton {
                        pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
                    }]);
                }
                frame(vec![])
            };
            for choice in [LayoutSource::Keyboard, LayoutSource::Game("Arrows Only")] {
                click(&mut frame, top);
                let key = egui::Id::new(("overlay-option", choice.caption()));
                let at = ctx.data(|d| d.get_temp::<Rect>(key)).unwrap().center();
                let (_, start, name) = click(&mut frame, at);
                let (_, end, _) = (0..24).map(|_| frame(vec![])).last().unwrap();
                if choice == LayoutSource::Keyboard {
                    assert!(name.is_empty() && closed <= start && start < end);
                } else {
                    assert_eq!(name, "Arrows Only");
                    assert!(start > end);
                    assert_eq!(end, closed);
                }
            }
        }
    }

    #[test]
    fn quick_layouts_round_trip_and_browsing_does_not_replace_the_live_scene() {
        let mut doc = ProfileDocument::default();
        let mut panel = OverlayPanel::new(&doc);
        let catalog = Catalog { items: Catalog::stock().collect(), warnings: vec![] };
        let mut config = Config::from_document(&doc);
        let groups: &[&[u16]] = &[
            &[26, 4, 22, 7], &[82, 80, 81, 79], &[26, 4, 22, 7, 44],
            &[26, 225, 4, 22, 7, 224, 44], &[20, 26, 8, 21, 7, 9], &[7, 9, 13, 14],
        ];
        for (name, keys) in crate::layouts::GAME_LAYOUTS.into_iter().zip(groups) {
            panel.choose(&catalog, &mut config.layout, LayoutSource::Game(name));
            config.write(&mut doc);
            let restored = Config::from_document(&doc);
            assert_eq!(LayoutSource::from_name(&catalog, &restored.layout), LayoutSource::Game(name));
            let layout = &catalog.items[catalog.index(&restored.layout).unwrap()];
            assert_eq!(layout.keys.iter().map(|k| k.hid).collect::<Vec<_>>(), *keys);
            Scene::new(restored.visual, layout, &doc).unwrap();
            panel.choose(&catalog, &mut config.layout, LayoutSource::Keyboard);
            assert!(panel.choosing_keyboard);
            assert_eq!(config.layout, name);
        }
        assert_eq!(LayoutSource::from_name(&catalog, "wasd only"), LayoutSource::Game("WASD Only"));
        config.layout = "Generic 100% ANSI".into();
        assert_eq!(LayoutSource::from_name(&catalog, &config.layout), LayoutSource::Keyboard);
        panel.choose(&catalog, &mut config.layout, LayoutSource::Main);
        assert!(config.layout.is_empty() && !panel.choosing_keyboard);
        assert_eq!(LayoutSource::from_name(&catalog, &config.layout), LayoutSource::Main);
    }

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
