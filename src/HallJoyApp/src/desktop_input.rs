//! Make keyboard focus and the order of mouse gestures independent of
//! redraw rate. A slow frame can receive several button edges at once.
use super::*;
use egui::{Event, Key, Modifiers, PointerButton};
use halljoy_mapping::mouse_preview::{FIRST_HID, WHEEL_UP, WHEEL_DOWN};

pub(super) fn gameplay(ctx: &egui::Context) {
    // egui resolves Tab and arrow navigation at begin_pass, before draw().
    // Removing only the events would still let a game key move focus.
    ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    ctx.input_mut(|input| {
        input.events.retain(|event| {
            !matches!(event, Event::Key { key, .. } if *key != Key::Escape)
                && !matches!(event, Event::Text(_) | Event::Ime(_) | Event::Paste(_) | Event::Copy | Event::Cut)
        })
    });
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Finish {
    Release(Pos2, Modifiers),
    Bind(u16),
}

fn first(events: &[Event], palette: bool) -> Option<Finish> {
    use PointerButton::*;
    for event in events {
        match *event {
            Event::PointerButton { pos, button: Primary, pressed: false, modifiers } =>
                return Some(Finish::Release(pos, modifiers)),
            Event::PointerButton { button, .. } if palette && button != Primary => {
                let offset = match button {
                    Secondary => 1,
                    Middle => 2,
                    Extra1 => 3,
                    Extra2 => 4,
                    Primary => unreachable!(),
                };
                return Some(Finish::Bind(FIRST_HID + offset));
            }
            Event::MouseWheel { delta, .. } if palette && delta.y.is_finite() && delta.y != 0. =>
                return Some(Finish::Bind(if delta.y > 0. { WHEEL_UP } else { WHEEL_DOWN })),
            _ => {}
        }
    }
    None
}

fn consume_wheel(input: &mut egui::InputState) {
    input.raw_scroll_delta = Vec2::ZERO;
    input.smooth_scroll_delta = Vec2::ZERO;
    input.events.retain(|event| !matches!(event, Event::MouseWheel { .. }));
}

pub(super) fn finish(ui: &egui::Ui, drag: Drag) -> Option<Finish> {
    ui.input_mut(|input| {
        let result = first(&input.events, drag.source == 0);
        if matches!(result, Some(Finish::Bind(_))) {
            consume_wheel(input);
        }
        result
    })
}

impl App {
    // The preview precedes both palettes. If a button or wheel event
    // followed the initial press in this same batch, handle it here.
    pub(super) fn start_palette(&mut self, ui: &egui::Ui, drag: Drag) {
        let direct = ui.input_mut(|input| {
            let press = input.events.iter().position(|event| matches!(event,
                Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. }
                    if drag.origin.contains(*pos)
            ))?;
            if let Some(Finish::Bind(hid)) = first(&input.events[press + 1..], true) {
                consume_wheel(input);
                return Some(hid);
            }
            None
        });
        if let Some(hid) = direct {
            let result = self.finish_drag(drag, hid, Modifiers::NONE, None, ui.input(|i| (i.time * 1000.) as u64 as u32));
            self.result(result);
        } else {
            self.drag = Some(drag);
        }
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn button(at: Pos2, button: PointerButton, pressed: bool) -> Event {
        Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::SHIFT }
    }
    fn wheel(y: f32) -> Event {
        Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0., y), modifiers: Modifiers::NONE }
    }
    #[test]
    fn release_position_and_first_side_button_follow_event_order() {
        let at = pos(51., 53.);
        let release = button(at, PointerButton::Primary, false);
        for (i, b) in [PointerButton::Secondary, PointerButton::Middle, PointerButton::Extra1, PointerButton::Extra2].into_iter().enumerate() {
            for down in [true, false] {
                let other = button(at, b, down);
                assert_eq!(first(&[other.clone(), wheel(1.), release.clone()], true),
                    Some(Finish::Bind(FIRST_HID + 1 + i as u16)));
                assert_eq!(first(&[wheel(-1.), wheel(1.), other.clone(), release.clone()], true),
                    Some(Finish::Bind(WHEEL_DOWN)));
                assert_eq!(first(&[wheel(0.), wheel(3.), other.clone()], true), Some(Finish::Bind(WHEEL_UP)));
                for from_palette in [true, false] {
                    assert_eq!(first(&[release.clone(), Event::PointerMoved(pos(300., 200.)), other.clone()], from_palette),
                        Some(Finish::Release(at, Modifiers::SHIFT)));
                }
                assert_eq!(first(&[other, wheel(-1.)], false), None);
            }
        }
    }

    #[test]
    fn game_navigation_cannot_focus_text_or_activate_a_control() {
        let ctx = egui::Context::default();
        for key in [Key::Tab, Key::ArrowDown, Key::Space, Key::Enter] {
            let input = egui::RawInput { events: vec![Event::Key {
                key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE
            }, Event::Text("x".into()), Event::Paste("y".into())], ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                gameplay(ctx);
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut text = String::new();
                    let entry = ui.text_edit_singleline(&mut text);
                    assert!(!entry.has_focus());
                    assert!(text.is_empty());
                    assert!(!ui.button("Action").clicked());
                });
            });
        }
    }
}
