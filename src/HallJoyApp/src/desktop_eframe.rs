//! eframe integration for desktops using the native GL window adapter.
use super::*;

pub(super) fn run_window(mut app: App, listener: shell::Listener, startup: bool) -> io::Result<()> {
    let icon = eframe::icon_data::from_png_bytes(DESKTOP_ICON)
    .map_err(|error| invalid(error.to_string()))?;
    let options = eframe::NativeOptions {
        // Waiting for a Wayland frame callback inside EGL swap can stall the
        // UI thread indefinitely on a suspended/hidden surface. Let the event
        // loop schedule work and keep processing close and activation requests.
        vsync: !crate::native_wayland(),
        // Shared raster assets already encode final 8-bit colors.
        dithering: false,
        viewport: app.placement.viewport()
            .with_icon(icon.clone())
            .with_app_id("halljoy"),
        ..Default::default()
    };
    eframe::run_native(
        "HallJoy",
        options,
        Box::new(move |creation| {
            configure_context(&creation.egui_ctx);
            if let Some(gl) = &creation.gl { blur::gl::warmup(gl); }
            app.attach_shell(&creation.egui_ctx, creation, listener, icon, startup)?;
            app.engine.set_repaint(creation.egui_ctx.clone())?;
            Ok(Box::new(app))
        }),
    )
    .map_err(|error| io::Error::other(error.to_string()))
}

impl eframe::App for App {
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(gl) = gl { blur::gl::destroy(gl); }
        if let Err(error) = self.save_session() {
            eprintln!("HallJoy window placement: {error}");
        }
    }

    fn update(&mut self, context: &egui::Context, frame: &mut eframe::Frame) {
        if let Some(gl) = frame.gl() { blur::gl::trim(gl); }
        self.update_frame(context);
    }
}
