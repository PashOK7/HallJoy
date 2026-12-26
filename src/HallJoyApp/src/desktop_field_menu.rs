//! Use the same TextEdit state for pointer commands, keyboard editing and IME.
//! Do not commit the field just because the user clicked inside its popup.
use super::*;
use egui::{Event, Key, text::{CCursor, CCursorRange}, text_edit::TextEditState};
use halljoy_mapping::overlay_palette::editor::Field;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Command { Undo, Redo, Cut, Copy, Paste, All }

fn key(key: Key) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
}

fn range(text: &str, state: &TextEditState) -> CCursorRange {
    let count = text.chars().count();
    let mut r = state.cursor.char_range().unwrap_or_else(|| CCursorRange::one(CCursor::new(count)));
    r.primary.index = r.primary.index.min(count);
    r.secondary.index = r.secondary.index.min(count);
    r
}

fn all(text: &str) -> CCursorRange {
    CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()))
}

fn do_command(ctx: &egui::Context, id: Id, text: &mut String, op: Command) -> bool {
    use egui::TextBuffer;
    let Some(mut state) = TextEditState::load(ctx, id) else { return false };
    let cursor = range(text, &state);
    let mut changed = false;
    let next = match op {
        Command::All => all(text),
        Command::Copy | Command::Cut => {
            if cursor.is_empty() { return false; }
            if !links::copy(ctx, cursor.slice_str(text)) {
                links::feedback(ctx, "Could not copy. Please try again.");
                return false;
            }
            if op == Command::Copy { return false; }
            let mut undoer = state.undoer();
            undoer.add_undo(&(cursor, text.clone()));
            state.set_undoer(undoer);
            changed = true;
            text.delete_char_range(cursor.as_sorted_char_range());
            CCursorRange::one(cursor.sorted_cursors()[0])
        }
        Command::Paste => {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            return false;
        }
        Command::Undo | Command::Redo => {
            let last = (cursor, text.clone());
            let mut undoer = state.undoer();
            let previous = if op == Command::Undo { undoer.undo(&last) } else { undoer.redo(&last) };
            let Some((cursor, value)) = previous.cloned() else { return false };
            state.set_undoer(undoer);
            changed = *text != value;
            *text = value;
            cursor
        }
    };
    state.cursor.set_char_range(Some(next));
    state.store(ctx, id);
    ctx.request_repaint();
    changed
}

pub(super) fn show(reply: &mut egui::Response, text: &mut String) {
    if !reply.enabled() || (!reply.secondary_clicked() && !reply.context_menu_opened()) { return; }
    let ctx = reply.ctx.clone();
    let id = reply.id;
    let mut clicked = None;
    let open = reply.context_menu(|ui| {
        let state = TextEditState::load(&ctx, id).unwrap_or_default();
        let cursor = range(text, &state);
        let undoer = state.undoer();
        let current = (cursor, text.clone());
        let selection = !cursor.is_empty();
        let paste = links::can_paste();
        for (command, label, keys, enabled) in [
            (Command::Undo, "Undo", "Ctrl+Z", undoer.has_undo(&current)),
            (Command::Redo, "Redo", "Ctrl+Y", undoer.has_redo(&current)),
            (Command::Cut, "Cut", "Ctrl+X", selection),
            (Command::Copy, "Copy", "Ctrl+C", selection),
            (Command::Paste, "Paste", "Ctrl+V", paste),
            (Command::All, "Select all", "Ctrl+A", !text.is_empty()),
        ] {
            if command == Command::Cut { ui.separator(); }
            let action = egui::Button::new(tr(label)).shortcut_text(keys);
            let hit = ui.add_enabled(enabled, action);
            #[cfg(test)]
            ui.data_mut(|d| d.insert_temp(id.with(label), hit.id));
            if hit.clicked() {
                clicked = Some(command);
                ui.close();
            }
        }
    });
    if open.is_some() {
        reply.request_focus();
        if let Some(cmd) = clicked && do_command(&ctx, id, text, cmd) { reply.mark_changed(); }
    }
}

fn draft_error(field: Field, paste: bool) -> &'static str {
    if paste {
        "Paste a port number or a six-digit HEX color."
    } else {
        match field {
            Field::Port => "Use up to five digits for the port.",
            Field::Hex => "Use six HEX digits, optionally starting with #.",
        }
    }
}

// Inspect short, ASCII-only overlay drafts before TextEdit deletes a
// selection to insert a pasted string. Reject a bad replacement as a whole.
fn prepare(field: Field, text: &str, cursor: CCursorRange, events: &mut Vec<Event>) -> Option<&'static str> {
    let mut range = cursor.as_sorted_char_range();
    let mut draft = text.to_owned();
    let mut rejected = None;
    events.retain_mut(|event| {
        let (input, paste) = match event {
            Event::Key { key: Key::A, pressed: true, modifiers, .. } if modifiers.command => {
                range = 0..draft.len();
                return true;
            }
            // The port and HEX grammar is ASCII. Only the final committed
            // composition can replace the selection in these two fields.
            Event::Ime(egui::ImeEvent::Commit(s)) => {
                *event = Event::Text(std::mem::take(s));
                let Event::Text(s) = event else { unreachable!() };
                (s, false)
            }
            Event::Ime(_) => return false,
            Event::Key { key: k @ (Key::Backspace | Key::Delete), pressed: true, modifiers, .. } => {
                if range.is_empty() {
                    if *k == Key::Backspace {
                        range.start = if modifiers.ctrl { 0 } else { range.start.saturating_sub(1) };
                    } else {
                        range.end = if modifiers.ctrl { draft.len() } else { (range.end + 1).min(draft.len()) };
                    }
                }
                if draft.is_ascii() {
                    draft.replace_range(range.clone(), "");
                    range.end = range.start;
                }
                return true;
            }
            Event::Text(s) => (s, false),
            Event::Paste(s) => (s, true),
            _ => return true,
        };
        let value = if paste { input.trim_matches([' ', '\t', '\r', '\n']) } else { input.as_str() };
        if !draft.is_ascii() || input.len() >= 128 || value.is_empty() || value.len() > 7 {
            rejected = Some(draft_error(field, paste));
            return false;
        }
        let mut next = draft.clone();
        let insert = value.to_ascii_uppercase();
        next.replace_range(range.clone(), &insert);
        if !field.draft(&next) {
            rejected = Some(draft_error(field, paste));
            return false;
        }
        let index = range.start + insert.len();
        range = index..index;
        rejected = None;
        *input = insert;
        draft = next;
        true
    });
    rejected
}

pub(in crate::desktop) fn overlay(ui: &mut Ui, id: Id, rect: Rect, text: &mut String, field: Field) -> egui::Response {
    let focused = ui.is_enabled() && ui.memory(|m| m.has_focus(id));
    let mut rejected = None;
    let mut before = None;
    if focused && let Some(paste) = ui.input(|i| i.events.iter().rev().find_map(|e| match e {
        Event::Paste(_) => Some(true),
        Event::Text(_) | Event::Ime(_) => Some(false),
        _ => None,
    })) {
        let state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
        let cursor = range(text, &state);
        before = Some((text.clone(), state.undoer(), cursor, paste));
        rejected = ui.input_mut(|i| prepare(field, text, cursor, &mut i.events));
    }
    let response = editor(ui, id, rect, text, "", false);
    // Pointer movement and a paste may be batched together by the host.
    // Re-check the actual editor result before applying to the server.
    if !field.draft(text) && let Some((original, undoer, old, paste)) = before {
        *text = original;
        let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
        state.cursor.set_char_range(Some(old));
        state.set_undoer(undoer);
        state.store(ui.ctx(), id);
        rejected = Some(draft_error(field, paste));
        ui.ctx().request_repaint();
    }
    let invalid = field.value(text).is_none();
    if invalid {
        // Draft text may stay invalid after focus leaves the port field.
        ui.painter().rect_stroke(rect, 3., egui::Stroke::new(
            1. / ui.ctx().pixels_per_point(), Color32::from_rgb(222, 104, 114),
        ), egui::StrokeKind::Inside);
    }
    let status = id.with("draft-error");
    if let Some(reason) = rejected {
        let until = ui.input(|i| i.time) + 1.8;
        ui.data_mut(|d| d.insert_temp(status, (until, reason)));
        ui.ctx().request_repaint_after(Duration::from_millis(1800));
    } else if response.changed() || !response.has_focus() {
        ui.data_mut(|d| d.remove::<(f64, &'static str)>(status));
    }
    if response.has_focus() && !response.context_menu_opened() {
        let now = ui.input(|i| i.time);
        let recent = ui.data(|d| d.get_temp::<(f64, &'static str)>(status))
            .filter(|(until, _)| now < *until).map(|(_, reason)| reason);
        let message = recent.or_else(|| invalid.then_some(match field {
            Field::Port => "Enter a port from 1 to 65535.",
            Field::Hex => "Enter six HEX digits, for example #4A90D9.",
        }));
        if let Some(message) = message {
            egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), status, rect)
                .show(|ui| { ui.label(tr(message)); });
        }
    }
    response
}

// Keyboard Cut must preserve the selection if the system clipboard is busy.
pub(super) fn protect_cut(ui: &Ui, id: Id, text: &str) {
    if !ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Cut | Event::Copy))) { return; }
    let Some(state) = TextEditState::load(ui.ctx(), id) else { return };
    let mut selected = range(text, &state);
    let mut events = ui.input_mut(|i| std::mem::take(&mut i.events));
    events.retain_mut(|event| {
        match event {
            Event::Key { key: Key::A, pressed: true, modifiers, .. } if modifiers.command => {
                selected = all(text);
            }
            Event::Cut | Event::Copy => {
                if selected.is_empty() { return false; }
                if !links::copy(ui.ctx(), selected.slice_str(text)) {
                    links::feedback(ui.ctx(), "Could not copy. Please try again.");
                    return false;
                }
                if matches!(event, Event::Copy) { return false; }
                *event = key(Key::Delete);
                selected = CCursorRange::one(selected.sorted_cursors()[0]);
            }
            _ => {}
        }
        true
    });
    ui.input_mut(|i| i.events = events);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Modifiers, PointerButton, RawInput};
    fn frame(ctx: &Context, text: &mut String, events: Vec<Event>) -> egui::FullOutput {
        ctx.run(RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(380., 320.))),
            events,
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let rect = Rect::from_min_size(pos(20., 20.), Vec2::new(102., 28.));
                overlay(ui, Id::new("hex"), rect, text, Field::Hex);
            });
        })
    }
    fn ctrl(key: Key) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false,
            modifiers: Modifiers { ctrl: true, command: true, ..Default::default() } }
    }
    fn click(ctx: &Context, text: &mut String, at: Pos2, button: PointerButton) {
        frame(ctx, text, vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            frame(ctx, text, vec![Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE }]);
        }
        frame(ctx, text, vec![]);
    }

    #[test]
    fn overlay_distinguishes_invalid_typing_from_pasting_and_clears_the_hint() {
        for (field, original, typed) in [
            (Field::Port, "1234", "Use up to five digits for the port."),
            (Field::Hex, "#12FFAA", "Use six HEX digits, optionally starting with #."),
        ] {
            let ctx = Context::default();
            let id = Id::new("draft");
            let mut text = original.to_owned();
            let mut show = |events| {
                let output = ctx.run(RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700., 220.))),
                    events, ..Default::default()
                }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        overlay(ui, id, Rect::from_min_size(pos(20., 20.), Vec2::new(102., 28.)),
                            &mut text, field);
                    });
                });
                output.shapes.into_iter().filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                }).collect::<Vec<_>>().join(" ")
            };
            show(vec![]);
            ctx.memory_mut(|m| m.request_focus(id));
            show(vec![ctrl(Key::A)]);
            for (event, expected) in [
                (Event::Text("~".into()), typed),
                (Event::Paste("~".into()), "Paste a port number or a six-digit HEX color."),
                (Event::Ime(egui::ImeEvent::Commit("~".into())), typed),
            ] {
                show(vec![event]);
                let output = show(vec![]);
                assert!(output.contains(tr(expected)), "expected {expected}, got {output}");
            }
            show(vec![ctrl(Key::A), Event::Text("12345".into())]);
            assert!(!show(vec![]).contains(tr(typed)));
            assert_eq!(text, "12345");
        }
    }

    #[test]
    fn incomplete_overlay_value_keeps_the_error_border_until_corrected() {
        let ctx = Context::default();
        for (text, invalid) in [("#00", true), ("#00FFAA", false)] {
            let frame = frame(&ctx, &mut text.to_owned(), vec![]);
            assert_eq!(frame.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(rect) if rect.stroke.color == Color32::from_rgb(222, 104, 114)
            )), invalid);
        }
    }

    #[test]
    fn overlay_drafts_share_selection_history_and_reject_invalid_paste() {
        let ctx = Context::default();
        let id = Id::new("hex");
        let mut text = "#CC00FF".to_string();
        frame(&ctx, &mut text, vec![]);
        ctx.memory_mut(|m| m.request_focus(id));
        frame(&ctx, &mut text, vec![ctrl(Key::A)]);
        for s in ["#abcddf00", "X", "  ", "синий", "#12#"] {
            frame(&ctx, &mut text, vec![Event::Paste(s.into())]);
            assert_eq!(text, "#CC00FF");
            assert_eq!(range(&text, &TextEditState::load(&ctx, id).unwrap()).as_sorted_char_range(), 0..7);
        }
        frame(&ctx, &mut text, vec![Event::Paste("\t#123abc \r\n".into())]);
        assert_eq!(text, "#123ABC");
        assert!(do_command(&ctx, id, &mut text, Command::Undo));
        assert_eq!(text, "#CC00FF");
        frame(&ctx, &mut text, vec![ctrl(Key::Y)]);
        assert_eq!(text, "#123ABC");
        frame(&ctx, &mut text, vec![ctrl(Key::Z)]);
        assert_eq!(text, "#CC00FF");
        assert!(do_command(&ctx, id, &mut text, Command::Redo));
        assert_eq!(text, "#123ABC");
        #[cfg(windows)]
        {
            // No HWND was supplied, so Cut must leave the text intact.
            frame(&ctx, &mut text, vec![ctrl(Key::A), Event::Cut]);
            assert_eq!(text, "#123ABC");
            assert!(links::take_feedback(&ctx).is_some());
        }
    }

    #[test]
    fn overlay_context_menu_uses_existing_field_and_returns_focus_after_selection() {
        let ctx = Context::default();
        let id = Id::new("hex");
        let mut text = "#1010FF".to_string();
        frame(&ctx, &mut text, vec![]);
        click(&ctx, &mut text, pos(49., 31.), PointerButton::Secondary);
        for label in ["Undo", "Redo", "Cut", "Copy", "Paste", "Select all"] {
            assert!(ctx.data(|d| d.get_temp::<Id>(id.with(label))).is_some(), "{label}");
        }
        // The popup has an invisible sizing pass before its final position.
        frame(&ctx, &mut text, vec![]);
        let item = ctx.data(|d| d.get_temp::<Id>(id.with("Select all"))).unwrap();
        let at = ctx.read_response(item).unwrap().rect.center();
        click(&ctx, &mut text, at, PointerButton::Primary);
        assert!(ctx.memory(|m| m.has_focus(id)));
        assert_eq!(range(&text, &TextEditState::load(&ctx, id).unwrap()).as_sorted_char_range(), 0..7);
        frame(&ctx, &mut text, vec![Event::Text("123aaa".into())]);
        assert_eq!(text, "123AAA");
        assert_eq!(Field::Hex.value(&text), Some(0x123AAA));
        let out = ctx.run(RawInput::default(), |ctx| {
            do_command(ctx, id, &mut text, Command::Paste);
        });
        assert!(out.viewport_output[&egui::ViewportId::ROOT].commands.iter()
            .any(|c| matches!(c, egui::ViewportCommand::RequestPaste)));
    }
}
