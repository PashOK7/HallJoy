//! Two endpoints on the standard Configuration track. Edits are drafts
//! until release. Animation never changes the profile or the mapped output.
use super::*;
use halljoy_mapping::{
    button_threshold_ui::{self as model, Setting, MAX, MIN},
    curve_graph::halljoy_curve_graph_ease,
    gamepad_profile::{CurveTarget, RapidTrigger},
    page_controls::{halljoy_page_slider_value_v1, slider_span},
    ui_scene,
};

pub(super) const RED: Color32 = Color32::from_rgb(255, 104, 104);
pub(super) const MORPH_MS: u32 = 250;
const ABOVE: &str = "This threshold is above the curve output: buttons cannot activate.";

#[derive(Clone, Copy)]
pub(super) struct Strip<'a> {
    pub profile: &'a str,
    pub key: Option<u16>,
    pub target: CurveTarget,
    pub stored: Setting,
    pub rapid: bool,
}

impl Strip<'_> {
    fn id(self, ui: &egui::Ui) -> egui::Id {
        ui.id().with(("keyboard-threshold", self.profile, self.key, self.target.history_id(), self.rapid))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Display {
    pub press: f32,
    pub release: f32,
    pub alpha: f32,
    pub red: f32,
}

impl Display {
    fn new(value: Setting, visible: bool) -> Self {
        Self {
            press: value.press as f32 / MAX as f32,
            release: value.release as f32 / MAX as f32,
            alpha: if visible { 1. } else { 0. },
            red: if visible && value.release < MAX { 1. } else { 0. },
        }
    }

    fn interpolate(self, to: Self, t: f32) -> Self {
        let mix = |x: f32, y: f32| x + (y - x) * t;
        Self {
            press: mix(self.press, to.press),
            release: mix(self.release, to.release),
            alpha: mix(self.alpha, to.alpha),
            red: mix(self.red, to.red),
        }
    }
}

#[derive(Clone, Copy)]
struct Drag {
    id: egui::Id,
    original: Setting,
    frame: u64,
    upper: bool,
    offset: f32,
    anchor: Option<f32>,
    track: Track,
    draft: Setting,
}

#[derive(Default)]
pub(super) struct Editor {
    drag: Option<Drag>,
    shown: Option<(egui::Id, Display)>,
    motion: Option<(Display, f64)>,
    graph: Option<(egui::Id, Display)>,
    graph_motion: Option<(Display, f64)>,
    trigger: RapidTrigger,
    warning: settings_ui::PresentedReveal,
}

fn legacy_hint() -> String {
    tr("K4 firmware update required for thresholds other than {0}.").replace("{0}", "10%")
}

fn caption(global: bool, upper: bool, ticks: i32) -> String {
    if upper && ticks == MAX {
        return tr("Drag left to set release").to_owned();
    }
    tr(if upper {
        "Release at %.1f%%"
    } else if global {
        "Global gamepad button threshold: %.1f%%"
    } else {
        "Gamepad button threshold: %.1f%%"
    }).replace("%.1f", &format!("{:.1}", ticks as f32 / 10.)).replace("%%", "%")
}

fn travel_caption(upper: bool, ticks: i32) -> String {
    let (label, distance) = if upper {
        (tr("RT release %.1f%%"), MAX - ticks)
    } else {
        (tr("RT press %.1f%%"), ticks)
    };
    label.replace("%.1f", &format!("{:.1}", distance as f32 / 10.)).replace("%%", "%")
}

struct Layout {
    labels: [Rect; 2],
    track: Rect,
    hint: ui_scene::Rect,
    height: f32,
}

fn layout(ui: &egui::Ui, page: &SettingsPage, hint: Option<&str>) -> Layout {
    let px = |n| ui_scene::scale(page.dpi, n);
    let base = model::halljoy_config_threshold_layout(page.dpi, 0, 0);
    let width = base.slider.width().min(page.width.max(1));
    let mut plan = base.local(width);
    let left = [caption(false, false, MAX), caption(true, false, MAX), travel_caption(false, MAX)];
    // Reserve both states up front so enabling release never moves the
    // track out from under the pointer. Allow long translations to wrap.
    let right = [caption(false, true, MAX), caption(false, true, MAX - 1), travel_caption(true, MIN)];
    let widest = |labels: &[String]| labels.iter().map(|s| page.measure(ui, s)).max().unwrap_or(0);
    let cap = widest(&right).max(px(100)) + px(16);
    let stack = width < cap + px(16) + widest(&left) + px(12);
    let first = if stack { width } else { width - cap - px(16) };
    let second = if stack { width } else { cap };
    let height = |labels: &[String], w: i32| labels.iter()
        .map(|s| page.wrapped(ui, s, w - px(12))).max().unwrap_or(0).max(px(24));
    let lh = height(&left, first);
    let rh = height(&right, second);
    let total = if stack { lh + rh } else { lh.max(rh) };
    let hh = hint.map_or(0, |s| page.wrapped(ui, s, width));
    model::halljoy_config_threshold_fit_v1(&mut plan, width, total, hh);
    let bottom = if hint.is_some() { plan.hint.bottom } else { plan.slider.bottom };
    Layout {
        labels: [
            page.at(ui_scene::Rect::new(0, 0, first, lh)),
            page.at(ui_scene::Rect::new(width - second, total - rh, width, total)),
        ],
        track: page.at(plan.slider),
        hint: plan.hint,
        height: (bottom + px(6)) as f32 / page.pixels,
    }
}

// Both pointer resolution and painting use the standard physical-pixel
// slider span. Stagger the knobs only when the two hit targets overlap.
#[derive(Clone, Copy)]
struct Track {
    rect: Rect,
    bounds: ui_scene::Rect,
    scale: f32,
    radius: f32,
    start: Pos2,
    end: Pos2,
}

impl Track {
    fn new(rect: Rect, scale: f32) -> Self {
        let bounds = ui_scene::Rect::new(0, 0, (rect.width()*scale).round() as i32,
            (rect.height()*scale).round() as i32);
        let (left, span) = slider_span(bounds);
        let at = |x: i32| pos(rect.left() + x as f32 / scale, rect.center().y);
        Self { rect, bounds, scale, radius: (bounds.height() as f32 * 0.22).clamp(7., 12.) / scale,
            start: at(left), end: at(left + span) }
    }

    fn knobs(&self, value: Display) -> [Pos2; 2] {
        let at = |v: f32| self.start.lerp(self.end, ((v * 1000. - 1.) / 999.).clamp(0., 1.));
        let (mut lo, mut hi) = (at(value.press), at(value.release));
        let overlap = (1. - (hi.x - lo.x) / (self.radius * 2.)).clamp(0., 1.);
        let shift = overlap * (self.rect.height() * 0.5 - self.radius).max(0.);
        lo.y += shift;
        hi.y -= shift;
        [lo, hi]
    }

    fn pick(&self, at: Pos2, shown: Display) -> (bool, f32) {
        let [lo, hi] = self.knobs(shown);
        // At the right stop a cancelled drag can leave both handles
        // exactly equidistant for the first frame of a key transition.
        // On the centre line prefer release. Below it press stays reachable.
        let upper = if hi.x == lo.x {
            at.y <= self.rect.center().y
        } else {
            hi.distance_sq(at) < lo.distance_sq(at)
        };
        let knob = if upper { hi } else { lo };
        let offset = if knob.distance(at) <= self.radius { at.x - knob.x } else { 0. };
        (upper, offset)
    }

    fn update(&self, drag: &mut Drag, at: Pos2) {
        if drag.anchor == Some(at.x) { drag.draft = drag.original; return; }
        let x = ((at.x - drag.offset - self.rect.left()) * self.scale).round() as i32;
        let ticks = halljoy_page_slider_value_v1(&self.bounds, MIN, MAX, x);
        if drag.upper {
            drag.draft.release = ticks.max(drag.original.min_release());
        } else {
            drag.draft.press = ticks.min(drag.original.max_press());
        }
    }

    fn paint(&self, ui: &egui::Ui, response: &egui::Response, shown: Display, held: Option<bool>) {
        if !ui.is_rect_visible(self.rect) { return; }
        let p = ui.painter();
        let px = 1. / self.scale;
        let h = (self.bounds.height() / 5).clamp(6, 10) as f32 * px;
        let body = Rect::from_min_max(self.start - Vec2::new(0., h/2.), self.end + Vec2::new(0., h/2.));
        p.rect(body, h/2., Color32::from_gray(55), Stroke::new(px, Color32::from_gray(70)), egui::StrokeKind::Middle);
        let [lo, hi] = self.knobs(shown);
        for (start, end, ink) in [(self.start.x, lo.x, ACCENT), (hi.x, self.end.x, RED)] {
            if end > start {
                p.rect_filled(Rect::from_min_max(pos(start, body.top()), pos(end, body.bottom())), h/2., ink);
            }
        }
        let hot = held.or_else(|| response.hover_pos().map(|at| self.pick(at, shown).0));
        for upper in [hot != Some(true), hot == Some(true)] {
            let at = if upper { hi } else { lo };
            let ink = if upper { RED } else { ACCENT };
            fields::slider_handle(ui, response.id.with(upper), at, self.radius, ink, hot == Some(upper));
        }
    }
}

impl Editor {
    pub(super) fn cancel(&mut self) { self.drag = None; }

    fn transition(&mut self, id: egui::Id, goal: Display, now: f64) -> Display {
        Self::animate(&mut self.shown, &mut self.motion, id, goal, now)
    }

    fn animate(
        shown: &mut Option<(egui::Id, Display)>, motion: &mut Option<(Display, f64)>,
        id: egui::Id, goal: Display, now: f64,
    ) -> Display {
        if let Some((previous, from)) = *shown && previous != id {
            *motion = (from != goal).then_some((from, now));
        }
        let mut next = goal;
        if let Some((from, start)) = *motion {
            let elapsed = ((now - start).max(0.) * 1000.) as u32;
            let t = halljoy_curve_graph_ease(elapsed, MORPH_MS);
            if t < 1. { next = from.interpolate(goal, t); } else { *motion = None; }
        }
        *shown = Some((id, next));
        next
    }

    // The handles show distances in RT mode. The graph shows the next
    // switching point, using a local sample history independent of the mapper.
    pub(super) fn markers(
        &mut self, ui: &egui::Ui, strip: Strip<'_>, visible: bool, sample: Option<f32>,
    ) -> Option<Display> {
        let _ = self.preview(ui, strip, visible);
        let id = strip.id(ui);
        let now = ui.input(|i| i.time);
        let mut goal = Display::new(self.drag.map_or(strip.stored, |d| d.draft), visible);
        let changed = self.graph.is_none_or(|(old, _)| old != id);
        if changed || !visible { self.trigger = RapidTrigger::default(); }
        if strip.rapid && visible {
            let lift = 1. - goal.release;
            self.trigger.sample(sample.unwrap_or(0.), goal.press, lift);
            let (down, edge) = self.trigger.next_edge(goal.press, lift);
            goal.press = edge;
            goal.release = edge;
            goal.alpha = if down { 0. } else { 1. };
            goal.red = 1. - goal.alpha;
        }
        if self.drag.is_some() { self.graph_motion = None; }
        let goal = Self::animate(&mut self.graph, &mut self.graph_motion, id, goal, now);
        if self.graph_motion.is_some() { ui.ctx().request_repaint(); }
        (goal.alpha > 0. || goal.red > 0.).then_some(goal)
    }

    pub(super) fn preview(&mut self, ui: &egui::Ui, strip: Strip<'_>, visible: bool) -> Option<Display> {
        let id = strip.id(ui);
        if let Some(drag) = &mut self.drag {
            if visible && drag.id == id && drag.original == strip.stored
                && ui.ctx().cumulative_frame_nr() <= drag.frame + 1
                && ui.is_enabled() && ui.input(|i| i.focused && !i.key_pressed(egui::Key::Escape)) {
                // The graph is drawn before the strip. Resolve captured
                // pointer motion here so neither line trails its handle.
                if let Some(at) = ui.input(|i| i.pointer.interact_pos()) {
                    let track = drag.track;
                    track.update(drag, at);
                }
                let shown = Display::new(drag.draft, true);
                self.shown = Some((id, shown));
                return Some(shown);
            }
            self.cancel();
        }
        let shown = self.transition(id, Display::new(strip.stored, visible), ui.input(|i| i.time));
        if self.motion.is_some() { ui.ctx().request_repaint(); }
        (shown.alpha > 0.).then_some(shown)
    }

    pub(super) fn show(
        &mut self, ui: &mut egui::Ui, typing: &mut Vec<egui::Id>,
        doc: &mut ProfileDocument, strip: Strip<'_>,
        curve: &halljoy_mapping::curve_graph::Definition, legacy: bool,
    ) -> bool {
        let id = strip.id(ui);
        let stored = strip.stored;
        let page = SettingsPage::new(ui);
        let shown = self.shown.filter(|s| s.0 == id).map_or(Display::new(stored, true), |s| s.1);
        let maximum = curve.points.iter().map(|p| p.y).fold(0., f32::max);
        let note;
        let hint = if shown.press > maximum {
            Some(tr(ABOVE))
        } else if legacy && stored.press != 100 {
            note = legacy_hint();
            Some(note.as_str())
        } else { None };
        let plan = layout(ui, &page, hint);
        let track = Track::new(plan.track, page.pixels);
        let response = ui.interact(plan.track, ui.id().with("threshold-track"), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        let pointer = egui::PointerButton::Primary;
        if self.drag.is_some_and(|d| d.id != id || d.original != stored) { self.cancel(); }
        let mut assign = None;
        let mut display = shown;
        if ui.is_enabled() && ui.input(|i| i.focused && !i.key_pressed(egui::Key::Escape)) {
            let frame = ui.ctx().cumulative_frame_nr();
            let clicked = response.clicked_by(pointer);
            if (response.is_pointer_button_down_on() || clicked) && ui.input(|i| i.pointer.button_pressed(pointer))
                && let Some(at) = ui.input(|i| i.pointer.press_origin().or(i.pointer.interact_pos()))
            {
                let (upper, offset) = track.pick(at, shown);
                self.motion = None;
                let knob = track.knobs(shown)[usize::from(upper)];
                let anchor = (knob.distance(at) <= track.radius).then_some(at.x);
                self.drag = Some(Drag { id, original: stored, frame, upper, offset, anchor, track, draft: stored });
            }
            if let Some(drag) = &mut self.drag {
                if let Some(at) = ui.input(|i| i.pointer.interact_pos()) {
                    track.update(drag, at);
                }
                drag.track = track;
                drag.frame = frame;
                display = Display::new(drag.draft, true);
                if clicked || response.drag_stopped_by(pointer) {
                    assign = Some(drag.draft);
                    self.cancel();
                } else if !ui.input(|i| i.pointer.button_down(pointer)) {
                    display = Display::new(stored, true);
                    self.cancel();
                }
            }
        } else { self.cancel(); }
        track.paint(ui, &response, display, self.drag.map(|d| d.upper));
        let global = strip.key.is_some() && strip.target == CurveTarget::Global;
        for (upper, rect, ticks, value, range, ink) in [
            (false, plan.labels[0], display.press, stored.press, MIN..=stored.max_press(), ACCENT),
            (true, plan.labels[1], display.release, stored.release, stored.min_release()..=MAX, RED),
        ] {
            let ticks = (ticks * 1000.).round() as i32;
            let label = if strip.rapid { travel_caption(upper, ticks) } else { caption(global, upper, ticks) };
            let mirrored = strip.rapid && upper;
            let (value, range) = if mirrored {
                (MAX - value, 0..=MAX - stored.min_release())
            } else { (value, range) };
            let dot = rect.left_center() + Vec2::new(3., 0.);
            if strip.rapid {
                // Vector arrows stay legible with any installed or embedded font.
                let dy = if upper { -4. } else { 4. };
                let tip = dot + Vec2::new(0., dy);
                let stroke = Stroke::new(1.5, ink);
                ui.painter().line_segment([dot - Vec2::new(0., dy), tip], stroke);
                for dx in [-3., 3.] {
                    ui.painter().line_segment([tip, dot + Vec2::new(dx, 0.)], stroke);
                }
            } else {
                ui.painter().circle_filled(dot, 2.5, ink);
            }
            let text = Rect::from_min_max(rect.min + Vec2::new(11., 0.), rect.max);
            if let Some(n) = fields::caption_number(ui, typing, text, id.with(("exact", upper)),
                &label, value, range, 1) {
                let mut next = stored;
                if upper { next.release = if mirrored { MAX - n } else { n }; } else { next.press = n; }
                assign = Some(next);
                self.motion = None;
                self.cancel();
            }
        }
        if let Some(hint) = hint {
            widgets::ink_label(&mut page.child(ui, "button-threshold-hint", plan.hint),
                hint, widgets::MUTED);
        }
        ui.add_space(plan.height);
        let mut rapid = strip.rapid;
        let toggle = ui.halljoy_check(&mut rapid, "Rapid Trigger");
        let zero = rapid && display.release >= 1.;
        let open = section_progress(ui, &mut self.warning, zero);
        show_section(ui, "rapid-zero-lift", open, zero, |ui| {
            ui.set_opacity(ui.opacity() * open);
            widgets::ink_label(ui, tr("At 0%, even a slight vibration can release the button."),
                Color32::from_rgb(255, 190, 96));
        });
        if toggle.changed() {
            self.cancel();
            doc.set_rapid_trigger(strip.target, rapid);
            ui.ctx().request_repaint();
            return true;
        }
        if display != shown { ui.ctx().request_repaint(); }
        if let Some(next) = assign.filter(|&next| next != stored) {
            next.assign(doc, strip.target);
            ui.ctx().request_repaint();
            return true;
        }
        false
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
            Setting { press: 300, release: MAX }.assign(&mut doc, CurveTarget::Global);
            doc.set_keyboard_override(7, true).unwrap();
            Setting { press: 500, release: MAX }.assign(&mut doc, CurveTarget::Key(7));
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
            let _ = self.ctx.clone().run(RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700., 300.))),
                events, ..Default::default()
            }, |ctx| egui::CentralPanel::default().show(ctx, |ui| {
                let page = SettingsPage::new(ui);
                let plan = layout(ui, &page, None);
                boxes = [plan.labels[0], plan.track, plan.labels[1]];
                let strip = Strip { profile: "Default", key: self.key, target: self.target(), stored: self.current(), rapid: self.doc.rapid_trigger(self.target()) };
                let curve = self.doc.keyboard_curve(None).unwrap();
                self.editor.markers(ui, strip, true, Some(0.));
                self.editor.show(ui, &mut vec![], &mut self.doc, strip, &curve, false);
            }).inner);
            boxes
        }
        fn click(&mut self, at: Pos2) {
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![button(at, true)]);
            self.frame(vec![button(at, false)]);
        }

        fn target(&self) -> CurveTarget {
            self.key.filter(|&k| self.doc.keyboard_override(k)).map_or(CurveTarget::Global, CurveTarget::Key)
        }
        fn current(&self) -> Setting { Setting::read(&self.doc, self.target()) }
    }

    #[test]
    fn full_travel_invites_dragging_instead_of_claiming_release() {
        for global in [true, false] {
            assert_eq!(caption(global, true, MAX), tr("Drag left to set release"));
            assert!(caption(global, true, MAX - 1).contains("99.9%"));
            assert!(caption(global, false, MAX).contains("100.0%"));
        }
    }

    #[test]
    fn rapid_graph_shows_the_next_edge_without_moving_the_handles() {
        let ctx = egui::Context::default();
        let mut editor = Editor::default();
        let strip = Strip {
            profile: "Default", key: Some(4), target: CurveTarget::Key(4),
            stored: Setting { press: 100, release: 900 }, rapid: true,
        };
        for (sample, pressed, next) in [(0., false, 0.1), (0.8, true, 0.7),
            (0.76, true, 0.7), (0.65, false, 0.75), (0.2, false, 0.3)] {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let marker = editor.markers(ui, strip, true, Some(sample)).unwrap();
                    assert_eq!(marker.red > 0., pressed);
                    assert_eq!(marker.alpha > 0., !pressed);
                    let edge = if pressed { marker.release } else { marker.press };
                    assert!((edge - next).abs() < 0.00001);
                    assert_eq!(editor.shown.unwrap().1, Display::new(strip.stored, true));
                });
            });
        }
    }

    #[test]
    fn rapid_lift_edits_distance_from_the_right_without_changing_dks_units() {
        let mut f = Fixture::default();
        f.doc.set_rapid_trigger(CurveTarget::Global, true);
        let [_, _, upper] = f.frame(vec![]);
        assert!(travel_caption(true, MAX).contains("0.0%"));
        let at = upper.left_center() + Vec2::new(16., 0.);
        f.click(at);
        f.frame(vec![Event::Text("10".into())]);
        f.frame(vec![key(Key::Enter)]);
        assert_eq!(f.current(), Setting { press: 300, release: 900 });
        assert!(travel_caption(true, 900).contains("10.0%"));
        f.click(at);
        f.frame(vec![Event::Text("0".into())]);
        f.frame(vec![key(Key::Enter)]);
        assert_eq!(f.current().release, MAX);
        f.doc.set_rapid_trigger(CurveTarget::Global, false);
        assert_eq!(caption(false, true, f.current().release), tr("Drag left to set release"));
    }

    #[test]
    fn exact_endpoints_edit_global_until_override_and_escape_cancels() {
        let mut f = Fixture::default();
        let [title, _, upper] = f.frame(vec![]);
        let at = title.left_center() + Vec2::new(16., 0.);
        f.click(at);
        f.frame(vec![Event::Text("43,2".into())]);
        f.frame(vec![key(Key::Enter)]);
        assert_eq!(f.current().press, 432);
        assert!(!f.doc.keyboard_override(4));
        f.click(upper.left_center() + Vec2::new(16., 0.));
        f.frame(vec![Event::Text("75.5".into())]);
        f.frame(vec![key(Key::Enter)]);
        assert_eq!(Setting::read(&f.doc, CurveTarget::Global), Setting { press: 432, release: 755 });
        f.doc.set_keyboard_override(4, true).unwrap();
        f.click(at);
        f.frame(vec![Event::Text("20".into())]);
        f.frame(vec![key(Key::Escape)]);
        assert_eq!(f.current().press, 432);
        f.click(at);
        f.frame(vec![Event::Text("20".into())]);
        f.frame(vec![key(Key::Enter)]);
        assert_eq!(f.current(), Setting { press: 200, release: 755 });
        assert_eq!(Setting::read(&f.doc, CurveTarget::Global).press, 432);
    }

    #[test]
    fn drag_is_scoped_cancellable_and_clamped_on_both_sides() {
        let mut f = Fixture::default();
        let [_, track, _] = f.frame(vec![]);
        let left = track.left_center() - Vec2::new(35., 0.);
        let right = track.right_center() + Vec2::new(35., 0.);
        let red = track.right_center() - Vec2::new(8., 0.);
        let blue = track.center();
        f.frame(vec![Event::PointerMoved(red), button(red,true)]);
        f.frame(vec![Event::PointerMoved(left)]);
        assert_eq!(f.editor.drag.unwrap().draft.release, 301);
        assert_eq!(f.current().release, MAX);
        f.frame(vec![key(Key::Escape)]);
        f.frame(vec![button(left,false)]);
        assert_eq!(f.current().release, MAX);
        f.frame(vec![Event::PointerMoved(blue), button(blue,true)]);
        f.frame(vec![Event::PointerMoved(right)]);
        assert_eq!(f.editor.drag.unwrap().draft.press, MAX);
        f.key = Some(7);
        f.frame(vec![button(right,false)]);
        assert_eq!(f.current().press, 500);
        f.key = None;
        f.frame(vec![Event::PointerMoved(red), button(red,true)]);
        f.frame(vec![Event::PointerMoved(left)]);
        f.frame(vec![button(left,false)]);
        assert_eq!(f.current(), Setting { press: 300, release: 301 });
        let (lo, hi) = (track.left_center(), track.right_center());
        f.click(hi - Vec2::new(1.,0.));
        f.click(lo + Vec2::new(1.,0.));
        assert_eq!(f.current(), Setting { press: MIN, release: MAX });
    }

    #[test]
    fn lines_follow_curve_easing_and_reverse_from_the_visible_frame() {
        let mut e = Editor::default();
        let a = Display::new(Setting { press: 100, release: MAX }, true);
        let b = Display::new(Setting { press: 500, release: 800 }, true);
        let id = egui::Id::new("global");
        assert_eq!(e.transition(id, a, 0.), a);
        assert_eq!(e.transition(id.with(4), b, 1.), a);
        let mid = e.transition(id.with(4), b, 1.125);
        assert_eq!(mid, a.interpolate(b, 0.5));
        assert_eq!(e.transition(id, a, 1.125), mid);
        assert_eq!(e.transition(id, a, 1.375), a);
        assert_eq!(a.red, 0.);
        assert!(e.motion.is_none());
    }

    #[test]
    fn release_at_full_travel_hides_the_line_and_restores_the_original_range() {
        let mut f = Fixture::default();
        let [_, track, _] = f.frame(vec![]);
        let red = track.right_center() - Vec2::new(8., 0.);
        let at = red - Vec2::new(118., 0.);
        f.frame(vec![Event::PointerMoved(red), button(red,true)]);
        f.frame(vec![Event::PointerMoved(at)]);
        let draft = f.editor.drag.unwrap().draft;
        assert_eq!(f.editor.shown.unwrap().1, Display::new(draft, true));
        assert!(draft.release < MAX && draft.press == 300);
        f.frame(vec![button(at,false)]);
        assert_eq!(f.current(), draft);
        f.frame(vec![Event::PointerMoved(at), button(at,true)]);
        f.frame(vec![Event::PointerMoved(red)]);
        f.frame(vec![button(red,false)]);
        assert_eq!(f.current().release, MAX);
        assert_eq!(f.editor.shown.unwrap().1.red, 0.);
    }

    #[test]
    fn overlapping_handles_remain_individually_reachable() {
        for scale in [1., 1.25, 1.5, 2.] {
            let track = Track::new(Rect::from_min_size(Pos2::ZERO, Vec2::new(260.,24.)), scale);
            let d = Display::new(Setting { press: MAX, release: MAX }, true);
            let [lo, hi] = track.knobs(d);
            assert!(track.pick(track.end, d).0);
            assert!(!track.pick(lo, d).0);
            assert!(track.pick(hi, d).0);
        }
    }
}
