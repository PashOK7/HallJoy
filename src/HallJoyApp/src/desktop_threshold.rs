//! Button threshold strip on the Keyboard page. Keep pointer drafts out
//! of the persisted profile until release, including a release off the track.
use super::*;
use halljoy_mapping::{
    button_threshold_ui::{self as model, Setting, MAX, MIN},
    page_controls::halljoy_page_slider_value_v1,
    ui_scene,
};

#[derive(Clone, Copy)]
struct Drag {
    id: egui::Id,
    original: Setting,
    frame: u64,
    ticks: i32,
}
#[derive(Default)]
pub(super) struct Editor {
    drag: Option<Drag>,
}

const ABOVE: &str = "This threshold is above the curve output: buttons cannot activate.";
const INHERITED: &str = "Drag to set this key's threshold. Curve Override is independent.";

fn legacy_hint() -> String {
    tr("K4 firmware update required for thresholds other than {0}.").replace("{0}", "10%")
}

fn caption(inherited: bool, ticks: i32) -> String {
    tr(if inherited {
        "Global gamepad button threshold: %.1f%%"
    } else {
        "Gamepad button threshold: %.1f%%"
    }).replace("%.1f", &format!("{:.1}", ticks as f32 / 10.)).replace("%%", "%")
}

fn id(ui: &egui::Ui, active: &str, key: Option<u16>) -> egui::Id {
    ui.id().with(("keyboard-threshold", active, key))
}

fn layout(ui: &egui::Ui, page: &SettingsPage, selected: bool, legacy: bool) -> (model::ThresholdLayout, i32) {
    let labels = [caption(false, MAX), caption(true, MAX)];
    let base = model::halljoy_config_threshold_layout(page.dpi, 0, u32::from(selected));
    let width = labels.iter().map(|s| page.measure(ui, s)).max().unwrap_or(0)
        .max(base.slider.width()).min(page.width.max(1));
    let mut plan = base.local(width);
    let lh = labels.iter().map(|s| page.wrapped(ui, s, width)).max().unwrap_or(0);
    let mut hh = [ABOVE, INHERITED].iter().map(|&s| page.wrapped(ui, tr(s), width)).max().unwrap_or(0);
    if legacy { hh = hh.max(page.wrapped(ui, &legacy_hint(), width)); }
    let extra = model::halljoy_config_threshold_fit_v1(&mut plan, width, lh, hh);
    let mut height = model::halljoy_config_threshold_section_height(page.dpi, u32::from(selected)) + extra;
    if selected {
        let text = tr("Override button threshold for this key");
        let add = (page.wrapped(ui, text, (width - ui_scene::scale(page.dpi, 48)).max(1))
            - plan.toggle_row.height()).max(0);
        plan.toggle_row.bottom += add;
        plan.hint.top += add;
        plan.hint.bottom += add;
        height += add;
    }
    (plan, height)
}

impl Editor {
    pub(super) fn cancel(&mut self) { self.drag = None; }

    pub(super) fn preview(&mut self, ui: &egui::Ui, profile: &str,
        key: Option<u16>, stored: Setting) -> u32 {
        if let Some(drag) = self.drag {
            if drag.id == id(ui, profile, key) && drag.original == stored
                && ui.ctx().cumulative_frame_nr() <= drag.frame + 1
                && ui.is_enabled() && ui.input(|i| i.focused && !i.key_pressed(egui::Key::Escape)) {
                return drag.ticks as u32;
            }
            self.cancel();
        }
        stored.ticks as u32
    }

    pub(super) fn show(
        &mut self, ui: &mut egui::Ui, typing: &mut Vec<egui::Id>,
        doc: &mut ProfileDocument, profile: &str, key: Option<u16>, stored: Setting,
        curve: &halljoy_mapping::curve_graph::Definition, legacy: bool,
    ) -> bool {
        let selected = key.is_some();
        let page = SettingsPage::new(ui);
        let id = id(ui, profile, key);
        let (plan, height) = layout(ui, &page, selected, legacy);
        let track = page.at(plan.slider);
        let bounds = ui_scene::Rect::new(0, 0, plan.slider.width(), plan.slider.height());
        // egui resolves pointer presses against the previous frame. Keep
        // the widget identity stable across selections. The draft itself
        // is scoped to the current profile, key and source value.
        let response = ui.interact(track, ui.id().with("threshold-track"), Sense::click_and_drag());
        let pointer = egui::PointerButton::Primary;
        let mut assign = None;
        let mut ticks = stored.ticks;
        let valid = ui.is_enabled() && ui.input(|i| i.focused && !i.key_pressed(egui::Key::Escape));
        if valid {
            let frame = ui.ctx().cumulative_frame_nr();
            let clicked = response.clicked_by(pointer);
            if (response.is_pointer_button_down_on() || clicked) && ui.input(|i| i.pointer.button_pressed(pointer)) {
                self.drag = Some(Drag { id, original: stored, frame, ticks });
            }
            if let Some(drag) = &mut self.drag {
                if let Some(at) = response.interact_pointer_pos().or_else(|| ui.input(|i| i.pointer.interact_pos())) {
                    let x = ((at.x - track.left()) * page.pixels).round() as i32;
                    drag.ticks = halljoy_page_slider_value_v1(&bounds, MIN, MAX, x);
                }
                drag.frame = frame;
                ticks = drag.ticks;
                if clicked || response.drag_stopped_by(pointer) {
                    assign = Some(ticks);
                    self.cancel();
                } else if !ui.input(|i| i.pointer.button_down(pointer)) {
                    ticks = stored.ticks;
                    self.cancel();
                }
            }
        } else { self.cancel(); }
        fields::paint_track(ui, track, id.with("mask"), bounds, MIN, MAX, ticks);
        let mut local = stored.individual || selected && (self.drag.is_some() || assign.is_some());
        let title = caption(selected && !local, ticks);
        if let Some(n) = fields::caption_number(ui, typing, page.at(plan.label), id.with("exact"),
            &title, stored.ticks, MIN..=MAX, 1) {
            assign = Some(n);
        }
        let mut changed = false;
        if let Some(hid) = key {
            let mut toggle = page.child(ui, "button-threshold-switch", plan.toggle_row);
            if toggle.halljoy_toggle(&mut local, tr("Override button threshold for this key")).changed() {
                self.cancel();
                Setting::toggle(doc, hid, local);
                assign = None;
                changed = true;
            }
        }
        if let Some(n) = assign && (n != stored.ticks || selected && !stored.individual) {
            Setting::assign(doc, key, n);
            changed = true;
        }
        let maximum = curve.points.iter().map(|p| p.y).fold(0., f32::max);
        let legacy_note;
        let hint = if ticks as f32 / MAX as f32 > maximum {
            Some(tr(ABOVE))
        } else if legacy && ticks != 100 {
            legacy_note = legacy_hint();
            Some(legacy_note.as_str())
        } else if selected && !local { Some(tr(INHERITED)) } else { None };
        if let Some(hint) = hint {
            widgets::ink_label(&mut page.child(ui, "button-threshold-hint", plan.hint),
                hint, widgets::MUTED);
        }
        ui.add_space(height as f32 / page.pixels);
        if changed || ticks != stored.ticks { ui.ctx().request_repaint(); }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, PointerButton, RawInput};
    struct Fixture {
        editor: Editor,
        doc: ProfileDocument,
        ctx: egui::Context,
        key: Option<u16>,
    }
    impl Default for Fixture {
        fn default() -> Self {
            let mut doc = ProfileDocument::default();
            Setting::assign(&mut doc, None, 300);
            Setting::assign(&mut doc, Some(7), 500);
            Self { editor: Default::default(), doc, ctx: Default::default(), key: Some(4) }
        }
    }
    fn button(at: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }
    fn key(k: Key) -> Event {
        Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
    }
    impl Fixture {
        fn frame(&mut self, events: Vec<Event>) -> [Rect; 3] {
            let mut boxes = [Rect::NOTHING; 3];
            let _ = self.ctx.run(RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700., 300.))),
                events, ..Default::default()
            }, |ctx| egui::CentralPanel::default().show(ctx, |ui| {
                let page = SettingsPage::new(ui);
                let (plan, _) = layout(ui, &page, self.key.is_some(), false);
                boxes = [page.at(plan.label), page.at(plan.slider), page.at(plan.toggle_row)];
                let stored = Setting::read(&self.doc, self.key);
                let curve = self.doc.keyboard_curve(None).unwrap();
                self.editor.preview(ui, "Default", self.key, stored);
                self.editor.show(ui, &mut vec![], &mut self.doc, "Default", self.key, stored, &curve, false);
            }).inner);
            boxes
        }
        fn click(&mut self, at: Pos2) {
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![button(at, true)]);
            self.frame(vec![button(at, false)]);
        }
        fn current(&self) -> Setting { Setting::read(&self.doc, self.key) }
    }
    #[test]
    fn caption_single_click_exact_enter_escape_and_toggle() {
        let mut f = Fixture::default();
        let [title, _, toggle] = f.frame(vec![]);
        let at = title.left_center() + Vec2::new(16., 0.);
        f.click(at);
        f.frame(vec![Event::Text("43,2".into())]);
        f.frame(vec![key(Key::Enter)]);
        assert_eq!(f.current(), Setting { individual: true, ticks: 432 });
        assert_eq!(Setting::read(&f.doc, None).ticks, 300);
        f.click(at);
        f.frame(vec![Event::Text("76.1".into())]);
        f.frame(vec![key(Key::Escape)]);
        assert_eq!(f.current().ticks, 432);
        let switch = toggle.left_center() + Vec2::new(10., 0.);
        f.click(switch);
        assert_eq!(f.current(), Setting { individual: false, ticks: 300 });
        f.click(switch);
        assert_eq!(f.current(), Setting { individual: true, ticks: 300 });
    }
    #[test]
    fn inherited_drag_stays_local_with_capture_loss_and_target_changes() {
        let mut f = Fixture::default();
        let [_, track, _] = f.frame(vec![]);
        let start = track.center();
        let end = track.right_center()+Vec2::new(40., 0.);
        f.frame(vec![Event::PointerMoved(start), button(start,true)]);
        f.frame(vec![Event::PointerMoved(end)]);
        assert_eq!(f.editor.drag.unwrap().ticks, MAX);
        assert!(!f.current().individual);
        f.frame(vec![key(Key::Escape)]);
        f.frame(vec![button(end,false)]);
        assert!(!f.current().individual);
        f.frame(vec![Event::PointerMoved(start), button(start,true)]);
        f.frame(vec![Event::PointerMoved(end)]);
        f.key = Some(7);
        f.frame(vec![button(end,false)]);
        assert_eq!(f.current().ticks, 500);
        f.key = Some(4);
        f.frame(vec![Event::PointerMoved(start), button(start,true)]);
        assert!(f.editor.drag.is_some(), "first pointer frame after changing keys");
        f.frame(vec![Event::PointerMoved(end)]);
        assert_eq!(f.editor.drag.unwrap().ticks, MAX);
        f.frame(vec![button(end,false)]);
        assert_eq!(f.current(), Setting { individual: true, ticks: MAX });
        assert!(!f.doc.keyboard_override(4));
        assert_eq!(Setting::read(&f.doc, None).ticks, 300);
        assert_eq!(Setting::read(&f.doc, Some(7)).ticks, 500);
        f.frame(vec![Event::PointerMoved(start), button(start,true)]);
        f.key = Some(7);
        f.frame(vec![button(start,false)]);
        assert_eq!(f.current().ticks, 500);
        f.click(track.left_center()+Vec2::new(1.,0.));
        assert_eq!(f.current().ticks, MIN);
        assert_eq!(Setting::read(&f.doc, Some(4)).ticks, MAX);
    }
}
