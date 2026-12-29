//! Replay real pointer and keyboard events against an isolated profile.
//! No native window, device probing, global shortcuts or output drivers.
use super::*;
use egui::{Event, Modifiers, PointerButton, RawInput};

struct Window {
    app: App,
    ctx: egui::Context,
    size: Vec2,
    _temp: isolated::Directory,
}

impl Window {
    fn new() -> Self {
        let temp = isolated::Directory::new().unwrap();
        let app = temp.window().unwrap();
        let ctx = egui::Context::default();
        Self { app, ctx, size: Vec2::new(900., 870.), _temp: temp }
    }

    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        self.ctx.run(input, |ctx| self.app.draw(ctx))
    }

    fn settle(&mut self) {
        self.frame(vec![]);
        self.frame(vec![]);
    }

    fn key(&self, hid: u16) -> Pos2 {
        let keys = &self.app.catalog.items[self.app.layout].keys;
        let index = keys.iter().position(|k| k.hid == hid).unwrap();
        let r = self.app.key_regions[index].bounds;
        pos((r.left + r.right) as f32 * 0.5, (r.top + r.bottom) as f32 * 0.5)
            / self.ctx.pixels_per_point()
    }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    }
}

#[test]
fn bound_badge_moves_even_when_motion_and_release_share_a_frame() {
    let mut w = Window::new();
    let mut doc = w.app.document.clone();
    doc.drop_binding(0, 13, 0, 41, false, false).unwrap();
    w.app.save(doc).unwrap();
    w.settle();
    let from = w.key(41);
    let to = w.key(4);
    w.frame(vec![Event::PointerMoved(from), button(from, true)]);
    w.frame(vec![Event::PointerMoved(to), button(to, false)]);
    let pads = w.app.store.read("Default").unwrap().configurations().unwrap();
    assert!(ProfileDocument::actions(&pads[0], 4).eq([13]));
    assert!(ProfileDocument::actions(&pads[0], 41).next().is_none());
    assert!(w.app.drag.is_none());
}

#[test]
fn iso_enter_accepts_a_press_without_a_prior_hover_frame() {
    let mut w = Window::new();
    w.app.tab = Tab::Configuration;
    w.app.layout = w.app.catalog.items.iter().position(|layout| {
        layout.keys.iter().any(|k| k.hid == 40 && k.notch[0] > 0)
    }).unwrap();
    w.app.refresh_assignments();
    w.settle();
    let enter = w.key(40);
    w.frame(vec![Event::PointerMoved(enter), button(enter, true)]);
    w.frame(vec![button(enter, false)]);
    assert_eq!(w.app.key, Some(40));
    let index = w.app.catalog.items[w.app.layout].keys.iter().position(|k| k.hid == 40).unwrap();
    let r = w.app.key_regions[index];
    let x = r.bounds.left as f32 + 0.5 * r.notch_x as f32;
    let y = (r.bounds.top + r.notch_y) as f32;
    for (point, on_enter) in [
        (pos(x, y + 5.), false),
        (pos(x, y - 5.), true),
        (pos(r.bounds.right as f32 - 6., y + 6.), true),
    ] {
        w.app.key = None;
        w.frame(vec![Event::PointerMoved(point), button(point, true)]);
        w.frame(vec![button(point, false)]);
        assert_eq!(w.app.key == Some(40), on_enter);
    }
}

#[test]
fn gear_cursor_only_covers_the_override_in_configuration() {
    let mut w = Window::new();
    w.app.tab = Tab::Configuration;
    let mut doc = w.app.document.clone();
    doc.set_keyboard_override(4, true).unwrap();
    w.app.save(doc).unwrap();
    w.settle();
    let index = w.app.catalog.items[w.app.layout].keys.iter().position(|k| k.hid == 4).unwrap();
    let r = w.app.key_regions[index].bounds;
    let gear = pos(r.right as f32 - 8., r.top as f32 + 8.);
    let cursor = |w: &mut Window, p| w.frame(vec![Event::PointerMoved(p)]).platform_output.cursor_icon;
    assert_eq!(cursor(&mut w, gear), CursorIcon::PointingHand);
    let center = w.key(4);
    assert_ne!(cursor(&mut w, center), CursorIcon::PointingHand);
    w.app.tab = Tab::Remap;
    assert_ne!(cursor(&mut w, gear), CursorIcon::PointingHand);
}

#[test]
fn inversion_remains_visible_when_one_opposite_binding_is_removed() {
    let mut w = Window::new();
    let mut doc = ProfileDocument::parse(
        b"[Main]\nVirtualGamepads=1\n[Input]\nInvert=1\n[Pad1_Axes]\nLX_Minus=4\nLX_Plus=7\n"
    ).unwrap();
    let mut depth = [0.; halljoy_mapping::KEY_COUNT];
    let lx = |doc: &ProfileDocument, d: Option<&halljoy_mapping::Depths>| {
        GamepadProfile::from_ini(&doc.serialize(), None).unwrap().frames(d)[0].axes[0]
    };
    assert_eq!(lx(&doc, Some(&depth)), 0);
    assert!(doc.unbind(0, 4).unwrap());
    assert_eq!(lx(&doc, Some(&depth)), i16::MAX);
    assert_eq!(lx(&doc, None), 0);
    w.app.save(doc.clone()).unwrap();
    w.app.live.depths = Some(depth);
    w.settle();
    let filled = |w: &mut Window, hid| {
        let center = w.key(hid);
        w.frame(vec![]).shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Rect(r) if r.fill == ACCENT && r.rect.contains(center)))
    };
    // Blue is the keyboard curve, including unbound keys. Green and the
    // raw graph input must not be synthesized by applying an inverse.
    assert!(filled(&mut w, 4) && filled(&mut w, 7));
    assert_eq!(w.app.live.digital_preview, [0; 4]);
    assert_eq!(w.app.live.depths.as_ref().unwrap()[7], 0.);
    depth[7] = 1.;
    assert_eq!(lx(&doc, Some(&depth)), 0);
    w.app.live.depths = Some(depth);
    assert!(filled(&mut w, 4) && !filled(&mut w, 7));
    w.app.live.depths = None;
    assert!(!filled(&mut w, 4) && !filled(&mut w, 7));

    // Recompile when the active profile changes, including inherited
    // versus per-key inversion. The layout geometry itself stays cached.
    doc.set_keyboard_override(7, true).unwrap();
    doc.set("KeyDeadzone", "7_Inv", 0);
    w.app.save(doc.clone()).unwrap();
    w.app.live.depths = Some([0.; halljoy_mapping::KEY_COUNT]);
    assert!(filled(&mut w, 4) && !filled(&mut w, 7));
    doc.set_keyboard_override(7, false).unwrap();
    w.app.save(doc.clone()).unwrap();
    assert!(filled(&mut w, 7));
    doc.set("Input", "Invert", 0);
    w.app.save(doc).unwrap();
    assert!(!filled(&mut w, 4) && !filled(&mut w, 7));
}

#[test]
fn key_preview_matches_mapped_axis_before_action_specific_curves() {
    let doc = ProfileDocument::parse(
        b"[Input]\nInvert=1\n[Pad1_Axes]\nLX_Plus=7\n[KeyDeadzone]\n7_Use=1\n7_Inv=0\n7_L=250\n7_H=820\n7_Mode=0\n"
    ).unwrap();
    let global = doc.keyboard_curve(None).unwrap();
    for hid in [0, u16::MAX] {
        assert_eq!(PreviewCurve::new(&doc, global, hid).unwrap().output(Some(0.)), 0.);
    }
    let curve = PreviewCurve::new(&doc, global, 7).unwrap();
    let mut pad = GamepadProfile::from_ini(&doc.serialize(), None).unwrap();
    let mut depth = [0.; halljoy_mapping::KEY_COUNT];
    for raw in [0., 0.04, 0.2, 0.37, 0.52, 0.8, 0.94, 1.] {
        depth[7] = raw;
        let output = curve.output(Some(raw));
        let axis = pad.frames(Some(&depth))[0].axes[0];
        assert!((output * 32767. - f32::from(axis)).abs() <= 2., "{raw}: {axis} vs {output}");
    }
}

#[test]
fn keyboard_switch_ignores_label_and_drag_out_but_accepts_keyboard_activation() {
    let ctx = egui::Context::default();
    let mut value = false;
    let mut frame = |events: Vec<Event>| {
        let mut row = Rect::NOTHING;
        let _ = ctx.run(RawInput { events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let r = ui.halljoy_toggle(&mut value, "Invert axis (press to release)");
                // A pointer click does not give a button keyboard focus by
                // default. Exercise keyboard activation with explicit focus.
                if r.changed() { r.request_focus(); }
                row = r.rect;
            });
        });
        (row, value)
    };
    let (row, _) = frame(vec![]);
    let track = row.left_center() + Vec2::new(20., 0.);
    let label = row.left_center() + Vec2::new(65., 0.);
    let click = |p| vec![Event::PointerMoved(p), button(p, true), button(p, false)];
    assert!(!frame(click(label)).1);
    frame(vec![Event::PointerMoved(track), button(track, true)]);
    assert!(!frame(vec![Event::PointerMoved(label), button(label, false)]).1);
    assert!(frame(click(track)).1);
    let enter = Event::Key { key: egui::Key::Enter, physical_key: None,
        pressed: true, repeat: false, modifiers: Modifiers::NONE };
    assert!(!frame(vec![enter]).1);
}

fn smooth_curve() -> (Window, Rect, Pos2) {
    use halljoy_mapping::curve_graph::Bounds;
    let mut w = Window::new();
    w.app.tab = Tab::Configuration;
    let mut doc = w.app.document.clone();
    let mut c = doc.keyboard_curve(None).unwrap();
    c.linear = 0;
    c.weights = [0.5; 2];
    doc.set_keyboard_curve(None, c);
    w.app.save(doc).unwrap();
    w.settle();
    let graph = w.frame(vec![]).shapes.into_iter().find_map(|s| match s.shape {
        egui::Shape::Rect(r) if (r.rect.height() - 145.6).abs() < 0.1 && r.rect.width() > 200. => Some(r.rect),
        _ => None,
    }).expect("keyboard curve");
    let handle = c.handles(Bounds::new(graph.left(), graph.top(), graph.width(), graph.height()))[1];
    (w, graph, pos(handle.x, handle.y))
}

fn detents(n: f32) -> Event {
    Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: Vec2::new(0., n),
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn scrolling_the_page_over_a_curve_does_not_change_the_profile() {
    let (mut w, _, h) = smooth_curve();
    w.frame(vec![Event::PointerMoved(h)]);
    w.frame(vec![detents(-1.)]);
    let c = w.app.store.read("Default").unwrap().keyboard_curve(None).unwrap();
    assert_eq!(c.weights, [0.5; 2]);
    assert!(w.app.keyboard_history.peek(0, false).is_none());
}

#[test]
fn stationary_held_control_receives_each_wheel_notch_without_jumping() {
    let (mut w, _, h) = smooth_curve();
    let before = w.app.document.keyboard_curve(None).unwrap();
    let edge = h + Vec2::new(0., 9.5);
    w.frame(vec![Event::PointerMoved(edge), button(edge, true)]);
    w.frame(vec![detents(2.), detents(1.)]);
    w.frame(vec![button(edge, false)]);
    let c = w.app.store.read("Default").unwrap().keyboard_curve(None).unwrap();
    assert!((c.weights[0] - 0.65).abs() < 0.001, "weight {}", c.weights[0]);
    assert_eq!(c.points, before.points);
    assert_eq!(w.app.keyboard_history.peek(0, false).unwrap().weights, [0.5; 2]);
}

#[test]
fn curve_commits_a_fast_motion_even_when_release_arrives_in_the_same_frame() {
    let (mut w, graph, h) = smooth_curve();
    let to = pos(h.x, graph.top() + 0.17 * graph.height());
    w.frame(vec![Event::PointerMoved(h), button(h, true)]);
    w.frame(vec![Event::PointerMoved(to), button(to, false)]);
    let c = w.app.store.read("Default").unwrap().keyboard_curve(None).unwrap();
    assert!((c.points[1].y - 0.83).abs() < 0.001, "control y {}", c.points[1].y);
}

fn multiple_actions() -> Window {
    use halljoy_mapping::configuration_bindings::Action;
    let mut w = Window::new();
    let mut doc = w.app.document.clone();
    let actions = [Action { pad: 0, action: 1 }, Action { pad: 0, action: 8 }];
    for hid in [4, 5] {
        doc.set_keyboard_override(hid, true).unwrap();
        for action in actions {
            doc.drop_binding(0, action.action as usize, 0, hid, false, true).unwrap();
        }
        doc.set_separate_binding_curves(hid, true, &actions).unwrap();
        let target = halljoy_mapping::gamepad_profile::CurveTarget::Binding(hid, actions[1]);
        let mut curve = doc.curve_for(target).unwrap();
        curve.points[0].x = 0.17;
        doc.set_curve_for(target, curve);
    }
    w.app.save(doc).unwrap();
    w.app.tab = Tab::Configuration;
    w.app.key = Some(4);
    w.app.curve_action = Some(actions[1]);
    w.settle();
    assert_eq!(w.app.curve_action, Some(actions[1]));
    w
}

#[test]
fn overridden_key_selects_on_press_and_starts_with_its_own_first_action() {
    let mut w = multiple_actions();
    let second = w.key(5);
    w.frame(vec![Event::PointerMoved(second), button(second, true)]);
    assert_eq!(w.app.key, Some(5));
    assert_eq!(w.app.curve_action.unwrap().action, 1);
    w.frame(vec![button(second, false)]);
    assert_eq!(w.app.curve_action.unwrap().action, 1);
}

#[test]
fn leaving_keyboard_clears_the_edit_target_and_action() {
    let mut w = multiple_actions();
    let tab = egui::Id::new(("halljoy-tab", Tab::Remap as u8));
    let p = w.ctx.read_response(tab).unwrap().rect.center();
    w.frame(vec![Event::PointerMoved(p), button(p, true)]);
    w.frame(vec![button(p, false)]);
    assert!(w.app.tab == Tab::Remap);
    assert_eq!(w.app.key, None);
    assert_eq!(w.app.curve_action, None);
}

#[test]
fn keyboard_marker_shows_rest_only_when_a_key_is_selected() {
    let (mut w, graph, _) = smooth_curve();
    let marker = |out: egui::FullOutput| out.shapes.into_iter().any(|s| match s.shape {
        egui::Shape::Circle(c) => (c.radius - 5.6).abs() < 0.01
            && graph.expand(55.).contains(c.center) && c.fill == ACCENT,
        _ => false,
    });
    assert!(!marker(w.frame(vec![])));
    w.app.key = Some(4);
    w.settle();
    assert!(marker(w.frame(vec![])));
    w.app.key = None;
    w.settle();
    assert!(!marker(w.frame(vec![])));
}

#[test]
fn yellow_banners_dispatch_open_and_save_as_independently() {
    use halljoy_mapping::support_advisory as notice;

    let mut w = Window::new();
    for (flags, connected, failure, yellow) in [
        (notice::Redragon, true, false, true),
        (0, false, true, true),
        (0, false, false, false),
        (notice::NuPhy, false, false, false),
        (notice::Mad68DualLimited, true, false, false),
    ] {
        let ctx = egui::Context::default();
        w.app.live.advisory = flags;
        w.app.live.depths = connected.then_some([0.; halljoy_mapping::KEY_COUNT]);
        w.app.live.link_warning = failure;
        w.app.live.notice = None;
        let frame = |events| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, w.size)),
                events,
                ..Default::default()
            };
            let mut action = LogAction::Poll;
            let mut id = egui::Id::NULL;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    id = ui.id();
                    action = App::support_banner(ui, &w.app.live, !failure, true).1;
                });
            });
            (action, id)
        };
        let (idle, id) = frame(vec![]);
        assert!(idle == LogAction::Poll);
        // Button IDs use the English key, so they do not depend on the language.
        let hit = |name: &str| ctx.read_response(id.with(name)).map(|r| r.rect);
        let open = hit("Open log").unwrap();
        let save = hit("Save log as...");
        assert_eq!(save.is_some(), yellow, "mask {flags}, failure {failure}");
        let click = |p| {
            assert!(frame(vec![Event::PointerMoved(p), button(p, true)]).0 == LogAction::Poll);
            frame(vec![button(p, false)]).0
        };
        assert!(click(open.center()) == LogAction::Open);
        if let Some(save) = save {
            assert!(!open.intersects(save));
            assert!(click(save.center()) == LogAction::SaveAs);
        }
    }
}
