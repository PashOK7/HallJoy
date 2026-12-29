//! Linux device access. Discovery is asynchronous, granting is strictly
//! user initiated, and the engine keeps its regular hotplug/retry schedule.
use super::{PageControls, egui, links, tr, widgets};
use crate::platform::access_setup::{self, Outcome, Plan, Rule};
use std::{collections::BTreeSet, io, sync::mpsc};

type ResultMessage = io::Result<(Plan, Option<Outcome>)>;

#[derive(Default)]
pub(super) struct Setup {
    opened: bool,
    automatic: bool,
    prompted: bool,
    pending: Option<mpsc::Receiver<ResultMessage>>,
    plan: Option<Plan>,
    chosen: BTreeSet<Rule>,
    remove: bool,
    message: Option<&'static str>,
}

impl Setup {
    pub(super) fn active(&self) -> bool { self.opened }

    pub(super) fn show(&mut self) {
        self.opened = true;
        self.automatic = false;
        self.prompted = true;
    }

    fn start(&mut self, ctx: &egui::Context, apply: bool) -> io::Result<()> {
        if self.pending.is_some() { return Ok(()); }
        let choice = if apply {
            let Some(plan) = self.plan.as_ref() else { return Ok(()); };
            if !plan.authorized_tool || !plan.contains(self.remove, &self.chosen) { return Ok(()); }
            Some((self.remove, self.chosen.clone()))
        } else { None };
        let wake = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new().name("halljoy-access-check".into()).spawn(move || {
            let result = match choice {
                Some((remove, rules)) => access_setup::submit(remove, &rules)
                    .map(|(plan, message)| (plan, Some(message))),
                None => access_setup::plan().map(|plan| (plan, None)),
            };
            let _ = sender.send(result);
            wake.request_repaint();
        })?;
        self.pending = Some(receiver);
        self.plan = None;
        self.message = None;
        Ok(())
    }

    fn complete(&mut self, result: ResultMessage) {
        self.pending = None;
        self.remove = false;
        self.chosen.clear();
        // Background discovery must never leave an invisible modal.
        let automatic = std::mem::take(&mut self.automatic);
        if automatic && result.as_ref().map_or(true, |(plan, _)| plan.defaults().is_empty()) {
            self.opened = false;
            return;
        }
        let Ok((plan, outcome)) = result else {
            self.message = Some("Could not configure device access. Run halljoy-linux --diagnose.");
            return;
        };
        self.chosen = plan.defaults();
        self.plan = Some(plan);
        self.message = match outcome {
            Some(Outcome::Applied) => Some("Device access is ready."),
            Some(Outcome::Pending) => Some("Rules saved. Reconnect the device or restart Linux, then check again."),
            Some(Outcome::Removed) => Some("Rules removed. Restart Linux to end existing access."),
            _ => None,
        };
    }

    pub(super) fn draw(&mut self, ctx: &egui::Context, _: isize, needed: bool, visible: bool) -> io::Result<()> {
        if !self.opened && needed && !self.prompted && visible && ctx.input(|i| i.focused) {
            self.show();
            self.automatic = true;
        }
        if !self.opened { return Ok(()); }
        if self.pending.is_none() && self.plan.is_none() && self.message.is_none()
            && let Err(error) = self.start(ctx, false)
        {
            *self = Self { prompted: true, ..Self::default() };
            return Err(error);
        }
        if let Some(worker) = &self.pending {
            match worker.try_recv() {
                Ok(result) => self.complete(result),
                Err(mpsc::TryRecvError::Disconnected) => self.complete(Err(io::ErrorKind::BrokenPipe.into())),
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        if !self.opened || self.automatic { return Ok(()); }
        let mut submit = None;
        let dialog = egui::Modal::new("halljoy-device-access".into()).show(ctx, |ui| {
            let area = ctx.content_rect().size();
            ui.set_width((area.x - 56.).clamp(140., 485.));
            ui.heading(tr("Device access"));
            ui.add_space(6.);
            if self.pending.is_some() {
                ui.spinner();
                return;
            }
            egui::ScrollArea::vertical().max_height((area.y - 164.).max(60.)).show(ui, |ui| {
                if let Some(message) = self.message {
                    widgets::label(ui, tr(message));
                    ui.add_space(6.);
                }
                let Some(plan) = &self.plan else { return; };
                if !plan.installed.is_empty() {
                    let before = self.remove;
                    ui.halljoy_check(&mut self.remove, tr("Remove HallJoy rules"));
                    if self.remove != before {
                        self.chosen = if self.remove { BTreeSet::new() } else { plan.defaults() };
                    }
                    ui.add_space(4.);
                }
                let choices = if self.remove { &plan.installed } else { &plan.available };
                if choices.is_empty() {
                    if self.message.is_none() { widgets::label(ui, tr("No additional device rules suggested.")); }
                    return;
                }
                widgets::label(ui, tr("Rules let all apps in the active local session access matching devices until the rules are removed."));
                ui.add_space(5.);
                for &rule in choices {
                    let mut checked = self.chosen.contains(&rule);
                    let label = match rule {
                        Rule::Gamepad => tr("Create virtual input devices (uinput)").to_owned(),
                        Rule::K4Onboard => format!("{} · 3434:0E40:01 · 1213 · xpad", tr("K4 HE onboard mode")),
                        Rule::Vendor(key, rev) => format!("{} · {key} · {rev:04X}", tr("USB keyboard control")),
                        Rule::Keyboard(key, rev) => format!("{} · {key} · {rev:04X}", tr("Keyboard input")),
                        Rule::Mouse(key, rev) => format!("{} · {key} · {rev:04X}", tr("Mouse input")),
                    };
                    ui.push_id(rule.selector(), |ui| {
                        ui.add_enabled_ui(checked || self.chosen.len() < 16, |ui| {
                            if ui.halljoy_check(&mut checked, &label).changed() {
                                if checked { self.chosen.insert(rule); } else { self.chosen.remove(&rule); }
                            }
                        });
                    });
                }
                if !self.remove && choices.iter().any(|r| matches!(r, Rule::Keyboard(..) | Rule::Mouse(..))) {
                    widgets::label(ui, tr("Input access allows other apps to read and send events, including keystrokes."));
                }
                if !plan.authorized_tool {
                    widgets::label(ui, tr("Automatic setup needs the installed helper, polkit and systemd. See Device access in README.md."));
                }
            });
            ui.add_space(8.);
            ui.horizontal_wrapped(|ui| {
                if ui.halljoy_button(tr("Close")).clicked() { ui.close(); }
                if ui.halljoy_button(tr("Check again")).clicked() { submit = Some(false); }
                if let Some(plan) = &self.plan {
                    ui.add_enabled_ui(plan.contains(self.remove, &self.chosen), |ui| {
                        if plan.authorized_tool {
                            let name = if self.remove { "Remove selected rules" } else { "Allow access" };
                            if ui.halljoy_button(tr(name)).clicked_by(egui::PointerButton::Primary) {
                                submit = Some(true);
                            }
                        } else if !self.remove && ui.halljoy_button(tr("Copy rules")).clicked() {
                            let text = self.chosen.iter().map(|&r| format!("# /etc/udev/rules.d/{}\n{}", r.filename(), r.body()))
                                .collect::<Vec<_>>().join("\n");
                            links::copy(ui.ctx(), &text);
                        }
                    });
                }
            });
        });
        if dialog.should_close() && self.pending.is_none() {
            *self = Self { prompted: true, ..Self::default() };
        } else if let Some(apply) = submit {
            self.start(ctx, apply)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discovery_never_grants_and_no_background_prompts_or_repeated_nags() {
        let ctx = egui::Context::default();
        let mut setup = Setup::default();
        setup.draw(&ctx, 0, true, false).unwrap();
        assert!(!setup.active() && setup.pending.is_none());
        setup.show();
        setup.automatic = true;
        setup.complete(Ok((Plan::default(), None)));
        assert!(!setup.active() && setup.prompted);
        setup.draw(&ctx, 0, true, true).unwrap();
        assert!(!setup.active());
        setup.show();
        setup.automatic = true;
        setup.complete(Err(io::ErrorKind::BrokenPipe.into()));
        assert!(!setup.active() && !setup.automatic && setup.prompted);
        setup.show();
        let mut plan = Plan::default();
        plan.available.insert(Rule::Gamepad);
        setup.complete(Ok((plan, None)));
        assert_eq!(setup.chosen, BTreeSet::from([Rule::Gamepad]));
        setup.start(&ctx, true).unwrap();
        assert!(setup.pending.is_none());
        setup.complete(Err(io::ErrorKind::Interrupted.into()));
        assert!(setup.chosen.is_empty() && setup.message.is_some());
    }
}
