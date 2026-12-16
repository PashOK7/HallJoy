#[path = "desktop_viewport.rs"]
mod viewport;
#[path = "desktop_shell.rs"]
mod shell;
#[path = "desktop_placement.rs"]
mod placement;
#[path = "desktop_midi.rs"]
mod midi;
use halljoy_mapping::midi_desktop::Settings as MidiSettings;
#[path = "desktop_language.rs"]
mod locale;
use locale::tr;
#[path = "desktop_panels.rs"]
mod panels;
#[path = "desktop_fields.rs"]
mod fields;
#[path = "desktop_layout_picker.rs"]
mod layout_picker;
#[path = "desktop_widgets.rs"]
mod widgets;
#[path = "desktop_plot.rs"]
mod plot;
#[path = "desktop_profiles.rs"]
mod games;
#[path = "focus_x11.rs"]
mod focus_x11;
#[path = "desktop_overlay.rs"]
mod overlay_panel;
#[path = "overlay.rs"]
mod overlay_transport;
#[path = "desktop_presets.rs"]
mod presets;

use std::{collections::HashMap, io, path::PathBuf, time::Duration};

use crate::{
    autostart,
    layouts::{self, Catalog, Key, Layout},
    platform::{Engine, MouseSettings, Snapshot, Source},
    store::{self, Store, invalid},
};
use eframe::egui::{self, Color32, CursorIcon, Frame, Pos2, Rect, Sense, Stroke, Vec2};
use halljoy_mapping::gamepad_profile::{GAMEPAD_ACTIONS, GamepadProfile, ProfileDocument};
use halljoy_mapping::remap_drop::{self, DragPose};
use halljoy_mapping::{remap_scene, remap_edit::MIDI_BASE};
use halljoy_mapping::remap_index::{self, ActionIndex};
use halljoy_mapping::ui_text::{CaptionStyle, Typeface};

use halljoy_mapping::mouse_speed::MouseStickSettings;
use halljoy_mapping::settings_pages as settings_ui;

// One conversion for painting, clipping and pointer hit boxes.
struct SettingsPage {
    rect: Rect,
    pixels: f32,
    dpi: u32,
    width: i32,
}
impl SettingsPage {
    fn new(ui: &egui::Ui) -> Self {
        let pixels = ui.ctx().pixels_per_point();
        Self {
            rect: Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), 0.)),
            pixels,
            dpi: (pixels * 96.).round() as u32,
            width: (ui.available_width() * pixels).round() as i32,
        }
    }
    fn at(&self, r: halljoy_mapping::ui_scene::Rect) -> Rect {
        combo_pixels(self.rect, self.pixels, r)
    }
    fn child(&self, ui: &mut egui::Ui, id: &str, r: halljoy_mapping::ui_scene::Rect) -> egui::Ui {
        ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(self.at(r)))
    }
    fn measure(&self, ui: &egui::Ui, text: &str) -> i32 {
        (widgets::measure(ui, text) * self.pixels).ceil() as i32
    }
    fn wrapped(&self, ui: &egui::Ui, text: &str, width: i32) -> i32 {
        let galley = ui.painter().layout(
            text.into(),
            egui::FontId::proportional(14.),
            widgets::MUTED,
            width.max(1) as f32 / self.pixels,
        );
        (galley.size().y * self.pixels).ceil() as i32
    }
}
fn mouse_toggle(ui: &mut egui::Ui, control: i32, value: &mut bool, label: &str) {
    let mut display = *value;
    if ui.halljoy_toggle(&mut display, tr(label)).clicked() {
        *value = settings_ui::halljoy_mouse_action_v1(control, *value).value;
    }
}

fn mouse_range(id: i32) -> std::ops::RangeInclusive<u32> {
    let limits = settings_ui::halljoy_mouse_limits_v1(id);
    limits.min as u32..=limits.max as u32
}
fn mouse_section(ui: &mut egui::Ui, reveal: &mut settings_ui::Reveal, enabled: bool) -> f32 {
    let open = reveal.sample((ui.input(|i| i.time) * 1000.) as u64, enabled);
    if open != if enabled { 1. } else { 0. } {
        ui.ctx().request_repaint();
    }

    open
}
fn show_section(
    ui: &mut egui::Ui,
    index: usize,
    open: f32,
    enabled: bool,
    body: impl FnOnce(&mut egui::Ui),
) {
    if open <= 0. {
        return;
    }
    let page = SettingsPage::new(ui);
    let id = ui.id().with(("mouse-section", index));
    let full = ui.data(|d| d.get_temp::<i32>(id)).unwrap_or_default();
    let part = settings_ui::halljoy_section_v1(page.dpi, full, open);
    let start = page.rect.min;
    let width = page.rect.width();
    let bounds = Rect::from_min_size(
        start + Vec2::new(0., part.slide as f32 / page.pixels),
        Vec2::new(width, ui.available_height()),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(bounds));
    if open < 1. {
        child.shrink_clip_rect(Rect::from_min_size(
            start,
            Vec2::new(width, part.height as f32 / page.pixels),
        ));
    }
    if !enabled {
        child.disable();
    }
    child.add_space(6.);
    body(&mut child);
    let actual = (child.min_rect().height() * page.pixels).ceil() as i32;
    if actual != full {
        ui.data_mut(|d| d.insert_temp(id, actual));
    }
    let h = settings_ui::halljoy_section_v1(page.dpi, actual, open).height;
    ui.allocate_space(Vec2::new(width, h as f32 / page.pixels));
}

const fn color32([red, green, blue]: [u8; 3]) -> Color32 {
    Color32::from_rgb(red, green, blue)
}

const BACKGROUND: Color32 = color32(halljoy_mapping::ui_palette::PANEL);
const PANEL: Color32 = color32(halljoy_mapping::ui_palette::CONTROL);
const BORDER: Color32 = color32(halljoy_mapping::ui_palette::BORDER);
const ACCENT: Color32 = color32(halljoy_mapping::ui_palette::ACCENT);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Remap,
    Configuration,
    Mouse,
    Tester,
    Global,
    Overlay,
    Profiles,
    Midi,
}
impl Tab {
    const BASE: [(Self, &'static str); 7] = [
        (Self::Remap, "Remap"),
        (Self::Configuration, "Keyboard"),
        (Self::Mouse, "Mouse"),
        (Self::Tester, "Gamepad Tester"),
        (Self::Global, "Global settings"),
        (Self::Overlay, "Input Overlay"),
        (Self::Profiles, "Profiles"),
    ];
    const ALL: [(Self, &'static str); 8] = [
        Self::BASE[0], Self::BASE[1], Self::BASE[2], (Self::Midi, "MIDI settings"),
        Self::BASE[3], Self::BASE[4], Self::BASE[5], Self::BASE[6],
    ];
}

#[derive(Clone, Copy)]
struct Drag {
    pad: usize,
    action: usize,
    source: u16,
    pose: DragPose,
    origin: Rect,
    scale: remap_scene::SourceScale,
}

#[derive(Clone, Copy)]
struct Landing {
    drag: Drag,
    target: u16,
}

#[derive(Clone, Copy)]
enum RemovedGlyph {
    Gamepad { pad: usize, action: usize },
    Midi(u16),
}

#[derive(Clone, Copy)]
struct Removal {
    glyph: RemovedGlyph,
    center: Pos2,
    started: u32,
}

impl Drag {
    fn new(pad: usize, action: usize, source: u16, area: Rect, pixels: f32) -> Self {
        let pose = if source == 0 {
            drag_pose(area.center(), 0.0, pixels)
        } else {
            drag_pose(area.min, area.width(), pixels)
        };
        Self { pad, action, source, pose, origin: area, scale: Default::default() }
    }

    fn note(self) -> Option<u16> {
        self.action.checked_sub(MIDI_BASE).map(|address| address as u16 + 1)
    }

    fn advance(&mut self, target: DragPose, elapsed: f32, snap: bool) -> bool {
        self.pose = remap_drop::halljoy_remap_step_drag(&self.pose, &target, elapsed, snap);
        remap_drop::halljoy_remap_drag_landed(&self.pose, &target)
    }

    // Resolve only the hovered key. Predict the same assignment the profile will commit.
    fn destination(
        self,
        configs: &[halljoy_mapping::Configuration],
        masks: [u32; 4],
        midi: bool,
        target: u16,
        mods: egui::Modifiers,
    ) -> (remap_drop::BadgeSlot, Option<usize>) {
        use remap_drop::Operation;
        if self.note().is_some() {
            let slot = remap_drop::halljoy_remap_badge_slot(
                &masks, configs.len() as u32, 0, self.action as u32,
                0, Operation::Replace, false, true, true,
            );
            return (slot, None);
        }
        let existing = masks[self.pad];
        let old = existing.trailing_zeros();
        let operation = if self.source == 0 {
            if mods.shift || (mods.ctrl && self.action < 10) { Operation::Append } else { Operation::Replace }
        } else {
            remap_drop::halljoy_remap_key_drop(
                self.source, target, mods.ctrl, mods.shift, self.action >= 10,
                (8..10).contains(&self.action), existing != 0, old as usize == self.action,
            ).operation
        };
        let full = (self.source == 0 || mods.ctrl) && self.action < 10
            && !configs[self.pad].sides[self.action].contains(&0);
        let slot = remap_drop::halljoy_remap_badge_slot(
            &masks, configs.len() as u32, self.pad as u32, self.action as u32,
            old, operation, full, midi, false,
        );
        (slot, (operation == Operation::Swap).then_some(old as usize))
    }
}

// Use the Windows surface geometry in physical pixels, then keep motion in points.
fn drag_pose(anchor: Pos2, slot_size: f32, pixels: f32) -> DragPose {
    let px = |v: f32| (v * pixels).round() as i32;
    let size = px(46.0);
    let pose = remap_drop::halljoy_remap_drag_target(
        px(anchor.x), px(anchor.y), px(slot_size), size, size,
    );
    DragPose { x: pose.x / pixels, y: pose.y / pixels, size: pose.size / pixels, ..pose }
}

#[derive(Default)]
struct DropHover {
    start: u32,
    from: f32,
    target: bool,
}

impl DropHover {
    fn sample(&mut self, now: u32, highlighted: bool) -> f32 {
        if !self.target && !highlighted && self.from == 0.0 {
            return 0.0;
        }
        let opacity = remap_drop::halljoy_remap_hover_alpha(
            self.from,
            now.wrapping_sub(self.start),
            self.target,
        );
        if self.target != highlighted {
            self.start = now;
            self.from = opacity;
            self.target = highlighted;
        } else if !highlighted && opacity == 0.0 {
            self.from = 0.0;
        }
        opacity
    }
}

#[path = "desktop_editor.rs"]
mod layout_editor;
use layout_editor::LayoutEdit;

#[derive(Default)]
struct PreviewCache {
    extent: Option<(usize, halljoy_mapping::ui_scene::Rect)>,
    regions: Option<(halljoy_mapping::ui_scene::Rect, u32, u32)>,
    overrides: Vec<bool>,
    gears: Vec<(bool, u32)>,
    spin: remap_scene::GearSpin,
    spin_key: usize,
    #[cfg(test)]
    rebuilds: usize,
}

struct App {
    assigned: Option<Layout>,
    preview_cache: PreviewCache,
    store: Store,
    engine: Engine,
    support: crate::platform::diagnostics::Log,
    midi: Option<MidiSettings>,
    keep: [bool; 3],
    filter_focus: bool,
    filter_dirty: bool,
    retry_filter_at: Option<std::time::Instant>,
    hint_source: Option<(Pos2, usize)>,
    hint_target: Option<Pos2>,
    hint: Option<(u32, Pos2, Pos2, usize)>,
    key_motion: Vec<remap_scene::KeyMotion>,
    midi_point: usize,
    midi_draft: Option<ProfileDocument>,
    midi_confirm: Option<bool>,
    dismissed_banner: Option<String>,
    focus_block: bool,
    live: Snapshot,
    active: String,
    names: Vec<String>,
    document: ProfileDocument,
    checkpoint: ProfileDocument,
    edited: bool,
    configs: Vec<halljoy_mapping::Configuration>,
    action_indexes: Vec<ActionIndex>,
    catalog: Catalog,
    layout: usize,
    tab: Tab,
    tab_indicator: halljoy_mapping::tab_transition::Indicator,
    pages: viewport::Pages,
    language: usize,
    preview_glow: halljoy_mapping::preview_glow::GlowState,
    mouse: MouseSettings,
    mouse_stick: MouseStickSettings,
    mouse_stick_reveal: settings_ui::Reveal,
    mouse_visibility: halljoy_mapping::mouse_preview::Visibility,
    drop_hover: Vec<DropHover>,
    landings: [Option<Landing>; 2],
    removal: Option<Removal>,
    mouse_motion_visible: bool,
    mouse_curve: panels::CurveEditor,
    keyboard_curve: panels::CurveEditor,
    keyboard_history: halljoy_mapping::curve_history::EditorHistory,
    curve_presets: presets::CurvePresets,
    curve_action: Option<halljoy_mapping::configuration_bindings::Action>,
    pad_styles: [usize; 4],
    key_regions: Vec<halljoy_mapping::keyboard_window_layout::KeyHitRegion>,
    key: Option<u16>,
    drag: Option<Drag>,
    notice: Option<(bool, String)>,
    edit: Option<LayoutEdit>,
    layout_picker: layout_picker::Picker,
    layout_path: String,
    browser: games::Browser,
    automatic: games::Automatic,
    autostart: bool,
    shell: shell::Shell,
    placement: placement::Placement,
    overlay: overlay_panel::OverlayPanel,
    typing: Vec<egui::Id>,
}

pub fn run(source: Source, profile: Option<PathBuf>, bindings: Option<PathBuf>, startup: bool) -> io::Result<()> {
    let store = match Store::open() {
        Ok(store) => store,
        Err(error) if error.kind() == io::ErrorKind::WouldBlock
            && profile.is_none() && bindings.is_none()
            && (startup || crate::profiles::default_directory().is_some_and(|root| shell::activate_existing(&root))) => return Ok(()),
        Err(error) => return Err(error),
    };
    let listener = shell::listen(&store.root)?;
    let names = store.names()?;
    let mut active = store.initial()?;
    if profile.is_some() || bindings.is_some() {
        let doc = Store::import(
            profile.as_deref(),
            bindings.as_deref(),
            profile.is_some(),
            bindings.is_some(),
        )?;
        let mut imported = "Imported profile".to_owned();
        for index in 2.. {
            if !store
                .names()?
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&imported))
            {
                break;
            }
            imported = format!("Imported profile {index}");
        }
        active = store.create(&imported, &doc)?;
        store.select(&active)?;
    }
    let names = if names.contains(&active) {
        names
    } else {
        store.names()?
    };
    let mut app = open_app(store, source, active, names)?;
    let icon = eframe::icon_data::from_png_bytes(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/desktop_icon.png"
    )))
    .map_err(|error| invalid(error.to_string()))?;
    let options = eframe::NativeOptions {
        viewport: app.placement.viewport()
            .with_icon(icon.clone())
            .with_app_id("halljoy"),
        ..Default::default()
    };
    eframe::run_native(
        "HallJoy",
        options,
        Box::new(move |creation| {
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = BACKGROUND;
            visuals.extreme_bg_color = Color32::from_gray(19);
            visuals.window_fill = PANEL;
            visuals.widgets.inactive.bg_fill = PANEL;
            visuals.widgets.inactive.weak_bg_fill = PANEL;
            visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
            visuals.selection.bg_fill = Color32::from_rgb(32, 75, 120);
            creation.egui_ctx.set_visuals(visuals);
            let fonts_ctx = creation.egui_ctx.clone();
            let _ = std::thread::Builder::new().name("halljoy-fonts".into())
                .spawn(move || locale::install_fonts(&fonts_ctx));
            app.attach_shell(creation, listener, icon, startup)?;
            app.engine.set_mouse_repaint(creation.egui_ctx.clone())?;
            Ok(Box::new(app))
        }),
    )
    .map_err(|error| io::Error::other(error.to_string()))
}

fn open_app(store: Store, source: Source, active: String, names: Vec<String>) -> io::Result<App> {
    let mut global = store.read("Default")?;
    let language = locale::initial(&mut global, &store)?;
    let mut document = if active == "Default" { global.clone() } else { store.read(&active)? };
    if active != "Default" && (global.get("KeyboardLayout", "Automatic").is_some()
        || global.get("KeyboardLayout", "PresetName").is_some()) {
        document.use_layout_from(&global);
    }
    let catalog = Catalog::load(&store.root.join("layouts"))?;
    let engine = Engine::start(source, compiled(&document)?)?;
    engine.set_onboard(matches!(source, Source::K4Onboard) || global.get("Window", "K4OnboardMode") == Some("1"),
                        global.get("Main", "BlockKeysAllowAltTab") != Some("0"))?;
    let mouse = MouseSettings::read(&global);
    engine.set_mouse_settings(mouse)?;
    let midi = MidiSettings::from_profile(&document);
    if midi.is_some() { engine.set_midi(midi.clone(), false)?; }
    engine.set_automatic_layout(automatic_layout(&document))?;
    let live = engine.snapshot()?;
    let layout = layout_for(&catalog, &document, live.layout, live.depths.is_none());
    let configs = document.configurations().map_err(invalid)?;
    let (autostart, mut notice) = match autostart::enabled(store.config_directory()) {
        Ok(enabled) => (enabled, None),
        Err(error) => (
            false,
            Some((true, format!("Could not read startup settings: {error}"))),
        ),
    };
    if store.read_only() {
        notice = Some((true, tr("Profiles cannot be changed in this session.").into()));
    }
    let mut automatic = games::Automatic::load(&store);
    automatic.restore_pause(&global);
    let mut app = App {
        assigned: None,
        shell: shell::Shell::preferences(&global),
        placement: placement::Placement::read(&global),
        keep: [
            global.get("Main", "BlockKeysAllowAltTab") != Some("0"),
            global.get("Window", "MidiBlockKeysAllowAltTab")
                .or_else(|| global.get("Main", "BlockKeysAllowAltTab")) != Some("0"),
            global.get("Window", "MouseKeepLeftButton") != Some("0"),
        ],
        filter_focus: true,
        filter_dirty: true,
        retry_filter_at: None,
        preview_cache: Default::default(),
        support: crate::platform::diagnostics::Log::new(&store.root,
            global.get("Main","DiagnosticLogging")==Some("1"))?,
        automatic,
        checkpoint: document.clone(),
        edited: false,
        mouse_stick: MouseStickSettings::read(&document),
        mouse_stick_reveal: Default::default(),
        store,
        engine,
        midi,
        hint_source: None,
        hint_target: None,
        hint: None,
        key_motion: Vec::new(),
        midi_point: 0,
        midi_draft: None,
        midi_confirm: None,
        dismissed_banner: None,
        focus_block: false,
        live,
        active,
        names,
        document,
        action_indexes: configs.iter().map(ActionIndex::new).collect(),
        configs,
        catalog,
        layout,
        tab: Tab::Remap,
        tab_indicator: Default::default(),
        pages: Default::default(),
        language,
        preview_glow: Default::default(),
        mouse,
        mouse_visibility: halljoy_mapping::mouse_preview::Visibility::new(mouse.visible),
        drop_hover: Vec::new(),
        landings: [None; 2],
        removal: None,
        mouse_motion_visible: false,
        mouse_curve: Default::default(),
        keyboard_curve: Default::default(),
        keyboard_history: Default::default(),
        curve_presets: Default::default(),
        curve_action: None,
        pad_styles: [1, 2, 3, 4],
        key_regions: Vec::new(),
        key: None,
        drag: None,
        notice,
        edit: None,
        layout_picker: layout_picker::Picker::default(),
        layout_path: String::new(),
        browser: Default::default(),
        autostart,
        typing: Vec::new(),
        overlay: overlay_panel::OverlayPanel::new(&global),
    };
    app.refresh_assignments();
    if let Err(error) = app.restore_overlay() {
        app.result(Err(error));
    }
    Ok(app)
}

fn compiled(doc: &ProfileDocument) -> io::Result<GamepadProfile> {
    GamepadProfile::from_ini(&doc.bundle().map_err(invalid)?, None).map_err(invalid)
}

fn automatic_layout(doc: &ProfileDocument) -> bool {
    doc.get("KeyboardLayout", "Automatic") != Some("0")
}

fn layout_for(catalog: &Catalog, doc: &ProfileDocument, matched: Option<&str>, waiting: bool) -> usize {
    let index = |name: Option<&str>| name.and_then(|name| catalog.index(name)).map_or(-1, |n| n as i32);
    let automatic = automatic_layout(doc);
    let live = if automatic { index(matched) } else { -1 };
    if live >= 0 { return live as usize; }
    remap_scene::halljoy_layout_choice_v1(
        automatic, live,
        if waiting && automatic { index(doc.get("KeyboardLayout", "LastAutomaticPreset")) } else { -1 },
        index(doc.get("KeyboardLayout", "PresetName")),
        catalog.index(layouts::DEFAULT).expect("generic layout") as i32,
    ) as usize
}

impl App {
    fn order(&self) -> &'static [(Tab, &'static str)] {
        if self.midi.is_some() { &Tab::ALL } else { &Tab::BASE }
    }

    fn tab_index(&self) -> usize {
        self.order().iter().position(|&(tab, _)| tab == self.tab).unwrap_or(0)
    }

    fn icon_style(&self, pad: usize) -> usize {
        if pad_count(&self.document) > 1 {
            self.pad_styles[pad]
        } else {
            0
        }
    }

    fn result(&mut self, result: io::Result<()>) {
        self.notice = result.err().map(|error| (true, error.to_string()));
    }

    fn set_document(&mut self, doc: ProfileDocument, config: Vec<halljoy_mapping::Configuration>) {
        let layout = layout_for(&self.catalog, &doc, self.live.layout, self.live.depths.is_none());
        let change_layout = self.layout != layout || automatic_layout(&doc) != automatic_layout(&self.document);
        self.layout = layout;
        self.drag = None;
        self.hint = None;
        self.midi_draft = None;
        let next = MidiSettings::from_profile(&doc);
        if next != self.midi {
            if let Err(error) = self.engine.set_midi(next.clone(), false) {
                self.notice = Some((true, error.to_string()));
            }
            let changed_tabs = next.is_some() != self.midi.is_some();
            self.midi = next;
            if changed_tabs {
                if self.midi.is_none() && self.tab == Tab::Midi { self.tab = Tab::Remap; }
                self.pages.clear();
                self.tab_indicator.reset(self.tab_index());
            }
        }
        self.preview_cache.overrides.clear();
        self.mouse_stick = MouseStickSettings::read(&doc);
        self.document = doc;
        if change_layout {
            if let Err(error) = self.engine.set_automatic_layout(automatic_layout(&self.document)) {
                self.notice = Some((true, error.to_string()));
            }
            self.refresh_assignments();
        }
        for (index, pad) in self.action_indexes.iter_mut().zip(&config) {
            remap_index::halljoy_remap_index_v1(pad, index);
        }
        self.configs = config;
        self.filter_dirty = true;
        self.landings = [None; 2];
        self.removal = None;
        self.overlay.invalidate();
    }

    fn save(&mut self, mut doc: ProfileDocument) -> io::Result<()> {
        if automatic_layout(&doc)
            && let Some(index) = self.live.layout.and_then(|name| self.catalog.index(name))
        {
            doc.set("KeyboardLayout", "LastAutomaticPreset", &self.catalog.items[index].name);
        }
        if self.active == "Default" {
            doc.set("Main", "ActiveGlobalProfile", "Default");
        }
        let (bytes,profile,config) = doc.prepare_bundle().map_err(invalid)?;
        self.store.save_prepared(&self.active,&bytes)?;
        if let Err(error) = self.engine.replace_profile(profile, false) {
            self.store.save(&self.active, &self.document)?;
            return Err(error);
        }
        self.set_document(doc, config);
        self.edited = true;
        Ok(())
    }

    fn activate(&mut self, name: String) -> io::Result<()> {
        use halljoy_mapping::profile_storage::{switch_profile, SwitchStep};
        if name == self.active { return Ok(()); }
        let mut prepared = None;
        let mut data = None;
        let mut error = None;
        let ok = switch_profile(|step| {
            let result = (|| -> io::Result<()> {
                match step {
                    SwitchStep::Prepare => {
                        self.store.writable()?;
                        let mut doc = self.store.read(&name)?;
                        doc.use_layout_from(&self.document);
                        let (_,profile,config) = doc.prepare_bundle().map_err(invalid)?;
                        prepared = Some(profile);
                        data = Some((doc, config));
                        Ok(())
                    }
                    // Every desktop edit is synchronously persisted by save().
                    SwitchStep::SavePrevious => Ok(()),
                    SwitchStep::SaveSelection => self.store.select(&name),
                    SwitchStep::Apply => self.engine.replace_profile(
                        prepared.take().ok_or_else(|| invalid("Missing profile"))?, true),
                    SwitchStep::RestoreSelection => self.store.select(&self.active),
                }
            })();
            if let Err(e) = result { error = Some(e); false } else { true }
        });
        if !ok {return Err(error.unwrap_or_else(|| invalid("Profile switch failed")))}
        let (doc,config) = data.ok_or_else(|| invalid("Missing profile"))?;
        self.midi_confirm = None;
        self.active = name;
        self.checkpoint = doc.clone();
        self.edited = false;
        self.profile_notification();
        self.browser = Default::default();
        self.pages.clear();
        self.mouse_curve = Default::default();
        self.mouse_stick_reveal = Default::default();
        self.keyboard_curve = Default::default();
        self.keyboard_history = Default::default();
        self.curve_presets = Default::default();
        self.curve_action = None;
        self.key = None;
        self.drag = None;
        self.edit = None;
        self.set_document(doc, config);
        Ok(())
    }

    fn refresh_assignments(&mut self) {
        self.assigned = self.live.assignments.as_ref()
            .filter(|_| automatic_layout(&self.document)
                && self.live.layout.and_then(|name| self.catalog.index(name)) == Some(self.layout))
            .map(|keys| self.catalog.items[self.layout].assigned(keys, tr("Unassigned")));
        self.preview_cache = Default::default();
        self.key_motion.clear();
        self.drop_hover.clear();
        self.key = None;
        self.drag = None;
        self.hint = None;
        self.landings = [None; 2];
        self.removal = None;
        self.overlay.invalidate();
    }

    fn save_layout(&mut self, doc: ProfileDocument) -> io::Result<()> {
        let mut global = self.store.read("Default")?;
        global.use_layout_from(&doc);
        self.store.save("Default", &global)?;
        self.document.use_layout_from(&doc);
        let next = layout_for(&self.catalog, &self.document, self.live.layout, self.live.depths.is_none());
        if self.layout != next { self.key_motion.clear(); }
        self.layout = next;
        self.engine.set_automatic_layout(automatic_layout(&self.document))?;
        self.refresh_assignments();
        Ok(())
    }

    fn layout_choice(&mut self, name: &str) -> io::Result<()> {
        let mut doc = self.document.clone();
        doc.set("KeyboardLayout", "PresetName", name);
        doc.set("KeyboardLayout", "Automatic", 0);
        self.save_layout(doc)?;
        self.key = None;
        self.edit = None;
        Ok(())
    }

    fn remove_binding(&mut self, hid: u16, clear_pad: bool, removal: Removal) -> io::Result<()> {
        let mut doc = self.document.clone();
        let changed = match removal.glyph {
            RemovedGlyph::Midi(code) => midi::apply_drop(&mut doc, hid, 0, code, false, false),
            RemovedGlyph::Gamepad { pad, action } => {
                if clear_pad {
                    doc.unbind(pad, hid)
                } else {
                    // A move off the keyboard removes just this action.
                    doc.drop_binding(pad, action, hid, 0, false, false)
                }.map_err(invalid)?
            }
        };
        if changed {
            self.save(doc)?;
            self.removal = Some(removal);
        }
        Ok(())
    }

    fn paint_removal(&mut self, ctx: &egui::Context) {
        let Some(removal) = self.removal else { return };
        let now = ctx.input(|i| (i.time * 1000.0) as u64 as u32);
        let pixels = ctx.pixels_per_point();
        let size = (37.0 * pixels).round().clamp(12.0, 128.0) as i32;
        let diameter = remap_index::halljoy_remap_remove_size_v1(size, now.wrapping_sub(removal.started));
        if diameter == 0 {
            self.removal = None;
            return;
        }
        let mut top = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip, egui::Id::new("binding-removal"),
        ));
        top.set_opacity(225.0 / 255.0);
        let area = Rect::from_center_size(removal.center, Vec2::splat(diameter as f32 / pixels));
        match removal.glyph {
            RemovedGlyph::Midi(code) => midi::badge(&top, area, code),
            RemovedGlyph::Gamepad { pad, action } => {
                paint_shared_gamepad_icon(&top, area, action, self.icon_style(pad), true, 0.075);
            }
        }
        ctx.request_repaint();
    }

    fn palette_area(&self, pad: usize, action: usize, area: Rect) -> Option<Rect> {
        let Some(drag) = self.drag.filter(|d| d.source == 0 && d.pad == pad && d.action == action)
        else { return Some(area) };
        let size = area.size() * drag.scale.value;
        (size.min_elem() > 1.).then(|| Rect::from_center_size(area.center(), size))
    }

    fn paint_hint(&mut self, ctx: &egui::Context) {
        let Some((started, from, to, style)) = self.hint else { return };
        let now = ctx.input(|i| (i.time * 1000.) as u64 as u32);
        let sample = remap_scene::halljoy_remap_hint_v1(now.wrapping_sub(started) as u64);
        if sample.finished || self.tab != Tab::Remap || self.drag.is_some()
            || self.hint_source != Some((from,style)) || self.hint_target != Some(to)
            || ctx.input(|i| !i.focused)
        {
            self.hint = None;
            return;
        }
        let mut top = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip, egui::Id::new("binding-hint"),
        ));
        top.set_opacity(sample.opacity * (220. / 255.));
        let area = Rect::from_center_size(from.lerp(to, sample.progress), Vec2::splat(46.));
        paint_shared_gamepad_icon(&top, area, 3, style, true, 0.135);
        ctx.request_repaint();
    }

    fn finish_drag(
        &mut self, drag: Drag, target: u16, mods: egui::Modifiers, reverse: Option<Drag>,
    ) -> io::Result<()> {
        let mut doc = self.document.clone();
        let changed = if let Some(code) = drag.note() {
            midi::apply_drop(&mut doc, drag.source, target, code, mods.ctrl, mods.shift)
        } else {
            doc.drop_binding(drag.pad, drag.action, drag.source, target, mods.ctrl, mods.shift)
                .map_err(invalid)?
        };
        if changed {
            self.save(doc)?;
            let bound = if let Some(code) = drag.note() {
                self.midi.as_ref().is_some_and(|m| m.binding(target) == code)
            } else {
                self.action_indexes[drag.pad].mask(target) & (1 << drag.action) != 0
            };
            if target != 0 && bound {
                self.landings[0] = Some(Landing { drag, target });
            }
            if let Some(other) = reverse {
                self.landings[1] = Some(Landing { drag: other, target: drag.source });
            }
        }
        Ok(())
    }

    fn keyboard(&mut self, ui: &mut egui::Ui) {
        use halljoy_mapping::{
            keyboard_paint::{KeyPaintPlan, halljoy_key_paint_plan_v1},
            keyboard_window_layout::{
                KEY_MIN_DIM, KeyHitRegion, halljoy_keyboard_hit_region_v1,
                halljoy_keyboard_surface_key_rect_v1, hit_test, preview_surface,
            },
            mouse_preview::FIRST_HID,
            preview_glow::{
                CASE_RADIUS, KEYBOARD_GLOW, MOUSE_GLOW, halljoy_preview_glow_sample_v1,
                halljoy_preview_glow_select_v1,
            },
            ui_scene,
        };
        let layout = self.assigned.as_ref().unwrap_or(&self.catalog.items[self.layout]);
        let Some(first) = layout.keys.first() else {
            self.preview_cache = Default::default();
            self.key_regions.clear();
            return;
        };
        // A live depth update changes paint only. Region coordinates are local to
        // the surface and stay valid even if the whole preview moves.
        let cache = &mut self.preview_cache;
        let extent = if let Some((index, extent)) = cache.extent && index == self.layout {
            extent
        } else {
            let extent = layout.keys.iter().fold(
                ui_scene::Rect::new(first.rect[0], first.rect[1], 1, 40),
                |extent, key| {
                    let [x, y, w, h] = key.rect;
                    ui_scene::Rect::new(
                        extent.left.min(x),
                        extent.top.min(y),
                        extent.right.max(x + w.max(KEY_MIN_DIM)),
                        extent.bottom.max(y + h.max(KEY_MIN_DIM)),
                    )
                },
            );
            cache.extent = Some((self.layout, extent));
            cache.regions = None;
            cache.overrides.clear();
            cache.gears.clear();
            cache.spin = Default::default();
            self.drop_hover.clear();
            extent
        };
        if cache.overrides.is_empty() {
            cache.overrides.extend(layout.keys.iter().map(|k| self.document.keyboard_override(k.hid)));
            cache.gears.resize(layout.keys.len(), (false, 0));
        }
        let pixels = ui.ctx().pixels_per_point();
        let px = |points: f32| (points * pixels).round() as i32;
        let dpi = px(96.0) as u32;
        let client = ui_scene::Rect::new(
            0,
            0,
            px(ui.available_width()),
            px(ui.ctx().content_rect().height()),
        );
        let now = ui.input(|input| (input.time * 1000.0) as u64 as u32);
        if cache.spin.hid != 0 {
            if self.tab != Tab::Configuration || self.key != Some(cache.spin.hid)
                || !cache.overrides[cache.spin_key]
            {
                remap_scene::halljoy_remap_spin_v1(&mut cache.spin, 2, 0, now);
            }
            remap_scene::halljoy_remap_spin_v1(&mut cache.spin, 0, 0, now);
            if cache.spin.hid != 0 { ui.ctx().request_repaint(); }
        }
        let show_mouse = self.mouse.visible;
        let (mouse_progress, mouse_animating) = self.mouse_visibility.sample(now, show_mouse);
        let surface = preview_surface(client, dpi, extent, mouse_progress);
        let gap = if self.live.paused || self.live.depths.is_none() || self.live.notice.is_some() {
            8
        } else {
            12
        };
        let preview_height = (surface.bottom + ui_scene::scale(dpi, gap)) as f32 / pixels
            - ui.spacing().item_spacing.y;
        let (space, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), preview_height),
            Sense::hover(),
        );
        let to_screen = |area: ui_scene::Rect| {
            let at = |x, y| space.min + Vec2::new(x as f32 / pixels, y as f32 / pixels);
            Rect::from_min_max(at(area.left, area.top), at(area.right, area.bottom))
        };
        let glow_target = match self.tab {
            Tab::Configuration => KEYBOARD_GLOW,
            Tab::Mouse if show_mouse => MOUSE_GLOW,
            _ => 0,
        };
        halljoy_preview_glow_select_v1(&mut self.preview_glow, glow_target, now);
        let glow = halljoy_preview_glow_sample_v1(&self.preview_glow, now);
        if glow.animating != 0 || mouse_animating {
            ui.ctx().request_repaint();
        }
        let radius = ui_scene::scale(dpi, CASE_RADIUS as i32) as f32
            * surface.metrics.transform.scale
            / pixels;
        paint_keyboard_case(
            ui.painter(),
            to_screen(surface.housing),
            radius,
            glow.keyboard,
        );

        let mouse_body = to_screen(surface.mouse.body);
        let mouse_painter = mouse_body.is_positive().then(|| {
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(mouse_progress);
            paint_mouse_shell(&painter, mouse_body, glow.mouse);
            painter
        });
        let geometry = (client, dpi, mouse_progress.to_bits());
        if cache.regions != Some(geometry) {
            cache.regions = Some(geometry);
            #[cfg(test)]
            { cache.rebuilds += 1; }
            self.key_regions
                .resize(layout.keys.len(), KeyHitRegion::default());
            for (key, region) in layout.keys.iter().zip(&mut self.key_regions) {
                let [x, y, w, h] = key.rect;
                let [cut, lower] = key.notch;
                let mut bounds = ui_scene::Rect::default();
                halljoy_keyboard_surface_key_rect_v1(
                    &surface.metrics.transform,
                    x - extent.left,
                    y - extent.top,
                    w.max(KEY_MIN_DIM),
                    h.max(KEY_MIN_DIM),
                    &mut bounds,
                );
                halljoy_keyboard_hit_region_v1(&bounds, w, h, cut, lower, u32::from(key.hid), region);
            }
            if mouse_painter.is_some() {
                for (slot, bounds) in surface.mouse.slots.iter().enumerate() {
                    let mut region = KeyHitRegion::default();
                    halljoy_keyboard_hit_region_v1(
                        bounds,
                        bounds.width(),
                        bounds.height(),
                        0,
                        0,
                        u32::from(FIRST_HID) + slot as u32,
                        &mut region,
                    );
                    self.key_regions.push(region);
                }
            }
        }
        let target_count = if show_mouse {
            self.key_regions.len()
        } else {
            layout.keys.len()
        };
        let pointer = ui.input(|input| input.pointer.interact_pos());
        let hit_at = |pos: Pos2, snap, palette_drop| {
            let local = pos - space.min;
            let index = hit_test(
                &self.key_regions[..target_count],
                px(local.x),
                px(local.y),
                snap,
                palette_drop,
            );
            (index < target_count && layout.keys.get(index).is_none_or(|key| key.hid != 0))
                .then_some(index)
        };
        let hit = pointer.and_then(|pos| hit_at(pos, -1, false));
        let target_index = hit.or_else(|| {
            let drag = self.drag?;
            pointer.and_then(|pos| hit_at(pos, ui_scene::scale(dpi, 42), drag.source == 0))
        });
        let started_at = ui.input(|input| input.pointer.press_origin());
        let mut select = None;
        let mut unbind = None;
        let mut new_drag = None;
        let mut reverse = None;
        let mut snapped = None;
        let mods = ui.input(|input| input.modifiers);
        let dt = ui.input(|input| input.stable_dt);
        let mut visible = [false; 2];
        let active = if self.document.get("Main", "VirtualGamepadsEnabled") == Some("0") {
            0
        } else {
            pad_count(&self.document)
        };
        let indexes = &self.action_indexes[..active];
        self.drop_hover.resize_with(self.key_regions.len(), DropHover::default);
        self.key_motion.resize(self.key_regions.len(), Default::default());
        for (index, region) in self.key_regions.iter().enumerate() {
            let key = layout.keys.get(index);
            let mouse_slot = index.saturating_sub(layout.keys.len());
            let hid = key.map_or(FIRST_HID + mouse_slot as u16, |key| key.hid);
            let rect = to_screen(region.bounds);
            if hid == 0x1a { self.hint_target = Some(rect.center()); }
            let id = ui.id().with(("key", index));
            // egui resolves presses using the previous frame's widget geometry.
            // Keep rectangular keys interactive before the pointer moves onto them.
            let sense = if hid != 0 && index < target_count
                && (region.notch_x == 0 || hit == Some(index) || ui.ctx().is_being_dragged(id))
            {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            };
            let response = ui.interact(rect, id, sense);
            let masks = remap_index::masks(indexes, hid);
            let held = self.drag.filter(|d| d.source == hid
                && remap_scene::halljoy_remap_hide_source_v1(d.action as u32, mods.ctrl));
            let note = if held.and_then(Drag::note).is_some() {
                0
            } else {
                self.midi.as_ref().map_or(0, |m| m.binding(hid))
            };
            let badges = remap_index::halljoy_remap_visible_v1(
                &masks, held.map_or(4, |d| d.pad as u32), held.map_or(0, |d| d.action as u32),
                u32::from(note),
            );
            let show_note = badges.midi != 0;
            let count = badges.gamepads as usize + usize::from(show_note);
            let press = if key.is_some() {
                self.live
                    .depths
                    .as_ref()
                    .and_then(|depths| depths.get(usize::from(hid)))
                    .copied()
                    .unwrap_or(0.0)
            } else {
                self.live.mouse_depths[mouse_slot]
            }
            .clamp(0.0, 1.0);
            let selected = key.is_some() && self.key == Some(hid) && self.tab == Tab::Configuration;
            let (selection, flash, animating) = self.key_motion[index].sample(now, selected, press);
            if animating { ui.ctx().request_repaint(); }
            let (notch_x, notch_y) = (region.notch_x, region.notch_y);
            let bounds = ui_scene::Rect::new(0, 0, region.bounds.width(), region.bounds.height());
            let mut plan = KeyPaintPlan::default();
            halljoy_key_paint_plan_v1(
                &bounds,
                notch_x,
                notch_y,
                dpi,
                37,
                count as i32,
                press,
                &mut plan,
            );
            let to_screen = |area: ui_scene::Rect| {
                let origin = rect.min;
                let corner = |x, y| origin + Vec2::new(x as f32 / pixels, y as f32 / pixels);
                Rect::from_min_max(corner(area.left, area.top), corner(area.right, area.bottom))
            };
            let drop_hover = target_index == Some(index) && self.drag.is_some() && hid != 0;
            let alpha = self.drop_hover[index].sample(now, drop_hover);
            if alpha != drop_hover as u8 as f32 {
                ui.ctx().request_repaint();
            }
            let mut swapped_action = None;
            if drop_hover && let Some(drag) = self.drag.filter(|d| d.note().is_some() || d.pad < active) {
                let (badge, other) = drag.destination(&self.configs[..active], masks, note != 0, hid, mods);
                swapped_action = other;
                let mut slots = [ui_scene::Rect::default(); 4];
                if badge.slot >= 0 && badge.slot < halljoy_mapping::keyboard_paint::halljoy_key_icon_rects_v1(
                    &bounds, notch_x, dpi, 37, badge.count, &mut slots,
                ) {
                    let slot = to_screen(slots[badge.slot as usize]);
                    snapped = Some(drag_pose(slot.min, slot.width(), pixels));
                }
            }
            let painter = if let Some(key) = key {
                paint_key(
                    ui.painter(),
                    rect,
                    key,
                    pixels,
                    [notch_x, notch_y],
                    &plan,
                    selection,
                    flash,
                    alpha,
                );
                ui.painter()
            } else {
                let painter = mouse_painter.as_ref().expect("visible mouse slot");
                paint_mouse_slot(painter, rect, mouse_slot, press, &plan, alpha);
                painter
            };
            let icons = plan.icon_count as usize;
            let pick = |pos: Pos2, remove| {
                let local = pos - rect.min;
                remap_index::halljoy_remap_pick_v1(
                    &plan.icons, plan.icon_count, badges.gamepads as i32, show_note,
                    (local.x * pixels).floor() as i32, (local.y * pixels).floor() as i32, remove,
                )
            };
            let mut grab = -1;
            let mut hover = -1;
            if self.tab == Tab::Remap && count != 0 {
                if response.drag_started_by(egui::PointerButton::Primary)
                    && let Some(origin) = started_at
                    && hit_at(origin, -1, false) == Some(index)
                {
                    grab = pick(origin, false).slot;
                }
                if hit == Some(index) && let Some(point) = pointer {
                    if response.secondary_clicked() && self.drag.is_none() {
                        let picked = pick(point, true);
                        let slot = picked.slot as usize;
                        let glyph = if slot < badges.gamepads as usize {
                            RemovedGlyph::Gamepad {
                                pad: badges.pads[slot] as usize,
                                action: badges.actions[slot] as usize,
                            }
                        } else {
                            RemovedGlyph::Midi(note)
                        };
                        unbind = Some((hid, picked.clear_pad, Removal {
                            glyph, center: rect.center(), started: now,
                        }));
                    } else if response.hovered() {
                        hover = pick(point, false).slot;
                    }
                }
            }
            for (slot, area) in plan.icons[..icons].iter().enumerate() {
                let is_note = slot == badges.gamepads as usize && show_note;
                let pad = badges.pads[slot] as usize;
                let action = if is_note { MIDI_BASE + note as usize - 1 } else { badges.actions[slot] as usize };
                let area = to_screen(*area);
                let outgoing = self.drag.is_some_and(|d| {
                    if is_note {
                        d.note().is_some_and(|n| n != note) && d.source != 0 && d.source != hid
                            && drop_hover && !mods.shift && !mods.ctrl
                    } else { swapped_action == Some(action) && d.pad == pad }
                }) && ui.input(|input| input.pointer.primary_released());
                if outgoing {
                    reverse = Some(Drag::new(pad, action, hid, area, pixels));
                }
                // A moving badge keeps its slot reserved, so other badges never reflow twice.
                let mut moving = false;
                for (i, flight) in self.landings.iter_mut().enumerate() {
                    if let Some(landing) = flight
                        && !visible[i] && landing.target == hid
                        && landing.drag.pad == pad && landing.drag.action == action
                    {
                        let destination = drag_pose(area.min, area.width(), pixels);
                        visible[i] = !landing.drag.advance(destination, dt, true);
                        moving |= visible[i];
                    }
                }
                if !moving && !outgoing {
                    if is_note {
                        midi::badge(painter, area, note);
                    } else {
                        paint_shared_gamepad_icon(painter, area, action, if active > 1 { self.pad_styles[pad] } else { 0 }, false, 0.075);
                    }
                }
                if grab == slot as i32 {
                    new_drag = Some(Drag::new(pad, action, hid, area, pixels));
                }
                if hover == slot as i32 {
                    let hover = response.clone().on_hover_cursor(CursorIcon::Grab);
                    if !is_note { hover.on_hover_text(GAMEPAD_ACTIONS[action]); }
                }
            }
            if key.is_some() {
                let enabled = cache.overrides[index];
                let (previous, since) = &mut cache.gears[index];
                if *previous != enabled {
                    *previous = enabled;
                    *since = now;
                }
                let elapsed = now.wrapping_sub(*since);
                if enabled || (*since != 0 && elapsed < 160) {
                    let inner = plan.inner;
                    let gear = remap_scene::halljoy_remap_gear_v1(
                        dpi, inner.left, inner.top, inner.right,
                        if enabled { 1 } else { 2 }, elapsed,
                        if cache.spin.hid == hid { cache.spin.angle } else { 0. },
                    );
                    paint_override(painter, rect.min, pixels, selected, gear);
                    if elapsed < (if enabled { 1000 } else { 160 }) { ui.ctx().request_repaint(); }
                }
            }
            if hit == Some(index) && key.is_some() && response.clicked() {
                select = Some((index, hid));
            }
        }
        let target = target_index.map_or(0, |index| {
            layout.keys.get(index).map_or_else(
                || FIRST_HID + (index - layout.keys.len()) as u16,
                |key| key.hid,
            )
        });
        if self.tab == Tab::Configuration {
            if let Some((index, hid)) = select {
                self.key = (hid != 0).then_some(hid);
                if cache.overrides[index] {
                    cache.spin_key = index;
                    remap_scene::halljoy_remap_spin_v1(&mut cache.spin, 1, hid, now);
                }
                ui.ctx().request_repaint();
            } else if hit.is_none() && pointer.is_some_and(|p| space.contains(p))
                && ui.rect_contains_pointer(space) && ui.input(|i| i.pointer.primary_pressed())
            {
                self.key = None;
            }
        }
        if select.is_some() && self.tab == Tab::Remap && self.hint.is_none()
            && let (Some((from, style)), Some(to)) = (self.hint_source, self.hint_target)
            && self.action_indexes.iter().all(|index| (1..halljoy_mapping::KEY_COUNT)
                .all(|hid| index.mask(hid as u16) == 0))
            && self.midi.as_ref().is_none_or(|m| (1..halljoy_mapping::KEY_COUNT)
                .all(|hid| m.binding(hid as u16) == 0))
        {
            self.hint = Some((now, from, to, style));
        }
        if let Some((hid, clear_pad, removal)) = unbind {
            let result = self.remove_binding(hid, clear_pad, removal);
            self.result(result);
        }
        for (flight, visible) in self.landings.iter_mut().zip(visible) {
            if !visible {
                *flight = None;
            }
        }
        if let Some(drag) = new_drag {
            self.drag = Some(drag);
        }
        if let Some(drag) = &mut self.drag {
            // A second mouse button or the wheel binds immediately while
            // holding a palette icon. Consume it before the scroll view.
            let direct = if drag.source == 0 {
                ui.input_mut(|input| {
                    use egui::PointerButton::*;
                    let button = [Secondary, Middle, Extra1, Extra2].into_iter()
                        .position(|b| input.pointer.button_pressed(b));
                    if let Some(index) = button { return Some(FIRST_HID + 1 + index as u16); }
                    let wheel = input.events.iter().find_map(|e| match e {
                        egui::Event::MouseWheel { delta, .. } if delta.y != 0. => Some(delta.y),
                        _ => None,
                    });
                    if let Some(y) = wheel {
                        input.raw_scroll_delta = Vec2::ZERO;
                        input.smooth_scroll_delta = Vec2::ZERO;
                        return Some(if y > 0. { halljoy_mapping::mouse_preview::WHEEL_UP }
                            else { halljoy_mapping::mouse_preview::WHEEL_DOWN });
                    }
                    None
                })
            } else { None };
            if direct.is_some() || ui.input(|i| i.pointer.primary_released()) {
                let drag = self.drag.take().unwrap();
                let mut mods = mods;
                let target = if let Some(hid) = direct {
                    mods.shift = false;
                    hid
                } else if drag.source == 0 {
                    let drop = remap_drop::halljoy_remap_palette_drop(target, FIRST_HID, mods.shift);
                    mods.shift = drop.append;
                    drop.target
                } else { target };
                let result = self.finish_drag(drag, target, mods, reverse);
                if target == 0 && result.is_ok() && !(drag.source != 0 && mods.ctrl) {
                    let glyph = drag.note().map(RemovedGlyph::Midi).unwrap_or(RemovedGlyph::Gamepad {
                        pad: drag.pad, action: drag.action,
                    });
                    self.removal = Some(Removal {
                        glyph, center: pos(drag.pose.x + 23., drag.pose.y + 23.), started: now,
                    });
                }
                self.result(result);
                ui.ctx().request_repaint();
            } else if let Some(pos) = pointer {
                if drag.source == 0 {
                    let t = remap_scene::halljoy_remap_detach_v1(
                        dpi, px(46.), px(drag.origin.width().max(drag.origin.height())),
                    );
                    drag.scale = remap_scene::halljoy_remap_source_v1(
                        t, pos.distance(drag.origin.center()) * pixels, drag.scale, dt,
                    );
                    if (drag.scale.value - drag.scale.target).abs() > 0.004 { ui.ctx().request_repaint(); }
                }
                let goal = snapped.unwrap_or_else(|| drag_pose(pos, 0.0, pixels));
                if !drag.advance(goal, dt, snapped.is_some()) {
                    ui.ctx().request_repaint();
                }
            }
        }
    }

    fn navigation(&mut self, ui: &mut egui::Ui) {
        use halljoy_mapping::{
            profile_strip::{
                SelectorPlacement, TabChrome, halljoy_profile_selector_place_v1, layout_tabs,
            },
            ui_palette, ui_scene,
        };

        let pixels = ui.ctx().pixels_per_point();
        let px = |points: f32| (points * pixels).round() as i32;
        let dpi = px(96.0) as u32;
        let scale = |units| ui_scene::scale(dpi, units);
        let width = px(ui.available_width());
        let order = self.order();
        let mut widths = [0; Tab::ALL.len()];
        for (width, (_, title)) in widths.iter_mut().zip(order) {
            *width = caption_width(ui.painter(), tr(title), 14.0) + scale(10);
        }
        let height = scale(24).max(
            px(ui.fonts_mut(|fonts| fonts.row_height(&egui::FontId::proportional(14.0))))
                + scale(8),
        );
        let mut tabs = [ui_scene::Rect::default(); Tab::ALL.len()];
        let tabs = &mut tabs[..order.len()];
        layout_tabs(width, height, dpi, true, &widths[..order.len()], tabs);
        let last = tabs.last().unwrap();
        let mut placement = SelectorPlacement::default();
        halljoy_profile_selector_place_v1(width, last, dpi, &mut placement);
        let strip_bottom = last.bottom.max(placement.bounds.bottom);
        let (strip, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), strip_bottom as f32 / pixels),
            Sense::hover(),
        );
        let at = |area: ui_scene::Rect| {
            let corner = |x, y| strip.min + Vec2::new(x as f32 / pixels, y as f32 / pixels);
            Rect::from_min_max(corner(area.left, area.top), corner(area.right, area.bottom))
        };
        let painter = ui.painter_at(strip);
        let previous = self.tab;
        if self.pages.selected != previous as usize {
            self.tab_indicator.reset(self.tab_index());
            self.pages.selected = previous as usize;
            self.pages.clear();
        }
        for ((tab, title), bounds) in order.iter().copied().zip(tabs.iter().copied()) {
            let rect = at(bounds);
            let response = ui.interact(
                rect,
                egui::Id::new(("halljoy-tab", tab as u8)),
                Sense::click(),
            );
            if response.clicked() {
                self.tab = tab;
            }
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr(title)));
        }
        let selected = self.tab_index();
        let camera = self
            .tab_indicator
            .position(ui.input(|input| input.time), selected);
        if camera.is_some() {
            ui.ctx().request_repaint();
        }
        let chrome = TabChrome::new(tabs, selected as i32, camera.unwrap_or(-1.0));
        let background = ui_palette::colorref(ui_palette::PANEL);
        let highlight = ui_palette::colorref(ui_palette::CONTROL);
        let border = ui_palette::colorref(ui_palette::BORDER);
        let color = |value: u32| {
            let [red, green, blue, _] = value.to_le_bytes();
            Color32::from_rgb(red, green, blue)
        };
        let fill = |bounds: ui_scene::Rect, ink| {
            if bounds.width() > 0 && bounds.height() > 0 {
                painter.rect_filled(at(bounds), 0.0, color(ink));
            }
        };
        chrome.paint_background(
            ui_scene::Rect::new(0, 0, width, strip_bottom),
            None,
            background,
            highlight,
            border,
            fill,
        );
        let muted = ui_palette::colorref(ui_palette::MUTED);
        let foreground = ui_palette::colorref(ui_palette::TEXT);
        for (index, ((_, title), bounds)) in order.iter().copied().zip(tabs.iter().copied()).enumerate() {
            let rect = at(bounds);
            let text = color(chrome.text_color(index, muted, foreground));
            paint_caption(
                &painter,
                rect.shrink2(Vec2::new(2.0, 0.0)),
                tr(title),
                14.0,
                text,
                CENTER_CAPTION,
            );
        }
        chrome.paint_foreground(None, ui_palette::colorref(ui_palette::ACCENT), border, fill);
        let mut profile = None;
        let mut selector = placement.bounds;
        let inset = ((selector.height() - scale(18)) / 2).max(0);
        selector.top += inset;
        selector.bottom -= inset;
        let side = selector.height();
        let label = self.automatic.label();
        let desired = (caption_width(ui.painter(), label, 13.0) + scale(16)).max(scale(76));
        let width = if selector.width() >= desired + scale(100) { desired } else { side };
        let auto = at(ui_scene::Rect::new(selector.right - width, selector.top, selector.right, selector.bottom));
        selector.right -= width + scale(6);
        let state = ui.interact(auto, ui.id().with("profile-automatic"), Sense::click());
        paint_remap_texture(ui.painter(), auto, GamepadTexture::Button {
            hot: state.hovered(), pressed: state.is_pointer_button_down_on(), enabled: true,
        });
        let ink = if label == tr("Auto off") { Color32::from_gray(170) }
            else if label == tr("Auto edit") { Color32::from_rgb(214, 150, 62) }
            else { ACCENT };
        if width == side {
            ui.painter().circle_filled(auto.center(), 4.0, ink);
        } else {
            paint_caption(ui.painter(), auto, label, 13.0, ink, CENTER_CAPTION);
        }
        if state.on_hover_text(label).clicked() { self.toggle_auto(); }
        let button = if let Some(bounds) = placement.icon_button(dpi) {
            let rect = at(bounds);
            let button = ui.interact(rect, ui.id().with("active-profile"), Sense::click());
            button.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, &self.active)
            });
            paint_remap_texture(
                ui.painter(),
                rect,
                GamepadTexture::Button {
                    hot: button.hovered(),
                    pressed: button.is_pointer_button_down_on(),
                    enabled: true,
                },
            );
            let letter = self
                .active
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .collect::<String>();
            paint_caption(
                ui.painter(),
                rect,
                &letter,
                13.0,
                color32(halljoy_mapping::ui_palette::TEXT),
                CENTER_CAPTION,
            );
            button
        } else {
            combo_face(ui, at(selector), "active-profile", &self.active)
        };
        combo_popup(&button, 130.0, |ui, row_height| {
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    for name in &self.names {
                        if combo_item(ui, row_height, name == &self.active, name).clicked() {
                            profile = Some(name.clone());
                            ui.close();
                        }
                    }
                });
            if combo_item(ui, row_height, false, tr("Manage profiles...")).clicked() {
                self.tab = Tab::Profiles;
                ui.close();
            }
        });
        if previous != self.tab {
            self.pages.scroll[previous as usize].stop();
            self.pages.selected = self.tab as usize;
            self.tab_indicator.position(ui.input(|i| i.time), self.tab_index());
            egui::Popup::close_all(ui.ctx());
            ui.ctx().request_repaint();
            self.drag = None;
            self.landings = [None; 2];
            self.removal = None;
            self.edit = None;
        }
        if let Some(profile) = profile {
            let result = self.activate(profile);
            if result.is_ok() { self.automatic.manual(); }
            self.result(result);
        }
    }
}

impl eframe::App for App {
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if let Err(error) = self.placement.save(&self.store) {
            eprintln!("HallJoy window placement: {error}");
        }
    }

    fn update(&mut self, context: &egui::Context, _: &mut eframe::Frame) {
        self.placement.observe(context);
        match self.engine.snapshot() {
            Ok(live) => {
                let previous_layout = self.layout;
                let changed = self.live.layout != live.layout
                    || self.live.depths.is_some() != live.depths.is_some()
                    || match (&self.live.assignments, &live.assignments) {
                        (Some(a), Some(b)) => !std::sync::Arc::ptr_eq(a, b),
                        (None, None) => false,
                        _ => true,
                    };
                if changed {
                    if automatic_layout(&self.document)
                        && let Some(index) = live.layout.and_then(|name| self.catalog.index(name))
                    {
                        self.document.set("KeyboardLayout", "LastAutomaticPreset", &self.catalog.items[index].name);
                    }
                    let layout = layout_for(&self.catalog, &self.document, live.layout, live.depths.is_none());
                    self.layout = layout;
                }
                let refresh = previous_layout != self.layout
                    || changed && (live.assignments.is_some() || self.assigned.is_some());
                self.live = live;
                if refresh { self.refresh_assignments(); }
            }
            Err(error) => self.notice = Some((true, error.to_string())),
        }
        self.shell_frame(context);
        self.update_support(false);
        if self.live.stopping {
            context.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        // An automatic profile switch would discard the open unsaved layout.
        if self.edit.is_none() {
            self.follow_focus(context);
        }
        self.draw(context);
        let focused = context.input(|i| i.focused);
        if self.filter_dirty || self.filter_focus != focused
            || self.retry_filter_at.is_some_and(|at| std::time::Instant::now() >= at) {
            let policy = crate::platform::filter::Policy::from_profile(&self.document,
                &self.action_indexes[..pad_count(&self.document)], self.midi.as_ref(), self.keep);
            let result = self.engine.set_filter(policy, focused);
            self.filter_dirty = false;
            self.filter_focus = focused;
            self.retry_filter_at = result.is_err().then(|| {
                context.request_repaint_after(Duration::from_secs(2));
                std::time::Instant::now() + Duration::from_secs(2)
            });
            if result.is_err() { self.result(result); }
        }
        if context.input(|i| !i.pointer.primary_down() || !i.focused || i.viewport().close_requested()) {
            self.flush_overlay();
        }
        self.update_overlay();
        let visible = self.tab == Tab::Mouse
            && halljoy_mapping::mouse_speed::MouseStickSettings::enabled_in(&self.document);
        if visible != self.mouse_motion_visible {
            let result = self.engine.show_mouse_motion(visible);
            if result.is_ok() {
                self.mouse_motion_visible = visible;
            }
            if let Err(error) = result {
                self.result(Err(error));
            }
        }
    }
}

impl App {
    fn draw_body(&mut self, ui: &mut egui::Ui) {
        if self.live.paused {
            Frame::new()
                .fill(Color32::from_rgb(47, 37, 21))
                .stroke(Stroke::new(1.0, Color32::from_rgb(113, 81, 32)))
                .inner_margin(8)
                .show(ui, |ui| {
                    widgets::ink_label(ui, tr("HallJoy is paused"), Color32::from_rgb(250, 198, 102));
                });
            ui.add_space(4.0);
        } else if self.live.depths.is_none() || self.live.notice.is_some() {
            let identity = self.live.notice.as_deref().unwrap_or_default();
            if self.dismissed_banner.as_deref() != Some(identity) {
                let (close, open) = Self::support_banner(ui, self.live.notice.as_deref());
                if close { self.dismissed_banner = Some(identity.to_owned()); }
                if open { self.update_support(true); }
            }
        } else {
            self.dismissed_banner = None;
        }
        ui.add_space(4.0);
        self.navigation(ui);
        if self.tab != Tab::Configuration {
            self.keyboard_curve.cancel();
        }
        if self.tab != Tab::Mouse {
            self.mouse_curve.cancel();
        }
        if let Some((error, text)) = &self.notice {
            widgets::ink_label(ui, text, if *error { Color32::LIGHT_RED } else { ACCENT });
        }
        self.viewport(ui);
    }

    fn mouse_panel(&mut self, ui: &mut egui::Ui) {
        let mut settings = self.mouse;
        mouse_toggle(ui, 7805, &mut settings.visible, "Mouse to bind");
        // The preview already sampled this frame. Keep the section in phase.
        let open = self.mouse_visibility.progress();
        if settings.visible != self.mouse.visible {
            ui.ctx().request_repaint();
        }
        show_section(ui, 0, open, settings.visible, |ui| {
            for (label, value, range, unit) in [
                (
                    "Wheel press duration",
                    &mut settings.press_ms,
                    mouse_range(7820),
                    " ms",
                ),
                ("Wheel analog step", &mut settings.step, mouse_range(7821), "%"),
                ("Wheel analog decay", &mut settings.decay, mouse_range(7822), "%/s"),
            ] {
                self.value_slider(ui, label, value, range, unit, 0,
                    halljoy_mapping::page_controls::slider_row::Kind::Standard, None);
            }
            ui.add_space(4.);
            let label = tr("Block Bound Mouse Buttons");
            let mut enabled = self.document.get("Input", "BlockBoundMouseButtons") == Some("1");
            if ui.halljoy_toggle(&mut enabled, label).changed() {
                let mut doc = self.document.clone();
                doc.set("Input", "BlockBoundMouseButtons", u8::from(enabled));
                let result = self.save(doc);
                self.result(result);
            }
            self.block_exception(ui, 2, enabled);
        });
        if ui.is_enabled() && settings != self.mouse {
            let result = (|| {
                let mut global = self.store.read("Default")?;
                settings.write(&mut global);
                self.store.save("Default", &global)?;
                if self.active == "Default" {
                    settings.write(&mut self.document);
                }
                self.mouse = settings;
                self.engine.set_mouse_settings(settings)
            })();
            self.result(result);
        }
        ui.add_space(11.0);
        let enabled = self.mouse_stick_panel(ui);
        if (settings.visible || enabled) && self.live.mouse_denied {
            widgets::label(ui,tr("HallJoy needs read access to the mouse input device (/dev/input/event*)."));
        }
    }

    fn draw(&mut self, context: &egui::Context) {
        locale::use_language(self.language);
        // Keep drag frames in memory. Flush one complete profile on release.
        if self.midi_draft.is_some() && !context.input(|i| i.focused && i.pointer.primary_down()) {
            if let Some(doc) = self.midi_draft.take() {
                let result = self.save(doc);
                self.result(result);
            }
        }
        if self.drag.is_some()
            && !context.input(|i| i.focused && (i.pointer.primary_down() || i.pointer.primary_released()))
        {
            self.drag = None;
        }
        let accepts_text =
            context.memory(|memory| self.typing.iter().any(|&id| memory.has_focus(id)));
        self.shortcuts(context, accepts_text);
        self.show_notification(context);
        self.typing.clear();
        // Keep gameplay keys from activating the last focused UI control.
        if !accepts_text && self.edit.is_none() {
            context.input_mut(|input| {
                input.events.retain(|event| {
                    !matches!(
                        event,
                        egui::Event::Text(_)
                            | egui::Event::Key { .. }
                            | egui::Event::Paste(_)
                            | egui::Event::Copy
                            | egui::Event::Cut
                    )
                })
            });
        }
        context.request_repaint_after(Duration::from_millis(
            if self.live.depths.is_some() && context.input(|i| i.focused) {
                8
            } else {
                120
            },
        ));
        let panel = Frame::central_panel(&context.style());
        let mut content_margin = panel.inner_margin;
        content_margin.top = 0;
        content_margin.left = 12;
        content_margin.right = 14;
        egui::CentralPanel::default()
            .frame(panel.inner_margin(0))
            .show(context, |ui| {
                if self.edit.is_some() {
                    let editor = egui::ViewportId::from_hash_of("halljoy-layout-editor");
                    let mut embedded = false;
                    context.show_viewport_immediate(
                        editor,
                        egui::ViewportBuilder::default()
                            .with_title(tr("Layout editor"))
                            .with_inner_size([1120., 780.])
                            .with_min_inner_size([420., 380.]),
                        |ctx, class| {
                            embedded = class == egui::ViewportClass::Embedded;
                            if ctx.input(|i| i.viewport().close_requested()) {
                                self.edit = None;
                                return;
                            }
                            let mut render = |child: &mut egui::Ui| {
                                Frame::new().inner_margin(16).show(child, |child| {
                                    egui::ScrollArea::vertical()
                                        .auto_shrink([false,false])
                                        .scroll_source(egui::scroll_area::ScrollSource { drag: false, ..Default::default() })
                                        .show(child, |child| self.layout_editor(child));
                                });
                            };
                            if embedded {
                                render(ui);
                            } else {
                                egui::CentralPanel::default().frame(panel.inner_margin(0)).show(ctx, render);
                            }
                        },
                    );
                    if embedded { return; }
                    if self.edit.is_some() { ui.disable(); }
                }
                self.hint_target = None;
                self.keyboard(ui);
                self.hint_source = None;
                Frame::new().inner_margin(content_margin).show(ui, |ui| {
                    self.draw_body(ui);
                });
                self.paint_hint(context);
                self.paint_removal(context);
                if self.drag.is_some() {
                    context.set_cursor_icon(CursorIcon::Grabbing);
                }
                for drag in self.landings.iter().flatten().map(|l| l.drag).chain(self.drag) {
                    let top = context.layer_painter(egui::LayerId::new(
                        egui::Order::Tooltip,
                        egui::Id::new("binding-drag"),
                    ));
                    let pose = drag.pose;
                    let pixels = context.pixels_per_point();
                    let inset = ((46.0 * pixels).round() - (pose.size * pixels).round()) * 0.5;
                    let min = pos(
                        ((pose.x * pixels).round() + inset.trunc()) / pixels,
                        ((pose.y * pixels).round() + inset.trunc()) / pixels,
                    );
                    let icon = Rect::from_min_size(min, Vec2::splat(pose.size));
                    if let Some(note) = drag.note() {
                        midi::badge(&top, icon, note);
                    } else {
                        paint_shared_gamepad_icon(
                            &top, icon, drag.action, self.icon_style(drag.pad), false, pose.padding,
                        );
                    }
                }
                if self.landings.iter().any(Option::is_some) {
                    context.request_repaint();
                }
            });
    }
}

fn pad_count(doc: &ProfileDocument) -> usize {
    doc.get("Main", "VirtualGamepads")
        .and_then(|count| count.parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, 4)
}

fn gamepad_icon_font() -> Option<halljoy_mapping::ui_text::Typeface<'static>> {
    use halljoy_mapping::ui_text::Typeface;
    use std::{fs, path::PathBuf, process::Command, sync::OnceLock};

    static FONT: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    FONT.get_or_init(|| {
        let fontconfig = Command::new("fc-match")
            .args(["--format=%{file}", "Segoe UI:style=Bold"])
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .map(PathBuf::from);
        let installed = [
            PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"),
            PathBuf::from("/usr/share/fonts/TTF/DejaVuSans-Bold.ttf"),
        ];
        for file in fontconfig.into_iter().chain(installed) {
            if let Ok(bytes) = fs::read(file)
                && Typeface::from_bytes(&bytes).is_some()
            {
                return Some(bytes);
            }
        }
        // Reuse the text face already bundled with the Linux window.
        egui::FontDefinitions::default()
            .font_data
            .get("Ubuntu-Light")
            .map(|font| font.font.as_ref().to_vec())
    })
    .as_deref()
    .and_then(Typeface::from_bytes)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum GamepadTexture {
    Control {
        action: usize,
        style: usize,
        pressed: bool,
        padding: u32,
    },
    Power {
        dpi: u32,
    },
    Button {
        hot: bool,
        pressed: bool,
        enabled: bool,
    },
    Chip { enabled: bool },
    ComboAction(halljoy_mapping::combo_popup::icons::Icon, u32),
    CurveReset { dpi: u32, mouse: bool, hot: bool, pressed: bool, enabled: bool },
    Field { focused: bool },
    Check { dpi: u32, checked: bool, enabled: bool },
    Combo {
        dpi: u32,
        hot: bool,
        arrow_hot: bool,
        open: bool,
    },
}

trait PageControls {
    fn halljoy_button(&mut self, label: impl AsRef<str>) -> egui::Response;
    fn halljoy_toggle(&mut self, value: &mut bool, label: &str) -> egui::Response;
    fn halljoy_check(&mut self, value: &mut bool, label: &str) -> egui::Response;
}

impl PageControls for egui::Ui {
    fn halljoy_button(&mut self, label: impl AsRef<str>) -> egui::Response {
        let label = label.as_ref();
        let color = color32(halljoy_mapping::ui_palette::TEXT);
        let text = self.painter().layout(label.into(), egui::FontId::proportional(14.0),
            color, (self.max_rect().width() - 24.0).max(28.0));
        let size = Vec2::new(24.0 + text.size().x, 28.0f32.max(text.size().y + 8.0));
        let (rect, response) = self.allocate_exact_size(size, Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, self.is_enabled(), label));
        if self.is_rect_visible(rect) {
            paint_remap_texture(self.painter(), rect, GamepadTexture::Button {
                hot: response.hovered(), pressed: response.is_pointer_button_down_on(), enabled: widgets::paint_enabled(self),
            });
            if text.rows.len() == 1 {
                paint_caption(self.painter(), rect, label, 14.0, color, CENTER_CAPTION);
            } else {
                self.painter().galley(rect.center() - text.size() * 0.5, text, color);
            }
        }
        response
    }

    fn halljoy_toggle(&mut self, value: &mut bool, label: &str) -> egui::Response {
        use halljoy_mapping::{configuration_layout::halljoy_config_curve_switch, ui_scene};
        let pixels = self.ctx().pixels_per_point();
        let color = color32(halljoy_mapping::ui_palette::TEXT);
        let bounds = halljoy_config_curve_switch(&ui_scene::Rect::new(0, 0, 0, 26));
        let w = bounds.width() as f32;
        let h = bounds.height() as f32;
        let text = self.painter().layout(label.into(), egui::FontId::proportional(14.0),
            color, (self.available_width() - w - 10.0).max(40.0));
        let width = if text.rows.len() == 1 {
            (widgets::measure(self, label) + 1.).max(text.size().x)
        } else {
            text.size().x
        };
        let size = Vec2::new(w + 10.0 + width, 26.0f32.max(text.size().y));
        let (row, mut response) = self.allocate_exact_size(size, Sense::click());
        if response.clicked() {
            *value = !*value;
            response.mark_changed();
        }
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, self.is_enabled(), *value, label));
        if self.is_rect_visible(row) {
            let at = self.ctx().animate_bool_with_time(response.id, *value, 0.12);
            let track = Rect::from_center_size(pos(row.left()+w*0.5, row.center().y), Vec2::new(w,h));
            let ink = Color32::from_gray(68).lerp_to_gamma(ACCENT, at);
            self.painter().rect_filled(track, h*0.5, ink);
            let center = pos(row.left()+h*0.5+(w-h)*at, row.center().y);
            self.painter().circle_filled(center, h*0.5-2.0/pixels.max(1.0), Color32::from_gray(239));
            if text.rows.len() == 1 {
                let left = row.left()+w+10.0;
                let rect = Rect::from_min_size(pos(left, row.top()), Vec2::new(width, row.height()));
                paint_caption(self.painter(), rect, label, 14., color, LEFT_CAPTION);
            } else {
                self.painter().galley(pos(row.left()+w+10.0, row.center().y-text.size().y*0.5), text, color);
            }
        }
        response
    }

    fn halljoy_check(&mut self, value: &mut bool, label: &str) -> egui::Response {
        let color = color32(halljoy_mapping::ui_palette::TEXT);
        let text = self.painter().layout(label.into(), egui::FontId::proportional(14.0),
            color, (self.available_width() - 28.0).max(40.0));
        let width = if text.rows.len() == 1 {
            (widgets::measure(self, label) + 1.).max(text.size().x)
        } else {
            text.size().x
        };
        let size = Vec2::new(28.0 + width, 26.0f32.max(text.size().y));
        let (row, mut response) = self.allocate_exact_size(size, Sense::click());
        if response.clicked() {
            *value = !*value;
            response.mark_changed();
        }
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox,
            self.is_enabled(), *value, label));
        if self.is_rect_visible(row) {
            let dpi = (96.0 * self.ctx().pixels_per_point()).round() as u32;
            let icon = Rect::from_center_size(pos(row.left() + 12.0, row.center().y), Vec2::splat(24.0));
            paint_remap_texture(self.painter(), icon, GamepadTexture::Check {
                dpi, checked: *value, enabled: widgets::paint_enabled(self),
            });
            if text.rows.len() == 1 {
                let left = row.left() + 28.0;
                let rect = Rect::from_min_size(pos(left, row.top()), Vec2::new(width, row.height()));
                paint_caption(self.painter(), rect, label, 14., color, LEFT_CAPTION);
            } else {
                self.painter().galley(pos(row.left() + 28.0, row.center().y - text.size().y * 0.5), text, color);
            }
        }
        response
    }
}

fn combo_face(ui: &egui::Ui, rect: Rect, id: &str, text: &str) -> egui::Response {
    combo_face_actions(ui, rect, id, text, false).0
}

fn combo_pixels(rect: Rect, scale: f32, area: halljoy_mapping::ui_scene::Rect) -> Rect {
    Rect::from_min_max(
        rect.min + Vec2::new(area.left as f32, area.top as f32) / scale,
        rect.min + Vec2::new(area.right as f32, area.bottom as f32) / scale,
    )
}

fn combo_face_actions(
    ui: &egui::Ui, rect: Rect, id: &str, text: &str, dirty: bool,
) -> (egui::Response, Option<halljoy_mapping::combo_popup::icons::Icon>) {
    use halljoy_mapping::{combo_popup::icons::Icon, ui_palette};
    use halljoy_mapping::{
        combo_popup::{FaceGeometry, halljoy_combo_face_geometry_v1},
        ui_scene,
    };

    let response = ui.interact(rect, ui.id().with(id), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, text));
    let scale = ui.ctx().pixels_per_point();
    let dpi = (scale * 96.0).round() as u32;
    let px = |value: f32| (value * scale).round() as i32;
    let bounds = ui_scene::Rect::new(0, 0, px(rect.width()), px(rect.height()));
    let mut geometry = FaceGeometry::default();
    halljoy_combo_face_geometry_v1(&bounds, dpi, if dirty { 2 } else { 0 }, 1.0, &mut geometry);
    let arrow_hot = response
        .hover_pos()
        .is_some_and(|position| px(position.x - rect.left()) >= geometry.arrow.left);
    let open = egui::Popup::from_response(&response)
        .open_memory(None)
        .is_open()
        ^ response.clicked();
    paint_remap_texture(
        ui.painter(),
        rect,
        GamepadTexture::Combo {
            dpi,
            hot: response.hovered(),
            arrow_hot,
            open,
        },
    );
    if geometry.text.width() > 0 {
        let left = rect.left() + geometry.text.left as f32 / scale;
        let right = rect.left() + geometry.text.right as f32 / scale;
        let label = Rect::from_min_max(pos(left, rect.top()), pos(right, rect.bottom()));
        paint_caption(
            ui.painter(),
            label,
            text,
            13.0,
            color32(halljoy_mapping::ui_palette::TEXT),
            LEFT_CAPTION,
        );
    }
    let mut action = None;
    if dirty {
        for (icon, area, draw, hint) in [
            (Icon::Save, geometry.save, geometry.save_draw, "Save changes"),
            (Icon::Revert, geometry.revert, geometry.revert_draw, "Apply the saved preset again"),
        ] {
            if area.width() <= 0 { continue; }
            let hit = ui.interact(combo_pixels(rect, scale, area), response.id.with(icon), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(tr(hint));
            let ink = if hit.hovered() { ui_palette::ACCENT } else { ui_palette::MUTED };
            paint_remap_texture(ui.painter(), combo_pixels(rect, scale, draw),
                GamepadTexture::ComboAction(icon, ui_palette::colorref(ink)));
            if hit.clicked() { action = Some(icon); }
        }
    }
    (response, action)
}

const CENTER_CAPTION: CaptionStyle = CaptionStyle {
    centered: true,
    ellipsis: true,
};
const LEFT_CAPTION: CaptionStyle = CaptionStyle {
    centered: false,
    ellipsis: true,
};

fn caption_bytes() -> Option<&'static [u8]> {
    use std::{process::Command, sync::OnceLock};
    static BYTES: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    BYTES
        .get_or_init(|| {
            let output = Command::new("fc-match")
                .args(["--format=%{file}", "Segoe UI,Liberation Sans,DejaVu Sans:style=Regular"])
                .output()
                .ok();
            output
                .filter(|value| value.status.success())
                .and_then(|value| String::from_utf8(value.stdout).ok())
                .and_then(|file| std::fs::read(file).ok())
                .filter(|data| Typeface::from_bytes(data).is_some())
                .or_else(|| {
                    egui::FontDefinitions::default()
                        .font_data
                        .get("Ubuntu-Light")
                        .map(|font| font.font.as_ref().to_vec())
                })
        })
        .as_deref()
}
fn caption_font() -> Option<&'static Typeface<'static>> {
    static FACE: std::sync::OnceLock<Option<Typeface<'static>>> = std::sync::OnceLock::new();
    FACE.get_or_init(|| Typeface::from_bytes(caption_bytes()?))
        .as_ref()
}

/// Returns the natural width in physical pixels, matching the mask renderer.
fn caption_width(painter: &egui::Painter, text: &str, points: f32) -> i32 {
    let scale = painter.ctx().pixels_per_point();
    caption_font()
        .and_then(|font| font.caption_width(text, (points * scale).round()))
        .unwrap_or_else(|| {
            let glyphs = painter.layout_no_wrap(
                text.into(),
                egui::FontId::proportional(points),
                Color32::WHITE,
            );
            (glyphs.size().x * scale).ceil() as i32
        })
}

fn paint_caption(
    painter: &egui::Painter,
    rect: Rect,
    text: &str,
    points: f32,
    color: Color32,
    style: CaptionStyle,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 || !painter.clip_rect().intersects(rect) {
        return;
    }
    let scale = painter.ctx().pixels_per_point();
    let size = [
        (rect.width() * scale).round() as u32,
        (rect.height() * scale).round() as u32,
    ];
    let em = (points * scale).round();
    let id = egui::Id::new("halljoy-caption-masks");
    type Captions = HashMap<(String, [u32; 2], u32, CaptionStyle), Option<egui::TextureHandle>>;
    let key = (text.to_owned(), size, em.to_bits(), style);
    let context = painter.ctx();
    let texture = context.data_mut(|data| {
        data.get_temp_mut_or_default::<Captions>(id)
            .get(&key)
            .cloned()
    });
    let texture = texture.unwrap_or_else(|| {
        let texture = caption_font()
            .and_then(|face| face.caption_mask(text, size, em, style))
            .map(|image| {
                context.load_texture(
                    "HallJoy caption mask",
                    egui::ColorImage::from_rgba_premultiplied(
                        size.map(|n| n as usize),
                        image.data(),
                    ),
                    egui::TextureOptions::NEAREST,
                )
            });
        context.data_mut(|data| {
            let captions = data.get_temp_mut_or_default::<Captions>(id);
            if captions.len() >= 256 {
                captions.clear();
            }
            captions.insert(key, texture.clone());
        });
        texture
    });
    let painter = painter.with_clip_rect(rect);
    if let Some(texture) = texture {
        painter.image(
            texture.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos(1.0, 1.0)),
            color,
        );
        return;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(
        text.into(),
        egui::FontId::proportional(points),
        color,
    );
    job.wrap = egui::text::TextWrapping {
        max_width: if style.ellipsis {
            rect.width()
        } else {
            f32::INFINITY
        },
        max_rows: 1,
        break_anywhere: true,
        overflow_character: style.ellipsis.then_some('…'),
        ..Default::default()
    };
    let glyphs = painter.layout_job(job);
    let x = if style.centered {
        rect.center().x - glyphs.size().x * 0.5
    } else {
        rect.left()
    };
    painter.galley(
        pos(x, rect.center().y - glyphs.size().y * 0.5),
        glyphs,
        color,
    );
}

fn combo_popup(
    response: &egui::Response,
    minimum_width: f32,
    draw: impl FnOnce(&mut egui::Ui, f32),
) {
    if !response.enabled() {
        return;
    }
    use halljoy_mapping::combo_popup::halljoy_combo_item_height_v1;
    let scale = response.ctx.pixels_per_point();
    let anchor = (response.rect.height() * scale).round() as i32;
    let height = halljoy_combo_item_height_v1(anchor, 0, (28.0 * scale).round() as i32);
    egui::Popup::menu(response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(response.rect.width().max(minimum_width))
        .frame(
            Frame::new()
                .fill(PANEL)
                .stroke(Stroke::new(1.0 / scale, BORDER)),
        )
        .show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            draw(ui, height as f32 / scale);
        });
}

fn combo_item(ui: &mut egui::Ui, height: f32, selected: bool, label: &str) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label)
    });
    let scale = ui.ctx().pixels_per_point();
    let bounds = halljoy_mapping::combo_popup::row_caption_bounds(
        halljoy_mapping::ui_scene::Rect::new(0, 0, (rect.width() * scale).round() as i32,
            (height * scale).round() as i32),
        (scale * 96.0).round() as u32,
    );
    paint_combo_item(ui, rect, combo_pixels(rect, scale, bounds), label, response.hovered(), selected);
    response
}

fn paint_combo_item(
    ui: &egui::Ui, rect: Rect, label_bounds: Rect, label: &str, hot: bool, selected: bool,
) {
    use halljoy_mapping::{combo_popup::row_colors, ui_palette};
    let (fill, ink) = row_colors(
        ui_palette::colorref(ui_palette::ACCENT),
        ui_palette::colorref(ui_palette::TEXT),
        hot,
        selected,
        false,
    );
    let color = |value: u32| {
        let [red, green, blue, _] = value.to_le_bytes();
        Color32::from_rgb(red, green, blue)
    };
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, 0.0, color(fill));
    }
    if label_bounds.is_positive() && !label.is_empty() {
        paint_caption(ui.painter(), label_bounds, label, 13.0, color(ink), LEFT_CAPTION);
    }
}

fn paint_shared_gamepad_icon(
    painter: &egui::Painter,
    rect: egui::Rect,
    action: usize,
    style: usize,
    pressed: bool,
    padding: f32,
) {
    paint_remap_texture(
        painter,
        rect,
        GamepadTexture::Control {
            action,
            style,
            pressed,
            padding: padding.to_bits(),
        },
    )
}

fn paint_remap_power(painter: &egui::Painter, rect: egui::Rect, dpi: u32) {
    paint_remap_texture(painter, rect, GamepadTexture::Power { dpi });
}

fn paint_remap_texture(painter: &egui::Painter, rect: egui::Rect, glyph: GamepadTexture) {
    use halljoy_mapping::remap_icons::{GamepadIcon, power_glyph};

    let context = painter.ctx();
    let scale = context.pixels_per_point();
    let size = [
        (rect.width() * scale).round() as u32,
        (rect.height() * scale).round() as u32,
    ];
    let image_size = if matches!(glyph, GamepadTexture::Button { .. } | GamepadTexture::Chip { .. } | GamepadTexture::Field { .. }) {
        size.map(|length| length + 1)
    } else {
        size
    };
    let target = Rect::from_min_size(
        rect.min,
        Vec2::new(image_size[0] as f32 / scale, image_size[1] as f32 / scale),
    );
    // The rasterizer rounds the inset to physical pixels. Reuse identical frames.
    let key = match glyph {
        GamepadTexture::Control { action, style, pressed, padding } => {
            let inset = (f32::from_bits(padding) * size[0] as f32).round().max(1.0);
            (GamepadTexture::Control { action, style, pressed, padding: inset.to_bits() }, size)
        }
        _ => (glyph, size),
    };
    // Keep moving icons out of the static control cache.
    let animated = matches!(glyph, GamepadTexture::Control { padding, pressed, .. }
        if (pressed && padding == 0.075f32.to_bits())
            || (padding != 0.075f32.to_bits() && padding != 0.135f32.to_bits()));
    let id = egui::Id::new(("halljoy-gamepad-textures", animated));
    type Entries = HashMap<(GamepadTexture, [u32; 2]), egui::TextureHandle>;
    let cached = context.data_mut(|data| {
        data.get_temp_mut_or_default::<Entries>(id)
            .get(&key)
            .cloned()
    });
    let texture = if let Some(texture) = cached {
        texture
    } else {
        let pixels = match glyph {
            GamepadTexture::Control {
                action,
                style,
                pressed,
                padding,
            } => {
                let font = gamepad_icon_font();
                GamepadIcon::from_action(action).and_then(|icon| {
                    icon.rasterize(
                        size[0],
                        size[1],
                        style,
                        pressed,
                        f32::from_bits(padding),
                        font.as_ref(),
                    )
                })
            }
            GamepadTexture::Check { dpi, checked, enabled } => {
                use halljoy_mapping::{page_controls::{PaintPlan, Theme, halljoy_page_checkbox_plan_v1}, ui_scene};
                let bounds = ui_scene::Rect::new(0, 0, size[0] as i32, size[1] as i32);
                let mut plan = PaintPlan::default();
                halljoy_page_checkbox_plan_v1(&bounds, &Theme::default(), dpi, checked, enabled, &mut plan);
                plan.rasterize(bounds)
            }
            GamepadTexture::CurveReset { dpi, mouse, hot, pressed, enabled } => {
                let accent = if mouse { 0xffa658 } else { 0x00aaff };
                halljoy_mapping::configuration_layout::toolbar::reset_image(
                    size[0], size[1], dpi, accent, hot, pressed, enabled,
                )
            }
            GamepadTexture::ComboAction(icon, color) => icon.rasterize(size[0], size[1], color),
            GamepadTexture::Power { dpi } => power_glyph(size[0], size[1], dpi, [235; 3]),
            GamepadTexture::Combo {
                dpi,
                hot,
                arrow_hot,
                open,
            } => {
                use halljoy_mapping::ui_palette;
                let colors = [
                    ui_palette::PANEL,
                    ui_palette::CONTROL,
                    ui_palette::BORDER,
                    ui_palette::ACCENT,
                    ui_palette::MUTED,
                ]
                .map(ui_palette::colorref);
                halljoy_mapping::combo_popup::raster_face(
                    size[0],
                    size[1],
                    dpi,
                    colors,
                    hot,
                    arrow_hot,
                    f32::from(u8::from(open)),
                )
            }
            GamepadTexture::Field { focused } => {
                use halljoy_mapping::{
                    page_controls::{PaintPlan, halljoy_page_round_box_plan_v1},
                    ui_palette::{ACCENT, BORDER, PANEL, colorref},
                    ui_scene,
                };
                let bounds = ui_scene::Rect::new(0, 0, size[0] as i32, size[1] as i32);
                let mut plan = PaintPlan::default();
                halljoy_page_round_box_plan_v1(
                    &bounds, colorref(PANEL), colorref(if focused { ACCENT } else { BORDER }),
                    3.0, 255, &mut plan,
                );
                plan.rasterize(ui_scene::Rect::new(0, 0, image_size[0] as i32, image_size[1] as i32))
            }
            GamepadTexture::Button { enabled, .. } | GamepadTexture::Chip { enabled } => {
                let (hot, pressed, chip) = match glyph {
                    GamepadTexture::Button { hot, pressed, .. } => (hot, pressed, false),
                    _ => (false, false, true),
                };
                use halljoy_mapping::{
                    page_controls::{PaintPlan, Theme, halljoy_page_button_plan_v1},
                    ui_scene,
                };
                let bounds = ui_scene::Rect::new(0, 0, size[0] as i32, size[1] as i32);
                let mut plan = PaintPlan::default();
                halljoy_page_button_plan_v1(
                    &bounds,
                    &Theme::default(),
                    hot,
                    pressed,
                    enabled,
                    chip,
                    &mut plan,
                );
                let region = ui_scene::Rect::new(0, 0, image_size[0] as i32, image_size[1] as i32);
                plan.rasterize(region)
            }
        };
        let Some(pixels) = pixels else {
            return;
        };
        let image = egui::ColorImage::from_rgba_premultiplied(
            image_size.map(|n| n as usize),
            pixels.data(),
        );
        let texture =
            context.load_texture("HallJoy gamepad icon", image, egui::TextureOptions::LINEAR);
        context.data_mut(|data| {
            let entries = data.get_temp_mut_or_default::<Entries>(id);
            if entries.len() >= (if animated { 32 } else { 512 }) {
                entries.clear();
            }
            entries.insert(key, texture.clone());
        });
        texture
    };
    painter.image(
        texture.id(),
        target,
        egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
}

fn bgra_texture(
    painter: &egui::Painter,
    name: &'static str,
    dimensions: [u32; 2],
    source: &[u8],
) -> egui::TextureHandle {
    let context = painter.ctx();
    let id = egui::Id::new(name);
    let existing = context.data(|data| data.get_temp::<egui::TextureHandle>(id));
    existing.unwrap_or_else(|| {
        let rgba = source
            .chunks_exact(4)
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect::<Vec<_>>();
        let image = egui::ColorImage::from_rgba_premultiplied(
            dimensions.map(|dimension| dimension as usize),
            &rgba,
        );
        let texture = context.load_texture(name, image, egui::TextureOptions::LINEAR);
        context.data_mut(|data| data.insert_temp(id, texture.clone()));
        texture
    })
}

fn paint_mouse_shell(painter: &egui::Painter, body: Rect, glow: f32) {
    use halljoy_mapping::{mouse_preview::mouse_shell, preview_glow::mouse_glow};

    let uv = Rect::from_min_max(Pos2::ZERO, pos(1.0, 1.0));
    if let Some((size, source)) = mouse_shell() {
        let contour = bgra_texture(painter, "HallJoy mouse contour", size, source);
        painter.image(contour.id(), body, uv, Color32::WHITE);
    }
    if glow > 0.0
        && let Some((info, source)) = mouse_glow()
    {
        let halo = bgra_texture(
            painter,
            "HallJoy mouse glow",
            [info.width, info.height],
            source,
        );
        let pad = info.padding as f32;
        let size = Vec2::new(
            info.width as f32 - 2.0 * pad,
            info.height as f32 - 2.0 * pad,
        );
        painter.image(
            halo.id(),
            body.expand2(body.size() * (Vec2::splat(pad) / size)),
            uv,
            Color32::WHITE.gamma_multiply(glow),
        );
    }
}

fn paint_mouse_slot(
    painter: &egui::Painter,
    rect: Rect,
    slot: usize,
    depth: f32,
    plan: &halljoy_mapping::keyboard_paint::KeyPaintPlan,
    hover: f32,
) {
    let pixel = 1.0 / painter.ctx().pixels_per_point();
    let face = rect.shrink(0.65 * pixel);
    if !face.is_positive() {
        return;
    }
    let radius = face.width().min(face.height()) * 0.21;
    let wheel = slot >= 5;
    let inactive = BORDER.lerp_to_gamma(color32(halljoy_mapping::ui_palette::MUTED), 0.34);
    if depth > 0.0 {
        let painter = if wheel && depth < 1.0 {
            painter.with_clip_rect(Rect::from_min_max(
                pos(face.left(), face.bottom() - face.height() * depth),
                face.max,
            ))
        } else {
            painter.clone()
        };
        painter.rect_filled(face, radius, ACCENT.gamma_multiply(0.4));
    }
    let outline = inactive.lerp_to_gamma(ACCENT, depth);
    painter.rect_stroke(
        face,
        radius,
        Stroke::new(pixel, outline),
        egui::StrokeKind::Middle,
    );
    if hover > 0.0 {
        let green = Color32::from_rgb(60, 200, 120).gamma_multiply(hover);
        painter.rect_stroke(
            face,
            radius,
            Stroke::new(pixel * 1.6, green),
            egui::StrokeKind::Middle,
        );
    }
    if plan.icon_count == 0 {
        paint_caption(
            painter,
            rect.shrink2(Vec2::new(2.0, 1.0) * pixel),
            halljoy_mapping::mouse_preview::CAPTIONS[slot],
            plan.label_px as f32 * pixel,
            Color32::from_gray(235),
            CENTER_CAPTION,
        );
    }
}

fn paint_keyboard_case(painter: &egui::Painter, bounds: Rect, radius: f32, glow: f32) {
    let pixel = 1.0 / painter.ctx().pixels_per_point();
    if bounds.width().min(bounds.height()) <= pixel {
        return;
    }
    let outline = bounds.shrink(pixel * 0.5);
    let radius = radius.min(outline.width().min(outline.height()) * 0.5);
    painter.rect_stroke(
        bounds,
        radius,
        Stroke::new(pixel, BORDER),
        egui::StrokeKind::Inside,
    );
    if glow <= 0.0 || radius <= 0.0 {
        return;
    }

    let (info, source) = halljoy_mapping::preview_glow::keyboard_case_glow();
    let texture = bgra_texture(
        painter,
        "HallJoy keyboard case glow",
        [info.width, info.height],
        source,
    );

    let pad = radius * info.padding as f32 / (info.slice - info.padding) as f32;
    let slice = info.slice as f32 / info.width as f32;
    let uv = [0.0, slice, 1.0 - slice, 1.0];
    let x = [
        outline.left() - pad,
        outline.left() + radius,
        outline.right() - radius,
        outline.right() + pad,
    ];
    let y = [
        outline.top() - pad,
        outline.top() + radius,
        outline.bottom() - radius,
        outline.bottom() + pad,
    ];
    let tint = Color32::WHITE.gamma_multiply(glow);
    let mut mesh = egui::Mesh::with_texture(texture.id());
    for row in 0..3 {
        for column in 0..3 {
            if (row == 1 && column == 1) || x[column] >= x[column + 1] || y[row] >= y[row + 1] {
                continue;
            }
            mesh.add_rect_with_uv(
                Rect::from_min_max(pos(x[column], y[row]), pos(x[column + 1], y[row + 1])),
                Rect::from_min_max(pos(uv[column], uv[row]), pos(uv[column + 1], uv[row + 1])),
                tint,
            );
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn paint_override(painter: &egui::Painter, origin: Pos2, pixels: f32, selected: bool,
    gear: halljoy_mapping::remap_scene::Gear) {
    if gear.hole <= 0. { return; }
    let point = |[x,y]: [f32;2]| origin + Vec2::new(x, y) / pixels;
    let center = point(gear.center);
    let points = gear.points.map(point);
    let color = if selected { Color32::from_rgb(255,190,40) } else { Color32::from_rgb(255,170,0) };
    let stroke = Stroke::new(1.2 / pixels, Color32::from_rgba_unmultiplied(15,15,15,220));
    // The six teeth are concave. Use a center fan, not a convex fill.
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, color);
    for (i, &v) in points.iter().enumerate() {
        mesh.colored_vertex(v, color);
        mesh.add_triangle(0, i as u32+1, ((i+1)%points.len()) as u32+1);
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.add(egui::Shape::closed_line(points.to_vec(), stroke));
    painter.circle(center, gear.hole / pixels, Color32::from_gray(28), stroke);
}

fn paint_key(
    painter: &egui::Painter,
    rect: Rect,
    key: &Key,
    pixels: f32,
    [notch_x, notch_y]: [i32; 2],
    plan: &halljoy_mapping::keyboard_paint::KeyPaintPlan,
    selection: f32,
    flash: f32,
    hover: f32,
) {
    let point = |x: i32, y: i32| rect.min + Vec2::new(x as f32 / pixels, y as f32 / pixels);
    let notch = notch_x as f32 / pixels;
    let outer_split = rect.top() + notch_y as f32 / pixels;
    let hot = Color32::from_rgb(255, 170, 90);
    let border_color = Color32::from_gray(70).lerp_to_gamma(hot, selection);
    let outer = Color32::from_gray(34);
    let inner = Color32::from_gray(28);
    let body = Rect::from_min_max(
        point(plan.inner.left, plan.inner.top),
        point(plan.inner.right, plan.inner.bottom),
    );
    let body_split =
        (outer_split - (body.top() - rect.top())).clamp(body.top(), body.bottom().max(body.top()));
    let stroke = Stroke::new(1.0 / pixels, border_color);
    let paint_depth = |area: Rect| {
        if area.is_positive() {
            painter.rect_filled(area, 0.0, inner);
            let clip = painter.with_clip_rect(area);
            let edge = body.top() + plan.whole_rows / pixels;
            if plan.whole_rows > 0.0 {
                clip.rect_filled(
                    Rect::from_min_max(body.min, pos(body.right(), edge)),
                    0.0,
                    ACCENT,
                );
            }
            if plan.partial_row > 0.002 {
                clip.rect_filled(
                    Rect::from_min_max(
                        pos(body.left(), edge),
                        pos(body.right(), edge + 1.0 / pixels),
                    ),
                    0.0,
                    ACCENT.gamma_multiply(plan.partial_row),
                );
            }
            if flash > 0.01 && plan.whole_rows > 0. {
                let bottom = edge + if plan.partial_row > 0.002 { 1. / pixels } else { 0. };
                let mut mesh = egui::Mesh::default();
                let white = Color32::from_white_alpha((flash * 200.).round() as u8);
                mesh.colored_vertex(body.left_top(), white);
                mesh.colored_vertex(body.right_top(), white);
                mesh.colored_vertex(pos(body.left(), bottom), Color32::TRANSPARENT);
                mesh.colored_vertex(pos(body.right(), bottom), Color32::TRANSPARENT);
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(1, 3, 2);
                clip.add(mesh);
            }
        }
    };
    if notch_x != 0 {
        painter.rect_filled(
            Rect::from_min_max(rect.min, pos(rect.right(), outer_split)),
            0.0,
            outer,
        );
        painter.rect_filled(
            Rect::from_min_max(pos(rect.left() + notch, outer_split), rect.max),
            0.0,
            outer,
        );
        paint_depth(Rect::from_min_max(body.min, pos(body.right(), body_split)));
        paint_depth(Rect::from_min_max(
            pos(body.left() + notch, body_split),
            body.max,
        ));
        let body_bounds = halljoy_mapping::ui_scene::Rect::new(
            0,
            0,
            (rect.width() * pixels).round() as i32,
            (rect.height() * pixels).round() as i32,
        );
        let contour = halljoy_mapping::keyboard_paint::key_outline(body_bounds, notch_x, notch_y);
        painter.add(egui::Shape::closed_line(
            contour.into_iter().map(|[x, y]| point(x, y)).collect(),
            stroke,
        ));
    } else {
        painter.rect(rect, 0.0, outer, stroke, egui::StrokeKind::Inside);
        paint_depth(body);
    }
    if selection > 0.001 {
        let clip = painter.with_clip_rect(rect);
        for (width, alpha) in [(7., 38.), (4., 70.), (2., 120.)] {
            let glow = Stroke::new(width / pixels, hot.gamma_multiply(alpha * selection / 255.));
            if notch_x == 0 {
                clip.rect_stroke(rect, 0., glow, egui::StrokeKind::Middle);
            } else {
                let bounds = halljoy_mapping::ui_scene::Rect::new(0, 0,
                    (rect.width() * pixels).round() as i32, (rect.height() * pixels).round() as i32);
                let outline = halljoy_mapping::keyboard_paint::key_outline(bounds, notch_x, notch_y);
                clip.add(egui::Shape::closed_line(
                    outline.into_iter().map(|[x,y]|point(x,y)).collect(), glow,
                ));
            }
        }
    }
    if hover > 0.0 && rect.is_positive() {
        let green = Color32::from_rgb(60, 200, 120).gamma_multiply(hover);
        let inset = plan.inner.left.min(2);
        let stroke = Stroke::new(3.0 / pixels, green);
        let hover_bounds = rect.shrink(inset as f32 / pixels);
        if notch_x == 0 {
            painter.rect_stroke(hover_bounds, 0.0, stroke, egui::StrokeKind::Middle);
        } else {
            let outline = halljoy_mapping::keyboard_paint::key_outline(
                halljoy_mapping::ui_scene::Rect::new(
                    inset, inset, (rect.width() * pixels).round() as i32 - inset,
                    (rect.height() * pixels).round() as i32 - inset,
                ),
                notch_x, notch_y - 2 * inset,
            );
            painter.add(egui::Shape::closed_line(
                outline.into_iter().map(|[x, y]| point(x, y)).collect(), stroke,
            ));
        }
    }
    if plan.icon_count == 0 && body.is_positive() {
        let label = Rect::from_min_max(body.min + Vec2::new(notch, 0.0), body.max);
        painter.with_clip_rect(label).text(
            label.center(),
            egui::Align2::CENTER_CENTER,
            &key.label,
            egui::FontId::proportional(plan.label_px as f32 / pixels),
            Color32::from_gray(235),
        );
    }
}

fn pos(x: f32, y: f32) -> Pos2 {
    Pos2::new(x, y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput};

    #[test]
    fn drag_prediction_matches_saved_action_order() {
        let mut original = ProfileDocument::default();
        for (pad, action, hid) in [(0, 10, 41), (1, 13, 41), (1, 11, 42)] {
            original.drop_binding(pad, action, 0, hid, false, false).unwrap();
        }
        let configs = original.configurations().unwrap();
        for (source, ctrl, shift) in [
            (0, false, false), (0, false, true), (42, false, false),
            (42, true, false), (42, false, true),
        ] {
            let mods = Modifiers { ctrl, shift, ..Modifiers::NONE };
            let area = Rect::from_min_size(pos(20.0, 70.0), Vec2::splat(22.0));
            let drag = Drag::new(1, 11, source, area, 1.5);
            let indexes: Vec<_> = configs[..2].iter().map(ActionIndex::new).collect();
            let masks = remap_index::masks(&indexes, 41);
            let (badge, reverse) = drag.destination(&configs[..2], masks, false, 41, mods);
            let (mixed, _) = drag.destination(&configs[..2], masks, true, 41, mods);
            assert_eq!(mixed.count, (badge.count + 1).min(4));
            assert_eq!(mixed.slot, badge.slot);
            let mut doc = original.clone();
            assert!(doc.drop_binding(1, 11, source, 41, ctrl, shift).unwrap());
            let saved = doc.configurations().unwrap();
            let shown: Vec<_> = saved[..2].iter().enumerate()
                .flat_map(|(pad, cfg)| ProfileDocument::actions(cfg, 41).map(move |a| (pad, a)))
                .take(4).collect();
            assert_eq!(badge.count as usize, shown.len());
            assert_eq!(shown[badge.slot as usize], (1, 11));
            assert_eq!(reverse, ProfileDocument::actions(&saved[1], 42).find(|&a| a == 13));
        }
    }

    #[test]
    fn caption_keeps_its_mask_during_a_color_transition() {
        let context = egui::Context::default();
        let frame = |color| {
            context.run(RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(54.0, 24.0), Sense::hover());
                    assert!(caption_width(ui.painter(), "Gamepad Tester", 14.0) > 54);
                    paint_caption(
                        ui.painter(),
                        rect,
                        "Gamepad Tester",
                        14.0,
                        color,
                        CENTER_CAPTION,
                    );
                });
            })
        };
        assert!(!frame(Color32::WHITE).textures_delta.set.is_empty());
        assert!(frame(ACCENT).textures_delta.set.is_empty());
    }

    #[test]
    fn shared_combo_keeps_search_open_and_closes_after_selection_or_anchor_click() {
        let context = egui::Context::default();
        let mut query = String::new();
        let mut selected = false;
        let mut button = Pos2::ZERO;
        let mut field = Pos2::ZERO;
        let mut row = Pos2::ZERO;
        let mut popup_id = egui::Id::NULL;
        let mut frame = |events| {
            let _ = context.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(420.0, 320.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let (bounds, _) =
                            ui.allocate_exact_size(Vec2::new(140.0, 24.0), Sense::hover());
                        let anchor = combo_face(ui, bounds, "test-selector", "Default");
                        button = anchor.rect.center();
                        popup_id = egui::Popup::default_response_id(&anchor);
                        combo_popup(&anchor, 140.0, |ui, height| {
                            field = ui.text_edit_singleline(&mut query).rect.center();
                            let item = combo_item(ui, height, false, "Profile");
                            assert_eq!(item.rect.height(), anchor.rect.height());
                            let another = combo_item(ui, height, false, "Another profile");
                            assert_eq!(another.rect.top(), item.rect.bottom());
                            row = item.rect.center();
                            if item.clicked() {
                                selected = true;
                                ui.close();
                            }
                        });
                    });
                },
            );
            let open = egui::Popup::is_id_open(&context, popup_id);
            (button, field, row, open, selected, query.clone())
        };
        let click = |at, pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        let (button, ..) = frame(vec![]);
        frame(click(button, true));
        assert!(frame(click(button, false)).3);
        let (_, field, _, _, _, _) = frame(vec![]);
        frame(click(field, true));
        assert!(frame(click(field, false)).3);
        let (_, _, row, open, _, query) = frame(vec![Event::Text("P".into())]);
        assert!(open);
        assert_eq!(query, "P");
        frame(click(row, true));
        let (_, _, _, _, selected, _) = frame(click(row, false));
        assert!(selected);
        assert!(!frame(vec![]).3);
        frame(click(button, true));
        assert!(frame(click(button, false)).3);
        frame(click(button, true));
        assert!(!frame(click(button, false)).3);
    }

    #[test]
    fn keyboard_case_reuses_the_glow_texture_at_new_sizes_and_opacities() {
        let context = egui::Context::default();
        let draw = |width, opacity| {
            context.run(RawInput::default(), |ctx| {
                let painter = ctx.layer_painter(egui::LayerId::background());
                paint_keyboard_case(
                    &painter,
                    Rect::from_min_size(pos(20.0, 20.0), Vec2::new(width, 120.0)),
                    5.0,
                    opacity,
                );
            })
        };
        let glow_mesh = |output: &egui::FullOutput| {
            output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Mesh(mesh) if mesh.indices.len() == 8 * 6 => Some(mesh.texture_id),
                _ => None,
            })
        };
        assert_eq!(glow_mesh(&draw(300.0, 0.0)), None);
        let first = draw(300.0, 1.0);
        let id = glow_mesh(&first).expect("eight textured patches around the case");
        assert!(
            first
                .textures_delta
                .set
                .iter()
                .any(|(texture, _)| *texture == id)
        );
        let resized = draw(450.0, 0.5);
        assert_eq!(glow_mesh(&resized), Some(id));
        assert!(
            !resized
                .textures_delta
                .set
                .iter()
                .any(|(texture, _)| *texture == id)
        );
    }

    #[test]
    #[ignore = "launches the native engine; run in an isolated Linux test session"]
    fn remap_pointer_gesture_updates_the_profile_on_disk() {
        let root = std::env::temp_dir().join(format!("halljoy-window-test-{}", std::process::id()));
        let store = Store::at(root.clone()).unwrap();
        let mut app = open_app(
            store,
            Source::Auto,
            "Default".into(),
            vec!["Default".into()],
        )
        .unwrap();
        let original = app.layout;
        app.live.layout = Some("GravaStar Mercury V75 Pro ANSI");
        app.live.assignments = Some(std::sync::Arc::from([(4, 7), (7, 4), (26, 0)]));
        app.layout = layout_for(&app.catalog, &app.document, app.live.layout, false);
        app.refresh_assignments();
        let base = &app.catalog.items[app.layout];
        let index = base.keys.iter().position(|k| k.hid == 4).unwrap();
        assert_eq!(app.assigned.as_ref().unwrap().keys[index].hid, 7);
        assert_eq!(base.keys[index].hid, 4);
        app.layout = original;
        app.live.assignments = None;
        app.live.layout = None;
        app.refresh_assignments();
        assert!(app.assigned.is_none());
        app.live.depths = None;
        let ctx = egui::Context::default();
        fn frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>) -> egui::FullOutput {
            frame_at(ctx, app, 850.0, events)
        }
        fn frame_at(
            ctx: &egui::Context,
            app: &mut App,
            width: f32,
            events: Vec<Event>,
        ) -> egui::FullOutput {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 870.0))),
                    events,
                    ..Default::default()
                },
                |context| app.draw(context),
            )
        }
        let press = |pos, button, pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut document = app.document.clone();
        document.set("Main", "VirtualGamepads", 2);
        app.save(document).unwrap();
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![]);
        let esc_center = |app: &App| {
            let index = app.catalog.items[app.layout]
                .keys
                .iter()
                .position(|key| key.hid == 41)
                .unwrap();
            let bounds = app.key_regions[index].bounds;
            pos(
                (bounds.left + bounds.right) as f32 * 0.5,
                (bounds.top + bounds.bottom) as f32 * 0.5,
            )
        };
        let keyboard = esc_center(&app);
        let rebuilt = app.preview_cache.rebuilds;
        frame(&ctx, &mut app, vec![]);
        assert_eq!(app.preview_cache.rebuilds, rebuilt);
        for pad in 0..2_usize {
            let item = if pad == 0 {
                egui::Id::new(("gamepad-control", 13_usize))
            } else {
                egui::Id::new(("gamepad-control", pad, 13_usize))
            };
            let palette = ctx.read_response(item).unwrap().rect.center();
            frame(&ctx, &mut app, vec![Event::PointerMoved(palette)]);
            frame(
                &ctx,
                &mut app,
                vec![press(palette, PointerButton::Primary, true)],
            );
            frame(&ctx, &mut app, vec![Event::PointerMoved(keyboard)]);
            assert_eq!(
                app.drag.map(|drag| drag.pad),
                Some(pad),
                "palette position {palette:?}"
            );
            frame(
                &ctx,
                &mut app,
                vec![press(keyboard, PointerButton::Primary, false)],
            );
            let saved = app.store.read("Default").unwrap().configurations().unwrap();
            assert_eq!(
                ProfileDocument::actions(&saved[pad], 41).collect::<Vec<_>>(),
                vec![13]
            );
        }
        frame_at(&ctx, &mut app, 400.0, vec![]);
        let resized_key = esc_center(&app);
        assert!(app.preview_cache.rebuilds > rebuilt);
        assert!(resized_key.x < keyboard.x && resized_key.y < keyboard.y);
        frame_at(
            &ctx,
            &mut app,
            400.0,
            vec![press(resized_key, PointerButton::Secondary, true)],
        );
        frame_at(
            &ctx,
            &mut app,
            400.0,
            vec![press(resized_key, PointerButton::Secondary, false)],
        );
        let saved = app.store.read("Default").unwrap().configurations().unwrap();
        assert!(ProfileDocument::actions(&saved[0], 41).next().is_none());
        assert_eq!(ProfileDocument::actions(&saved[1], 41).next(), Some(13));
        assert!(app.removal.is_some());
        for down in [true, false] {
            frame_at(&ctx, &mut app, 400.0, vec![press(resized_key, PointerButton::Secondary, down)]);
        }
        let saved = app.store.read("Default").unwrap().configurations().unwrap();
        assert!(
            saved
                .iter()
                .all(|pad| ProfileDocument::actions(pad, 41).next().is_none())
        );
        // A four-way key has two bindings on pad one, one on pad two and a note.
        // The saved profile must retain everything the pointer missed.
        let original = app.document.clone();
        let mut mixed = original.clone();
        for (pad, action) in [(0, 0), (0, 8), (1, 13)] {
            mixed.drop_binding(pad, action, 0, 41, false, true).unwrap();
        }
        mixed.set("Midi", "Enabled", 1);
        assert!(midi::apply_drop(&mut mixed, 0, 41, 61, false, false));
        app.save(mixed).unwrap();
        for _ in 0..2 {
            frame(&ctx, &mut app, vec![]);
        }
        let click = |app: &mut App, horizontal: f32, vertical: f32| {
            let layout = &app.catalog.items[app.layout];
            let idx = layout.keys.iter().position(|k| k.hid == 41).unwrap();
            let key = app.key_regions[idx].bounds;
            let position = esc_center(app) + Vec2::new(
                key.width() as f32 * horizontal, key.height() as f32 * vertical,
            );
            frame(&ctx, app, vec![Event::PointerMoved(position)]);
            for down in [true, false] {
                frame(&ctx, app, vec![press(position, PointerButton::Secondary, down)]);
            }
            app.store.read("Default").unwrap()
        };
        let saved = click(&mut app, 0.25, -0.25);
        let config = saved.configurations().unwrap();
        assert!(ProfileDocument::actions(&config[0], 41).eq([0]));
        assert!(ProfileDocument::actions(&config[1], 41).eq([13]));
        assert_eq!(saved.get("Midi", "K41"), Some("61"));
        let saved = click(&mut app, 0., 0.25);
        let config = saved.configurations().unwrap();
        assert!(ProfileDocument::actions(&config[0], 41).eq([0]));
        assert!(ProfileDocument::actions(&config[1], 41).eq([13]));
        assert_eq!(saved.get("Midi", "K41"), Some("0"));
        let saved = click(&mut app, 0.25, 0.);
        let config = saved.configurations().unwrap();
        assert!(ProfileDocument::actions(&config[0], 41).eq([0]));
        assert!(ProfileDocument::actions(&config[1], 41).next().is_none());
        // A MIDI swap must persist both endpoints and animate both notes.
        let mut piano = original.clone();
        piano.set("Midi", "Enabled", 1);
        assert!(midi::apply_drop(&mut piano, 0, 41, 61, false, false));
        assert!(midi::apply_drop(&mut piano, 0, 4, 68, false, false));
        piano.set_keyboard_override(4, true).unwrap();
        app.save(piano).unwrap();
        frame(&ctx, &mut app, vec![]);
        let source = esc_center(&app);
        let a = app.catalog.items[app.layout].keys.iter().position(|k| k.hid == 4).unwrap();
        assert!(app.preview_cache.gears[a].0);
        let bounds = app.key_regions[a].bounds;
        let dest = pos((bounds.left + bounds.right) as f32 * 0.5,
            (bounds.top + bounds.bottom) as f32 * 0.5);
        frame(&ctx, &mut app, vec![Event::PointerMoved(source)]);
        frame(&ctx, &mut app, vec![press(source, PointerButton::Primary, true)]);
        frame(&ctx, &mut app, vec![Event::PointerMoved(dest)]);
        assert_eq!(app.drag.and_then(Drag::note), Some(61));
        frame(&ctx, &mut app, vec![press(dest, PointerButton::Primary, false)]);
        let saved = app.store.read("Default").unwrap();
        assert_eq!(saved.get("Midi", "K4"), Some("61"));
        assert_eq!(saved.get("Midi", "K41"), Some("68"));
        assert_eq!(app.landings[0].unwrap().target, 4);
        assert_eq!(app.landings[1].unwrap().target, 41);

        app.tab = Tab::Configuration;
        frame(&ctx, &mut app, vec![]);
        for _ in 0..2 {
            frame(&ctx, &mut app, vec![press(dest, PointerButton::Primary, true)]);
            frame(&ctx, &mut app, vec![press(dest, PointerButton::Primary, false)]);
            assert_eq!(app.key, Some(4));
            assert_eq!(app.preview_cache.spin.hid, 4);
        }
        let background = pos(3., dest.y);
        frame(&ctx, &mut app, vec![Event::PointerMoved(background)]);
        for down in [true, false] {
            frame(&ctx, &mut app, vec![press(background, PointerButton::Primary, down)]);
        }
        assert_eq!(app.key, None);
        app.tab = Tab::Remap;
        app.save(original).unwrap();
        assert!(app.removal.is_none());

        let mut global = app.store.read("Default").unwrap();
        app.mouse.visible = true;
        app.mouse.write(&mut global);
        app.save(global).unwrap();
        for _ in 0..18 {
            frame(&ctx, &mut app, vec![]);
        }
        assert!(MouseSettings::read(&app.store.read("Default").unwrap()).visible);
        let mouse_button = |app: &App| {
            let key_count = app.catalog.items[app.layout].keys.len();
            assert_eq!(app.key_regions.len(), key_count + 7);
            let bounds = app.key_regions[key_count].bounds;
            pos(
                (bounds.left + bounds.right) as f32 * 0.5,
                (bounds.top + bounds.bottom) as f32 * 0.5,
            )
        };
        let mouse = mouse_button(&app);
        let palette = ctx
            .read_response(egui::Id::new(("gamepad-control", 13_usize)))
            .unwrap()
            .rect
            .center();
        frame(&ctx, &mut app, vec![Event::PointerMoved(palette)]);
        frame(
            &ctx,
            &mut app,
            vec![press(palette, PointerButton::Primary, true)],
        );
        frame(&ctx, &mut app, vec![Event::PointerMoved(mouse)]);
        assert!(app.drag.is_some());
        frame(
            &ctx,
            &mut app,
            vec![press(mouse, PointerButton::Primary, false)],
        );
        let hid = halljoy_mapping::mouse_preview::FIRST_HID;
        let actions = |app: &App| {
            let saved = app.store.read("Default").unwrap().configurations().unwrap();
            ProfileDocument::actions(&saved[0], hid).collect::<Vec<_>>()
        };
        assert_eq!(actions(&app), [13]);
        let release = app.landings[0].expect("early release").drag.pose;
        frame(&ctx, &mut app, vec![]);
        let next = app.landings[0].expect("still moving").drag.pose;
        assert!(next.size < release.size);
        assert!(next.y < release.y);
        // Start another binding before the first animation finishes.
        let other = ctx.read_response(egui::Id::new(("gamepad-control", 10_usize)))
            .unwrap().rect.center();
        let esc = esc_center(&app);
        frame(&ctx, &mut app, vec![Event::PointerMoved(other)]);
        frame(&ctx, &mut app, vec![press(other, PointerButton::Primary, true)]);
        frame(&ctx, &mut app, vec![Event::PointerMoved(esc)]);
        assert_eq!(app.drag.unwrap().action, 10);
        frame(&ctx, &mut app, vec![]);
        assert!(app.drag.unwrap().pose.size < 46.0);
        frame(&ctx, &mut app, vec![press(esc, PointerButton::Primary, false)]);
        for _ in 0..32 {
            frame(&ctx, &mut app, vec![]);
        }
        assert!(app.landings.iter().all(Option::is_none));
        frame(&ctx, &mut app, vec![Event::PointerMoved(esc)]);
        frame(&ctx, &mut app, vec![press(esc, PointerButton::Primary, true)]);
        frame(&ctx, &mut app, vec![Event::PointerMoved(mouse)]);
        assert_eq!(app.drag.unwrap().source, 41);
        frame(&ctx, &mut app, vec![press(mouse, PointerButton::Primary, false)]);
        assert_eq!(actions(&app), [10]);
        assert_eq!(app.landings[0].unwrap().target, hid);
        assert_eq!(app.landings[1].unwrap().target, 41);
        assert_eq!(app.landings[1].unwrap().drag.action, 13);
        assert!(ProfileDocument::actions(&app.configs[0], 41).eq([13]));
        frame_at(&ctx, &mut app, 400.0, vec![]);
        let resized_mouse = mouse_button(&app);
        assert!(resized_mouse.x < mouse.x);
        frame_at(
            &ctx,
            &mut app,
            400.0,
            vec![press(resized_mouse, PointerButton::Secondary, true)],
        );
        frame_at(
            &ctx,
            &mut app,
            400.0,
            vec![press(resized_mouse, PointerButton::Secondary, false)],
        );
        assert!(actions(&app).is_empty());

        let mut document = ProfileDocument::default();
        app.mouse.visible = false;
        document.set("Main", "MouseToStickEnabled", 1);
        app.save(document).unwrap();
        app.tab = Tab::Mouse;
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![]);
        let field = app.typing[0];
        let number = ctx.read_response(field).unwrap().rect.center();
        frame(&ctx, &mut app, vec![Event::PointerMoved(number)]);
        frame(&ctx, &mut app, vec![press(number, PointerButton::Primary, true)]);
        frame(&ctx, &mut app, vec![press(number, PointerButton::Primary, false)]);
        assert!(ctx.memory(|memory| memory.has_focus(field)));
        frame(&ctx, &mut app, vec![Event::Text("345".into())]);
        frame(&ctx, &mut app, vec![Event::Key {
            key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        let stored = app.store.read("Default").unwrap();
        assert_eq!(stored.get("Main", "MouseToStickSensitivity"), Some("3450"));
        assert!(!MouseSettings::read(&stored).visible);
        for (text, expected) in [("-5", "3450"), ("801", "3450"), ("12.5", "3450"), ("9", "3450"), ("125", "1250")] {
            frame(&ctx, &mut app, vec![]);
            let number = ctx.read_response(app.typing[0]).unwrap().rect.center();
            frame(&ctx, &mut app, vec![Event::PointerMoved(number)]);
            frame(&ctx, &mut app, vec![press(number, PointerButton::Primary, true)]);
            frame(&ctx, &mut app, vec![press(number, PointerButton::Primary, false)]);
            frame(&ctx, &mut app, vec![Event::Text(text.into())]);
            frame(&ctx, &mut app, vec![Event::Key {
                key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false,
                modifiers: Modifiers::NONE,
            }]);
            let current = app.store.read("Default").unwrap();
            assert_eq!(current.get("Main", "MouseToStickSensitivity"), Some(expected), "{text}");
        }

        app.tab = Tab::Configuration;
        app.key = None;
        frame(&ctx, &mut app, vec![]);
        let drag_start = |app: &mut App, key| {
            let shown = frame(&ctx, app, vec![]);
            let graph = shown
                .shapes
                .into_iter()
                .find_map(|shape| match shape.shape {
                    egui::Shape::Rect(rect) if (rect.rect.size() - Vec2::new(505.6, 145.6)).length() < 0.01 => {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .expect("keyboard curve plot");
            let curve = app.document.keyboard_curve(key).unwrap();
            let start = curve.points[0];
            let from = pos(
                graph.left() + graph.width() * start.x,
                graph.bottom() - graph.height() * start.y,
            );
            let to = pos(graph.left() + graph.width() * 0.21, graph.bottom() - 13.0);
            frame(&ctx, app, vec![Event::PointerMoved(from)]);
            frame(&ctx, app, vec![press(from, PointerButton::Primary, true)]);
            frame(&ctx, app, vec![Event::PointerMoved(to)]);
            assert_eq!(
                app.document.keyboard_curve(key).unwrap().points,
                curve.points
            );
            frame(&ctx, app, vec![press(to, PointerButton::Primary, false)]);
            let saved = app
                .store
                .read("Default")
                .unwrap()
                .keyboard_curve(key)
                .unwrap();
            assert!((saved.points[0].x - 0.21).abs() < 0.01);
            assert!(saved.points[0].y > 0.05);
            saved
        };
        let updated_global = drag_start(&mut app, None);
        let mut document = app.document.clone();
        document.set_keyboard_override(4, true).unwrap();
        let mut separate = document.keyboard_curve(Some(4)).unwrap();
        separate.points[0].x = 0.13;
        document.set_keyboard_curve(Some(4), separate);
        app.save(document).unwrap();
        app.key = Some(4);
        drag_start(&mut app, Some(4));
        assert_eq!(
            app.document.keyboard_curve(None).unwrap().points,
            updated_global.points
        );
        assert!(app.keyboard_history.peek(0, false).is_some());
        assert!(app.keyboard_history.peek(4, false).is_some());

        use halljoy_mapping::{configuration_bindings::Action, gamepad_profile::CurveTarget};
        let stick = Action { pad: 0, action: 1 };
        let trigger = Action { pad: 1, action: 8 };
        let mut document = app.document.clone();
        document.set("Main", "VirtualGamepads", 2);
        document.drop_binding(0, 1, 0, 4, false, false).unwrap();
        document.drop_binding(1, 8, 0, 4, false, false).unwrap();
        document
            .set_separate_binding_curves(4, true, &[stick, trigger])
            .unwrap();
        app.save(document).unwrap();
        let shown = frame(&ctx, &mut app, vec![]);
        assert_eq!(app.curve_action, Some(stick));
        let active_row = shown
            .shapes
            .into_iter()
            .find_map(|shape| match shape.shape {
                egui::Shape::Rect(rect) if rect.rect.size() == Vec2::new(64.0, 32.0) => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("active binding curve row");
        let next = active_row.center() + Vec2::new(0.0, 36.0);
        frame(&ctx, &mut app, vec![Event::PointerMoved(next)]);
        frame(
            &ctx,
            &mut app,
            vec![press(next, PointerButton::Primary, true)],
        );
        frame(
            &ctx,
            &mut app,
            vec![press(next, PointerButton::Primary, false)],
        );
        let shown = frame(&ctx, &mut app, vec![]);
        assert_eq!(app.curve_action, Some(trigger));
        let graph = shown
            .shapes
            .into_iter()
            .find_map(|shape| match shape.shape {
                egui::Shape::Rect(rect) if (rect.rect.size() - Vec2::new(505.6, 145.6)).length() < 0.01 => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("action curve plot");
        let trigger_target = CurveTarget::Binding(4, trigger);
        let before = app.document.curve_for(trigger_target).unwrap();
        let start = before.points[0];
        let from = pos(
            graph.left() + graph.width() * start.x,
            graph.bottom() - graph.height() * start.y,
        );
        let to = pos(graph.left() + graph.width() * 0.31, graph.bottom() - 13.0);
        frame(&ctx, &mut app, vec![Event::PointerMoved(from)]);
        frame(
            &ctx,
            &mut app,
            vec![press(from, PointerButton::Primary, true)],
        );
        frame(&ctx, &mut app, vec![Event::PointerMoved(to)]);
        frame(
            &ctx,
            &mut app,
            vec![press(to, PointerButton::Primary, false)],
        );
        let updated = app.store.read("Default").unwrap();
        assert!((updated.curve_for(trigger_target).unwrap().points[0].x - 0.31).abs() < 0.01);
        assert!(updated.curve_for(CurveTarget::Binding(4, stick)).unwrap() == before);
        assert!(
            app.keyboard_history
                .peek(trigger_target.history_id(), false)
                .is_some()
        );
        assert!(
            app.keyboard_history
                .peek(CurveTarget::Binding(4, stick).history_id(), false)
                .is_none()
        );

        app.tab = Tab::Tester;
        frame(&ctx, &mut app, vec![]);
        let snapshot = app.store.read("Default").unwrap().bundle().unwrap();
        let click_tab = |app: &mut App, tab: Tab| {
            let at = ctx.read_response(egui::Id::new(("halljoy-tab", tab as u8)))
                .expect("tab header").rect.center();
            frame(&ctx, app, vec![Event::PointerMoved(at), press(at, PointerButton::Primary, true)]);
            frame(&ctx, app, vec![press(at, PointerButton::Primary, false)]);
            assert_eq!(app.tab as usize, tab as usize);
            assert!(app.pages.bounds.is_some());
        };
        click_tab(&mut app, Tab::Profiles);
        for _ in 0..4 { frame(&ctx, &mut app, vec![]); }
        click_tab(&mut app, Tab::Remap);
        for _ in 0..16 { frame_at(&ctx, &mut app, 420.0, vec![]); }
        assert!(app.pages.bounds.is_none());
        assert_eq!(app.store.read("Default").unwrap().bundle().unwrap(), snapshot);

        app.tab = Tab::Overlay;
        let small = |app: &mut App, events| {
            let _ = ctx.run(RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(560.0, 480.0))),
                events, ..Default::default()
            }, |context| app.draw(context));
        };
        small(&mut app, vec![]);
        small(&mut app, vec![Event::PointerMoved(pos(130.0, 405.0)), Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line, delta: Vec2::new(0.0, -2.0),
            modifiers: Modifiers::NONE,
        }]);
        for _ in 0..10 { small(&mut app, vec![]); }
        let now = ctx.input(|i| i.time);
        assert!(app.pages.scroll[Tab::Overlay as usize].offset(now) > 0);
        assert_eq!(app.pages.scroll[Tab::Remap as usize].offset(now), 0);
        for overlay in [false,true] {
            app.edit = Some(LayoutEdit::new(app.layout, &app.catalog, overlay));
            frame(&ctx, &mut app, vec![]);
            small(&mut app, vec![]);
            app.edit = None;
            assert_eq!(app.store.read("Default").unwrap().bundle().unwrap(), snapshot);
        }
        let other = app.store.create("Test profile", &app.document).unwrap();
        app.activate(other.clone()).unwrap();
        let previous = app.language;
        let before = app.document.bundle().unwrap();
        app.tab = Tab::Global;
        let shortcut = |key| Event::Key {
            key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::CTRL,
        };
        app.arm_pause_test();
        frame(&ctx, &mut app, vec![shortcut(egui::Key::P)]);
        let stored_pause = 0x213;
        let read_pause = |app: &App| settings_ui::Pause::read(&app.store.read("Default").unwrap()).unwrap().keys[0];
        assert_eq!(read_pause(&app), stored_pause);
        app.arm_pause_test();
        frame(&ctx, &mut app, vec![shortcut(egui::Key::Escape)]);
        assert!(!app.pause_test_capturing());
        app.arm_pause_test();
        let _ = ctx.run(RawInput { focused: false, ..Default::default() }, |ctx| app.shortcuts(ctx, false));
        assert!(!app.pause_test_capturing());
        app.arm_pause_test();
        app.tab = Tab::Mouse;
        frame(&ctx, &mut app, vec![shortcut(egui::Key::Q)]);
        assert!(!app.pause_test_capturing());
        assert_eq!(read_pause(&app), stored_pause);
        assert_eq!(app.document.bundle().unwrap(), before);
        app.change_language(usize::MAX).unwrap();
        assert_eq!(app.language, previous);
        app.change_language(3).unwrap();
        assert_eq!(app.store.read("Default").unwrap().get("Window", "Language"), Some("ru"));
        // Every page must survive compact and wide layout and language changes
        // without mutating profile settings or requiring a physical keyboard.
        let original = app.store.read(&other).unwrap().bundle().unwrap();
        for scale in [1.0, 1.5, 2.0] {
            ctx.set_pixels_per_point(scale);
            for (tab, _) in Tab::BASE {
                app.tab = tab;
                for width in [400., 850., 1300.] {
                    let output = frame_at(&ctx, &mut app, width, vec![]);
                    assert!(output.shapes.iter().all(|shape| shape.clip_rect.is_finite()));
                }
            }
        }
        assert_eq!(app.store.read(&other).unwrap().bundle().unwrap(), original);
        let before_midi = app.document.clone();
        let mut doc = app.document.clone();
        doc.set("Midi","Enabled",1);
        doc.set("Midi","K41",61);
        app.save(doc).unwrap();
        assert_eq!(app.order()[3].0 as u8,Tab::Midi as u8);
        let midi_copy = app.store.read(&other).unwrap().bundle().unwrap();
        for scale in [1.,1.5,2.] {
            ctx.set_pixels_per_point(scale);
            for tab in [Tab::Remap,Tab::Midi,Tab::Tester,Tab::Profiles] {
                app.tab=tab;
                for w in [400.,850.,1300.] {
                    let out=frame_at(&ctx,&mut app,w,vec![]);
                    assert!(out.shapes.iter().all(|s|s.clip_rect.is_finite()));
                }
            }
        }
        assert_eq!(app.store.read(&other).unwrap().bundle().unwrap(),midi_copy);
        app.tab=Tab::Midi;
        app.save(before_midi).unwrap();
        assert!(app.tab==Tab::Remap && app.midi.is_none());
        let rules_path = app.store.root.join("GameProfiles.ini");
        let mut rules = ProfileDocument::default();
        rules.set("Profiles", "Version", 2);
        rules.set("Profiles", "Count", 1);
        rules.set("Game0", "Profile", &other);
        rules.set("Game0", "Exe", "example");
        store::write(&rules_path, &rules.serialize(), false).unwrap();
        app.automatic = games::Automatic::load(&app.store);
        let rule_count = || ProfileDocument::parse(&std::fs::read(&rules_path).unwrap()).unwrap()
            .get("Profiles", "Count").unwrap().to_owned();
        app.check_profile_browsing(&other);
        let before_delete = app.document.bundle().unwrap();
        app.remove_named_profile(&other).unwrap();
        assert_eq!(app.active, "Default");
        assert!(!app.names.contains(&other));
        assert_eq!(rule_count(), "0");
        app.store.create(&other, &ProfileDocument::default()).unwrap();
        assert!(app.restore_profile().is_err());
        assert_eq!(rule_count(), "0");
        app.store.delete(&other).unwrap();
        app.restore_profile().unwrap();
        assert_eq!(rule_count(), "1");
        assert_eq!(app.active, other);
        assert_eq!(app.document.bundle().unwrap(), before_delete);
        app.activate("Default".into()).unwrap();
        assert_eq!(tr("Keyboard"), "Клавиатура");
        app.change_language(0).unwrap();
        assert_eq!(app.document.get("Window", "Language"), Some("en"));
        let mut separate = app.catalog.items[app.layout].clone();
        separate.brand = "A".to_owned();
        app.install_layout(&separate, "ZZ Main", false).unwrap();
        let original = app.layout;
        separate.keys[0].label = "Overlay only".into();
        app.edit = Some(LayoutEdit::new(original, &app.catalog, true));
        app.install_layout(&separate, "AA Overlay", true).unwrap();
        assert_eq!(app.layout, original + 1);
        assert_eq!(app.catalog.items[app.layout].name, "ZZ Main");
        assert_ne!(app.catalog.items[app.layout].keys[0].label, "Overlay only");
        let persisted = app.store.read("Default").unwrap();
        assert_eq!(persisted.get("InputOverlay", "LayoutPresetName"), Some("AA Overlay"));
        assert_eq!(persisted.get("KeyboardLayout", "PresetName"), Some("ZZ Main"));
        assert!(app.edit.is_none());
        app.activate(other.clone()).unwrap();
        assert_eq!(app.catalog.items[app.layout].name, "ZZ Main");
        app.activate("Default".into()).unwrap();
        assert!(app.install_layout(&separate, "ZZ Main", true).is_err());
        let index = app.catalog.index("AA Overlay").unwrap();
        let mut modified = app.catalog.items[index].clone();
        modified.keys[0].label = "Revised".into();
        app.replace_custom_layout(index, &modified, true).unwrap();
        let path = app.store.root.join("layouts/AA Overlay.ini");
        assert_eq!(Layout::load(&path).unwrap().keys, modified.keys);
        separate.save(&path, true).unwrap();
        assert!(app.replace_custom_layout(index, &modified, true).is_err());
        assert_eq!(Layout::load(&path).unwrap().keys, separate.keys);
        let reopened = Catalog::load(&app.store.root.join("layouts")).unwrap();
        assert_eq!(reopened.index("ZZ Main"), Some(app.layout));
        assert_eq!(reopened.items[reopened.index("AA Overlay").unwrap()].keys, separate.keys);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }
}
