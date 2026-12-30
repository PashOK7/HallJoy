#[path = "desktop_host.rs"]
mod host;
#[path = "desktop_prompts.rs"]
pub(crate) mod prompts;
#[path = "desktop_viewport.rs"]
mod viewport;
#[path = "desktop_blur.rs"]
pub(crate) mod blur;
#[cfg_attr(not(target_os = "android"), path = "desktop_shell.rs")]
#[cfg_attr(target_os = "android", path = "../../HallJoyAndroid/src/activity.rs")]
mod shell;
#[cfg(not(target_os = "android"))]
#[path = "desktop_placement.rs"]
mod placement;
#[path = "desktop_midi.rs"]
pub(crate) mod midi;
use halljoy_mapping::midi_desktop::Settings as MidiSettings;
#[path = "desktop_fonts.rs"]
mod fonts;
use fonts::{caption_font, gamepad_icon_font};
#[path = "desktop_language.rs"]
mod locale;
use locale::tr;
#[path = "desktop_links.rs"]
mod links;
#[path = "desktop_input.rs"]
mod gestures;
#[path = "desktop_badges.rs"]
mod badge_motion;
#[path = "desktop_factory.rs"]
mod factory;
#[cfg(not(target_os = "android"))]
pub(crate) use factory::restart_if_requested;
#[path = "desktop_panels.rs"]
mod panels;
#[cfg(not(target_os="android"))]
#[path="desktop_transaction_checks.rs"]
pub(crate) mod transactions;
#[path="desktop_crash.rs"]
pub(crate) mod crash;
#[path="desktop_legal.rs"]
pub(crate) mod legal;
#[cfg(not(target_os = "android"))]
#[path="desktop_isolated.rs"]
pub(crate) mod isolated;
#[cfg(all(test, not(target_os = "android")))]
#[path = "desktop_parity_checks.rs"]
mod parity_checks;
#[cfg(not(target_os = "android"))]
#[path = "desktop_support_checks.rs"]
pub(crate) mod support_checks;
#[cfg(any(windows, target_os = "linux"))]
#[cfg_attr(windows, path = "desktop_driver.rs")]
#[cfg_attr(target_os = "linux", path = "../../HallJoyLinux/src/desktop_access.rs")]
mod driver;
#[path = "desktop_fields.rs"]
mod fields;
#[path = "desktop_layout_picker.rs"]
mod layout_picker;
#[path = "desktop_layout_catalog.rs"]
mod layout_catalog;
#[path = "desktop_widgets.rs"]
mod widgets;
#[path = "desktop_plot.rs"]
mod plot;
#[path = "desktop_profiles.rs"]
mod games;
#[cfg(not(target_os = "android"))]
#[path = "focus_events.rs"]
mod focus_events;
#[cfg(not(target_os = "android"))]
#[cfg_attr(target_os = "linux", path = "../../HallJoyLinux/src/focus_x11.rs")]
#[cfg_attr(target_os = "macos", path = "../../HallJoyMac/src/focus.rs")]
#[cfg_attr(windows, path = "../../HallJoyWindows/src/focus.rs")]
mod focus_host;
#[path = "desktop_overlay.rs"]
mod overlay_panel;
#[path = "overlay.rs"]
mod overlay_transport;
#[path = "desktop_presets.rs"]
mod presets;

#[path = "desktop_texture_cache.rs"]
mod texture_cache;
#[path="desktop_image.rs"]
mod images;
#[path="desktop_lettering.rs"]
mod lettering;
use texture_cache::{Captions, Entries};
use std::{io, path::PathBuf, time::Duration};

#[cfg(not(target_os = "android"))]
use crate::autostart;
use crate::{
    layouts::{self, Catalog, Key, Layout},
    platform::{Engine, MouseSettings, Phase, RuntimeNotice, Snapshot, Source, midi::Destination as MidiDestination},
    store::{self, Store, invalid},
};
use crate::platform::{diagnostics::LogAction, egui};
use egui::{Color32, CursorIcon, Frame, Pos2, Rect, Sense, Stroke, Vec2};
use halljoy_mapping::gamepad_profile::{GAMEPAD_ACTIONS, GamepadProfile, ProfileDocument};
use halljoy_mapping::remap_drop::{self, DragPose};
use halljoy_mapping::{remap_scene, remap_edit::MIDI_BASE};
use halljoy_mapping::remap_index::{self, ActionIndex};
use halljoy_mapping::ui_text::CaptionStyle;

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
        let text = lettering::Paragraph::new(
            ui.painter(), text, widgets::MUTED, width.max(1) as f32 / self.pixels,
        );
        (text.size().y * self.pixels).round() as i32
    }
}
fn mouse_toggle(ui: &mut egui::Ui, control: i32, value: &mut bool, label: &str) {
    let mut display = *value;
    if ui.halljoy_switch_row(&mut display, tr(label), 28, false).clicked() {
        *value = settings_ui::halljoy_mouse_action_v1(control, *value).value;
    }
}

fn mouse_range(id: i32) -> std::ops::RangeInclusive<u32> {
    let limits = settings_ui::halljoy_mouse_limits_v1(id);
    limits.min as u32..=limits.max as u32
}
fn section_progress(ui: &mut egui::Ui, reveal: &mut settings_ui::PresentedReveal, enabled: bool) -> f32 {
    let open = reveal.sample((ui.input(|i| i.time) * 1000.) as u64, enabled);
    if open != if enabled { 1. } else { 0. } {
        ui.ctx().request_repaint();
    }

    open
}
fn show_section(
    ui: &mut egui::Ui,
    name: &str,
    open: f32,
    enabled: bool,
    body: impl FnOnce(&mut egui::Ui),
) {
    if open <= 0. {
        return;
    }
    let page = SettingsPage::new(ui);
    let id = ui.id().with(("settings-section", name));
    let full = ui.data(|d| d.get_temp::<i32>(id)).unwrap_or_else(|| {
        if name == "key-override" { (26. * page.pixels).ceil() as i32 } else { 0 }
    });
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
        child.set_opacity(ui.opacity());
    }
    body(&mut child);
    let actual = (child.min_rect().height() * page.pixels).ceil() as i32;
    if actual != full {
        ui.data_mut(|d| d.insert_temp(id, actual));
    }
    let h = settings_ui::halljoy_section_v1(page.dpi, actual, open).height;
    // Include the gap below the row in the reveal, even on the first frame.
    let gap = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = gap * open;
    ui.allocate_space(Vec2::new(width, h as f32 / page.pixels));
    ui.spacing_mut().item_spacing.y = gap;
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
    source_drawn: bool,
}

// Retain earlier landings during rapid successive drops. A swap takes two slots.
const LANDINGS: usize = 1 + 4;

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
    size: f32,
    padding: f32,
    started: u32,
}

impl Drag {
    fn new(pad: usize, action: usize, source: u16, area: Rect, pixels: f32) -> Self {
        // Lift the actual tile, including a scaled-down compact palette tile.
        let mut pose = drag_pose(area.min, area.width(), pixels);
        if source == 0 { pose.padding = 0.135; }
        Self { pad, action, source, pose, origin: area, scale: Default::default(), source_drawn: false }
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

const FREE_DRAG_SIDE: f32 = 46.;

// Use the Windows surface geometry in physical pixels, then keep motion in points.
fn drag_pose(anchor: Pos2, slot_size: f32, pixels: f32) -> DragPose {
    let px = |v: f32| (v * pixels).round() as i32;
    let size = px(FREE_DRAG_SIDE);
    let pose = remap_drop::halljoy_remap_drag_target(
        px(anchor.x), px(anchor.y), px(slot_size), size, size,
    );
    DragPose { x: pose.x / pixels, y: pose.y / pixels, size: pose.size / pixels, ..pose }
}

#[derive(Clone, Copy, Default)]
struct PaletteHover {
    offset: Vec2,
    amount: f32,
    missing: f32,
}

impl PaletteHover {
    fn sample(&mut self, area: Rect, pointer: Option<Pos2>, pixels: f32, dt: f32) -> (Rect, bool) {
        if pointer.is_none() && self.amount == 0. && self.missing == 0. && self.offset == Vec2::ZERO {
            return (area, false);
        }
        let target = pointer.map_or(Vec2::ZERO, |p| {
            let pull = (p - area.center()) * 0.16;
            pull * (3. / pull.length().max(3.))
        });
        let active = f32::from(u8::from(pointer.is_some()));
        let blend = -(-30. * dt.clamp(0., 0.05)).exp_m1();
        self.offset += (target - self.offset) * blend;
        self.amount += (active - self.amount) * blend;
        self.missing *= 1. - blend;
        if self.missing < 0.002 { self.missing = 0.; }
        if (self.offset - target).length_sq() < 0.0004 { self.offset = target; }
        if (self.amount - active).abs() < 0.002 { self.amount = active; }
        let side = area.width();
        let held = (FREE_DRAG_SIDE * pixels).round() / pixels;
        let size = (side + (held - side) * (0.5 * self.amount)) * (1. - self.missing);
        (Rect::from_center_size(area.center() + self.offset, Vec2::splat(size)),
            self.offset != target || self.amount != active || self.missing > 0.)
    }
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

#[path = "desktop_threshold.rs"]
mod threshold;

#[path = "desktop_editor.rs"]
mod layout_editor;
use layout_editor::LayoutEdit;

// Both the main keyboard and the overlay's mapped channel show the key's
// curve. A single physical key may drive several different action curves.
// Compile only on layout/profile changes, never in the HID or paint loop.
#[derive(Default)]
struct PreviewCurve {
    overridden: bool,
    curve: Option<halljoy_mapping::curve_graph::RuntimeCurve>,
}

impl PreviewCurve {
    fn new(
        profile: &ProfileDocument,
        global: halljoy_mapping::curve_graph::Definition,
        hid: u16,
    ) -> io::Result<Self> {
        if hid == 0 || usize::from(hid) >= halljoy_mapping::KEY_COUNT {
            return Ok(Self::default());
        }
        let overridden = profile.keyboard_override(hid);
        let definition = if overridden {
            profile.keyboard_curve(Some(hid)).map_err(invalid)?
        } else {
            global
        };
        Ok(Self {
            overridden,
            curve: Some(halljoy_mapping::curve_graph::RuntimeCurve::new(definition)),
        })
    }

    fn output(&self, sample: Option<f32>) -> f32 {
        // Absence of a sample must remain dark even with inversion enabled.
        sample.zip(self.curve.as_ref()).map_or(0.0, |(raw, curve)| curve.apply(raw))
    }
}

// One spin per clicked HID. A key can coast to a stop while another
// accelerates. The animation clock resets on completion, the pose does not.
#[derive(Default)]
struct PreviewSpin {
    motion: remap_scene::GearSpin,
    angle: f32,
}

impl PreviewSpin {
    fn start(&mut self, hid: u16, now: u32) {
        remap_scene::halljoy_remap_spin_v1(&mut self.motion, 1, hid, now);
        self.motion.angle = self.angle;
    }

    fn advance(&mut self, selected: bool, now: u32) -> bool {
        if self.motion.hid == 0 { return false; }
        if !selected {
            remap_scene::halljoy_remap_spin_v1(&mut self.motion, 2, 0, now);
        }
        remap_scene::halljoy_remap_spin_v1(&mut self.motion, 0, 0, now);
        if self.motion.hid == 0 { return false; }
        self.angle = self.motion.angle;
        true
    }
}

#[test]
fn gear_selection_change_keeps_the_final_angle_until_reselected() {
    let mut gears = PreviewCache::default();
    let a = gears.spins.entry(4).or_default();
    a.start(4, 1000);
    assert!(a.advance(true, 1080));
    let selected = a.angle;
    assert!(a.advance(false, 1100));
    gears.spins.entry(5).or_default().start(5, 1100);
    for now in (1120..1420).step_by(20) {
        for (&hid, spin) in &mut gears.spins {
            assert!(spin.advance(hid == 5, now));
        }
    }
    let a = gears.spins.get_mut(&4).unwrap();
    let stopped = a.angle;
    assert!(stopped > selected);
    assert!(!a.advance(false, 1420));
    assert!(!a.advance(false, 9000));
    assert_eq!(a.angle, stopped);
    a.start(4, 9001);
    assert_eq!(a.motion.angle, stopped);
    assert!(a.advance(true, 9041));
    assert!(a.angle > stopped);
    assert_eq!(gears.spins[&5].motion.hid, 5);
}

#[derive(Default)]
struct PreviewCache {
    extent: Option<(usize, halljoy_mapping::ui_scene::Rect)>,
    regions: Option<(halljoy_mapping::ui_scene::Rect, u32, u32)>,
    curves: Vec<PreviewCurve>,
    gears: Vec<(bool, u32)>,
    spins: std::collections::BTreeMap<u16, PreviewSpin>,
    badges: Vec<badge_motion::Row>,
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
    #[cfg(not(target_os = "android"))]
    filter_focus: (bool, bool),
    filter_dirty: bool,
    #[cfg(not(target_os = "android"))]
    retry_filter_at: Option<std::time::Instant>,
    hint_source: Option<(Pos2, usize)>,
    hint_target: Option<Pos2>,
    hint: Option<(u32, Pos2, Pos2, usize)>,
    key_motion: Vec<remap_scene::KeyMotion>,
    midi_point: usize,
    midi_draft: Option<ProfileDocument>,
    midi_confirm: Option<bool>,
    banner_started: std::time::Instant,
    dismissed_banner: bool,
    focus_block: bool,
    live: Snapshot,
    #[cfg(not(target_os = "android"))]
    observed_layout: Option<&'static str>,
    tester: crate::platform::diagnostics::Tester,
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
    font_language: Option<locale::faces::Applied>,
    preview_glow: halljoy_mapping::preview_glow::GlowState,
    mouse: MouseSettings,
    mouse_stick: MouseStickSettings,
    override_reveal: settings_ui::PresentedReveal,
    override_key: Option<u16>,
    mouse_stick_reveal: settings_ui::PresentedReveal,
    block_reveal: [settings_ui::PresentedReveal; 3],
    mouse_visibility: halljoy_mapping::mouse_preview::Visibility,
    drop_hover: Vec<DropHover>,
    palette_hover: [[PaletteHover; GAMEPAD_ACTIONS.len()]; 4],
    palette_return: Option<Drag>,
    landings: [Option<Landing>; LANDINGS],
    removals: Vec<Removal>,
    mouse_motion_visible: bool,
    mouse_curve: panels::CurveEditor,
    keyboard_curve: panels::CurveEditor,
    threshold: threshold::Editor,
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
    #[cfg(not(target_os = "android"))]
    file_dialog: Option<games::FileDialog>,
    #[cfg(not(target_os = "android"))]
    manual_log: Option<(String, Vec<u8>)>,
    automatic: games::Automatic,
    #[cfg(not(target_os = "android"))]
    autostart: bool,
    shell: shell::Shell,
    licenses:legal::Viewer,
    settings_dialogs: factory::SettingsDialogs,
    #[cfg(any(windows, target_os = "linux"))]
    driver:driver::Setup,
    #[cfg(not(target_os = "android"))]
    placement: placement::Placement,
    overlay: overlay_panel::OverlayPanel,
    typing: Vec<egui::Id>,
}

#[cfg(windows)]
pub(crate) fn activate_existing() {
    if let Some(root) = crate::profiles::default_directory() { shell::activate_existing(&root); }
}

pub fn run(source: Source, profile: Option<PathBuf>, bindings: Option<PathBuf>, startup: bool) -> io::Result<()> {
    let store = match Store::open() {
        Ok(store) => store,
        #[cfg(not(target_os = "android"))]
        Err(error) if error.kind() == io::ErrorKind::WouldBlock
            && profile.is_none() && bindings.is_none()
            && (startup || crate::profiles::default_directory().is_some_and(|root| shell::activate_existing(&root))) => return Ok(()),
        Err(error) => return Err(error),
    };
    #[cfg(not(target_os = "android"))]
    let listener = shell::listen(&store.root)?;
    crash::install(&store.root);
    #[cfg(target_os = "android")]
    crate::host::stage("store open");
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
    #[cfg(target_os = "android")]
    crate::host::stage("profile ready");
    let app = open_app(store, source, active, names)?;
    #[cfg(target_os = "android")]
    crate::host::stage("engine ready");
    #[cfg(target_os = "android")]
    {
        let _ = startup;
        shell::run(app)
    }
    #[cfg(not(target_os = "android"))]
    run_window(app, listener, startup)
}

fn configure_context(ctx: &egui::Context) {
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.extreme_bg_color = Color32::from_gray(19);
    visuals.window_fill = PANEL;
    visuals.widgets.inactive.bg_fill = PANEL;
    visuals.widgets.inactive.weak_bg_fill = PANEL;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.selection.bg_fill = Color32::from_rgb(32, 75, 120);
    ctx.set_visuals(visuals);
    locale::install(ctx);
    fonts::initialize(ctx);
    locale::prime(ctx);
    let fonts_ctx = ctx.clone();
    let _ = std::thread::Builder::new().name("halljoy-fonts".into())
        .spawn(move || locale::faces::install_fonts(&fonts_ctx));
}

#[cfg(not(target_os = "android"))]
pub(crate) const DESKTOP_ICON:&[u8]=include_bytes!("../catalog/desktop_icon.png");

#[cfg(not(target_os = "android"))]
#[cfg_attr(windows, path = "../../HallJoyWindows/src/window.rs")]
#[cfg_attr(not(windows), path = "desktop_eframe.rs")]
mod window;
#[cfg(not(target_os = "android"))]
use window::run_window;

fn open_app(store: Store, source: Source, active: String, names: Vec<String>) -> io::Result<App> {
    workspace(store,source,active,names,false)
}

fn workspace(store:Store,source:Source,active:String,names:Vec<String>,isolated:bool)->io::Result<App>{
    let mut global = store.read("Default")?;
    let language = locale::initial(&mut global, &store)?;
    let mut document = if active == "Default" { global.clone() } else { store.read(&active)? };
    if active != "Default" && (global.get("KeyboardLayout", "Automatic").is_some()
        || global.get("KeyboardLayout", "PresetName").is_some()
        || global.get("KeyboardLayout", "LastAutomaticPreset").is_some()) {
        document.use_layout_from(&global);
    }
    let catalog = Catalog::load(&store.root.join(halljoy_mapping::profile_files::LAYOUTS_DIR))?;
    let (_, config, configs) = document.prepare_bundle().map_err(invalid)?;
    #[cfg(not(target_os = "android"))]
    let mut engine = if isolated{Engine::isolated(source,config)?}else{Engine::start(source,config)?};
    #[cfg(target_os = "android")]
    let mut engine = Engine::start(source, config)?;
    engine.set_onboard(source.onboard() || global.get("Window", "K4OnboardMode") == Some("1"),
                        global.get("Main", "BlockKeysAllowAltTab") != Some("0"))?;
    let mouse = MouseSettings::read(&global);
    engine.set_mouse_settings(mouse)?;
    let midi = MidiSettings::from_profile(&document);
    if midi.is_some() { engine.set_midi(midi.clone(), MidiDestination::load(&document), false)?; }
    engine.set_automatic_layout(automatic_layout(&document))?;
    let live = engine.snapshot()?;
    let layout = layout_for(&catalog, &document, live.layout, live.depths.is_none());
    #[cfg(not(target_os = "android"))]
    let (autostart, mut notice) = match if isolated{ Ok(false) }else{ autostart::enabled(store.config_directory()) } {
        Ok(enabled) => (enabled, None),
        Err(error) => (
            false,
            Some((true, format!("Could not read startup settings: {error}"))),
        ),
    };
    #[cfg(target_os = "android")]
    let mut notice = None;
    if store.read_only() {
        notice = Some((true, tr("Profiles cannot be changed in this session.").into()));
    }
    let mut automatic = games::Automatic::load(&store);
    automatic.restore_pause(&global);
    let mut settings_dialogs = factory::SettingsDialogs::default();
    settings_dialogs.recovery = store.recovery_detail.get().is_some();
    let mut app = App {
        settings_dialogs,
        assigned: None,
        shell: shell::Shell::preferences(&global),
        licenses:Default::default(),
        #[cfg(any(windows, target_os = "linux"))]
        driver:Default::default(),
        #[cfg(not(target_os = "android"))]
        placement: placement::Placement::read(&global),
        keep: [
            global.get("Main", "BlockKeysAllowAltTab") != Some("0"),
            global.get("Window", "MidiBlockKeysAllowAltTab")
                .or_else(|| global.get("Main", "BlockKeysAllowAltTab")) != Some("0"),
            global.get("Window", "MouseKeepLeftButton") != Some("0"),
        ],
        #[cfg(not(target_os = "android"))]
        filter_focus: (true, false),
        filter_dirty: true,
        #[cfg(not(target_os = "android"))]
        retry_filter_at: None,
        preview_cache: Default::default(),
        support: crate::platform::diagnostics::Log::new(&store.root,
            global.get("Main","DiagnosticLogging")==Some("1"), engine.evidence.clone())?,
        automatic,
        checkpoint: document.clone(),
        edited: false,
        mouse_stick: MouseStickSettings::read(&document),
        override_reveal: Default::default(),
        override_key: None,
        mouse_stick_reveal: Default::default(),
        block_reveal: Default::default(),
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
        banner_started: std::time::Instant::now(),
        dismissed_banner: false,
        focus_block: false,
        live,
        #[cfg(not(target_os = "android"))]
        observed_layout: None,
        tester: Default::default(),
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
        font_language: None,
        preview_glow: Default::default(),
        mouse,
        mouse_visibility: halljoy_mapping::mouse_preview::Visibility::new(mouse.visible),
        drop_hover: Vec::new(),
        palette_hover: Default::default(),
        palette_return: None,
        landings: [None; LANDINGS],
        removals: Vec::new(),
        mouse_motion_visible: false,
        mouse_curve: Default::default(),
        keyboard_curve: Default::default(),
        threshold: Default::default(),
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
        #[cfg(not(target_os = "android"))]
        file_dialog: None,
        #[cfg(not(target_os = "android"))]
        manual_log: None,
        #[cfg(not(target_os = "android"))]
        autostart,
        typing: Vec::new(),
        overlay: overlay_panel::OverlayPanel::new(&global),
    };
    app.remember_layout(app.live.layout);
    app.refresh_assignments();
    if !isolated && let Err(error) = app.restore_overlay() {
        app.result(Err(error));
    }
    Ok(app)
}

#[cfg(not(target_os = "android"))]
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
        catalog.index(layouts::DEFAULT).unwrap_or(0) as i32,
    ) as usize
}

// Invert TabChrome's interpolation using the actual localized tab centers.
// Each wrapped row has its own horizontal range. Clamp outside the strip.
fn tab_cursor(tabs: &[halljoy_mapping::ui_scene::Rect], at: Vec2) -> (usize, f32) {
    let center = |i: usize| (tabs[i].left + tabs[i].right) as f32 * 0.5;
    let row = tabs.iter().min_by(|a, b| {
        let dy = |t: &halljoy_mapping::ui_scene::Rect| ((t.top + t.bottom) as f32 * 0.5 - at.y).abs();
        dy(a).total_cmp(&dy(b))
    }).unwrap().top;
    let first = tabs.iter().position(|t| t.top == row).unwrap();
    let last = tabs.iter().rposition(|t| t.top == row).unwrap();
    let selected = (first..last).find(|&i| at.x < tabs[i].right as f32).unwrap_or(last);
    let mut position = first as f32;
    for i in first..last {
        let span = (center(i + 1) - center(i)).max(0.5);
        let t = ((at.x - center(i)) / span).clamp(0., 1.);
        position = i as f32 + t;
        if t < 1. { break; }
    }
    (selected, position)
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
        let target = MidiDestination::load(&doc);
        if next != self.midi || (next.is_some() && target != MidiDestination::load(&self.document)) {
            if let Err(error) = self.engine.set_midi(next.clone(), target, false) {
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
        self.preview_cache.curves.clear();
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
        self.palette_return = None;
        self.palette_hover = Default::default();
        self.landings = [None; LANDINGS];
        self.removals.clear();
        self.preview_cache.badges.clear();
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
            // A fresh gamepad/mouse document may not carry Window settings.
            // Keep the selected language when replacing the default bindings.
            if doc.get("Window","Language").is_none_or(|s|s.trim().is_empty()){
                doc.set("Window","Language",halljoy_mapping::language::LANGUAGES[self.language].0);
            }
        }
        let (bytes,profile,config) = doc.prepare_for_save(self.active == "Default").map_err(invalid)?;
        self.store.edit(&self.active, bytes, || self.engine.replace_profile(profile, false))?;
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
                    SwitchStep::SavePrevious => self.store.flush(),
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
        self.override_reveal = Default::default();
        self.override_key = None;
        self.mouse_stick_reveal = Default::default();
        self.block_reveal = Default::default();
        self.keyboard_curve = Default::default();
        self.threshold.cancel();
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
        self.curve_action = None;
        self.keyboard_curve.cancel();
        self.threshold.cancel();
        self.drag = None;
        self.hint = None;
        self.palette_return = None;
        self.palette_hover = Default::default();
        self.landings = [None; LANDINGS];
        self.removals.clear();
        self.overlay.invalidate();
    }

    fn edit_preferences(&mut self, change: impl Fn(&mut ProfileDocument)) -> io::Result<()> {
        self.apply_preferences(change, |_| Ok(()))
    }

    fn apply_preferences(
        &mut self, change: impl Fn(&mut ProfileDocument), apply: impl FnOnce(&Engine) -> io::Result<()>,
    ) -> io::Result<()> {
        let active_default = self.active == "Default";
        self.store.edit_preferences_checked(active_default.then_some(&self.document), &change, || apply(&self.engine))?;
        if active_default {
            change(&mut self.document);
            change(&mut self.checkpoint);
        }
        Ok(())
    }

    // A cached name is geometry only. Record live matches in memory, never
    // assignments or ownership. Reuse the normal shutdown write for the INI.
    fn remember_layout(&mut self, matched: Option<&'static str>) {
        if automatic_layout(&self.document)
            && let Some(index) = matched.and_then(|name| self.catalog.index(name))
        {
            self.document.set("KeyboardLayout", "LastAutomaticPreset", &self.catalog.items[index].name);
            #[cfg(not(target_os = "android"))]
            { self.observed_layout = matched; }
        }
    }

    #[cfg(not(target_os = "android"))]
    fn save_session(&self) -> io::Result<()> {
        let last = self.observed_layout.and_then(|name| self.catalog.index(name))
            .map(|index| self.catalog.items[index].name.as_str());
        self.placement.save(&self.store, last)
    }

    fn save_layout(&mut self, doc: ProfileDocument) -> io::Result<()> {
        self.edit_preferences(|global| global.use_layout_from(&doc))?;
        if self.active != "Default" {
            self.document.use_layout_from(&doc);
        }
        self.remember_layout(self.live.layout);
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

    // Only in-place binding edits preserve the presented preview. Loading a
    // profile or replacing a layout must never animate unrelated assignments.
    fn save_bindings(&mut self, doc: ProfileDocument) -> io::Result<()> {
        let previous = std::mem::take(&mut self.preview_cache.badges);
        let removals = std::mem::take(&mut self.removals);
        let flights = self.landings;
        let layout = self.layout;
        let result = self.save(doc);
        if layout == self.layout {
            self.preview_cache.badges = previous;
            self.removals = removals;
            self.landings = flights;
        }
        result
    }

    fn land(&mut self, drag: Drag, target: u16) {
        for slot in &mut self.landings {
            if slot.is_some_and(|l| l.target == target && l.drag.pad == drag.pad && l.drag.action == drag.action) {
                *slot = None;
            }
        }
        self.landings.rotate_right(1);
        self.landings[0] = Some(Landing { drag, target });
    }

    fn return_drag(&mut self, drag: Drag, now: u32) {
        if drag.source == 0 && drag.note().is_none() {
            // The release frame runs before the palette. Use what the last
            // frame actually drew, including the tail of a detach animation.
            if drag.source_drawn {
                self.palette_hover[drag.pad][drag.action].missing = 1. - drag.scale.value;
                self.shrink_drag(drag, now);
            } else {
                self.palette_return = Some(drag);
            }
            return;
        }
        // Ctrl-copy can leave the original badge visible throughout the drag.
        let present = self.preview_cache.badges.iter()
            .any(|row| row.hid == drag.source
                && row.slot(badge_motion::Id::from_drag(drag)).is_some());
        if drag.source != 0 && !present {
            self.land(drag, drag.source);
        } else {
            self.shrink_drag(drag, now);
        }
    }

    fn shrink_drag(&mut self, drag: Drag, now: u32) {
        self.removals.push(Removal {
            glyph: badge_motion::Id::from_drag(drag).glyph(),
            center: pos(drag.pose.x + 23., drag.pose.y + 23.),
            size: drag.pose.size, padding: drag.pose.padding, started: now,
        });
    }

    fn remove_binding(&mut self, hid: u16, clear_pad: bool, glyph: RemovedGlyph) -> io::Result<()> {
        let mut doc = self.document.clone();
        let changed = match glyph {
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
            self.save_bindings(doc)?;
        }
        Ok(())
    }

    fn paint_removal(&mut self, ctx: &egui::Context) {
        if self.removals.is_empty() { return; }
        let now = ctx.input(|i| (i.time * 1000.0) as u64 as u32);
        let pixels = ctx.pixels_per_point();
        let mut top = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip, egui::Id::new("binding-removal"),
        ));
        let multi = pad_count(&self.document) > 1;
        self.removals.retain(|removal| {
            let size = (removal.size * pixels).round() as i32;
            let diameter = remap_index::halljoy_remap_remove_size_v1(size, now.wrapping_sub(removal.started));
            if diameter == 0 { return false; }
            top.set_opacity((diameter as f32 / size as f32).sqrt());
            let area = Rect::from_center_size(removal.center, Vec2::splat(diameter as f32 / pixels));
            match removal.glyph {
                RemovedGlyph::Midi(code) => midi::badge(&top, area, code, false, removal.padding),
                RemovedGlyph::Gamepad { pad, action } => {
                    let style = if multi { self.pad_styles[pad] } else { 0 };
                    paint_shared_gamepad_icon(&top, area, action, style, false, removal.padding);
                }
            }
            true
        });
        if !self.removals.is_empty() { ctx.request_repaint(); }
    }

    fn palette_area(&self, pad: usize, action: usize, area: Rect) -> Option<Rect> {
        let Some(drag) = self.drag.filter(|d| d.source == 0 && d.pad == pad && d.action == action)
        else { return Some(area) };
        let size = area.size() * drag.scale.value;
        (size.min_elem() > 1.).then(|| Rect::from_center_size(area.center(), size))
    }

    fn palette_tile(&mut self, ui: &egui::Ui, response: &egui::Response, pad: usize, action: usize, area: Rect) -> Rect {
        let pixels = ui.ctx().pixels_per_point();
        let dt = ui.input(|i| i.stable_dt);
        let returning = self.palette_return.as_mut().filter(|d| d.pad == pad && d.action == action);
        let target = if self.drag.is_none() && returning.is_none() && ui.is_enabled() {
            response.hover_pos()
        } else { None };
        let (shown, moving) = self.palette_hover[pad][action].sample(area, target, pixels, dt);
        if moving { ui.ctx().request_repaint(); }
        if let Some(drag) = returning {
            let mut goal = drag_pose(area.min, area.width(), pixels);
            goal.padding = 0.135;
            if drag.advance(goal, dt, true) {
                self.palette_return = None;
                return area;
            }
            // The flight owns the only visible copy until it lands.
            return Rect::from_center_size(area.center(), Vec2::ZERO);
        }
        shown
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
        now: u32,
    ) -> io::Result<()> {
        if drag.source == 0 && target == 0 && drag.note().is_none() {
            self.return_drag(drag, now);
            return Ok(());
        }
        let mut doc = self.document.clone();
        let changed = if let Some(code) = drag.note() {
            midi::apply_drop(&mut doc, drag.source, target, code, mods.ctrl, mods.shift)
        } else {
            doc.drop_binding(drag.pad, drag.action, drag.source, target, mods.ctrl, mods.shift)
                .map_err(invalid)?
        };
        if changed {
            self.save_bindings(doc)?;
            let bound = if let Some(code) = drag.note() {
                self.midi.as_ref().is_some_and(|m| m.binding(target) == code)
            } else {
                self.action_indexes[drag.pad].mask(target) & (1 << drag.action) != 0
            };
            if let Some(other) = reverse {
                self.land(other, drag.source);
            }
            if target != 0 && bound {
                self.land(drag, target);
            } else {
                self.shrink_drag(drag, now);
            }
        } else {
            self.return_drag(drag, now);
        }
        Ok(())
    }

    fn keyboard(&mut self, ui: &mut egui::Ui) {
        use halljoy_mapping::{
            keyboard_paint::{KeyPaintPlan, halljoy_key_paint_plan_v1},
            keyboard_window_layout::{
                KEY_MIN_DIM, KeyHitRegion, halljoy_keyboard_hit_region_v1,
                hit_test, preview_surface, surface_key_region,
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
            cache.curves.clear();
            cache.gears.clear();
            cache.spins.clear();
            cache.badges.clear();
            self.drop_hover.clear();
            extent
        };
        if cache.curves.is_empty() {
            let result = self.document.keyboard_curve(None).map_err(invalid).and_then(|global| {
                layout.keys.iter().try_for_each(|k| {
                    cache.curves.push(PreviewCurve::new(&self.document, global, k.hid)?);
                    Ok(())
                })
            });
            if let Err(error) = result {
                self.notice = Some((true, error.to_string()));
                cache.curves.resize_with(layout.keys.len(), PreviewCurve::default);
            }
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
        let show_mouse = self.mouse.visible;
        let (mouse_progress, mouse_animating) = self.mouse_visibility.sample(now, show_mouse);
        let surface = preview_surface(client, dpi, extent, mouse_progress);
        let gap = if !self.live.pause_visible() && (self.live.depths.is_none() || self.live.banner_notice().is_some()) {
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
                *region = surface_key_region(
                    &surface.metrics.transform,
                    [x - extent.left, y - extent.top, w, h],
                    key.notch,
                    u32::from(key.hid),
                );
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
        let card = self.live.pause_visible().then(|| pause_bounds(to_screen(surface.housing)));
        let covered = |p| card.is_some_and(|r| r.contains(p));
        use gestures::Finish;
        let finish = self.drag.and_then(|drag| gestures::finish(ui, drag));
        let raw_pointer = match finish {
            Some(Finish::Release(at, _)) => Some(at),
            _ => ui.input(|input| input.pointer.interact_pos()),
        };
        let over_card = raw_pointer.is_some_and(covered);
        let pointer = raw_pointer.filter(|&p| !covered(p));
        let hit_at = |pos: Pos2, snap, palette_drop| {
            if covered(pos) { return None; }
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
        let started_at = ui.input(|i| {
            (i.focused && i.pointer.primary_pressed() && i.pointer.primary_down())
                .then(|| i.pointer.press_origin()).flatten()
        });
        let mut select = None;
        let mut unbind = None;
        let mut new_drag = None;
        let mut reverse = None;
        let mut snapped = None;
        let mods = match finish {
            Some(Finish::Release(_, mods)) => mods,
            Some(Finish::Bind(_)) => egui::Modifiers::NONE,
            None => ui.input(|input| input.modifiers),
        };
        let dt = ui.input(|input| input.stable_dt);
        let mut visible = [false; LANDINGS];
        let mut matched = [false; LANDINGS];
        let remapping = self.tab == Tab::Remap;
        if remapping {
            cache.badges.resize_with(self.key_regions.len(), Default::default);
        }
        let active = pad_count(&self.document);
        let indexes = &self.action_indexes[..active];
        let mut links = badge_motion::Links::default();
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
            // Keep both pieces of ISO Enter live even before the first move.
            // A rectangular widget over the notch would steal its neighbour.
            let sense = if hid != 0 && index < target_count {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            };
            let response = if region.notch_x != 0 {
                let split = rect.min + Vec2::new(region.notch_x as f32, region.notch_y as f32) / pixels;
                let top = Rect::from_min_max(rect.min, pos(rect.right(), split.y));
                let stem = Rect::from_min_max(split, rect.max);
                ui.interact(top, id, sense).union(ui.interact(stem, id.with("stem"), sense))
            } else {
                ui.interact(rect, id, sense)
            };
            let masks = remap_index::masks(indexes, hid);
            let held = self.drag.filter(|d| d.source != 0 && d.source == hid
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
                let sample = self.live.depths.as_ref().and_then(|d| d.get(usize::from(hid))).copied();
                cache.curves[index].output(sample)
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
            let identity = |slot: usize| {
                let action = if slot == badges.gamepads as usize && show_note {
                    MIDI_BASE + note as usize - 1
                } else { badges.actions[slot] as usize };
                badge_motion::Id(badges.pads[slot] as usize, action)
            };
            // Both the painter and hit testing use the current on-screen
            // rectangles. A flight owns its destination until it lands.
            if remapping {
                let mut ids = [badge_motion::Id(0, 0); 4];
                for (i, id) in ids[..icons].iter_mut().enumerate() { *id = identity(i); }
                let flights = &self.landings;
                cache.badges[index].hid = hid;
                let moving = cache.badges[index].layout(
                    &mut plan.icons[..icons], &ids[..icons], dt,
                    |id| flights.iter().flatten().any(|l| l.target == hid
                        && badge_motion::Id::from_drag(l.drag) == id),
                    |old| {
                        if held.is_some_and(|d| badge_motion::Id::from_drag(d) == old.id)
                            || flights.iter().flatten().any(|l| (l.drag.source == hid || l.target == hid)
                                && badge_motion::Id::from_drag(l.drag) == old.id)
                        {
                            return;
                        }
                        let area = to_screen(old.bounds());
                        self.removals.push(Removal {
                            glyph: old.id.glyph(), center: area.center(),
                            size: area.width(), padding: 0.075, started: now,
                        });
                    },
                );
                if moving { ui.ctx().request_repaint(); }
            }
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
                // Match StartKeyDragFromButton on button-down. Motion and up
                // can arrive together before egui crosses its drag threshold.
                if let Some(origin) = started_at
                    && response.is_pointer_button_down_on()
                    && self.drag.is_none()
                    && hit_at(origin, -1, false) == Some(index)
                {
                    grab = pick(origin, false).slot;
                }
                if hit == Some(index) && let Some(point) = pointer {
                    if response.secondary_clicked() && self.drag.is_none() {
                        let picked = pick(point, true);
                        let slot = picked.slot as usize;
                        unbind = Some((hid, picked.clear_pad, identity(slot).glyph()));
                    } else if response.hovered() {
                        hover = pick(point, false).slot;
                    }
                }
            }
            for (slot, area) in plan.icons[..icons].iter().enumerate() {
                let is_note = slot == badges.gamepads as usize && show_note;
                let badge_motion::Id(pad, action) = identity(slot);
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
                        && !matched[i] && landing.target == hid
                        && landing.drag.pad == pad && landing.drag.action == action
                    {
                        matched[i] = true;
                        let destination = drag_pose(area.min, area.width(), pixels);
                        visible[i] = !landing.drag.advance(destination, dt, true);
                        moving |= visible[i];
                    }
                }
                let visible_here = !moving && !outgoing && grab != slot as i32;
                let group = if !is_note && action < halljoy_mapping::SIDE_COUNT {
                    let count = badge_motion::group_size(&self.configs[pad], action, hid);
                    links.add(ui, identity(slot), hid, area, visible_here, count > 1,
                        hover == slot as i32, if key.is_some() { 1. } else { mouse_progress });
                    count
                } else { 0 };
                if visible_here {
                    if is_note {
                        midi::badge(painter, area, note, false, 0.075);
                    } else {
                        paint_shared_gamepad_icon(painter, area, action, if active > 1 { self.pad_styles[pad] } else { 0 }, false, 0.075);
                    }
                }
                if grab == slot as i32 {
                    let mut picked = Drag::new(pad, action, hid, area, pixels);
                    for (i, flight) in self.landings.iter().enumerate() {
                        if let Some(l) = flight && l.target == hid && l.drag.pad == pad && l.drag.action == action {
                            picked.pose = l.drag.pose;
                            visible[i] = false;
                        }
                    }
                    new_drag = Some(picked);
                }
                if hover == slot as i32 {
                    let hover = response.clone().on_hover_cursor(CursorIcon::Grab);
                    if group > 1 {
                        hover.on_hover_text(format!("{}  ·  1/{group}", tr(GAMEPAD_ACTIONS[action])));
                    } else if !is_note {
                        hover.on_hover_text(GAMEPAD_ACTIONS[action]);
                    }
                }
            }
            if key.is_some() {
                // The assigned usage, including an unbound key, is independent
                // of analog travel. Paint over the badge and below the gear.
                if (1..256).contains(&hid)
                    && self.live.digital_down(hid)
                {
                    let mut inner = plan.inner;
                    inner.left += notch_x;
                    paint_digital_indicator(painter, to_screen(inner), dpi, pixels);
                }
                let enabled = cache.curves[index].overridden;
                let (previous, since) = &mut cache.gears[index];
                if *previous != enabled {
                    *previous = enabled;
                    *since = now;
                }
                let elapsed = now.wrapping_sub(*since);
                if enabled || (*since != 0 && elapsed < 160) {
                    let inner = plan.inner;
                    let angle = cache.spins.get_mut(&hid).map_or(0., |spin| {
                        if spin.advance(selected && enabled, now) { ui.ctx().request_repaint(); }
                        spin.angle
                    });
                    let gear = remap_scene::halljoy_remap_gear_v1(
                        dpi, inner.left, inner.top, inner.right,
                        if enabled { 1 } else { 2 }, elapsed,
                        angle,
                    );
                    if enabled && self.tab == Tab::Configuration && hit == Some(index)
                        && response.hovered() && let Some(at) = pointer
                    {
                        let d = ui_scene::scale(dpi, 11).clamp(7, 24);
                        let left = (inner.right - d).max(inner.left + 1);
                        let top = inner.top + 1;
                        if to_screen(ui_scene::Rect::new(left, top, left + d, top + d)).contains(at) {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                    }
                    paint_override(painter, rect.min, pixels, selected, gear);
                    if elapsed < (if enabled { 1000 } else { 160 }) { ui.ctx().request_repaint(); }
                }
            }
            if hit == Some(index) && key.is_some() {
                // An overridden key takes focus and starts spinning on press,
                // even if the pointer subsequently leaves the key.
                let on_press = self.tab == Tab::Configuration && cache.curves[index].overridden;
                let clicked = if on_press {
                    started_at.is_some() && response.is_pointer_button_down_on()
                        || (response.clicked() && ui.input(|i| i.pointer.primary_pressed()))
                } else {
                    response.clicked()
                };
                if clicked {
                    select = Some((index, hid));
                }
            }
        }
        links.paint(ui);
        let target = target_index.map_or(0, |index| {
            layout.keys.get(index).map_or_else(
                || FIRST_HID + (index - layout.keys.len()) as u16,
                |key| key.hid,
            )
        });
        if self.tab == Tab::Configuration {
            if let Some((index, hid)) = select {
                self.key = (hid != 0).then_some(hid);
                self.curve_action = None;
                self.threshold.cancel();
                self.keyboard_curve.change_key(ui);
                if cache.curves[index].overridden {
                    cache.spins.entry(hid).or_default().start(hid, now);
                }
                ui.ctx().request_repaint();
            } else if hit.is_none() && pointer.is_some_and(|p| space.contains(p))
                && ui.rect_contains_pointer(space) && ui.input(|i| i.pointer.primary_pressed())
            {
                if self.key.take().is_some() {
                    self.curve_action = None;
                    self.threshold.cancel();
                    self.keyboard_curve.change_key(ui);
                }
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
        if let Some((hid, clear_pad, glyph)) = unbind {
            let result = self.remove_binding(hid, clear_pad, glyph);
            self.result(result);
            ui.ctx().request_repaint();
        }
        for i in 0..LANDINGS {
            if !visible[i] && let Some(l) = self.landings[i].take() && !matched[i] {
                // A fifth assignment may commit without a visible destination.
                self.shrink_drag(l.drag, now);
            }
        }
        if let Some(drag) = new_drag {
            self.drag = Some(drag);
            ui.ctx().request_repaint();
        }
        // The card is above the keys. A drop onto it cancels the gesture,
        // just like leaving a drag over an unrelated control.
        if over_card && ui.input(|i| i.pointer.primary_released())
            && let Some(drag) = self.drag.take()
        {
            self.return_drag(drag, now);
            ui.ctx().request_repaint();
        }
        if let Some(drag) = &mut self.drag {
            let direct = match finish {
                Some(Finish::Bind(hid)) if !over_card => Some(hid),
                _ => None,
            };
            if direct.is_some() || ui.input(|i| i.pointer.primary_released()) {
                let drag = self.drag.take().unwrap();
                let mut mods = mods;
                let target = if let Some(hid) = direct {
                    mods.shift = false;
                    hid
                } else if drag.source == 0 && drag.note().is_none()
                    && pointer.is_some_and(|p| drag.origin.contains(p))
                {
                    // Returning to the original tile also cancels a Shift drag.
                    0
                } else if drag.source == 0 {
                    let drop = remap_drop::halljoy_remap_palette_drop(target, FIRST_HID, mods.shift);
                    mods.shift = drop.append;
                    drop.target
                } else { target };
                let reverse = if direct.is_some() { None } else { reverse };
                let result = self.finish_drag(drag, target, mods, reverse, now);
                if result.is_err() { self.return_drag(drag, now); }
                self.result(result);
                ui.ctx().request_repaint();
            } else if let Some(pos) = pointer {
                if drag.source == 0 {
                    let t = remap_scene::halljoy_remap_detach_v1(
                        dpi, px(FREE_DRAG_SIDE), px(drag.origin.width().max(drag.origin.height())),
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
        if let Some(rect) = card && paint_pause(ui, rect, now, self.live.phase) {
            self.engine.set_paused(false);
            ui.ctx().request_repaint();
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
            *width = caption_width(ui.painter(), tr(title), 14.0) + scale(12);
        }
        // The desktop strip uses a 16-unit row with four units above and below.
        let height = scale(24);
        let mut tabs = [ui_scene::Rect::default(); Tab::ALL.len()];
        let tabs = &mut tabs[..order.len()];
        // A dot works with the desktop hover hint. A phone has no hover,
        // so reserve the measured USB caption even beside a compact profile.
        let extension = if cfg!(target_os = "android") {
            (caption_width(ui.painter(), "USB", 13.) + scale(12) - scale(18)).max(0)
        } else { 0 };
        let strip_width = (width - extension).max(0);
        layout_tabs(strip_width, height, dpi, true, &widths[..order.len()], tabs);
        let last = tabs.last().unwrap();
        let mut placement = SelectorPlacement::default();
        halljoy_profile_selector_place_v1(strip_width, last, dpi, &mut placement);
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
        let (now, focused, pressed, down, released, pointer) = ui.input(|i| (
            i.time, i.focused && !i.key_pressed(egui::Key::Escape),
            i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.primary_released(),
            i.pointer.interact_pos(),
        ));
        let mut captured = self.tab_indicator.held();
        for ((tab, title), bounds) in order.iter().copied().zip(tabs.iter().copied()) {
            let rect = at(bounds);
            let response = ui.interact(
                rect,
                egui::Id::new(("halljoy-tab", tab as u8)),
                Sense::click_and_drag(),
            );
            if pressed && (response.is_pointer_button_down_on()
                || response.clicked_by(egui::PointerButton::Primary))
            {
                captured = true;
            }
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr(title)));
        }
        let mut held = None;
        if captured && focused && ui.is_enabled() && (down || released)
            && let Some(point) = pointer
        {
            let (index, cursor) = tab_cursor(tabs, (point - strip.min) * pixels);
            self.tab = order[index].0;
            if down {
                held = Some(self.tab_indicator.hold(now, cursor, order.len()));
            }
        }
        let selected = self.tab_index();
        let camera = held.or_else(|| self.tab_indicator.position(now, selected, order.len()));
        if self.tab_indicator.animating(now) {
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
        let icon = placement.icon_button(dpi);
        let compact = placement.compact();
        #[cfg(not(target_os = "android"))]
        let (label, ink) = self.automatic.badge(compact);
        #[cfg(target_os = "android")]
        let (label, ink) = ("USB", ACCENT);
        let mut selector = placement.bounds;
        selector.right += extension;
        let width = if icon.is_some() {
            selector.height() + extension
        } else {
            let inset = scale(2);
            selector.top += inset;
            selector.bottom -= inset;
            selector.left += inset;
            selector.right -= inset;
            // Keep the compact chip a labelled button even when two rows
            // of tabs or a translated caption reduce the available width.
            (caption_width(ui.painter(), label, 13.0) + scale(20))
                .max(scale(if compact { 56 } else { 74 }))
                .min((selector.width() - scale(44)).max(1))
        };
        let auto = at(ui_scene::Rect::new(selector.right - width, selector.top, selector.right, selector.bottom));
        selector.right -= width + scale(6);
        let state = ui.interact(auto, ui.id().with("profile-automatic"), Sense::click());
        paint_remap_texture(ui.painter(), auto, GamepadTexture::Button {
            hot: state.hovered(), pressed: state.is_pointer_button_down_on(), enabled: true,
        });
        if icon.is_some() && !cfg!(target_os = "android") {
            ui.painter().circle_filled(auto.center(), 4.0, ink);
        } else {
            paint_caption(ui.painter(), auto, label, 13.0, ink, CENTER_CAPTION);
        }
        #[cfg(not(target_os = "android"))]
        let hint = self.automatic.description();
        #[cfg(target_os = "android")]
        let hint = label;
        if state.on_hover_text(hint).clicked() {
            #[cfg(not(target_os = "android"))]
            self.toggle_auto();
            #[cfg(target_os = "android")]
            { self.shell.usb = true; }
        }
        let button = if let Some(bounds) = icon {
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
        let profile = self.profile_menu(&button, icon.is_some());
        if previous != self.tab {
            if previous == Tab::Configuration {
                self.key = None;
                self.curve_action = None;
                self.keyboard_curve.cancel();
                self.threshold.cancel();
            }
            self.pages.scroll[previous as usize].stop();
            self.pages.selected = self.tab as usize;
            egui::Popup::close_all(ui.ctx());
            ui.ctx().request_repaint();
            self.drag = None;
            self.palette_return = None;
            self.palette_hover = Default::default();
            self.landings = [None; LANDINGS];
            self.removals.clear();
            self.preview_cache.badges.clear();
            self.edit = None;
        }
        if let Some(profile) = profile {
            let result = self.activate(profile);
            if result.is_ok() { self.automatic.manual(); }
            self.result(result);
        }
    }
}

impl App {
    fn save_close_dialog(&mut self, ctx: &egui::Context) {
        if !self.shell.failed_close { return; }
        let response = egui::Modal::new(egui::Id::new("save-failed-close")).show(ctx, |ui| {
            ui.set_max_width(420.);
            widgets::label(ui, tr("HallJoy - save failed"));
            if let Some(error) = self.store.save_error() { widgets::label(ui, &error); }
            ui.horizontal_wrapped(|ui| {
                if ui.halljoy_button(tr("Cancel")).clicked() {
                    self.shell.failed_close = false;
                }
                if ui.halljoy_button(tr("Save")).clicked() {
                    self.store.retry_save();
                    if self.store.flush().is_ok() {
                        self.shell.failed_close = false;
                        self.shell.exiting = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                if ui.halljoy_button(tr("Discard changes")).clicked() {
                    self.shell.failed_close = false;
                    self.shell.discard_on_exit = true;
                    self.shell.exiting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
        if response.should_close() { self.shell.failed_close = false; }
    }

    fn update_frame(&mut self, context: &egui::Context) {
        if locale::faces::apply(context, self.language, &mut self.font_language) {
            self.pages.clear();
        }
        fonts::begin_frame(context);
        #[cfg(not(target_os = "android"))]
        self.placement.observe(context);
        let visible = self.shell.visible();
        // A host with no readable digital channel can still show real window
        // key events. A detached native owner must never seed the fallback.
        let digital = if self.live.native_preview { [0; 4] } else {
            context.input(|i| focused_digital_preview(self.live.digital_preview, visible && i.focused, &i.events))
        };
        let tester = (visible && self.tab == Tab::Tester).then_some(&mut self.tester);
        match self.engine.read_snapshot(visible, tester, false) {
            Ok(None) => context.request_repaint_after(std::time::Duration::from_millis(2)),
            Ok(Some(live)) => {
                let previous_layout = self.layout;
                let changed = self.live.layout != live.layout
                    || self.live.depths.is_some() != live.depths.is_some()
                    || match (&self.live.assignments, &live.assignments) {
                        (Some(a), Some(b)) => !std::sync::Arc::ptr_eq(a, b),
                        (None, None) => false,
                        _ => true,
                    };
                if changed {
                    self.remember_layout(live.layout);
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
        #[cfg(not(target_os = "android"))]
        self.poll_file_dialog(context);
        if !self.live.native_preview { self.live.digital_preview = digital; }
        if let Some(reason) = links::take_feedback(context) {
            self.notice = Some((true, reason));
        }
        self.shell_frame(context);
        self.update_support(context, LogAction::Poll);
        if self.live.stopping {
            // Console termination and Unix session shutdown have no save
            // prompt. Use the same transaction as the native session query.
            #[cfg(not(target_os = "android"))]
            if !self.shell.discard_on_exit && let Err(error) = self.prepare_logoff(context) {
                eprintln!("HallJoy could not save the session: {error}");
            }
            context.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        // An automatic profile switch would discard the open unsaved layout.
        #[cfg(not(target_os = "android"))]
        if self.edit.is_none() && !self.secondary_dialog() && !self.browser.busy() {
            self.follow_focus(context);
        }
        self.draw(context);
        let _ = self.licenses.draw(context);
        #[cfg(any(windows, target_os = "linux"))]
        if let Err(e)=self.driver.draw(context,self.shell.owner,self.live.setup_needed,
            self.shell.visible() && self.edit.is_none() && !self.secondary_dialog() && !self.browser.busy()) {
            self.result(Err(e));
        }
        #[cfg(not(target_os = "android"))]
        self.manual_log_dialog(context);
        self.settings_dialogs(context);
        self.save_close_dialog(context);
        self.sync_commands(context);
        #[cfg(not(target_os = "android"))]
        let focused = context.input(|i| i.focused);
        #[cfg(not(target_os = "android"))]
        let filter_focus = (focused, focused && self.keyboard_gameplay(context));
        #[cfg(not(target_os = "android"))]
        if self.filter_dirty || self.filter_focus != filter_focus
            || self.retry_filter_at.is_some_and(|at| std::time::Instant::now() >= at) {
            let policy = crate::platform::filter::Plan::from_profile(&self.document,
                &self.action_indexes[..pad_count(&self.document)], self.midi.as_ref(), self.keep);
            let result = self.engine.set_filter(policy.in_main_window(filter_focus.1), focused);
            self.filter_dirty = false;
            self.filter_focus = filter_focus;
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
        let visible = self.shell.visible() && self.tab == Tab::Mouse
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

// Keep the card in the keyboard housing, independent of the mouse and
// surplus window width. Painting it must never allocate a row above the tabs.
fn pause_bounds(housing: Rect) -> Rect {
    Rect::from_center_size(housing.center(), housing.size().min(Vec2::new(440., 96.)))
}

fn pause_button(card: Rect) -> Rect {
    if card.width() < 174. || card.height() < 48. {
        return card.shrink(2.0_f32.min(card.height().min(card.width()).max(0.) * 0.1));
    }
    let size = Vec2::new((card.width() / 3.).min(104.), (card.height() - 28.).clamp(0., 32.));
    Rect::from_center_size(pos(card.right() - 18. - size.x * 0.5, card.center().y), size)
}

fn paint_pause(ui: &egui::Ui, card: Rect, now: u32, phase: Phase) -> bool {
    if !card.is_positive() || !ui.is_rect_visible(card) { return false; }
    let (heading, detail_text) = match phase {
        Phase::Retrying => ("Input could not start", "Retrying automatically"),
        Phase::Manual => ("Input could not start", "Click Resume to try again"),
        Phase::Restart => ("Restart required", "Devices could not be restored"),
        Phase::Starting | Phase::Resuming | Phase::Pausing => (phase.label(), ""),
        _ => ("HallJoy is paused", "Input processing is stopped"),
    };
    let ready = phase.actionable();
    if card.width() < 174. || card.height() < 48. {
        ui.painter().rect_filled(card, 4., Color32::from_rgb(222, 167, 82));
        let label = if ready { "Resume" } else { phase.label() };
        return widgets::button(ui, pause_button(card), "pause-preview-resume", tr(label), ready);
    }
    // Eat clicks over the panel, including the gaps between its labels.
    ui.interact(card, ui.id().with("pause-preview"), Sense::click_and_drag());
    let painter = ui.painter().with_clip_rect(card);
    let panel = card.shrink(8.);
    let accent = Color32::from_rgb(222, 167, 82);
    let pulse = 0.5 - 0.5 * ((now % 2400) as f32 * std::f32::consts::TAU / 2400.).cos();
    painter.rect_filled(card, 10., Color32::from_gray(26));
    for spread in (1..=6).rev() {
        let alpha = (5. + pulse * if spread > 3 { 8. } else { 15. }) / 255.;
        painter.rect_filled(panel.expand(spread as f32), 8 + spread, accent.gamma_multiply(alpha));
    }
    painter.rect_filled(panel, 8., Color32::from_rgb(40, 33, 24));
    painter.rect_stroke(panel, 8., Stroke::new(1., accent), egui::StrokeKind::Inside);
    let button = pause_button(card);
    let left = card.left() + 20.;
    let right = button.left() - 12.;
    let split = card.center().y + 6.;
    let compact = card.height() < 70. || detail_text.is_empty();
    let title = Rect::from_min_max(pos(left, card.top() + 14.),
        pos(right, if compact { card.bottom() - 14. } else { split }));
    paint_caption(&painter, title, tr(heading), if compact { 16. } else { 24. },
        Color32::from_rgb(250, 219, 166), LEFT_CAPTION);
    if !compact {
        let detail = Rect::from_min_max(pos(left, split), pos(right, card.bottom() - 14.));
        paint_caption(&painter, detail, tr(detail_text), 16., widgets::MUTED, LEFT_CAPTION);
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    widgets::button(ui, button, "pause-preview-resume", tr("Resume"), ready)
}

impl Snapshot {
    fn banner_notice(&self) -> Option<RuntimeNotice> {
        if self.link_warning { Some(RuntimeNotice::Hint(crate::platform::waiting::UNSTABLE)) }
        else { self.notice }
    }

    fn pause_visible(&self) -> bool {
        self.paused || matches!(self.phase, Phase::Resuming | Phase::Pausing)
    }
}

impl App {
    fn draw_body(&mut self, ui: &mut egui::Ui) {
        if !self.live.pause_visible() && (self.live.depths.is_none() || self.live.banner_notice().is_some() || self.live.advisory != 0) {
            use halljoy_mapping::support_advisory::{DISMISS_DELAY_SECS, dismissible};
            let dismissible = dismissible(self.live.advisory, self.live.depths.is_some(), self.live.banner_notice().is_some());
            if !self.dismissed_banner || !dismissible {
                let ready = self.banner_started.elapsed().as_secs() >= DISMISS_DELAY_SECS;
                let (close, log_action) = Self::support_banner(
                    ui, &self.live, dismissible, ready);
                if close { self.dismissed_banner = true; }
                if log_action != LogAction::Poll { self.update_support(ui.ctx(), log_action); }
            }
        }
        self.navigation(ui);
        if self.tab != Tab::Profiles { self.browser.leave(); }
        if self.tab != Tab::Configuration {
            self.keyboard_curve.cancel();
            self.threshold.cancel();
        }
        if self.tab != Tab::Mouse {
            self.mouse_curve.cancel();
        }
        if let Some(error) = self.store.save_error() {
            ui.horizontal_wrapped(|ui| {
                widgets::ink_label(ui, tr("HallJoy - save failed"), Color32::LIGHT_RED);
                widgets::label(ui, &error);
                if ui.halljoy_button(tr("Save")).clicked() { self.store.retry_save(); }
            });
        }
        if let Some((error, text)) = &self.notice {
            widgets::ink_label(ui, tr(text), if *error { Color32::LIGHT_RED } else { ACCENT });
        }
        self.viewport(ui);
    }

    fn mouse_panel(&mut self, ui: &mut egui::Ui) {
        // Shared slider rows and animated sections include their spacing.
        // Extra toolkit gaps otherwise jump into view on the first frame.
        ui.spacing_mut().item_spacing.y = 0.;
        let mut settings = self.mouse;
        mouse_toggle(ui, 7805, &mut settings.visible, "Mouse to bind");
        // The preview already sampled this frame. Keep the section in phase.
        let open = self.mouse_visibility.progress();
        if !settings.visible && ui.is_enabled() {
            self.cancel_block_capture(2);
        }
        if settings.visible != self.mouse.visible {
            ui.ctx().request_repaint();
        }
        show_section(ui, "mouse", open, settings.visible, |ui| {
            ui.add_space(6.);
            for (label, value, range, unit) in [
                (
                    "Wheel scroll pulse duration",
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
            if !cfg!(target_os = "android") {
                ui.add_space(4.);
                let label = tr("Block Bound Mouse Buttons");
                let mut enabled = self.document.get("Input", "BlockBoundMouseButtons") == Some("1");
                if ui.halljoy_switch_row(&mut enabled, label, 28, false).changed() {
                    let mut doc = self.document.clone();
                    doc.set("Input", "BlockBoundMouseButtons", u8::from(enabled));
                    let result = self.save(doc);
                    self.result(result);
                }
                self.block_exception(ui, 2, enabled);
            }
        });
        if ui.is_enabled() && settings != self.mouse {
            let result = (|| {
                self.apply_preferences(|global| settings.write(global), |engine| engine.set_mouse_settings(settings))?;
                self.mouse = settings;
                Ok(())
            })();
            self.result(result);
        }
        ui.add_space(12.0);
        let enabled = self.mouse_stick_panel(ui);
        if (settings.visible || enabled) && let Some(message) = self.live.mouse_access_hint() {
            widgets::label(ui, locale::banner_text(message));
        }
    }

    fn cancel_pointer(&mut self, context: &egui::Context) {
        if self.tab_indicator.held() {
            self.tab_indicator.position(context.input(|i| i.time), self.tab_index(), self.order().len());
        }
        if let Some(drag) = self.drag.take() {
            self.return_drag(drag, context.input(|i| (i.time * 1000.) as u64 as u32));
            context.request_repaint();
        }
        self.mouse_curve.cancel();
        self.keyboard_curve.cancel();
        self.threshold.cancel();
        self.pages.scroll[self.tab as usize].stop();
        if let Some(edit) = &mut self.edit {
            edit.cancel_gesture();
        }
        context.stop_dragging();
    }

    fn secondary_dialog(&self)->bool{
        #[cfg(any(windows, target_os = "linux"))]
        if self.driver.active() {return true;}
        #[cfg(not(target_os = "android"))]
        if self.file_dialog.is_some() || self.manual_log.is_some() {return true;}
        self.licenses.visible()||self.shell.failed_close||self.settings_dialogs.active()
    }
    fn draw(&mut self, context: &egui::Context) {
        locale::use_language(self.language);
        // Android and some desktop touch drivers send a synthetic release
        // after cancellation. That release must never remove or swap a bind.
        if context.input(|i| i.events.iter().any(|e| matches!(e,
            egui::Event::Touch { phase: egui::TouchPhase::Cancel, .. }
            | egui::Event::WindowFocused(false)
        ))) {
            self.cancel_pointer(context);
        }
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
            self.cancel_pointer(context);
        }
        let accepts_text =
            context.memory(|memory| self.typing.iter().any(|&id| memory.has_focus(id)));
        let blocked=self.secondary_dialog();
        if self.drag.is_some() && (blocked || !context.input(|i| i.focused)
            || context.input(|i| i.key_pressed(egui::Key::Escape)))
        {
            self.cancel_pointer(context);
        }
        if !blocked { self.shortcuts(context, accepts_text); }
        self.show_notification(context);
        self.typing.clear();
        // Keep gameplay keys from activating the last focused UI control.
        if !accepts_text && self.edit.is_none() && !self.licenses.visible() {
            gestures::gameplay(context);
        }
        // HID/mouse changes wake the window. Keep a slow check for signals,
        // foreground profiles, diagnostic timeouts and shell state.
        context.request_repaint_after(Duration::from_millis(120));
        // Tray, input, profiles, shortcuts, overlay and service recovery
        // continue independently. Suppress only the invisible root scene.
        if !self.shell.visible() && self.edit.is_none() {
            if self.drag.is_some() { self.cancel_pointer(context); }
            return;
        }
        let panel = Frame::central_panel(&context.style());
        let mut content_margin = panel.inner_margin;
        content_margin.top = 0;
        content_margin.left = 12;
        content_margin.right = 14;
        egui::CentralPanel::default()
            .frame(panel.inner_margin(0))
            .show(context, |ui| {
                if let Some(edit) = &self.edit {
                    let editor = egui::ViewportId::from_hash_of("halljoy-layout-editor");
                    let mut embedded = false;
                    context.show_viewport_immediate(
                        editor,
                        egui::ViewportBuilder::default()
                            .with_title(locale::plain(&edit.window_title(&self.catalog)))
                            .with_inner_size([1120., 780.])
                            .with_min_inner_size([420., 380.]),
                        |ctx, class| {
                            embedded = class == egui::ViewportClass::Embedded;
                            if !embedded && ctx.input(|i| i.viewport().close_requested()) {
                                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                                if let Some(edit) = &mut self.edit { edit.window_close(); }
                            }
                            let mut render = |child: &mut egui::Ui| {
                                Frame::new().inner_margin(16).show(child, |child| {
                                    egui::ScrollArea::vertical()
                                        .auto_shrink([false,false])
                                        .scroll_source(egui::scroll_area::ScrollSource {
                                            drag: child.input(|i| i.any_touches()),
                                            ..Default::default()
                                        })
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
                if blocked {ui.disable();}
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
                for drag in self.landings.iter().flatten().map(|l| l.drag).chain(self.palette_return).chain(self.drag) {
                    let top = context.layer_painter(egui::LayerId::new(
                        egui::Order::Tooltip,
                        egui::Id::new("binding-drag"),
                    ));
                    let pose = drag.pose;
                    let pixels = context.pixels_per_point();
                    let inset = ((FREE_DRAG_SIDE * pixels).round() - (pose.size * pixels).round()) * 0.5;
                    let min = pos(
                        ((pose.x * pixels).round() + inset.trunc()) / pixels,
                        ((pose.y * pixels).round() + inset.trunc()) / pixels,
                    );
                    let icon = Rect::from_min_size(min, Vec2::splat(pose.size));
                    if let Some(note) = drag.note() {
                        midi::badge(&top, icon, note, false, pose.padding);
                    } else {
                        paint_shared_gamepad_icon(
                            &top, icon, drag.action, self.icon_style(drag.pad), false, pose.padding,
                        );
                    }
                }
                if self.palette_return.is_some() || self.landings.iter().any(Option::is_some) {
                    context.request_repaint();
                }
            });
    }
}

fn pad_count(doc: &ProfileDocument) -> usize {
    doc.active_gamepads()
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
    fn halljoy_toggle(&mut self, value: &mut bool, label: &str) -> egui::Response {
        self.halljoy_switch_row(value, label, 26, true)
    }
    fn halljoy_switch_row(&mut self, value: &mut bool, label: &str, height: i32, switch_only: bool) -> egui::Response;
    fn halljoy_check(&mut self, value: &mut bool, label: &str) -> egui::Response;
}

impl PageControls for egui::Ui {
    fn halljoy_button(&mut self, label: impl AsRef<str>) -> egui::Response {
        let label = label.as_ref();
        let color = color32(halljoy_mapping::ui_palette::TEXT);
        let text = lettering::Paragraph::new(self.painter(), label, color,
            (self.available_width() - 24.).max(1.));
        let size = Vec2::new(24.0 + text.size().x, 28.0f32.max(text.size().y + 8.0));
        let (rect, response) = self.allocate_exact_size(size, Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, self.is_enabled(), label));
        if self.is_rect_visible(rect) {
            paint_remap_texture(self.painter(), rect, GamepadTexture::Button {
                hot: response.hovered(), pressed: response.is_pointer_button_down_on(), enabled: widgets::paint_enabled(self),
            });
            let at = rect.center() - text.size()*0.5;
            text.paint(self.painter(), at, color);
        }
        response
    }

    fn halljoy_switch_row(&mut self, value: &mut bool, label: &str, height: i32, switch_only: bool) -> egui::Response {
        use halljoy_mapping::{configuration_layout::halljoy_config_curve_switch, ui_scene};
        let pixels = self.ctx().pixels_per_point();
        let color = color32(halljoy_mapping::ui_palette::TEXT);
        let bounds = halljoy_config_curve_switch(&ui_scene::Rect::new(0, 0, 0, height));
        let w = bounds.width() as f32;
        let h = bounds.height() as f32;
        let left = w + 10.;
        let text = lettering::Paragraph::new(self.painter(), label, color,
            (self.available_width() - left).max(1.));
        let width = text.size().x;
        let size = Vec2::new(w + 10.0 + width, (height as f32).max(text.size().y));
        let (row, area) = self.allocate_exact_size(size, Sense::hover());
        let track = Rect::from_center_size(pos(row.left()+w*0.5, row.center().y), Vec2::new(w,h));
        // Like ToggleSwitchOnly in the original keyboard settings, reserve
        // the whole label for localized help but hit-test only the switch.
        // Mouse settings retain their existing full-row targets.
        let hit = if switch_only { track } else { area.rect };
        let mut response = self.interact(hit, area.id.with("toggle"), Sense::click());
        response.rect = area.rect;
        if response.clicked() && (!switch_only || !response.clicked_by(egui::PointerButton::Primary)
            || response.interact_pointer_pos().is_some_and(|p| track.contains(p)))
        {
            *value = !*value;
            response.mark_changed();
        }
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, self.is_enabled(), *value, label));
        if self.is_rect_visible(row) {
            let at = self.ctx().animate_bool_with_time(response.id, *value, 0.12);
            let ink = Color32::from_gray(68).lerp_to_gamma(ACCENT, at);
            self.painter().rect_filled(track, h*0.5, ink);
            let center = pos(row.left()+h*0.5+(w-h)*at, row.center().y);
            self.painter().circle_filled(center, h*0.5-2.0/pixels.max(1.0), Color32::from_gray(239));
            let at = pos(row.left() + left, row.center().y - text.size().y * 0.5);
            text.paint(self.painter(), at, color);
        }
        response
    }

    fn halljoy_check(&mut self, value: &mut bool, label: &str) -> egui::Response {
        let color = color32(halljoy_mapping::ui_palette::TEXT);
        let text = lettering::Paragraph::new(self.painter(), label, color,
            (self.available_width() - 28.).max(1.));
        let width = text.size().x;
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
            let at = pos(row.left() + 28., row.center().y - text.size().y * 0.5);
            text.paint(self.painter(), at, color);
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
// Short physical button names identify distinct inputs even in a small preview.
const FIT_CAPTION: CaptionStyle = CaptionStyle {
    centered: true,
    ellipsis: false,
};
const LEFT_CAPTION: CaptionStyle = CaptionStyle {
    centered: false,
    ellipsis: true,
};

/// Returns the natural width in physical pixels, matching the renderer for this point size.
fn caption_width(painter: &egui::Painter, text: &str, points: f32) -> i32 {
    let scale = painter.ctx().pixels_per_point();
    if points == 14. {
        return lettering::width(painter, text);
    }
    caption_font(text)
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
    if points == 14. && style != FIT_CAPTION {
        lettering::paint(painter, rect, text, color, style.centered);
        return;
    }
    let scale = painter.ctx().pixels_per_point();
    let size = [
        (rect.width() * scale).round() as u32,
        (rect.height() * scale).round() as u32,
    ];
    let em = (points * scale).round();
    let id = fonts::caption_cache();
    let key = (egui::Id::new(text), size, em.to_bits(), style);
    let context = painter.ctx();
    let texture = context.data_mut(|data| {
        data.get_temp_mut_or_default::<Captions>(id).get(key, Some(text))
    });
    let texture = texture.unwrap_or_else(|| {
        let texture = images::Image::caption(context,text,size,em,style);
        let draw = texture.as_ref().map(images::Image::view);
        context.data_mut(|data| {
            data.get_temp_mut_or_default::<Captions>(id)
                .put(key, Some(text), texture, texture_cache::CAPTIONS);
        });
        draw
    });
    let painter = painter.with_clip_rect(rect);
    if let Some(texture) = texture {
        texture.paint(&painter,rect,color);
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
    let mut glyphs = painter.layout_job(job);
    if style == FIT_CAPTION {
        let factor = (rect.size() / glyphs.size()).min_elem();
        if factor < 1. {
            glyphs = painter.layout_no_wrap(
                text.into(),
                egui::FontId::proportional(points * factor),
                color,
            );
        }
    }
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

// An egui Area seeds the next frame with its last measured size. Give dynamic
// lists fresh room to grow, while letting short results shrink to their content.
fn prepare_list_surface(ui: &mut egui::Ui, max_height: f32) {
    ui.set_max_height(max_height.max(1.));
    // Keep partially scrolled rows out of fixed search fields and footer actions.
    ui.visuals_mut().clip_rect_margin = 0.;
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
    let screen = response.ctx.content_rect();
    let border = 1.0 / scale;
    let width = response.rect.width().max(minimum_width).min(screen.width());
    let room = (screen.bottom() - response.rect.bottom()).max(response.rect.top() - screen.top());
    egui::Popup::menu(response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(width)
        .frame(
            Frame::new()
                .fill(PANEL)
                .stroke(Stroke::new(border, BORDER)),
        )
        .show(|ui| {
            ui.set_width((width - 2. * border).max(1.));
            prepare_list_surface(ui, room - 2. * border);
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
    paint_combo_row(ui, rect, label_bounds, label, hot, selected, false);
}

fn paint_combo_row(
    ui: &egui::Ui, rect: Rect, label_bounds: Rect, label: &str, hot: bool, selected: bool, confirming: bool,
) {
    use halljoy_mapping::{combo_popup::row_colors, ui_palette};
    let (fill, ink) = row_colors(
        ui_palette::colorref(ui_palette::ACCENT),
        ui_palette::colorref(ui_palette::TEXT),
        hot,
        selected,
        confirming,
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
    paint_remap_texture_at(painter, rect, glyph, None);
}

// A hovered palette tile reuses its resting texture at a fractional
// destination. This keeps small movements smooth and the cache bounded.
fn paint_remap_texture_at(painter: &egui::Painter, rect: Rect, glyph: GamepadTexture, dest: Option<Rect>) {
    use halljoy_mapping::remap_icons::{GamepadIcon, power_glyph};

    let context = painter.ctx();
    let scale = context.pixels_per_point();
    let size = [
        (rect.width() * scale).round() as u32,
        (rect.height() * scale).round() as u32,
    ];
    let origin = if matches!(glyph, GamepadTexture::Button { .. } | GamepadTexture::Chip { .. }
        | GamepadTexture::Field { .. } | GamepadTexture::Check { .. }) {
        (rect.min * scale).round() / scale
    } else {
        rect.min
    };
    let target = Rect::from_min_size(
        origin,
        Vec2::new(size[0] as f32 / scale, size[1] as f32 / scale),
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
    let id = fonts::texture_cache(animated);
    let cached = context.data_mut(|data| {
        data.get_temp_mut_or_default::<Entries>(id).get(key, None).flatten()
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
                        font,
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
                plan.rasterize(bounds)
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
                plan.rasterize(bounds)
            }
        };
        let Some(pixels) = pixels else {
            return;
        };
        let image = egui::ColorImage::from_rgba_premultiplied(
            size.map(|n| n as usize),
            pixels.data(),
        );
        let texture =
            images::Image::load(context,"HallJoy control",image,egui::TextureOptions::LINEAR);
        let draw = texture.view();
        let budget = if animated { texture_cache::ANIMATED } else { texture_cache::STATIC };
        context.data_mut(|data| {
            data.get_temp_mut_or_default::<Entries>(id).put(key, None, Some(texture), budget);
        });
        draw
    };
    texture.paint(painter, dest.unwrap_or(target), Color32::WHITE);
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
            FIT_CAPTION,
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

// On hosts without a global Raw Input sink, consume only key identities
// already delivered to the main window. Never infer a switch from travel.
fn focused_digital_preview(mut held: [u64; 4], focused: bool, events: &[egui::Event]) -> [u64; 4] {
    if !focused { return [0; 4]; }
    for event in events {
        if matches!(event, egui::Event::WindowFocused(false)) { held = [0; 4]; }
        let egui::Event::Key { key, physical_key, pressed, .. } = event else { continue };
        let key = physical_key.unwrap_or(*key);
        let hid = match key {
            egui::Key::Escape => 41,
            _ => match halljoy_mapping::settings_pages::shortcut_code(key.name()) {
                Some(code @ 1..=255) => code as usize,
                _ => continue,
            },
        };
        let mask = 1u64 << (hid % 64);
        if *pressed { held[hid / 64] |= mask; } else { held[hid / 64] &= !mask; }
    }
    held
}

fn paint_digital_indicator(painter: &egui::Painter, inner: Rect, dpi: u32, pixels: f32) {
    use halljoy_mapping::ui_scene::scale;
    let radius = scale(dpi, 7).clamp(5, 12) as f32 * 0.5 / pixels;
    let inset = scale(dpi, 3).clamp(1, 8) as f32 / pixels + radius;
    painter.with_clip_rect(inner).circle(
        inner.left_bottom() + Vec2::new(inset, -inset), radius,
        Color32::from_rgba_unmultiplied(120, 210, 140, 230),
        Stroke::new(1.2 / pixels, Color32::from_rgba_unmultiplied(10, 10, 10, 220)),
    );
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
        fonts::paint_key_label(painter, label, &key.label, plan.label_px as f32 / pixels, pixels);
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
    fn pause_is_centered_on_keyboard_and_resume_does_not_move_the_tabs() {
        let ctx = egui::Context::default();
        for size in [Vec2::new(915., 282.), Vec2::new(310., 78.), Vec2::new(220., 54.), Vec2::new(140., 37.), Vec2::new(84., 23.)] {
            let housing = Rect::from_min_size(pos(18., 10.), size);
            let card = pause_bounds(housing);
            assert_eq!(card.center(), housing.center());
            assert!(housing.contains_rect(card));
            assert!(card.contains_rect(pause_button(card)));
            if size.x > 440. { assert_eq!(card.size(), Vec2::new(440., 96.)); }
            let point = pause_button(card).center();
            let frame = |events| {
                let mut resume = false;
                let _ = ctx.run(RawInput { events, screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO, Vec2::new(1200.,720.))), ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.allocate_space(size);
                        let cursor = ui.cursor();
                        resume = paint_pause(ui, card, 123, Phase::Paused);
                        assert_eq!(ui.cursor(), cursor);
                    });
                });
                resume
            };
            let press = |pressed| Event::PointerButton {
                pos: point, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
            };
            assert!(!frame(vec![]));
            assert!(!frame(vec![Event::PointerMoved(point), press(true)]));
            assert!(frame(vec![press(false)]));
        }
    }

    #[test]
    fn digital_preview_dot_preserves_physical_dpi_limits() {
        let ctx = egui::Context::default();
        for (dpi, diameter, pad) in [(48, 5., 2.), (96, 7., 3.), (144, 11., 5.), (192, 12., 6.), (384, 12., 8.)] {
            let pixels = dpi as f32 / 96.;
            let inner = Rect::from_min_size(pos(20., 15.), Vec2::splat(60.));
            let shapes = ctx.run(Default::default(), |ctx| {
                paint_digital_indicator(&ctx.debug_painter(), inner, dpi, pixels);
            });
            assert!(shapes.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Circle(c)
                if (c.radius * pixels * 2. - diameter).abs() < 0.001
                && ((c.center.x - inner.left() - c.radius) * pixels - pad).abs() < 0.001
                && ((inner.bottom() - c.center.y - c.radius) * pixels - pad).abs() < 0.001
                && (c.stroke.width * pixels - 1.2).abs() < 0.001)));
        }
    }

    #[test]
    fn digital_preview_uses_physical_keys_and_clears_on_focus_loss() {
        let event = |pressed| Event::Key { key: egui::Key::Z, physical_key: Some(egui::Key::W),
            pressed, repeat: false, modifiers: Modifiers::NONE };
        let held = focused_digital_preview([0; 4], true, &[event(true)]);
        assert_eq!(held, [1 << 26, 0, 0, 0]);
        assert_eq!(focused_digital_preview(held, true, &[event(false)]), [0; 4]);
        assert_eq!(focused_digital_preview(held, false, &[]), [0; 4]);
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn digital_preview_green_dot_is_independent_of_blue_depth() {
        let temp = isolated::Directory::new().unwrap();
        let mut app = temp.window().unwrap();
        let ctx = egui::Context::default();
        let draw = |app: &mut App| ctx.run(RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(940., 870.))),
            ..Default::default()
        }, |context| app.draw(context));
        let dot = |out: &egui::FullOutput| out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Circle(c) if c.fill == Color32::from_rgba_unmultiplied(120, 210, 140, 230) =>
                Some((s.clip_rect, c.center, c.radius, c.stroke.width)),
            _ => None,
        });
        app.live.depths = None;
        app.live.digital_preview[0] = 1 << 26;
        let (inner, center, radius, width) = dot(&draw(&mut app)).unwrap();
        assert_eq!(center, inner.left_bottom() + Vec2::new(6.5, -6.5));
        assert_eq!((radius, width), (3.5, 1.2));
        app.live.depths = Some([0.; halljoy_mapping::KEY_COUNT]);
        app.live.depths.as_mut().unwrap()[26] = 0.85;
        let both = draw(&mut app);
        let has_fill = |out: &egui::FullOutput| out.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Rect(r) if r.fill == ACCENT && r.rect.contains(center)));
        assert!(dot(&both).is_some() && has_fill(&both));
        app.live.blocked_preview[0] = 1 << 26;
        let blocked = draw(&mut app);
        assert!(dot(&blocked).is_none() && has_fill(&blocked));
        assert_eq!(app.live.digital_preview[0], 1 << 26);
        app.live.blocked_preview[0] = 1 << 4;
        assert!(dot(&draw(&mut app)).is_some());
        app.live.digital_preview = [0; 4];
        let analog = draw(&mut app);
        assert!(dot(&analog).is_none() && has_fill(&analog));
    }

    #[test]
    fn mouse_buttons_resize_with_complete_labels() {
        let font = caption_font("LMB").unwrap();
        let ctx = egui::Context::default();
        for (slot, &label) in halljoy_mapping::mouse_preview::CAPTIONS.iter().enumerate() {
            for w in [8, 12, 18, 25, 40] {
                for h in [8, 14, 20, 28] {
                    let mut plan = halljoy_mapping::keyboard_paint::KeyPaintPlan::default();
                    plan.label_px = 16;
                    let size = [w,h];
                    let em = font.fitted_caption_em(label, size, 16.).unwrap();
                    assert!(em <= 16. && em > 0.);
                    assert!(font.caption_width(label, em).unwrap() <= w as i32);
                    let expected = font.caption_mask(label, size, em, FIT_CAPTION).unwrap();
                    assert!(expected.data().iter().any(|&v| v != 0));
                    let output = ctx.run(Default::default(), |ctx| {
                        paint_mouse_slot(&ctx.debug_painter(), Rect::from_min_size(
                            pos(5., 5.), Vec2::new(w as f32 + 4., h as f32 + 2.)),
                            slot, 0., &plan, 0.);
                    });
                    let mask = output.textures_delta.set.iter().find(|(_, delta)|
                        delta.image.size() == [w as usize, h as usize]).unwrap();
                    let egui::ImageData::Color(data) = &mask.1.image;
                    for (pixel, rgba) in data.pixels.iter().zip(expected.data().chunks_exact(4)) {
                        assert_eq!(pixel.to_array(), rgba, "partial {label} at {w}x{h}");
                    }
                }
            }
        }
        assert_eq!(font.fitted_caption_em("LMB", [40, 28], 12.), Some(12.));
        assert_eq!(font.fitted_caption_em("LMB", [0, 0], 12.), None);
    }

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
    fn shared_combo_resizes_after_filtering_and_clips_scrolled_rows() {
        for searchable in [false, true] {
            let context = egui::Context::default();
            let frame = |width, count| {
                let mut geometry = None;
                let _ = context.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900., 720.))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let (bounds, _) =
                                ui.allocate_exact_size(Vec2::new(width, 26.), Sense::hover());
                            let anchor = combo_face(ui, bounds, "resizing", "Test");
                            egui::Popup::open_id(ctx, egui::Popup::default_response_id(&anchor));
                            combo_popup(&anchor, 200., |ui, h| {
                                let w = ui.available_width();
                                if searchable {
                                    ui.allocate_space(Vec2::new(w, 28.));
                                }
                                let mut clip = Rect::NOTHING;
                                let scroll = egui::ScrollArea::vertical()
                                    .vertical_scroll_offset(if count > 10 { 13. } else { 0. })
                                    .max_height(h * 10.);
                                let mut draw = |ui: &mut egui::Ui, rows: std::ops::Range<usize>| {
                                    clip = ui.clip_rect();
                                    for _ in rows {
                                        combo_item(ui, h, false, "Item");
                                    }
                                };
                                let list = if searchable {
                                    scroll.show_rows(ui, h, count, draw)
                                } else {
                                    scroll.show(ui, |ui| draw(ui, 0..count))
                                };
                                // inner_rect is the available space before auto-shrink.
                                let mut used = list.inner_rect;
                                used.max.y = ui.min_rect().bottom();
                                geometry = Some((w, h, used, clip));
                            });
                        });
                    },
                );
                geometry.unwrap()
            };
            frame(245., 2);
            let (_, h, short, _) = frame(245., 2);
            assert_eq!(short.height(), 2. * h);
            let (width, _, long, clip) = frame(565., 80);
            assert_eq!(long.height(), 10. * h);
            assert_eq!(width, 565. - 2.);
            assert!(clip.top() >= long.top() && clip.bottom() <= long.bottom());
            let (width, _, short, _) = frame(245., 1);
            assert_eq!(short.height(), h);
            assert_eq!(width, 245. - 2.);
        }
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
    #[cfg(not(target_os = "android"))]
    fn detected_layout_survives_exit_without_edits_on_default_and_named_profiles() {
        for active in ["Default", "Race", "Unconfigured"] {
            let temp = isolated::Directory::new().unwrap();
            let mut app = temp.window().unwrap();
            let manual = layouts::DEFAULT;
            let matched = "GravaStar Mercury V75 Pro ANSI";
            let mut preferences = app.document.clone();
            let explicit = active != "Unconfigured";
            if explicit {
                preferences.set("KeyboardLayout", "PresetName", manual);
                preferences.set("KeyboardLayout", "Automatic", 1);
            }
            app.save_layout(preferences).unwrap();
            if active != "Default" {
                app.store.create(active, &ProfileDocument::default()).unwrap();
                app.activate(active.into()).unwrap();
            }
            app.store.flush().unwrap();
            app.remember_layout(Some(matched));
            app.remember_layout(None);
            app.remember_layout(Some("Unknown layout"));
            let expected = app.catalog.index(matched).unwrap();
            let canonical = app.catalog.items[expected].name.clone();
            assert_eq!(layout_for(&app.catalog, &app.document, None, true), expected);
            assert!(!app.edited);
            assert_eq!(app.store.read("Default").unwrap().get("KeyboardLayout", "LastAutomaticPreset"), None);
            app.save_session().unwrap();
            drop(app);

            let store = Store::at(temp.path.clone()).unwrap();
            let saved = store.read("Default").unwrap();
            assert_eq!(saved.get("KeyboardLayout", "LastAutomaticPreset"), Some(canonical.as_str()));
            assert_eq!(saved.get("KeyboardLayout", "PresetName"), explicit.then_some(manual));
            assert_eq!(saved.get("Main", "ActiveGlobalProfile"), Some(active));
            let mut app = workspace(store, Source::Auto, active.into(), vec![active.into()], true).unwrap();
            assert_eq!(app.layout, expected);
            assert!(app.live.layout.is_none() && app.assigned.is_none());
            app.layout_choice(manual).unwrap();
            app.remember_layout(Some(manual));
            app.save_session().unwrap();
            let saved = app.store.read("Default").unwrap();
            assert_eq!(saved.get("KeyboardLayout", "LastAutomaticPreset"), Some(canonical.as_str()));
            assert_eq!(saved.get("KeyboardLayout", "Automatic"), Some("0"));
        }
    }

    #[test]
    fn palette_hover_tracks_the_pointer_and_returns_to_rest() {
        for scale in [1., 1.25, 1.5, 2.] {
            for side in [30., 43.] {
                let area = Rect::from_min_size(pos(20., 50.), Vec2::splat(side));
                let mut hover = PaletteHover::default();
                let cursor = Some(area.center() + Vec2::new(14., -10.));
                let (first, moving) = hover.sample(area, cursor, scale, 0.016);
                assert!(moving && first.width() > side);
                for _ in 0..24 { hover.sample(area, cursor, scale, 0.016); }
                let (raised, moving) = hover.sample(area, cursor, scale, 0.016);
                assert!(!moving && raised.width() > first.width());
                let held = drag_pose(area.center(), 0., scale).size;
                assert!((raised.width() - (side + held) * 0.5).abs() < 0.001);
                assert!(raised.center().x > area.center().x && raised.center().y < area.center().y);
                assert!(raised.center().distance(area.center()) <= 3.01);
                for _ in 0..24 { hover.sample(area, None, scale, 0.016); }
                assert_eq!(hover.sample(area, None, scale, 0.016), (area, false));
            }
        }
    }

    #[test]
    fn tab_cursor_tracks_unequal_widths_and_clamps_to_the_hovered_row() {
        use halljoy_mapping::ui_scene::Rect;
        let tabs = [Rect::new(0, 0, 60, 24), Rect::new(60, 0, 200, 24),
                    Rect::new(0, 24, 80, 48), Rect::new(80, 24, 160, 48)];
        for (x, y, tab, camera) in [
            (-10., -4., 0, 0.), (80., 12., 1, 0.5), (105., 12., 1, 0.75),
            (300., 12., 1, 1.), (40., 25., 2, 2.), (100., 36., 3, 2.75),
            (300., 60., 3, 3.),
        ] {
            assert_eq!(tab_cursor(&tabs, Vec2::new(x, y)), (tab, camera));
        }
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn tab_press_hold_and_release_drive_the_page_camera() {
        let temp = isolated::Directory::new().unwrap();
        let mut app = temp.window().unwrap();
        let ctx = egui::Context::default();
        fn frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>) {
            let _ = ctx.run(RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(850., 870.))),
                events, ..Default::default()
            }, |context| app.draw(context));
        }
        let press = |pos, button, pressed| Event::PointerButton {
            pos, button, pressed, modifiers: Modifiers::NONE,
        };
        // The tab strip owns only presses that begin on a tab.
        frame(&ctx, &mut app, vec![]);
        let tab_center = |tab: Tab| ctx.read_response(egui::Id::new(("halljoy-tab", tab as u8)))
            .unwrap().rect.center();
        let keyboard_tab = tab_center(Tab::Configuration);
        let mouse_tab = tab_center(Tab::Mouse);
        frame(&ctx, &mut app, vec![Event::PointerMoved(keyboard_tab),
            press(keyboard_tab, PointerButton::Primary, true)]);
        assert!(app.tab == Tab::Configuration && app.tab_indicator.held());
        for _ in 0..15 { frame(&ctx, &mut app, vec![]); }
        let between = keyboard_tab.lerp(mouse_tab, 0.5);
        let held_frame = |app: &mut App, events| ctx.run(RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(850., 870.))),
            events, ..Default::default()
        }, |context| app.draw(context));
        let blurred = |out: egui::FullOutput| out.shapes.iter().any(|s| matches!(s.shape, egui::Shape::Callback(_)));
        assert!(blurred(held_frame(&mut app, vec![Event::PointerMoved(between)])));
        assert!(!blurred(held_frame(&mut app, vec![])));
        assert!(app.tab_indicator.held());
        let plan = app.tab_indicator.frame(10., 0.016, 800., 24., app.order().len()).unwrap();
        assert_eq!(plan.visible_pages().collect::<Vec<_>>(), [(1, -412.), (2, 412.)]);
        let near = keyboard_tab.lerp(mouse_tab, 0.82);
        frame(&ctx, &mut app, vec![Event::PointerMoved(near)]);
        assert!(app.tab == Tab::Mouse);
        frame(&ctx, &mut app, vec![press(near, PointerButton::Primary, false)]);
        assert!(app.tab == Tab::Mouse && !app.tab_indicator.held());
        for _ in 0..15 { frame(&ctx, &mut app, vec![]); }
        assert!(app.pages.bounds.is_none());
        let remap = tab_center(Tab::Remap);
        frame(&ctx, &mut app, vec![Event::PointerMoved(remap),
            press(remap, PointerButton::Primary, true), press(remap, PointerButton::Primary, false)]);
        assert!(app.tab == Tab::Remap && !app.tab_indicator.held());
        for _ in 0..15 { frame(&ctx, &mut app, vec![]); }

    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn remap_pointer_gesture_updates_the_profile_on_disk() {
        let temp = isolated::Directory::new().unwrap();
        let root = temp.path.clone();
        let mut app = temp.window().unwrap();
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
        frame_at(&ctx, &mut app, 400.0, vec![]);
        assert!(!app.removals.is_empty());
        for down in [true, false] {
            frame_at(&ctx, &mut app, 400.0, vec![press(resized_key, PointerButton::Secondary, down)]);
        }
        let saved = app.store.read("Default").unwrap().configurations().unwrap();
        assert!(
            saved
                .iter()
                .all(|pad| ProfileDocument::actions(pad, 41).next().is_none())
        );
        let original = app.document.clone();
        // Shift-append a lower-numbered action. The resident must shrink
        // towards its new slot from the full-size pose, not jump there.
        let mut single = original.clone();
        single.drop_binding(0, 13, 0, 41, false, true).unwrap();
        app.save(single).unwrap();
        for _ in 0..4 { frame(&ctx, &mut app, vec![]); }
        let origin = ctx.read_response(egui::Id::new(("gamepad-control", 10_usize))).unwrap().rect.center();
        let key = esc_center(&app);
        let before_return = app.document.bundle().unwrap();
        for (offset, wait, duplicate) in [(0., 14, false), (26., 14, false), (0., 0, true)] {
            let at = origin + Vec2::new(offset, 0.);
            frame(&ctx, &mut app, vec![Event::PointerMoved(origin)]);
            for _ in 0..18 { frame(&ctx, &mut app, vec![]); }
            assert_eq!(ctx.read_response(egui::Id::new(("gamepad-control", 10_usize))).unwrap().rect.center(), origin);
            frame(&ctx, &mut app, vec![press(origin, PointerButton::Primary, true)]);
            frame(&ctx, &mut app, vec![Event::PointerMoved(key)]);
            for _ in 0..8 { frame(&ctx, &mut app, vec![]); }
            frame(&ctx, &mut app, vec![Event::PointerMoved(at)]);
            for _ in 0..wait { frame(&ctx, &mut app, vec![]); }
            let held = app.drag.unwrap();
            assert_eq!(held.source_drawn, duplicate);
            frame(&ctx, &mut app, vec![press(at, PointerButton::Primary, false)]);
            assert!(app.drag.is_none());
            if duplicate {
                assert!(app.palette_return.is_none());
                assert_eq!(app.removals.len(), 1);
                assert_eq!(app.removals[0].size, held.pose.size);
            } else {
                assert!(app.removals.is_empty());
                let home = app.palette_return.unwrap();
                assert_eq!((home.pad, home.action), (0, 10));
                frame(&ctx, &mut app, vec![]);
                let distance = |d: Drag| pos(d.pose.x + 23., d.pose.y + 23.).distance(origin);
                assert!(distance(app.palette_return.unwrap()) <= distance(home));
            }
            for _ in 0..32 { frame(&ctx, &mut app, vec![]); }
            assert!(app.palette_return.is_none() && app.removals.is_empty());
            assert_eq!(app.document.bundle().unwrap(), before_return);
        }
        frame(&ctx, &mut app, vec![Event::PointerMoved(origin)]);
        frame(&ctx, &mut app, vec![press(origin, PointerButton::Primary, true)]);
        frame(&ctx, &mut app, vec![Event::PointerMoved(key)]);
        frame(&ctx, &mut app, vec![Event::PointerButton {
            pos: key, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::SHIFT,
        }]);
        assert_eq!(app.landings[0].unwrap().drag.action, 10);
        let resident = |app: &App, action| {
            let i = app.catalog.items[app.layout].keys.iter().position(|k| k.hid == 41).unwrap();
            app.preview_cache.badges[i].slot(badge_motion::Id(0, action)).unwrap()
        };
        let old = resident(&app, 13);
        frame(&ctx, &mut app, vec![]);
        let mid = resident(&app, 13);
        assert!(mid.width() < old.width() && mid.width() > old.width() * 2 / 5);
        assert!(mid.left > old.left);
        for _ in 0..32 { frame(&ctx, &mut app, vec![]); }
        assert!(app.landings.iter().all(Option::is_none));
        assert!(ProfileDocument::actions(&app.configs[0], 41).eq([10, 13]));

        let compact = resident(&app, 13);
        let picked = resident(&app, 10);
        let point = key + Vec2::new((picked.left - compact.left) as f32 * 0.5, 0.);
        frame(&ctx, &mut app, vec![Event::PointerMoved(point)]);
        frame(&ctx, &mut app, vec![press(point, PointerButton::Primary, true)]);
        assert_eq!(app.drag.unwrap().action, 10);
        frame(&ctx, &mut app, vec![]);
        let expanding = resident(&app, 13);
        assert!(compact.width() < expanding.width() && expanding.width() < old.width());
        for _ in 0..20 { frame(&ctx, &mut app, vec![]); }
        assert_eq!(resident(&app, 13), old);
        frame(&ctx, &mut app, vec![press(point, PointerButton::Primary, false)]);
        assert_eq!(app.landings[0].unwrap().target, 41);
        frame(&ctx, &mut app, vec![]);
        assert!(resident(&app, 13).width() < old.width() && resident(&app, 13).width() > compact.width());
        for _ in 0..20 { frame(&ctx, &mut app, vec![]); }
        assert_eq!(resident(&app, 13), compact);
        assert!(ProfileDocument::actions(&app.configs[0], 41).eq([10, 13]));
        // Escape while moving another badge back into its original slot.
        frame(&ctx, &mut app, vec![press(point, PointerButton::Primary, true)]);
        frame(&ctx, &mut app, vec![Event::PointerMoved(point + Vec2::new(80., 0.))]);
        assert!(resident(&app, 13).width() > compact.width());
        frame(&ctx, &mut app, vec![Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert!(app.drag.is_none());
        assert_eq!(app.landings[0].unwrap().target, 41);
        frame(&ctx, &mut app, vec![press(point, PointerButton::Primary, false), Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: false, repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        for _ in 0..20 { frame(&ctx, &mut app, vec![]); }
        assert_eq!(resident(&app, 13), compact);
        assert!(ProfileDocument::actions(&app.configs[0], 41).eq([10, 13]));

        // A four-way key has two bindings on pad one, one on pad two and a note.
        // The saved profile must retain everything the pointer missed.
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
            assert_eq!(app.preview_cache.spins[&4].motion.hid, 4);
        }
        assert_eq!(app.override_key, Some(4));
        let progress = |app: &App| {
            let mut clock = app.override_reveal;
            clock.sample(0, app.key.is_some())
        };
        let background = pos(3., dest.y);
        frame(&ctx, &mut app, vec![Event::PointerMoved(background)]);
        let entering = progress(&app);
        assert!(entering > 0. && entering < 1.);
        frame(&ctx, &mut app, vec![press(background, PointerButton::Primary, true)]);
        assert_eq!(app.key, None);
        assert_eq!(progress(&app), entering, "reverse at the displayed height");
        frame(&ctx, &mut app, vec![press(background, PointerButton::Primary, false)]);
        assert_eq!(app.override_key, Some(4));
        assert!(progress(&app) > 0. && progress(&app) < entering);
        for _ in 0..18 { frame(&ctx, &mut app, vec![]); }
        assert_eq!(app.override_key, None);
        assert_eq!(progress(&app), 0.);
        app.tab = Tab::Remap;
        app.save(original).unwrap();
        assert!(app.removals.is_empty());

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
        let before_cancel = app.document.bundle().unwrap();
        let outside = pos(-10000., -10000.);
        frame(&ctx, &mut app, vec![
            Event::Touch {
                device_id: egui::TouchDeviceId(2), id: egui::TouchId(1),
                phase: egui::TouchPhase::Cancel, pos: outside, force: None,
            },
            press(outside, PointerButton::Primary, false),
            Event::PointerGone,
        ]);
        assert!(app.drag.is_none());
        assert_eq!(app.document.bundle().unwrap(), before_cancel);
        assert_eq!(app.store.read(&app.active).unwrap().bundle().unwrap(), before_cancel);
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

        // Wheel and side-button edges in the same redraw (also the
        // initial press) must not scroll the page or bind the later edge.
        // Let the 400 -> 850 width change reflow both pad panels, then
        // take the first panel's hit rectangle from the presented layout.
        for _ in 0..4 { frame(&ctx, &mut app, vec![]); }
        for first in [true, false] {
            frame(&ctx, &mut app, vec![]);
            let origin = ctx.read_response(egui::Id::new(("gamepad-control", 13_usize)))
                .unwrap().rect.center();
            frame(&ctx, &mut app, vec![Event::PointerMoved(origin)]);
            assert_eq!(ctx.read_response(egui::Id::new(("gamepad-control", 13_usize)))
                .unwrap().rect.center(), origin, "stable first gamepad position");
            let down = press(origin, PointerButton::Primary, true);
            let mut events = Vec::new();
            if first {
                events.push(down);
            } else {
                frame(&ctx, &mut app, vec![down]);
                assert!(app.drag.is_some());
            }
            events.push(Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0., if first { 1. } else { -1. }),
                modifiers: Modifiers::NONE,
            });
            events.push(press(origin, PointerButton::Extra2, true));
            frame(&ctx, &mut app, events);
            assert!(app.drag.is_none(), "quick bind, first={first}");
            let key = if first { halljoy_mapping::mouse_preview::WHEEL_UP }
                else { halljoy_mapping::mouse_preview::WHEEL_DOWN };
            let saved = app.store.read("Default").unwrap().configurations().unwrap();
            let flight = app.landings[0].unwrap();
            assert_eq!((flight.target, flight.drag.pad, flight.drag.action), (key, 0, 13));
            assert!(ProfileDocument::actions(&saved[0], key).eq([13]), "wheel, first={first}");
            assert!(ProfileDocument::actions(&saved[1], key).next().is_none());
            assert!(ProfileDocument::actions(&saved[0], hid + 4).next().is_none());
            frame(&ctx, &mut app, vec![
                press(origin, PointerButton::Extra2, false),
                press(origin, PointerButton::Primary, false),
            ]);
        }

        // Minimized frames still process the shell/shortcuts above draw(),
        // but must not build the keyboard or leave a stale drag behind.
        #[cfg(not(target_os = "android"))]
        {
            app.shell.covered = true;
            let hidden = frame(&ctx, &mut app, vec![]);
            assert!(!hidden.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(_))));
            app.shell.covered = false;
            let shown = frame(&ctx, &mut app, vec![]);
            assert!(shown.shapes.len() > hidden.shapes.len());
        }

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
        assert!(!app.keyboard_gameplay(&ctx));
        frame(&ctx, &mut app, vec![Event::Text("345".into())]);
        frame(&ctx, &mut app, vec![Event::Key {
            key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        let stored = app.store.read("Default").unwrap();
        assert_eq!(stored.get("Main", "MouseToStickSensitivity"), Some("3450"));
        assert!(!MouseSettings::read(&stored).visible);
        // Hiding the parent must end capture even with a still-enabled
        // child rule. The next keystroke must not become a hidden shortcut.
        app.arm_block_test(2);
        frame(&ctx, &mut app, vec![]);
        assert!(!app.pause_test_capturing());
        assert_eq!(app.store.read("Default").unwrap().bundle().unwrap(), stored.bundle().unwrap());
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
        // The native page keeps the sensitivity chip editable before
        // enabling Last Key Priority. Editing must not activate the rule.
        let mut document = app.document.clone();
        document.set("Input", "LastKeyPriority", 0);
        document.set("Input", "BlockBoundKeys", 0);
        app.save(document).unwrap();
        app.arm_block_test(0);
        frame(&ctx, &mut app, vec![]);
        assert!(!app.pause_test_capturing());
        let priority_id = *app.typing.last().expect("priority chip");
        let chip = ctx.read_response(priority_id).unwrap().rect.center();
        frame(&ctx, &mut app, vec![Event::PointerMoved(chip)]);
        frame(&ctx, &mut app, vec![press(chip, PointerButton::Primary, true)]);
        frame(&ctx, &mut app, vec![press(chip, PointerButton::Primary, false)]);
        assert!(ctx.memory(|memory| memory.has_focus(priority_id)));
        frame(&ctx, &mut app, vec![Event::Text("53".into())]);
        frame(&ctx, &mut app, vec![Event::Key {
            key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        let changed = app.store.read("Default").unwrap();
        assert_eq!(changed.get("Input", "LastKeyPriority"), Some("0"));
        let ticks: f32 = changed.get("Input", "LastKeyPrioritySensitivity").unwrap().parse().unwrap();
        assert_eq!(halljoy_mapping::configuration_layout::halljoy_config_sensitivity_to_slider(ticks / 1000.), 53);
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
        let transition_pass = |output: &egui::FullOutput, app: &App| {
            let mut passes = output.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Callback(c) => Some((c.rect, s.clip_rect)),
                _ => None,
            });
            let pass = passes.next();
            if let Some((rect, clip)) = pass {
                assert_eq!(rect, app.pages.bounds.unwrap().0);
                assert_eq!(clip, rect);
                assert!(passes.next().is_none());
            }
            pass.is_some()
        };
        let click_tab = |app: &mut App, tab: Tab| {
            let at = ctx.read_response(egui::Id::new(("halljoy-tab", tab as u8)))
                .expect("tab header").rect.center();
            let output = frame(&ctx, app, vec![Event::PointerMoved(at), press(at, PointerButton::Primary, true)]);
            assert_eq!(app.tab as usize, tab as usize);
            assert!(app.pages.bounds.is_some());
            let first = transition_pass(&output, app);
            let released = frame(&ctx, app, vec![press(at, PointerButton::Primary, false)]);
            assert!(transition_pass(&released, app));
            first
        };
        // At rest the first shutter is closed. Mid-flight a retarget
        // preserves the camera speed, even when reversing direction.
        assert!(!click_tab(&mut app, Tab::Profiles));
        for _ in 0..4 {
            assert!(transition_pass(&frame(&ctx, &mut app, vec![]), &app));
        }
        assert!(click_tab(&mut app, Tab::Remap));
        let filtered: Vec<_> = (0..16).map(|_| {
            transition_pass(&frame_at(&ctx, &mut app, 420.0, vec![]), &app)
        }).collect();
        assert!(filtered[..10].iter().filter(|&&b| b).count() >= 7);
        assert!(filtered[12..].iter().all(|&b| !b));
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
        assert!(app.keyboard_gameplay(&ctx));
        app.arm_pause_test();
        assert!(!app.keyboard_gameplay(&ctx));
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
        // A missing-device banner must never prevent access to the page
        // or the USB connection area, including with display insets.
        let compact = egui::Context::default();
        app.live.depths = None;
        app.live.paused = false;
        app.dismissed_banner = false;
        app.notice = None;
        let before = app.document.bundle().unwrap();
        app.tab = Tab::Overlay;
        for (width, height) in [(320., 460.), (536., 264.), (740., 300.)] {
            let client = Rect::from_min_size(pos(3., 25.), Vec2::new(width, height));
            let small = |app: &mut App, events| {
                let output = compact.run(RawInput {
                    screen_rect: Some(client),
                    events, ..Default::default()
                }, |context| app.draw(context));
                assert!(output.shapes.iter().all(|s| s.clip_rect.is_finite()));
            };
            small(&mut app, vec![]);
            small(&mut app, vec![]);
            for &(tab, _) in app.order() {
                let id = egui::Id::new(("halljoy-tab", tab as u8));
                let button = compact.read_response(id).unwrap();
                assert!(client.contains_rect(button.rect), "{width} {height} {:?}", button.rect);
                let controls = if height >= 460. { 120. } else { 45. };
                assert!(client.bottom() - button.rect.bottom() >= controls, "{width} {height} {:?}", button.rect);
            }
            // Start over an unoccupied part of the page, then lift. The
            // scroll offset must survive the end of the contact.
            let mut y = client.bottom() - 13.;
            let touch = |phase, at| Event::Touch {
                device_id: egui::TouchDeviceId(2), id: egui::TouchId(3), phase,
                pos: at, force: None,
            };
            let at = pos(client.left() + 16., y);
            let now = compact.input(|i|i.time);
            let old = app.pages.scroll[Tab::Overlay as usize].offset(now);
            small(&mut app, vec![touch(egui::TouchPhase::Start, at), Event::PointerMoved(at),
                press(at, PointerButton::Primary, true)]);
            for _ in 0..3 {
                y -= 9.;
                let p = pos(at.x, y);
                small(&mut app, vec![touch(egui::TouchPhase::Move, p), Event::PointerMoved(p)]);
            }
            let p = pos(at.x, y);
            small(&mut app, vec![touch(egui::TouchPhase::End, p),
                press(p, PointerButton::Primary, false), Event::PointerGone]);
            let now = compact.input(|i|i.time);
            let new = app.pages.scroll[Tab::Overlay as usize].offset(now);
            assert!(new > old, "{width} x {height}, offset {old} -> {new}");
        }
        assert_eq!(app.document.bundle().unwrap(), before);
        app.tab = Tab::Remap;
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
        app.replace_layout(index, &modified).unwrap();
        let path = app.store.root.join(halljoy_mapping::profile_files::LAYOUTS_DIR).join("AA Overlay.ini");
        assert_eq!(Layout::load(&path).unwrap().keys, modified.keys);
        separate.save(&path, true).unwrap();
        assert!(app.replace_layout(index, &modified).is_err());
        assert_eq!(Layout::load(&path).unwrap().keys, separate.keys);
        let reopened = Catalog::load(&app.store.root.join(halljoy_mapping::profile_files::LAYOUTS_DIR)).unwrap();
        assert_eq!(reopened.index("ZZ Main"), Some(app.layout));
        assert_eq!(reopened.items[reopened.index("AA Overlay").unwrap()].keys, separate.keys);

        super::layout_editor::exercise_editor(&mut app, &ctx);

        // A failed autosave must cancel the OS close request. Use a disposable
        // directory in place of the destination to simulate a refused replace.
        app.store.flush().unwrap();
        let blocked = root.join(halljoy_mapping::profile_files::PROFILES_DIR).join("Refused.settings.ini");
        std::fs::create_dir_all(&blocked).unwrap();
        let bytes = app.document.bundle().unwrap();
        app.store.edit("Refused", bytes.clone(), || Ok(())).unwrap();
        assert!(app.store.flush().is_err());
        assert!(app.store.save_error().is_some());
        assert!(app.store.select("Default").is_err());
        let mut close = RawInput::default();
        close.viewports.get_mut(&egui::ViewportId::ROOT).unwrap()
            .events.push(egui::ViewportEvent::Close);
        let response = ctx.run(close, |c| {
            app.shell_frame(c);
            app.save_close_dialog(c);
        });
        assert!(response.viewport_output[&egui::ViewportId::ROOT].commands
            .iter().any(|command| matches!(command, egui::ViewportCommand::CancelClose)));
        assert!(blocked.is_dir());
        std::fs::remove_dir(&blocked).unwrap();
        app.store.retry_save();
        app.store.flush().unwrap();
        assert!(app.store.save_error().is_none());
        assert_eq!(std::fs::read(blocked).unwrap(), bytes);
        drop(app);
        temp.cleanup().unwrap();
    }
}
