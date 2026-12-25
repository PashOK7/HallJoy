//! This test needs a surfaceless EGL driver such as Mesa softpipe. An EGL
//! pbuffer ensures that only this test's own synthetic pixels can be read.
use super::{super::fixture, destroy, warmup};
use eframe::{
    egui,
    egui_glow::Painter,
    glow::{self, HasContext as _},
};
use glutin::{
    api::egl::{device::Device, display::Display},
    config::{Api, ConfigSurfaceTypes, ConfigTemplateBuilder, GlConfig},
    context::{ContextApi, ContextAttributesBuilder, Version},
    display::GlDisplay,
    prelude::{NotCurrentGlContext, PossiblyCurrentGlContext},
    surface::{PbufferSurface, SurfaceAttributesBuilder},
};
use std::sync::Arc;

#[path = "desktop_transition_pixels.rs"]
mod transition;

#[test]
#[ignore = "private offscreen EGL context, GL and GLES"]
fn private_egl_tab_shutter() {
    for (api, context) in [
        (Api::OPENGL, ContextApi::OpenGl(Some(Version::new(3, 2)))),
        (Api::GLES3, ContextApi::Gles(Some(Version::new(3, 0)))),
    ] {
        exercise(api, context);
    }
}

#[test]
#[ignore = "private EGL 2.0 fallback with MESA_GLES_VERSION_OVERRIDE=2.0"]
fn private_egl_legacy_shutter() {
    exercise(Api::GLES2, ContextApi::Gles(Some(Version::new(2, 0))));
}

fn exercise(api: Api, context_api: ContextApi) {
    let [w, h] = [fixture::WIDTH, fixture::HEIGHT];
    offscreen(api, context_api.clone(), [w, h], |gl, painter| {
        let ctx = egui::Context::default();
        for sigma in fixture::SIGMAS {
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32));
            let out = ctx.run(
                egui::RawInput {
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
            assert_eq!(out.pixels_per_point, 1.);
            let jobs = ctx.tessellate(out.shapes, 1.);
            painter.clear([w, h], [0., 0., 0., 1.]);
            painter.paint_and_update_textures([w, h], 1., &jobs, &out.textures_delta);
            let data = read_rgba(gl, [w, h]);
            fixture::verify(sigma, |x, y| {
                let p = (((h - y - 1) * w + x) * 4) as usize;
                data[p..p + 4].try_into().unwrap()
            });
        }
        println!(
            "SHUTTER=PASS frames={} GL={:?}",
            fixture::SIGMAS.len(),
            gl.version()
        );
    });
    let size = transition::SIZE;
    offscreen(api, context_api, size, |gl, painter| {
        transition::exercise(|jobs, scale, textures| {
            painter.clear(size, [0., 0., 0., 1.]);
            painter.paint_and_update_textures(size, scale, jobs, textures);
            let data = read_rgba(gl, size);
            data.chunks_exact(4 * size[0] as usize)
                .rev()
                .flat_map(|row| row.chunks_exact(4).map(|p| p.try_into().unwrap()))
                .collect()
        });
    });
}

fn read_rgba(gl: &glow::Context, [w, h]: [u32; 2]) -> Vec<u8> {
    let mut data = vec![0; (w * h * 4) as usize];
    // SAFETY: this test owns a current pbuffer of exactly the supplied size.
    unsafe {
        gl.read_pixels(
            0,
            0,
            w as i32,
            h as i32,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelPackData::Slice(Some(&mut data)),
        );
        assert_eq!(gl.get_error(), glow::NO_ERROR);
    }
    data
}

fn offscreen(
    api: Api,
    context_api: ContextApi,
    [w, h]: [u32; 2],
    render: impl FnOnce(&glow::Context, &mut Painter),
) {
    let device = Device::query_devices()
        .unwrap()
        .next()
        .expect("offscreen EGL device");
    let template = ConfigTemplateBuilder::new()
        .with_alpha_size(8)
        .with_surface_type(ConfigSurfaceTypes::PBUFFER)
        .with_api(api)
        .build();
    let attrs = ContextAttributesBuilder::new()
        .with_context_api(context_api)
        .build(None);
    let extent = SurfaceAttributesBuilder::<PbufferSurface>::new()
        .build(w.try_into().unwrap(), h.try_into().unwrap());
    // SAFETY: a private EGL device owns this display. There are no native
    // windows. All GL work and deletion precede the context release.
    unsafe {
        let d = Display::with_device(&device, None).unwrap();
        let config = d
            .find_configs(template)
            .unwrap()
            .find(|c| c.num_samples() == 0)
            .unwrap();
        let surface = d.create_pbuffer_surface(&config, &extent).unwrap();
        let current = d
            .create_context(&config, &attrs)
            .unwrap()
            .make_current(&surface)
            .unwrap();
        let gl = Arc::new(glow::Context::from_loader_function_cstr(|name| {
            d.get_proc_address(name)
        }));
        let mut painter = Painter::new(gl.clone(), "", None, false).unwrap();
        warmup(&gl);
        render(&gl, &mut painter);
        destroy(&gl);
        painter.destroy();
        drop(painter);
        assert_eq!(gl.get_error(), glow::NO_ERROR);
        drop(gl);
        current.make_not_current().unwrap();
    }
}
