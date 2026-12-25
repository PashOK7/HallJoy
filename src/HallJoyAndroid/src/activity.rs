//! NativeActivity owns only the surface and OS events. All page layout,
//! actions, profiles and textures go through desktop::App::update_frame.
use super::*;
use crate::{devices, display_input::Input, egl::Surface, host, services};
use android_activity::{AndroidApp, MainEvent, PollEvent};
use egui::{OutputCommand, ViewportCommand as Cmd, ViewportId};
use std::{
    cell::RefCell,
    fs,
    io::Read,
    path::Path,
    sync::{Arc, Mutex},
    time::Instant,
};

#[derive(Default)]
pub(super) struct Shell {
    pub(super) usb: bool,
    pub(super) exiting: bool,
    pub(super) failed_close: bool,
    pub(super) discard_on_exit: bool,
    offered_usb: bool,
    pub(super) document: Option<crate::documents::Picker>,
}

impl Shell {
    pub(super) fn preferences(_: &ProfileDocument) -> Self {
        Self::default()
    }
    pub(super) fn visible(&self) -> bool {
        true
    }
    pub(super) fn available(&self) -> bool {
        false
    }
}

struct Document {
    title: &'static str,
    contents: String,
    offsets: Vec<usize>,
}
thread_local! {
    static VIEW: RefCell<Option<Document>> = const { RefCell::new(None) };
}
fn view(title: &'static str, mut reader: impl Read) -> io::Result<()> {
    // Limit memory even if a damaged profile or an oversized support report
    // is passed in. Scrolling and copying require no external file access.
    const LIMIT: u64 = 4 << 20;
    let mut contents = String::new();
    reader
        .by_ref()
        .take(LIMIT + 1)
        .read_to_string(&mut contents)?;
    if contents.len() as u64 > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let offsets = std::iter::once(0)
        .chain(contents.match_indices('\n').map(|(i, _)| i + 1))
        .chain(std::iter::once(contents.len()))
        .collect();
    VIEW.with(|v| {
        v.replace(Some(Document {
            title,
            contents,
            offsets,
        }))
    });
    Ok(())
}
pub(super) fn open_file(path: &Path) -> io::Result<()> {
    let root = crate::profiles::default_directory()
        .ok_or(io::ErrorKind::NotFound)?
        .canonicalize()?;
    let path = path.canonicalize()?;
    if path == root {
        let mut files = fs::read_dir(root)?
            .take(1024)
            .filter_map(|f| f.ok()?.file_name().into_string().ok())
            .collect::<Vec<_>>();
        files.sort();
        return view("HallJoy", files.join("\n").as_bytes());
    }
    if !path.starts_with(&root)
        || !path.is_file()
        || path.file_name() != Some("HallJoy.log".as_ref())
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    view("HallJoy.log", fs::File::open(path)?)
}

impl App {
    pub(super) fn shell_frame(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.live.stopping {
            if self.confirm_editor_exit(ctx, self.shell.exiting) {
                ctx.send_viewport_cmd(Cmd::CancelClose);
                self.shell.exiting = false;
            } else if !self.shell.discard_on_exit && self.store.flush().is_err() {
                ctx.send_viewport_cmd(Cmd::CancelClose);
                self.shell.exiting = false;
                self.shell.failed_close = true;
            }
        }
        self.document_events(ctx);
        let choices = devices::choices(ctx);
        if !self.shell.offered_usb && !choices.is_empty() {
            self.shell.offered_usb = true;
            self.shell.usb = true;
        }
        let bounds = ctx.content_rect().size() * 0.88;
        if self.shell.usb {
            egui::Window::new("USB")
                .id(egui::Id::new("android-usb"))
                .open(&mut self.shell.usb)
                .default_width(bounds.x.min(420.))
                .max_size(bounds)
                .collapsible(false)
                .vscroll(true)
                .show(ctx, |ui| {
                    ui.label(tr(
                        "Choose a USB keyboard and allow access when Android asks.",
                    ));
                    ui.separator();
                    if choices.is_empty() {
                        ui.label(tr("Connect a keyboard with a USB host adapter or cable."));
                    }
                    for device in choices.iter() {
                        let (vid, pid) = device.key.id;
                        ui.push_id(device.key.device, |ui| {
                            ui.label(format!("{}  {vid:04X}:{pid:04X}", device.name));
                            let (action, enable) = match device.state {
                                devices::Status::Ready => ("Connect keyboard", true),
                                devices::Status::Waiting => ("Cancel", false),
                                devices::Status::InUse => ("Disconnect keyboard", false),
                                devices::Status::Unavailable => {
                                    ui.label(tr("HallJoy could not open the analog interface."));
                                    ("Disconnect keyboard", false)
                                }
                            };
                            if ui.halljoy_button(tr(action)).clicked() {
                                devices::select(device.key, enable);
                            }
                        });
                    }
                    ui.separator();
                    ui.label(tr(
                        "Gamepad output is available only in the HallJoy tester on Android.",
                    ));
                });
        }
        VIEW.with(|v| {
            let mut slot = v.borrow_mut();
            let Some(doc) = slot.as_ref() else { return };
            let mut open = true;
            egui::Window::new(tr(doc.title))
                .id(egui::Id::new("android-document"))
                .open(&mut open)
                .default_size(bounds)
                .max_size(bounds)
                .collapsible(false)
                .show(ctx, |ui| {
                    if doc.contents.len() <= 300_000 && ui.halljoy_button(tr("Copy")).clicked() {
                        self.result(services::copy(&doc.contents));
                    }
                    let height = ui.text_style_height(&egui::TextStyle::Monospace);
                    egui::ScrollArea::both().show_rows(
                        ui,
                        height,
                        doc.offsets.len() - 1,
                        |ui, range| {
                            for row in range {
                                let line = &doc.contents[doc.offsets[row]..doc.offsets[row + 1]];
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(line.trim_end()).monospace(),
                                    )
                                    .extend(),
                                );
                            }
                        },
                    );
                });
            if !open {
                *slot = None;
            }
        });
    }
}

type Deadline = Arc<Mutex<Option<Instant>>>;
fn create_context(app: &AndroidApp, ui: &mut App, due: &Deadline) -> io::Result<egui::Context> {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(true);
    let wake = app.create_waker();
    let next = Arc::clone(due);
    ctx.set_request_repaint_callback(move |request| {
        let Some(at) = Instant::now().checked_add(request.delay) else {
            return;
        };
        let mut due = next.lock().unwrap_or_else(|e| e.into_inner());
        if due.is_none_or(|old| at < old) {
            *due = Some(at);
            drop(due);
            wake.wake();
        }
    });
    configure_context(&ctx);
    // The app and its language survive EGL loss. The new atlas does not.
    // Reuse discovered faces before its first draw without waiting for I/O.
    ui.font_language = None;
    super::locale::faces::apply(&ctx, ui.language, &mut ui.font_language);
    ui.preview_cache = Default::default();
    ui.pages.clear();
    if let Some(editor) = &mut ui.edit {
        editor.release_grid();
    }
    ui.engine.set_repaint(ctx.clone())?;
    Ok(ctx)
}

fn density(app: &AndroidApp) -> f32 {
    match app.config().density() {
        Some(d @ 72..=960) => d as f32 / 160.,
        _ => 1.,
    }
}
fn content(app: &AndroidApp, size: [u32; 2], scale: f32) -> Rect {
    let [w, h] = size.map(|n| n as f32);
    let window = Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h) / scale);
    let r = app.content_rect();
    let inside = Rect::from_min_max(
        egui::pos2(r.left as f32 / scale, r.top as f32 / scale),
        egui::pos2(r.right as f32 / scale, r.bottom as f32 / scale),
    )
    .intersect(window);
    if inside.is_positive() { inside } else { window }
}

fn render(
    ui: &mut App,
    app: &AndroidApp,
    ctx: &egui::Context,
    input: &mut Input,
    surface: &mut Surface,
    started: Instant,
    focused: bool,
    size: [u32; 2],
) -> io::Result<bool> {
    let ppp = density(app);
    let rect = content(app, size, ppp * ctx.zoom_factor());
    input.raw.focused = focused;
    input.raw.screen_rect = Some(rect);
    input.raw.time = Some(started.elapsed().as_secs_f64());
    let viewport = input.raw.viewports.entry(ViewportId::ROOT).or_default();
    viewport.native_pixels_per_point = Some(ppp);
    viewport.focused = Some(focused);
    viewport.inner_rect = Some(rect);
    let mut closing = false;
    if std::mem::take(&mut input.back) {
        if input.keyboard {
            input.select_editor(app, None);
            ctx.memory_mut(|m| m.stop_text_input());
        } else if egui::Popup::is_any_open(ctx) {
            egui::Popup::close_all(ctx);
        } else if ctx.memory(|m| m.top_modal_layer().is_some()) {
            // Let the topmost confirmation follow its usual Cancel path.
            // Neither this event nor the Back key enters the device mixer.
            for pressed in [true, false] {
                input.raw.events.push(egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
        } else if VIEW.with(|v| v.take().is_some()) {
            // Close the foremost document without losing the underlying editor.
        } else if ui.shell.usb {
            ui.shell.usb = false;
        } else if ui.shell.failed_close {
            ui.shell.failed_close = false;
        } else if let Some(editor) = &mut ui.edit {
            editor.window_close();
        } else {
            viewport.events.push(egui::ViewportEvent::Close);
            closing = true;
        }
    }
    let output = ctx.run(input.raw.take(), |ctx| {
        if std::mem::take(&mut input.cancel_mouse) {
            ui.cancel_pointer(ctx);
        }
        ui.update_frame(ctx);
    });
    for cmd in output.platform_output.commands {
        let result = match cmd {
            OutputCommand::CopyText(text) => services::copy(&text),
            OutputCommand::OpenUrl(url) => services::url(&url.url),
            _ => continue,
        };
        if let Err(e) = result {
            ui.result(Err(e));
            ctx.request_repaint();
        }
    }
    let field = if focused && output.platform_output.ime.is_some() {
        ctx.memory(|m| m.focused())
    } else {
        None
    };
    input.select_editor(app, field);
    if let Some(viewport) = output.viewport_output.get(&ViewportId::ROOT) {
        for cmd in &viewport.commands {
            match cmd {
                Cmd::CancelClose => closing = false,
                Cmd::Close => closing = true,
                _ => {}
            }
        }
    }
    let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
    surface.present(
        size,
        output.pixels_per_point,
        &primitives,
        &output.textures_delta,
    )?;
    Ok(closing)
}

pub(super) fn run(mut ui: App) -> io::Result<()> {
    let app = host::app()?;
    let due = Deadline::default();
    let mut ctx = create_context(&app, &mut ui, &due)?;
    let mut surface: Option<Surface> = None;
    let mut input = Input::default();
    match crate::callbacks::Bridge::start(&app) {
        Ok(bridge) => input.bridge = Some(bridge),
        Err(_) => host::stage("input method unavailable"),
    }
    let (mut resumed, mut focused, mut window, mut finishing, mut destroyed) =
        (false, false, false, false, false);
    let mut was_paused = ui.engine.is_paused();
    ui.engine.set_paused(true);
    let (mut dirty, mut presented, mut retries) = (false, false, 0u8);
    let mut graphics_started = false;
    let started = Instant::now();
    while !destroyed {
        let active = resumed && window && !finishing;
        let timeout = if !active {
            None
        } else if dirty || input.ready() {
            Some(Duration::ZERO)
        } else {
            due.lock()
                .unwrap_or_else(|e| e.into_inner())
                .map(|at| at.saturating_duration_since(Instant::now()))
        };
        // Never block the Android main looper with a frame pump. While the
        // surface is absent, skip repaint deadlines and wait for OS events.
        app.poll_events(timeout, |event| {
            let PollEvent::Main(main) = event else { return };
            dirty = true;
            match main {
                MainEvent::InitWindow { .. } => {
                    window = true;
                    presented = false;
                    retries = 0;
                    host::stage("window ready");
                }
                MainEvent::TerminateWindow { .. } => {
                    window = false;
                    input.clear(&ui.engine);
                    // The native window is invalid after this callback.
                    if surface.as_mut().is_some_and(|s| s.detach().is_err()) {
                        surface = None;
                    }
                    host::stage("window released");
                }
                MainEvent::GainedFocus => {
                    focused = true;
                    input.raw.events.push(egui::Event::WindowFocused(true));
                }
                MainEvent::LostFocus => {
                    focused = false;
                    input.clear(&ui.engine);
                }
                MainEvent::InputAvailable => {
                    input.poll(
                        &app,
                        &ui.engine,
                        density(&app) * ctx.zoom_factor(),
                        resumed && focused && !finishing,
                    );
                }
                MainEvent::Resume { .. } => {
                    if !resumed && !finishing {
                        resumed = true;
                        ui.engine.set_paused(was_paused);
                        host::stage("resumed");
                    }
                }
                MainEvent::Pause | MainEvent::Stop | MainEvent::Destroy => {
                    if resumed {
                        was_paused = ui.engine.is_paused();
                        ui.engine.set_paused(true);
                        input.clear(&ui.engine);
                        input.select_editor(&app, None);
                        ui.flush_overlay();
                        if ui.store.flush().is_err() {
                            host::stage("save failed");
                        }
                        host::stage("paused");
                    }
                    resumed = false;
                    if matches!(main, MainEvent::Destroy) {
                        destroyed = true;
                    }
                }
                MainEvent::SaveState { .. } => {
                    ui.flush_overlay();
                    if ui.store.flush().is_err() {
                        host::stage("save failed");
                    }
                }
                MainEvent::LowMemory => {
                    ui.preview_cache = Default::default();
                    if !window && surface.take().is_some() {
                        host::stage("graphics released on low memory");
                    }
                }
                _ => {}
            }
        });
        if destroyed || !resumed || !window || finishing {
            continue;
        }
        if input.ready() {
            input.callbacks(&ui.engine, focused, &ctx);
            dirty = true;
        }
        {
            let mut deadline = due.lock().unwrap_or_else(|e| e.into_inner());
            if !dirty && !deadline.is_some_and(|at| at <= Instant::now()) {
                continue;
            }
            *deadline = None;
        }
        dirty = false;
        let frame = (|| -> io::Result<bool> {
            if surface.is_none() {
                if graphics_started {
                    ctx = create_context(&app, &mut ui, &due)?;
                }
                surface = Some(Surface::new()?);
                graphics_started = true;
            }
            let surface = surface.as_mut().unwrap();
            if !surface.attached() {
                surface.attach(&app)?;
            }
            let Some(size) = surface.size() else {
                return Err(io::Error::other("surface size"));
            };
            render(
                &mut ui, &app, &ctx, &mut input, surface, started, focused, size,
            )
        })();
        match frame {
            Ok(close) => {
                if !presented {
                    host::stage("frame presented");
                    presented = true;
                }
                retries = 0;
                if close {
                    services::finish()?;
                    finishing = true;
                }
            }
            Err(error) => {
                // Recreate both the GL context and its egui texture namespace.
                // Keep the App (including any unsaved edit and active profile).
                surface = None;
                retries += 1;
                host::stage(&format!("surface retry {retries} {:?}", error.kind()));
                if error.kind() == io::ErrorKind::Unsupported || retries > 3 {
                    return Err(error);
                }
                *due.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some(Instant::now() + Duration::from_millis(32));
            }
        }
    }
    Ok(())
}
