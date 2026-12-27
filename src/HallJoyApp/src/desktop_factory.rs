//! Reset is a deferred transaction. Relaunch only after save, output
//! shutdown, and release of both the settings lock and the single instance.
use super::*;

#[cfg(not(target_os = "android"))]
static RESTART: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(not(target_os = "android"))]
pub(crate) fn restart_if_requested() -> io::Result<()> {
    use std::sync::atomic::Ordering;
    if !RESTART.swap(false, Ordering::AcqRel) { return Ok(()); }
    // Never replay import, helper, startup or hardware-selection arguments.
    let restart = std::env::current_exe().and_then(|path| std::process::Command::new(path).spawn());
    #[cfg(windows)]
    if restart.is_err() {
        crate::os::actions::fatal(&locale::plain(tr("HallJoy closed safely, but Windows could not restart it automatically.\n\nStart HallJoy again to finish the factory reset.")));
    }
    restart.map(drop)
}

#[derive(Default)]
pub(super) struct SettingsDialogs {
    #[cfg(windows)]
    reset: Option<crate::os::prompts::Prompt<bool>>,
    #[cfg(not(windows))]
    reset: bool,
    pub(super) recovery: bool,
}

impl SettingsDialogs {
    pub(super) fn active(&self) -> bool {
        #[cfg(windows)]
        let reset = self.reset.is_some();
        #[cfg(not(windows))]
        let reset = self.reset;
        reset || self.recovery
    }
}

#[cfg(not(target_os = "android"))]
const CONFIRM: &str = "Reset all HallJoy settings to defaults?\n\nHallJoy will safely back up and reset:\n  - application and Input Overlay settings\n  - all keyboard and gamepad bindings\n  - global profiles and custom layouts\n  - curve presets\n\nHallJoy will then restart automatically. Your backup will be kept in the HallJoy data folder.";

impl App {
    pub(super) fn reset_button(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let enabled = !self.store.read_only() && !self.settings_dialogs.active() && ui.is_enabled();
        let reply = ui.interact(rect, ui.id().with("factory-reset"),
            if enabled { Sense::click() } else { Sense::hover() });
        let name = tr("Reset All Settings");
        reply.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name));
        let opacity = if self.store.read_only() { 0.45 } else { 1. };
        let ink = |r,g,b| Color32::from_rgb(r,g,b).gamma_multiply(opacity);
        let painter = ui.painter();
        painter.rect(rect, 7., ink(108,35,43), Stroke::new(1.0_f32, ink(222,78,91)), egui::StrokeKind::Inside);
        paint_caption(painter, rect, name, 14., ink(255,238,240), CENTER_CAPTION);
        if enabled && reply.clicked() {
            #[cfg(windows)]
            match crate::os::prompts::confirm_reset(ui.ctx(), self.shell.owner,
                &locale::plain(tr("Reset all HallJoy settings")), &locale::plain(tr(CONFIRM))) {
                Ok(dialog) => self.settings_dialogs.reset = Some(dialog),
                Err(error) => self.result(Err(error)),
            }
            #[cfg(not(windows))]
            { self.settings_dialogs.reset = true; }
        }
    }

    pub(super) fn settings_dialogs(&mut self, ctx: &egui::Context) {
        if self.settings_dialogs.recovery {
            let dialog = egui::Modal::new(egui::Id::new("profile-recovery")).show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 52.).clamp(150., 470.));
                ui.heading(tr("HallJoy settings recovery"));
                ui.add_space(12.);
                let text = if self.store.read_only() {
                    if cfg!(windows) {
                        "HallJoy is running, but Windows prevented safe recovery or saving.\n\nYour existing files were not replaced without a backup. Changes in this session will not be saved."
                    } else { "Profiles cannot be changed in this session." }
                } else {
                    "HallJoy recovered the settings it could read and reset any unavailable data.\n\nPlease check your bindings before playing. Other saved profiles and layouts were not removed."
                };
                widgets::label(ui, tr(text));
                if let Some(detail) = self.store.recovery_detail.get() {
                    ui.add_space(8.);
                    widgets::ink_label(ui, detail, widgets::MUTED);
                }
                ui.add_space(12.);
                if ui.halljoy_button(tr("OK")).clicked() { ui.close(); }
            });
            if dialog.should_close() { self.settings_dialogs.recovery = false; }
            return;
        }

        #[cfg(windows)]
        let answer = {
            let Some(prompt) = &self.settings_dialogs.reset else { return };
            let Some(answer) = prompt.poll() else { return };
            self.settings_dialogs.reset = None;
            match answer {
                Ok(yes) => yes,
                Err(error) => { self.result(Err(error)); return; }
            }
        };
        #[cfg(not(windows))]
        let answer = {
            if !self.settings_dialogs.reset { return; }
            let response = egui::Modal::new(egui::Id::new("reset-all-confirm")).show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 52.).clamp(150., 470.));
                widgets::label(ui, tr("Reset all HallJoy settings"));
                #[cfg(not(target_os = "android"))]
                widgets::label(ui, tr(CONFIRM));
                #[cfg(target_os = "android")]
                widgets::label(ui, tr("Backs up and resets settings, bindings, profiles, layouts and curve presets."));
                ui.horizontal_wrapped(|ui| {
                    if ui.halljoy_button(tr("Cancel")).clicked() { ui.close(); }
                    ui.halljoy_button(tr("Reset All Settings")).clicked()
                }).inner
            });
            if !response.inner && !response.should_close() { return; }
            self.settings_dialogs.reset = false;
            response.inner
        };
        if !answer || self.shell.exiting || self.live.stopping { return; }
        match self.store.writable().and_then(|_| halljoy_mapping::profile_files::request_reset(&self.store.root)) {
            Ok(()) => {
                self.shell.exiting = true;
                #[cfg(not(target_os = "android"))]
                RESTART.store(true, std::sync::atomic::Ordering::Release);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(error) => self.result(Err(error)),
        }
    }
}
