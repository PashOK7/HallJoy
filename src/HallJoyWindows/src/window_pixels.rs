//! Use actual swap-chain buffers on an invisible HWND. No desktop capture,
//! settings, input hooks, device enumeration or user interface automation.
use super::{Images, Renderer, Surface};
use egui::{Color32, ColorImage, Context, RawInput, Rect, TextureOptions, pos2, vec2};
use std::ptr::null_mut;
use windows::Win32::{
    Foundation::HWND,
    Graphics::{Direct3D::*, Direct3D11::*, Dxgi::*},
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Hidden(HWND);
impl Hidden {
    fn new() -> Self {
        // SAFETY: private unowned popup on the current thread. Never shown.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                windows_sys::core::w!("STATIC"),
                null_mut(),
                WS_POPUP,
                0,
                0,
                320,
                220,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        assert!(!hwnd.is_null());
        Self(HWND(hwnd))
    }
    fn size(&self, w: u32, h: u32) {
        unsafe {
            assert_ne!(
                SetWindowPos(
                    self.0.0,
                    null_mut(),
                    0,
                    0,
                    w as i32,
                    h as i32,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE
                ),
                0
            );
            let mut r = windows_sys::Win32::Foundation::RECT::default();
            assert_ne!(GetClientRect(self.0.0, &mut r), 0);
            assert_eq!([r.right as u32, r.bottom as u32], [w, h]);
            assert_eq!(IsWindowVisible(self.0.0), 0);
        }
    }
}
impl Drop for Hidden {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0.0);
        }
    }
}

fn pixels(renderer: &Renderer, surface: &Surface, points: &[[u32; 2]]) -> Vec<[u8; 4]> {
    let (src, desc) = surface.inspect().unwrap();
    assert_eq!(desc.Scaling, DXGI_SCALING_NONE);
    assert_eq!(desc.SwapEffect, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL);
    assert!(
        points
            .iter()
            .all(|&[x, y]| x < desc.Width && y < desc.Height)
    );
    let mut dst = None;
    let mut copy = D3D11_TEXTURE2D_DESC::default();
    let mut map = D3D11_MAPPED_SUBRESOURCE::default();
    // SAFETY: the source and staging texture have the same size and RGBA8
    // format. Coordinates are bounded above. Copy only requested pixels.
    unsafe {
        src.GetDesc(&mut copy);
        copy.Usage = D3D11_USAGE_STAGING;
        copy.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        copy.BindFlags = 0;
        copy.MiscFlags = 0;
        renderer
            .device
            .CreateTexture2D(&copy, None, Some(&mut dst))
            .unwrap();
        let dst = dst.unwrap();
        renderer.context.CopyResource(&dst, &src);
        renderer
            .context
            .Map(&dst, 0, D3D11_MAP_READ, 0, Some(&mut map))
            .unwrap();
        let values = points
            .iter()
            .map(|&[x, y]| {
                let offset = (map.RowPitch * y + 4 * x) as usize;
                map.pData
                    .cast::<u8>()
                    .add(offset)
                    .cast::<[u8; 4]>()
                    .read_unaligned()
            })
            .collect();
        renderer.context.Unmap(&dst, 0);
        values
    }
}

fn check_shutter(win: &Hidden, renderer: &mut Renderer, surface: &mut Surface) {
    use super::super::blur::fixture::{self, HEIGHT, WIDTH};
    win.size(WIDTH, HEIGHT);
    let ctx = Context::default();
    let mut images = Images::default();
    let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(WIDTH as f32, HEIGHT as f32));
    let points: Vec<_> = (0..HEIGHT)
        .flat_map(|y| (0..WIDTH).map(move |x| [x, y]))
        .collect();
    for sigma in fixture::SIGMAS {
        let out = ctx.run(
            RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        fixture::draw(ui, sigma);
                    });
            },
        );
        images.set(renderer, &out.textures_delta).unwrap();
        let size = [WIDTH, HEIGHT];
        let jobs = ctx.tessellate(out.shapes, 1.);
        let target = surface.prepare(renderer, size).unwrap();
        assert!(renderer.draw(&mut images, target, size, 1., &jobs).unwrap());
        let data = pixels(renderer, surface, &points);
        fixture::verify(sigma, |x, y| data[(y * WIDTH + x) as usize]);
        surface.present().unwrap();
        images.release(&out.textures_delta);
    }
    println!(
        "SHUTTER=PASS frames={} odd_width=501 foreground=sharp",
        fixture::SIGMAS.len()
    );
}

fn exercise(driver: D3D_DRIVER_TYPE) {
    let win = Hidden::new();
    let mut renderer = Renderer::create(driver).unwrap();
    let mut surface = Surface::new(&renderer, win.0, [320, 220]).unwrap();
    let mut images = Images::default();
    let ctx = Context::default();
    let mut tex = ctx.load_texture(
        "scan",
        ColorImage::filled([3, 3], Color32::WHITE),
        TextureOptions::NEAREST,
    );
    let mut passed = 0;
    for (i, [w, h]) in (0u32..40)
        .map(|i| [400 + i * 3, 345 + i * 2])
        .chain([
            [945, 904],
            [403, 350],
            [640, 500],
            [640, 500],
            [1120, 777],
            [401, 349],
            [1601, 901],
            [450, 350],
        ])
        .enumerate()
    {
        win.size(w, h);
        let ppp = [1., 1.25, 1.5, 2.][i % 4];
        let size = vec2(w as f32, h as f32) / ppp;
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(ppp);
        let cue = Color32::from_rgb(25 + i as u8, 102, 205);
        tex.set_partial(
            [1, 1],
            ColorImage::filled([1, 1], cue),
            TextureOptions::NEAREST,
        );
        let out = ctx.run(input, |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            let px = |x: u32, y: u32| pos2(x as f32 / ppp, y as f32 / ppp);
            let fill = |x: u32, color| {
                p.rect_filled(Rect::from_min_max(px(x, 0), px(x + 4, h)), 0., color)
            };
            fill(0, Color32::GREEN);
            fill(w - 4, Color32::BLUE);
            p.image(
                tex.id(),
                Rect::from_center_size(px(w / 2, h / 2), vec2(12., 12.) / ppp),
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
        });
        images.set(&renderer, &out.textures_delta).unwrap();
        assert_eq!(out.pixels_per_point, ppp);
        let jobs = ctx.tessellate(out.shapes, ppp);
        let size = [w, h];
        let target = surface.prepare(&renderer, size).unwrap();
        assert!(
            renderer
                .draw(&mut images, target, size, ppp, &jobs)
                .unwrap()
        );
        // A delayed or empty paint must never destroy the submitted image.
        assert!(!renderer.draw(&mut images, target, size, ppp, &[]).unwrap());
        let points = [
            [1, 4],
            [3, h - 2],
            [4, 10],
            [w / 2, h / 2],
            [w - 5, h - 2],
            [w - 4, 1],
            [w - 1, h - 1],
        ];
        let bg = super::super::BACKGROUND.to_array();
        let colors = [
            Color32::GREEN.to_array(),
            Color32::GREEN.to_array(),
            bg,
            cue.to_array(),
            bg,
            Color32::BLUE.to_array(),
            Color32::BLUE.to_array(),
        ];
        assert_eq!(
            pixels(&renderer, &surface, &points),
            colors,
            "{w} x {h} at {ppp}"
        );
        if surface.present().unwrap() {
            passed += 1;
        }
        images.release(&out.textures_delta);
        if i == 23 {
            images.reset();
        }
    }
    check_shutter(&win, &mut renderer, &mut surface);
    unsafe {
        renderer.device.GetDeviceRemovedReason().unwrap();
    }
    assert!(passed > 0);
    println!("DXGI_RESIZE=PASS extents=48 pixels=336 accepted={passed} hidden=1");
}

#[test]
#[ignore = "Uses a hidden Windows swap chain with the system software renderer"]
fn software_pixels() {
    exercise(D3D_DRIVER_TYPE_WARP);
}
#[test]
#[ignore = "Uses a hidden Windows swap chain with an installed graphics driver"]
fn hardware_pixels() {
    exercise(D3D_DRIVER_TYPE_HARDWARE);
}

#[path = "../../HallJoyApp/src/desktop_transition_pixels.rs"]
mod transition;

#[test]
#[ignore = "Interacting desktop rendered in a private swap chain"]
fn window_tab_pixels() {
    let win = Hidden::new();
    let [w, h] = transition::SIZE;
    win.size(w, h);
    let points: Vec<_> = (0..h).flat_map(|y| (0..w).map(move |x| [x, y])).collect();
    for driver in [D3D_DRIVER_TYPE_WARP, D3D_DRIVER_TYPE_HARDWARE] {
        let mut renderer = Renderer::create(driver).unwrap();
        let mut surface = Surface::new(&renderer, win.0, [w, h]).unwrap();
        let mut images = Images::default();
        transition::exercise(|jobs, scale, textures| {
            images.set(&renderer, textures).unwrap();
            let target = surface.prepare(&renderer, [w, h]).unwrap();
            assert!(
                renderer
                    .draw(&mut images, target, [w, h], scale, jobs)
                    .unwrap()
            );
            let data = pixels(&renderer, &surface, &points);
            images.release(textures);
            data
        });
    }
}

// The application owns the same egui state across resize, editor, focus and
// close. No tray, hardware or global service is started in this exercise.
#[test]
#[ignore = "Exercises the Windows event loop and two hidden swap chains"]
fn desktop_and_editor() {
    use super::super::{LayoutEdit, Tab, isolated};
    use super::{Client, Host, Wake};
    use winit::{
        application::ApplicationHandler, dpi::PhysicalSize, event::WindowEvent,
        event_loop::ActiveEventLoop, platform::windows::EventLoopBuilderExtWindows,
        window::WindowId,
    };
    struct Script(Host, usize);
    impl ApplicationHandler<Wake> for Script {
        fn resumed(&mut self, events: &ActiveEventLoop) {
            let h = &mut self.0;
            let c = Client::new(
                &h.ctx,
                events,
                egui::ViewportId::ROOT,
                egui::ViewportBuilder::default().with_inner_size([945., 904.]),
            )
            .unwrap();
            h.main = Some(c);
            for (i, [width, height]) in [
                [945, 904],
                [1200, 860],
                [400, 345],
                [420, 370],
                [625, 535],
                [948, 905],
                [750, 740],
                [950, 800],
                [945, 904],
                [945, 904],
                [640, 500],
                [640, 500],
                [640, 500],
                [516, 736],
                [802, 539],
                [802, 539],
            ]
            .into_iter()
            .enumerate()
            {
                let size = PhysicalSize::new(width, height);
                let window = &h.main.as_ref().unwrap().window;
                let _ = window.request_inner_size(size);
                let id = window.id();
                {
                    let mut app = h.app.borrow_mut();
                    app.tab = Tab::BASE[i % Tab::BASE.len()].0;
                    if i == 9 {
                        app.edit = Some(LayoutEdit::new(app.layout, &app.catalog, false));
                    }
                    if i == 12 {
                        app.edit = None;
                    }
                }
                if i == 13 {
                    h.command(
                        events,
                        egui::ViewportId::ROOT,
                        egui::ViewportCommand::Visible(false),
                    );
                    h.paint(events).unwrap();
                    let main = h.main.as_ref().unwrap();
                    assert!(!main.visible && !main.presented);
                    h.window_event(events, id, WindowEvent::Occluded(true));
                    h.command(
                        events,
                        egui::ViewportId::ROOT,
                        egui::ViewportCommand::Visible(true),
                    );
                    h.command(events, egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
                    let main = h.main.as_ref().unwrap();
                    assert!(main.visible && !main.presented && main.focus_when_shown);
                }
                if i == 14 {
                    h.recover(DXGI_ERROR_DEVICE_RESET.into()).unwrap();
                    assert!(h.main.as_ref().unwrap().surface.is_none());
                }
                h.window_event(events, id, WindowEvent::Resized(size));
                assert!(h.fault.is_none(), "{:?}", h.fault);
                assert!(!events.exiting());
                for _ in 0..3 {
                    h.paint(events).unwrap();
                    if h.main.as_ref().unwrap().presented
                        && h.editor.as_ref().is_none_or(|c| c.presented)
                    {
                        break;
                    }
                }
                assert_eq!(h.editor.is_some(), (9..12).contains(&i));
                for client in h.main.iter().chain(h.editor.iter()) {
                    assert!(client.presented && !client.focus_when_shown);
                    assert_eq!(client.window.is_visible(), Some(false));
                    assert_eq!(
                        client.last_size,
                        <[u32; 2]>::from(client.window.inner_size())
                    );
                    let (_, desc) = client.surface.as_ref().unwrap().inspect().unwrap();
                    assert_eq!(desc.Scaling, DXGI_SCALING_NONE);
                    assert!(
                        desc.Width >= client.last_size[0] && desc.Height >= client.last_size[1]
                    );
                }
                assert!(!h.app.borrow().key_regions.is_empty());
                self.1 += 1;
            }
            events.exit();
        }
        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }
    let events = winit::event_loop::EventLoop::<Wake>::with_user_event()
        .with_any_thread(true)
        .build()
        .unwrap();
    let dir = isolated::Directory::new().unwrap();
    let app = dir.window().unwrap();
    let mut script = Script(Host::new(&events, app, None, false).unwrap(), 0);
    events.run_app(&mut script).unwrap();
    assert_eq!(script.1, 16);
    drop(script);
    dir.cleanup().unwrap();
    println!("WINDOW_RESIZE=PASS extents=16 editor=1 hidden=1 restore=1 reset=1");
}

#[test]
fn editor_second_pass_keeps_geometry_without_duplicating_input() {
    let mut pass = super::EditorPass::default();
    let mut raw = RawInput::default();
    let id = egui::ViewportId::from_hash_of("editor");
    raw.viewport_id = id;
    raw.viewports.insert(
        id,
        egui::ViewportInfo {
            native_pixels_per_point: Some(1.5),
            events: vec![egui::ViewportEvent::Close],
            ..Default::default()
        },
    );
    let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(555., 456.));
    raw.screen_rect = Some(screen);
    raw.events.push(egui::Event::Text("x".into()));
    pass.input = Some(raw);
    let first = pass.next_input().unwrap();
    let next = pass.next_input().unwrap();
    assert_eq!(first.events.len(), 1);
    assert!(first.viewport().close_requested());
    assert!(next.events.is_empty());
    assert!(!next.viewport().close_requested());
    assert_eq!(next.viewport().native_pixels_per_point, Some(1.5));
    assert_eq!(next.screen_rect, Some(screen));
    for n in 1..=2 {
        let mut out = egui::FullOutput::default();
        out.textures_delta.free.push(egui::TextureId::Managed(n));
        out.pixels_per_point = n as f32;
        pass.finish(id, egui::ViewportBuilder::default(), out);
    }
    let (_, _, out) = pass.output.unwrap();
    assert_eq!(out.textures_delta.free.len(), 2);
    assert_eq!(out.pixels_per_point, 2.);
}
