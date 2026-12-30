//! Windows event and presentation adapter. App::update_frame owns the entire
//! interface, including the independent editor. No native controls are used.
use super::{App, DESKTOP_ICON, configure_context, shell};
#[path = "coverage.rs"]
mod coverage;
#[path = "graphics.rs"]
mod graphics;
#[path = "present.rs"]
mod present;
#[path = "session_end.rs"]
mod session_end;

use egui::{
    Context, FullOutput, RawInput, ViewportBuilder, ViewportCommand, ViewportId, ViewportInfo,
};
use graphics::{Images, Renderer};
use present::Surface;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::RefCell,
    io,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::{
    Win32::{Foundation::HWND, Graphics::Dxgi::*},
    core::Error as GpuError,
};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    monitor::MonitorHandle,
    window::{Window, WindowId},
};

// Only a successful Present advances the page camera's exposure clock. A
// rejected submission may schedule an immediate retry. At sync interval zero,
// even accepted buffers can be superseded before the next monitor refresh.
#[derive(Default)]
struct FrameClock {
    previous: Option<f64>,
    current: f64,
    display_period: f64,
}

impl FrameClock {
    fn set_rate(&mut self, millihertz: Option<u32>) {
        self.display_period = millihertz
            .filter(|&hz| hz >= 10_000)
            .map_or(0.0, |hz| 1000.0 / f64::from(hz));
        self.previous = None;
    }

    fn begin(&mut self, now: f64) -> f64 {
        self.current = now;
        self.previous
            .map_or(0., |then| now - then)
            .max(self.display_period)
    }

    fn accepted(&mut self) {
        self.previous = Some(self.current);
    }
}

// winit uses SetCapture while any mouse button is down. A lost
// WM_CAPTURECHANGED resets winit's counter without emitting an up, and
// egui-winit ignores button events after CursorLeft until the next move.
// Preserve a genuine outside release, but never turn capture loss into
// a drop of the current assignment on an empty part of the window.
fn primary(event: &egui::Event) -> Option<bool> {
    match event {
        egui::Event::PointerButton { button: egui::PointerButton::Primary, pressed, .. } => Some(*pressed),
        _ => None,
    }
}

fn actual_release(hwnd: windows_sys::Win32::Foundation::HWND, scale: f32, modifiers: egui::Modifiers) -> Option<egui::Event> {
    use windows_sys::Win32::{
        Foundation::POINT, Graphics::Gdi::ScreenToClient, UI::WindowsAndMessaging::GetCursorPos,
    };
    let mut point = POINT::default();
    if hwnd.is_null() || unsafe { GetCursorPos(&mut point) } == 0
        || unsafe { ScreenToClient(hwnd, &mut point) } == 0
    {
        return None;
    }
    Some(egui::Event::PointerButton {
        pos: egui::pos2(point.x as f32, point.y as f32) / scale,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers,
    })
}

fn abort_capture(input: &mut RawInput) {
    input.events.retain(|e| primary(e).is_none());
    input.events.push(egui::Event::PointerGone);
}

// A fast drag or held wheel gesture can share one native batch. egui hit
// tests the pointer only once per pass. Keep the press on its original
// widget and the release (with its modifiers) on the destination. Ordinary
// clicks, keyboard, touch and HID delivery do not need an extra pass.
fn pointer_split(events: &[egui::Event]) -> Option<usize> {
    let mut press = None;
    let mut release = false;
    for (i, event) in events.iter().enumerate() {
        match primary(event) {
            Some(true) if release => return Some(i),
            Some(true) => press = Some(i),
            Some(false) => release = true,
            None if matches!(event, egui::Event::PointerMoved(_) | egui::Event::MouseWheel { .. })
                && press.is_some() && !release => {
                return Some(i);
            }
            None => {}
        }
    }
    None
}

struct Client {
    // Drop the swap chain before destroying its HWND.
    surface: Option<Surface>,
    window: Window,
    icons: crate::os::icons::WindowIcons,
    state: egui_winit::State,
    title: Option<String>,
    info: ViewportInfo,
    id: ViewportId,
    visible: bool,
    presented: bool,
    focus_when_shown: bool,
    occluded: bool,
    coverage: coverage::Coverage,
    left_down: bool,
    lost_capture: bool,
    last_scale: f64,
    last_size: [u32; 2],
    monitor: Option<MonitorHandle>,
    clock: FrameClock,
}

impl Client {
    fn new(
        ctx: &Context,
        events: &ActiveEventLoop,
        id: ViewportId,
        builder: ViewportBuilder,
    ) -> io::Result<Self> {
        use winit::platform::windows::WindowExtWindows;
        let title = builder.title.clone();
        let icon = builder.icon.clone();
        let window = egui_winit::create_window(ctx, events, &builder.with_visible(false))
            .map_err(io::Error::other)?;
        // Keep the PNG as a fallback if Windows cannot load an ICO resource.
        if let Some(icon) = icon {
            let large = winit::window::Icon::from_rgba(icon.rgba.clone(), icon.width, icon.height)
                .map_err(io::Error::other)?;
            window.set_taskbar_icon(Some(large));
        }
        let state = egui_winit::State::new(
            ctx.clone(),
            id,
            events,
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(8192),
        );
        let mut info = ViewportInfo::default();
        if id != ViewportId::ROOT {
            info.parent = Some(ViewportId::ROOT);
        }
        egui_winit::update_viewport_info(&mut info, ctx, &window, true);
        let monitor = window.current_monitor();
        let mut clock = FrameClock::default();
        clock.set_rate(
            monitor
                .as_ref()
                .and_then(MonitorHandle::refresh_rate_millihertz),
        );
        let mut client = Self {
            icons: Default::default(),
            monitor,
            clock,
            surface: None,
            window,
            state,
            title,
            info,
            id,
            visible: true,
            presented: false,
            focus_when_shown: false,
            occluded: false,
            coverage: Default::default(),
            left_down: false,
            lost_capture: false,
            last_scale: 1.0,
            last_size: [0; 2],
        };
        client.icons.apply(client.hwnd(), client.window.scale_factor());
        Ok(client)
    }

    fn hwnd(&self) -> windows_sys::Win32::Foundation::HWND {
        if let Ok(handle) = self.window.window_handle()
            && let RawWindowHandle::Win32(raw) = handle.as_raw()
        {
            return raw.hwnd.get() as _;
        }
        std::ptr::null_mut()
    }

    fn input(&mut self, ctx: &Context, time: f64) -> RawInput {
        self.last_scale = self.window.scale_factor();
        if self.left_down
            && unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture() } != self.hwnd()
        {
            self.left_down = false;
            self.lost_capture = true;
        }
        egui_winit::update_viewport_info(&mut self.info, ctx, &self.window, false);
        self.last_size = self.window.inner_size().into();
        let mut input = self.state.take_egui_input(&self.window);
        input.time = Some(time);
        input.viewports.insert(self.id, self.info.clone());
        self.info.events.clear();
        input
    }

    fn handle(&mut self, event: &WindowEvent) -> bool {
        if let WindowEvent::ScaleFactorChanged { scale_factor, .. } = event {
            self.icons.apply(self.hwnd(), *scale_factor);
        }
        if matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_)
            | WindowEvent::Focused(_) | WindowEvent::CursorEntered { .. }
            | WindowEvent::ScaleFactorChanged { .. } | WindowEvent::Occluded(_))
        {
            self.coverage.invalidate();
        }
        match event {
            WindowEvent::CloseRequested => self.info.events.push(egui::ViewportEvent::Close),
            WindowEvent::Occluded(value) => {
                self.occluded = *value;
                self.clock.previous = None;
            }
            WindowEvent::Moved(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::Focused(true) => {
                let monitor = self.window.current_monitor();
                // Reading the display mode can be slow. Never do so per frame
                // or on each pixel of a drag across the same screen.
                if monitor != self.monitor || !matches!(event, WindowEvent::Moved(_)) {
                    self.clock.set_rate(
                        monitor
                            .as_ref()
                            .and_then(MonitorHandle::refresh_rate_millihertz),
                    );
                    self.monitor = monitor;
                }
            }
            _ => {}
        }
        let before = self.state.egui_input_mut().events.len();
        let response = self.state.on_window_event(&self.window, event);
        if let WindowEvent::MouseInput { state, button: winit::event::MouseButton::Left, .. } = event {
            let pressed = state.is_pressed();
            let received = self.state.egui_input_mut().events[before..].iter().any(|e| primary(e) == Some(pressed));
            if self.left_down && !pressed && !received {
                let modifiers = self.state.egui_input_mut().modifiers;
                if let Some(release) = actual_release(self.hwnd(), self.window.scale_factor() as f32, modifiers) {
                    let events = &mut self.state.egui_input_mut().events;
                    events.push(release);
                    events.push(egui::Event::PointerGone);
                } else {
                    self.lost_capture = true;
                }
            }
            self.left_down = pressed && received;
        } else if matches!(event, WindowEvent::Focused(false)) && self.left_down {
            self.left_down = false;
            self.lost_capture = true;
        }
        response.repaint
            || self.lost_capture
            || matches!(
                event,
                WindowEvent::Occluded(_) | WindowEvent::CloseRequested | WindowEvent::Focused(_)
            )
    }

    fn command(&mut self, ctx: &Context, cmd: ViewportCommand) {
        if let ViewportCommand::Visible(visible) = cmd {
            if self.visible == visible {
                return;
            }
            self.visible = visible;
            self.clock.previous = None;
            if visible {
                // Both the initial show and tray restore wait for a complete
                // frame. A stale Occluded event cannot starve the first one.
                self.occluded = false;
                return;
            }
            self.presented = false;
            self.focus_when_shown = false;
        } else if matches!(cmd, ViewportCommand::Focus) && !self.presented {
            self.focus_when_shown = self.visible;
            return;
        }
        // The winit adapter reports clipboard actions to the host. Queue
        // them on the correct viewport, including the layout editor.
        let mut actions = Vec::new();
        egui_winit::process_viewport_commands(
            ctx,
            &mut self.info,
            [cmd],
            &self.window,
            &mut actions,
        );
        for action in actions {
            use egui_winit::ActionRequested;
            let event = match action {
                ActionRequested::Cut => egui::Event::Cut,
                ActionRequested::Copy => egui::Event::Copy,
                ActionRequested::Paste => match self.state.clipboard_text() {
                    Some(text) => egui::Event::Paste(text),
                    None => {
                        super::links::feedback(ctx, "Clipboard is busy. Please try again.");
                        continue;
                    }
                },
                ActionRequested::Screenshot(_) => continue,
            };
            self.state.egui_input_mut().events.push(event);
            self.window.request_redraw();
        }
    }

    fn paint(
        &mut self,
        ctx: &Context,
        gpu: &mut Renderer,
        images: &mut Images,
        output: &mut FullOutput,
    ) -> windows::core::Result<bool> {
        self.state
            .handle_platform_output(&self.window, std::mem::take(&mut output.platform_output));
        let size: [u32; 2] = self.window.inner_size().into();
        if !self.visible
            || size.contains(&0)
            || self.window.is_minimized() == Some(true)
            || (self.presented && self.occluded)
        {
            return Ok(true);
        }
        // A native command or a DPI transition can change the extent between
        // input and submission. Never show a scene measured for another size.
        if self.last_size != size || self.window.scale_factor() != self.last_scale {
            return Ok(false);
        }
        let ppp = output.pixels_per_point;
        let jobs = ctx.tessellate(std::mem::take(&mut output.shapes), ppp);
        if self.surface.is_none() {
            let handle = self
                .window
                .window_handle()
                .map_err(|_| windows::Win32::Foundation::E_HANDLE)?;
            let RawWindowHandle::Win32(raw) = handle.as_raw() else {
                return Err(windows::Win32::Foundation::E_HANDLE.into());
            };
            self.surface = Some(Surface::new(gpu, HWND(raw.hwnd.get() as _), size)?);
        }
        let surface = self.surface.as_mut().unwrap();
        let target = surface.prepare(gpu, size)?;
        if !gpu.draw(images, target, size, ppp, &jobs)? {
            return Ok(self.presented);
        }
        if size != <[u32; 2]>::from(self.window.inner_size())
            || self.window.scale_factor() != self.last_scale
            || !surface.present()?
        {
            return Ok(false);
        }
        self.clock.accepted();
        if !self.presented {
            self.presented = true;
            #[cfg(not(test))]
            self.window.set_visible(true);
            if std::mem::take(&mut self.focus_when_shown) {
                #[cfg(not(test))]
                self.window.focus_window();
            }
        }
        Ok(true)
    }
}

// Complete the immediate child pass in the same context. Window creation and
// GPU calls happen after the callback, with no borrowed ActiveEventLoop pointer.
#[derive(Default)]
struct EditorPass {
    input: Option<RawInput>,
    output: Option<(ViewportId, ViewportBuilder, FullOutput)>,
}

impl EditorPass {
    fn next_input(&mut self) -> Option<RawInput> {
        let pending = self.input.as_mut()?;
        // A discard pass can run the editor again in the same frame.
        // Consume gestures and close events once, retain actual geometry.
        let input = pending.take();
        pending.screen_rect = input.screen_rect;
        pending.safe_area_insets = input.safe_area_insets;
        Some(input)
    }
    fn finish(&mut self, id: ViewportId, builder: ViewportBuilder, out: FullOutput) {
        if let Some((old_id, prev, output)) = &mut self.output {
            debug_assert_eq!(*old_id, id);
            *prev = builder;
            output.append(out);
        } else {
            self.output = Some((id, builder, out));
        }
    }
}

struct Host {
    session: Option<Rc<session_end::Registration>>,
    main: Option<Client>,
    editor: Option<Client>,
    images: Images,
    gpu: Renderer,
    ctx: Context,
    app: Rc<RefCell<App>>,
    listener: Option<shell::Listener>,
    startup: bool,
    epoch: Instant,
    repaint: Option<Instant>,
    child: Rc<RefCell<EditorPass>>,
    fault: Option<io::Error>,
    last_reset: Option<Instant>,
}

fn app_icon() -> io::Result<egui::IconData> {
    let image = image::load_from_memory_with_format(DESKTOP_ICON, image::ImageFormat::Png)
        .map_err(io::Error::other)?
        .into_rgba8();
    let (width, height) = image.dimensions();
    Ok(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}

impl Host {
    fn new(
        events: &EventLoop<Wake>,
        app: App,
        listener: Option<shell::Listener>,
        startup: bool,
    ) -> io::Result<Self> {
        let proxy = events.create_proxy();
        let ctx = Context::default();
        configure_context(&ctx);
        ctx.set_embed_viewports(false);
        ctx.set_request_repaint_callback(move |request| {
            if let Some(at) = Instant::now().checked_add(request.delay) {
                let _ = proxy.send_event(Wake {
                    at,
                    id: request.viewport_id,
                    pass: request.current_cumulative_pass_nr,
                });
            }
        });
        let child = Rc::new(RefCell::new(EditorPass::default()));
        let callback = Rc::clone(&child);
        Context::set_immediate_viewport_renderer(move |ctx, mut viewport| {
            let id = viewport.ids.this;
            let input = callback.borrow_mut().next_input().filter(|input| input.viewport_id == id).unwrap_or_else(|| {
                let size = viewport
                    .builder
                    .inner_size
                    .unwrap_or(egui::vec2(1120., 780.));
                let mut input = RawInput {
                    viewport_id: id,
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                };
                input.viewports.insert(
                    id,
                    ViewportInfo {
                        parent: Some(viewport.ids.parent),
                        native_pixels_per_point: ctx.native_pixels_per_point(),
                        ..Default::default()
                    },
                );
                input
            });
            let result = ctx.run(input, |ctx| (viewport.viewport_ui_cb)(ctx));
            callback.borrow_mut().finish(id, viewport.builder, result);
        });
        Ok(Self {
            ctx,
            child,
            session: None,
            app: Rc::new(RefCell::new(app)),
            listener,
            startup,
            epoch: Instant::now(),
            main: None,
            editor: None,
            images: Images::default(),
            gpu: Renderer::new().map_err(io::Error::other)?,
            repaint: None,
            fault: None,
            last_reset: None,
        })
    }

    fn init(&mut self, events: &ActiveEventLoop) -> io::Result<()> {
        let icon = app_icon()?;
        let viewport = self
            .app
            .borrow_mut()
            .placement
            .viewport()
            .with_title("HallJoy")
            .with_icon(icon.clone())
            .with_app_id("halljoy");
        let primary = Client::new(&self.ctx, events, ViewportId::ROOT, viewport)?;
        self.app.borrow_mut().attach_shell(
            &self.ctx,
            &primary.window,
            self.listener.take().unwrap(),
            icon,
            self.startup,
        )?;
        self.app.borrow().engine.set_repaint(self.ctx.clone())?;
        match session_end::Registration::attach(primary.hwnd(), &self.app, &self.ctx) {
            Ok(binding) => self.session = Some(binding),
            Err(error) => self.app.borrow_mut().result(Err(error)),
        }
        self.main = Some(primary);
        self.paint(events)
    }

    fn wake(&mut self, at: Instant) {
        self.repaint = Some(self.repaint.map_or(at, |old| old.min(at)));
    }

    fn command(&mut self, events: &ActiveEventLoop, id: ViewportId, cmd: ViewportCommand) {
        if id == ViewportId::ROOT && matches!(cmd, ViewportCommand::Close) {
            events.exit();
            return;
        }
        if let Some(client) = if id == ViewportId::ROOT {
            self.main.as_mut()
        } else {
            self.editor.as_mut()
        } {
            client.command(&self.ctx, cmd);
        }
    }

    fn paint(&mut self, events: &ActiveEventLoop) -> io::Result<()> {
        let Some(main) = self.main.as_mut() else {
            return Ok(());
        };
        self.repaint = None;
        let now = self.epoch.elapsed().as_secs_f64();
        let mut app = self.app.borrow_mut();
        app.pages.presentation_seconds = main.clock.begin(now);
        let mut input = main.input(&self.ctx, now);
        let closing = input.viewport().close_requested();
        let obscured = main.coverage.sample(main.hwnd(),
            main.presented && main.visible && !input.focused && !closing
                && !main.left_down && !main.lost_capture && !main.occluded
                && self.editor.is_none() && app.edit.is_none()
                && input.viewport().minimized != Some(true));
        app.shell.covered = obscured || (main.presented && main.occluded)
            || main.last_size.contains(&0) || input.viewport().minimized == Some(true);
        if app.shell.covered { main.clock.previous = None; }
        if std::mem::take(&mut main.lost_capture) {
            abort_capture(&mut input);
            app.cancel_pointer(&self.ctx);
            self.ctx.input_mut(|i| i.pointer = Default::default());
        } else if input.focused && !closing && matches!(app.tab,
            super::Tab::Remap | super::Tab::Configuration | super::Tab::Mouse)
            && !app.secondary_dialog() && app.edit.is_none()
            && !input.events.iter().any(|e| matches!(e, egui::Event::Touch { .. } | egui::Event::WindowFocused(false)))
            && let Some(split) = pointer_split(&input.events)
        {
            let tail = input.events.split_off(split);
            main.state.egui_input_mut().events.extend(tail);
            self.ctx.request_repaint();
        }
        if let Some(editor) = &mut self.editor {
            let mut child = editor.input(&self.ctx, now);
            child.viewports.insert(ViewportId::ROOT, main.info.clone());
            input.viewports.insert(editor.id, editor.info.clone());
            self.child.borrow_mut().input = Some(child);
        }
        let owner = self.editor.as_ref()
            .filter(|window| window.id == ViewportId::from_hash_of("halljoy-layout-editor"))
            .map_or(0, |window| window.hwnd() as isize);
        self.ctx.data_mut(|d| d.insert_temp(egui::Id::new("editor-owner"), owner));
        let mut root = self.ctx.run(input, |ctx| app.update_frame(ctx));
        drop(app);
        let mut editor_pass = self.child.borrow_mut().output.take();
        self.child.borrow_mut().input = None;
        let new_editor = editor_pass.as_ref().is_some_and(|(id, _, _)|
            self.editor.as_ref().is_none_or(|old| old.id != *id));
        if let Some((id, builder, _)) = &editor_pass {
            if new_editor {
                self.editor = Some(Client::new(
                    &self.ctx,
                    events,
                    *id,
                    builder.clone().with_icon(app_icon()?),
                )?);
                self.ctx.request_repaint();
            } else if let Some(editor) = &mut self.editor
                && let Some(title) = builder.title.as_deref()
                && editor.title.as_deref() != Some(title)
            {
                editor.window.set_title(title);
                editor.title = Some(title.to_owned());
            }
        } else {
            self.editor = None;
        }
        let mut cancel = false;
        for view in editor_pass
            .as_mut()
            .map(|(_, _, o)| o)
            .into_iter()
            .chain(std::iter::once(&mut root))
        {
            for (id, result) in &mut view.viewport_output {
                for cmd in result.commands.drain(..) {
                    if *id == ViewportId::ROOT && matches!(cmd, ViewportCommand::CancelClose) {
                        cancel = true;
                    } else {
                        self.command(events, *id, cmd);
                    }
                }
            }
        }
        if closing && !cancel {
            events.exit();
        }
        if events.exiting() {
            return Ok(());
        }
        let result = (|| -> windows::core::Result<bool> {
            if let Some((_, _, out)) = &editor_pass {
                self.images.set(&self.gpu, &out.textures_delta)?;
            }
            self.images.set(&self.gpu, &root.textures_delta)?;
            // Never retain an App borrow across Present or a nested native dispatch.
            let visible = self.app.borrow().shell.visible();
            let mut done = !visible || self.main.as_mut().unwrap().paint(
                &self.ctx,
                &mut self.gpu,
                &mut self.images,
                &mut root,
            )?;
            if !new_editor
                && let (Some(editor), Some((_, _, out))) = (&mut self.editor, &mut editor_pass)
            {
                done &= editor.paint(&self.ctx, &mut self.gpu, &mut self.images, out)?;
            }
            Ok(done)
        })();
        if let Some((_, _, out)) = &editor_pass {
            self.images.release(&out.textures_delta);
        }
        self.images.release(&root.textures_delta);
        match result {
            Ok(true) => {}
            Ok(false) => self.wake(Instant::now() + Duration::from_millis(1)),
            Err(e) => self.recover(e)?,
        }
        Ok(())
    }

    fn recover(&mut self, error: GpuError) -> io::Result<()> {
        if !matches!(
            error.code(),
            DXGI_ERROR_DEVICE_REMOVED
                | DXGI_ERROR_DEVICE_RESET
                | DXGI_ERROR_DEVICE_HUNG
                | DXGI_ERROR_DRIVER_INTERNAL_ERROR
        ) || self
            .last_reset
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            return Err(io::Error::other(error));
        }
        for client in self.main.iter_mut().chain(self.editor.iter_mut()) {
            client.surface = None;
            client.clock.previous = None;
        }
        self.images.reset();
        self.gpu = Renderer::new().map_err(io::Error::other)?;
        self.last_reset = Some(Instant::now());
        self.ctx.request_repaint();
        Ok(())
    }
    fn finish(&mut self, events: &ActiveEventLoop, result: io::Result<()>) {
        if let Err(e) = result {
            self.fault = Some(e);
            events.exit();
        }
    }
}

// Coalesce repaint requests from the UI, engine and tray. Use ordinary
// invalidation for animation; resize synchronously inside the modal size loop.
struct Wake {
    at: Instant,
    pass: u64,
    id: ViewportId,
}
impl ApplicationHandler<Wake> for Host {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.main.is_none() {
            let result = self.init(events);
            self.finish(events, result);
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, w: Wake) {
        if self.ctx.cumulative_pass_nr_for(w.id) <= w.pass.saturating_add(1) {
            self.wake(w.at);
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if events.exiting() {
            return;
        }
        let Some(client) = self
            .main
            .iter_mut()
            .chain(self.editor.iter_mut())
            .find(|c| c.window.id() == id)
        else {
            return;
        };
        let draw = client.handle(&event);
        match event {
            WindowEvent::RedrawRequested
            | WindowEvent::Resized(_)
            | WindowEvent::CloseRequested => {
                let result = self.paint(events);
                self.finish(events, result);
            }
            WindowEvent::Destroyed if client.id == ViewportId::ROOT => events.exit(),
            _ if draw => self.wake(Instant::now()),
            _ => {}
        }
    }
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if self.session.as_ref().is_some_and(|s| s.ended()) {
            events.exit();
            return;
        }
        if events.exiting() {
            return;
        }
        if let Some(at) = self.repaint
            && at <= Instant::now()
            && let Some(main) = &self.main
        {
            self.repaint = None;
            if main.visible && !main.occluded && !self.app.borrow().shell.covered && main.window.is_minimized() != Some(true) {
                main.window.request_redraw();
            } else {
                // A hidden or covered HWND may get no WM_PAINT. Keep the
                // shell, hotkeys and visibility recheck independent of it.
                let result = self.paint(events);
                self.finish(events, result);
            }
        }
        events.set_control_flow(
            self.repaint
                .map_or(ControlFlow::Wait, ControlFlow::WaitUntil),
        );
    }
}

pub(super) fn run_window(app: App, listener: shell::Listener, startup: bool) -> io::Result<()> {
    let events = EventLoop::<Wake>::with_user_event()
        .build()
        .map_err(io::Error::other)?;
    let mut host = Host::new(&events, app, Some(listener), startup)?;
    let result = events.run_app(&mut host).map_err(io::Error::other);
    if host.main.is_some() {
        host.app.borrow().save_session()?;
    }
    result?;
    host.fault.map_or(Ok(()), Err)
}

#[test]
fn rapid_remap_keeps_press_and_release_targets_and_discards_lost_capture() {
    use egui::{Event, Modifiers, PointerButton, pos2};
    let start = pos2(65., 488.);
    let end = pos2(541., 112.);
    let button = |pressed| Event::PointerButton {
        pos: if pressed { start } else { end },
        button: PointerButton::Primary, pressed, modifiers: Modifiers::SHIFT,
    };
    let moved = Event::PointerMoved(end);
    let steps = [button(true), moved.clone(), button(false), button(true)];
    assert_eq!(pointer_split(&steps), Some(1));
    assert_eq!(pointer_split(&steps[1..]), Some(2));
    assert_eq!(pointer_split(&steps[1..3]), None);
    assert_eq!(pointer_split(&[button(true), button(false)]), None);
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0., 1.), modifiers: Modifiers::NONE,
    };
    assert_eq!(pointer_split(&[button(true), wheel, button(false)]), Some(1));
    let mut input = RawInput { events: steps.to_vec(), ..Default::default() };
    abort_capture(&mut input);
    assert_eq!(input.events, [moved, Event::PointerGone]);
    assert!(actual_release(std::ptr::null_mut(), 1., Modifiers::NONE).is_none());
}

#[test]
fn shutter_follows_monitor_and_accepted_frames_only() {
    let mut clock = FrameClock::default();
    clock.set_rate(Some(60_000));
    let period = 1. / 60.;
    assert_eq!(clock.begin(2.), period);
    clock.accepted();
    // Two unpresented attempts and another callback only 1 ms later.
    assert_eq!(clock.begin(2.001), period);
    assert_eq!(clock.begin(2.010), period);
    assert!((clock.begin(2.025) - 0.025).abs() < 1e-8);
    clock.accepted();
    assert_eq!(clock.begin(2.026), period);
    // A move to another display or a hide/restore forgets the old interval.
    clock.set_rate(Some(240_000));
    assert_eq!(clock.begin(8.), 1. / 240.);
    clock.set_rate(Some(0));
    assert_eq!(clock.begin(9.), 0.);
    clock.accepted();
    assert!((clock.begin(9.02) - 0.02).abs() < 1e-8);
}

#[cfg(test)]
#[path = "window_pixels.rs"]
mod pixels;
