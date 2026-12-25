//! Feed both the common egui frame and physical mouse/keyboard workers from
//! NativeActivity. A finger on a control must never become a gamepad button.
use crate::{
    callbacks::Bridge,
    devices, events,
    ime::{self, Signal},
    platform::Engine,
    services,
};
use android_activity::{
    AndroidApp, InputStatus,
    input::{
        Axis, InputEvent, KeyAction, KeyEvent, KeyMapChar, MetaState, MotionAction, MotionEvent,
        Source,
    },
};
use egui::{
    Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, RawInput, TouchDeviceId, TouchId,
    TouchPhase, Vec2,
};
use std::{collections::BTreeMap, time::Instant};

fn physical(hid: u16) -> Option<Key> {
    use Key::*;
    const LETTERS: [Key; 26] = [
        A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
    ];
    const DIGITS: [Key; 10] = [Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9, Num0];
    const FN: [Key; 24] = [
        F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12, F13, F14, F15, F16, F17, F18, F19, F20,
        F21, F22, F23, F24,
    ];
    Some(match hid {
        4..=29 => LETTERS[hid as usize - 4],
        30..=39 => DIGITS[hid as usize - 30],
        40 | 88 => Enter,
        41 => Escape,
        42 => Backspace,
        43 => Tab,
        44 => Space,
        45 | 86 => Minus,
        46 | 103 => Equals,
        47 => OpenBracket,
        48 => CloseBracket,
        49 | 100 => Backslash,
        51 => Semicolon,
        52 => Quote,
        53 => Backtick,
        54 => Comma,
        55 | 99 => Period,
        56 | 84 => Slash,
        58..=69 => FN[hid as usize - 58],
        73 => Insert,
        74 => Home,
        75 => PageUp,
        76 => Delete,
        77 => End,
        78 => PageDown,
        79 => ArrowRight,
        80 => ArrowLeft,
        81 => ArrowDown,
        82 => ArrowUp,
        87 => Plus,
        89..=98 => DIGITS[hid as usize - 89],
        104..=115 => FN[hid as usize - 92],
        _ => return None,
    })
}
fn logical(code: u32) -> Option<Key> {
    match code {
        7 => Some(Key::Num0),
        8..=16 => physical(30 + (code - 8) as u16),
        29..=54 => physical(4 + (code - 29) as u16),
        19 => Some(Key::ArrowUp),
        20 => Some(Key::ArrowDown),
        21 => Some(Key::ArrowLeft),
        22 => Some(Key::ArrowRight),
        61 => Some(Key::Tab),
        62 => Some(Key::Space),
        66 | 160 => Some(Key::Enter),
        67 => Some(Key::Backspace),
        92 => Some(Key::PageUp),
        93 => Some(Key::PageDown),
        111 => Some(Key::Escape),
        112 => Some(Key::Delete),
        122 => Some(Key::Home),
        123 => Some(Key::End),
        124 => Some(Key::Insert),
        131..=142 => physical(58 + (code - 131) as u16),
        _ => None,
    }
}
fn modifiers(meta: MetaState) -> Modifiers {
    Modifiers {
        alt: meta.alt_on(),
        ctrl: meta.ctrl_on(),
        shift: meta.shift_on(),
        mac_cmd: false,
        command: meta.ctrl_on() || meta.meta_on(),
    }
}
#[derive(Default)]
pub(crate) struct Input {
    pub raw: RawInput,
    pub back: bool,
    pub cancel_mouse: bool,
    pub keyboard: bool,
    pub bridge: Option<Bridge>,
    field: Option<egui::Id>,
    token: i32,
    composing: bool,
    devices: BTreeMap<i32, Option<(u16, u16)>>,
    masks: BTreeMap<i32, u8>,
    contact: Option<(i32, i32)>,
    accent: Option<char>,
    last_pos: Pos2,
}
impl Input {
    pub fn ready(&self) -> bool {
        self.bridge.as_ref().is_some_and(Bridge::pending)
    }

    pub fn select_editor(&mut self, app: &AndroidApp, field: Option<egui::Id>) {
        if self.field == field {
            return;
        }
        self.field = field;
        self.composing = false;
        self.keyboard = field.is_some();
        if self.keyboard {
            self.token = self.token.checked_add(1).unwrap_or(1);
        }
        let token = if self.keyboard { self.token } else { 0 };
        if self.bridge.as_ref().is_some_and(|b| b.edit(token).is_ok()) {
            return;
        }
        if self.keyboard {
            app.show_soft_input(true);
        } else {
            app.hide_soft_input(false);
        }
    }

    fn tap(&mut self, key: Key) {
        for pressed in [true, false] {
            self.raw.events.push(Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
        }
    }

    fn removed(&mut self, id: i32, engine: &Engine, changed: bool) {
        if let Some(identity) = self.devices.remove(&id).flatten() {
            if !changed || services::identity(id) != Some(identity) {
                for owner in devices::current()
                    .iter()
                    .filter(|o| o.layout.id == identity)
                {
                    *owner.keys.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
                }
            }
        }
        if changed {
            return;
        }
        let outside = Pos2::new(-10000., -10000.);
        if let Some((device, touch)) = self.contact
            && id == device
        {
            self.touch(id, touch, TouchPhase::Cancel, outside);
        }
        self.cancel_buttons(id);
        engine.pointer(|p| {
            p.remove(id);
            true
        });
    }

    pub fn callbacks(&mut self, engine: &Engine, focused: bool, ctx: &egui::Context) {
        if !self.ready() {
            return;
        }
        use egui::ImeEvent;
        let Some(bridge) = self.bridge.as_ref() else {
            return;
        };
        let Ok(items) = bridge.drain() else {
            self.clear(engine);
            self.back = false;
            return;
        };
        for item in &items {
            let token = if focused && self.keyboard {
                self.token
            } else {
                0
            };
            let Some(signal) = ime::parse(item, token) else {
                continue;
            };
            match signal {
                Signal::Reset => {
                    self.clear(engine);
                    self.raw.events.push(Event::WindowFocused(focused));
                    ctx.memory_mut(|m| m.stop_text_input());
                }
                Signal::Remove(id) => self.removed(id, engine, false),
                Signal::Change(id) => self.removed(id, engine, true),
                Signal::Hide => ctx.memory_mut(|m| m.stop_text_input()),
                Signal::Done => self.tap(Key::Enter),
                Signal::Mark(word) => {
                    if !self.composing {
                        self.raw.events.push(Event::Ime(ImeEvent::Enabled));
                        self.composing = true;
                    }
                    self.raw
                        .events
                        .push(Event::Ime(ImeEvent::Preedit(word.into())));
                }
                Signal::Commit(word) => {
                    if std::mem::take(&mut self.composing) {
                        if word.is_empty() {
                            self.raw
                                .events
                                .push(Event::Ime(ImeEvent::Preedit(String::new())));
                        }
                        self.raw
                            .events
                            .push(Event::Ime(ImeEvent::Commit(word.into())));
                        self.raw.events.push(Event::Ime(ImeEvent::Disabled));
                    } else if !word.is_empty() {
                        self.raw.events.push(Event::Text(word.into()));
                    }
                }
                Signal::Delete(left, right) => {
                    for _ in 0..left {
                        self.tap(Key::Backspace);
                    }
                    for _ in 0..right {
                        self.tap(Key::Delete);
                    }
                }
            }
        }
    }

    pub fn clear(&mut self, engine: &Engine) {
        self.composing = false;
        self.devices.clear();
        self.accent = None;
        self.back = false;
        self.raw.events.clear();
        self.raw.modifiers = Modifiers::default();
        let outside = Pos2::new(-10000., -10000.);
        if let Some((device, id)) = self.contact {
            self.touch(device, id, TouchPhase::Cancel, outside);
        }
        for id in self.masks.keys().copied().collect::<Vec<_>>() {
            self.buttons(id, 0, outside);
        }
        self.masks.clear();
        self.raw.events.push(Event::WindowFocused(false));
        self.raw.events.push(Event::PointerGone);
        for usb in devices::current() {
            *usb.keys.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
        }
        engine.pointer(|p| {
            p.reset();
            true
        });
    }
    pub fn poll(&mut self, app: &AndroidApp, engine: &Engine, scale: f32, focused: bool) {
        let Ok(mut queue) = app.input_events_iter() else {
            return;
        };
        while queue.next(|event| {
            if !focused {
                return InputStatus::Unhandled;
            }
            match event {
                InputEvent::MotionEvent(motion) => self.motion(motion, engine, scale),
                InputEvent::KeyEvent(key) => self.key(app, key),
                InputEvent::TextEvent(text) if self.keyboard => {
                    if !text.text.is_empty() {
                        self.raw.events.push(Event::Text(text.text.clone()));
                    }
                    InputStatus::Handled
                }
                _ => InputStatus::Unhandled,
            }
        }) {}
    }
    fn key(&mut self, app: &AndroidApp, event: &KeyEvent<'_>) -> InputStatus {
        let pressed = match event.action() {
            KeyAction::Down => true,
            KeyAction::Up => false,
            _ => return InputStatus::Unhandled,
        };
        let code = u32::from(event.key_code());
        let repeat = event.repeat_count() > 0;
        if code == 4 {
            if pressed && !repeat {
                self.back = true;
            }
            return InputStatus::Handled;
        }
        // Leave volume, media and system buttons to Android.
        if matches!(code,3|24..=28|79|85..=91|126..=130|164) {
            return InputStatus::Unhandled;
        }
        let mods = modifiers(event.meta_state());
        self.raw.modifiers = mods;
        let usage = events::usb_usage(event.scan_code());
        if let Some(hid) = usage
            && !repeat
            && event.device_id() > 0
        {
            let device = event.device_id();
            let id = *self
                .devices
                .entry(device)
                .or_insert_with(|| services::identity(device));
            if let Some(id) = id {
                for owner in devices::current()
                    .iter()
                    .filter(|o| o.unique() && o.layout.id == id)
                {
                    owner.keys.lock().unwrap_or_else(|e| e.into_inner()).change(
                        hid,
                        pressed,
                        Instant::now(),
                    );
                }
            }
        }
        let physical_key = usage.and_then(physical);
        if let Some(key) = logical(code).or(physical_key) {
            self.raw.events.push(Event::Key {
                key,
                physical_key,
                pressed,
                repeat,
                modifiers: mods,
            });
            if pressed && mods.command && !repeat {
                match key {
                    Key::X => self.raw.events.push(Event::Cut),
                    Key::C => self.raw.events.push(Event::Copy),
                    Key::V => {
                        if let Some(value) = services::paste() {
                            self.raw.events.push(Event::Paste(value));
                        }
                    }
                    _ => {}
                }
            }
        }
        if pressed
            && (!mods.command || mods.alt)
            && let Ok(map) = app.device_key_character_map(event.device_id())
        {
            match map.get(event.key_code(), event.meta_state()) {
                Ok(KeyMapChar::Unicode(c)) if !c.is_control() => {
                    let c = self
                        .accent
                        .take()
                        .and_then(|a| map.get_dead_char(a, c).ok().flatten())
                        .unwrap_or(c);
                    self.raw.events.push(Event::Text(c.to_string()));
                }
                Ok(KeyMapChar::CombiningAccent(a)) => self.accent = Some(a),
                _ => {}
            }
        }
        InputStatus::Handled
    }
    fn pointer_button(&mut self, pos: Pos2, button: PointerButton, pressed: bool) {
        self.raw.events.push(Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: self.raw.modifiers,
        });
    }
    fn motion(&mut self, event: &MotionEvent<'_>, engine: &Engine, scale: f32) -> InputStatus {
        let device = event.device_id();
        let action = event.action();
        let mouse = matches!(event.source(), Source::Mouse | Source::MouseRelative);
        if !mouse && !event.source().is_pointer_class() {
            return InputStatus::Unhandled;
        }
        self.raw.modifiers = modifiers(event.meta_state());
        if action == MotionAction::Cancel {
            if mouse {
                self.cancel_buttons(device);
                engine.pointer(|p| {
                    p.remove(device);
                    true
                });
            } else if let Some((id, touch)) = self.contact
                && id == device
            {
                self.touch(id, touch, TouchPhase::Cancel, Pos2::new(-10000., -10000.));
            }
            self.raw.events.push(Event::PointerGone);
            return InputStatus::Handled;
        }
        if event.pointer_count() == 0 {
            return InputStatus::Unhandled;
        }
        let scroll = action == MotionAction::Scroll;
        let p = event.pointer_at_index(0);
        let point = [p.axis_value(Axis::X), p.axis_value(Axis::Y)];
        if !point.iter().all(|v| v.is_finite()) {
            return InputStatus::Handled;
        }
        let mut pos = Pos2::new(point[0] / scale, point[1] / scale);
        let dy = if scroll {
            p.axis_value(Axis::Vscroll)
        } else {
            0.
        };
        if scroll && dy.is_finite() {
            self.raw.events.push(Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: Vec2::new(p.axis_value(Axis::Hscroll), dy),
                modifiers: self.raw.modifiers,
            });
        }
        if mouse {
            let buttons = event.button_state();
            let mask = u8::from(buttons.primary())
                | (u8::from(buttons.secondary()) << 1)
                | (u8::from(buttons.teriary()) << 2)
                | (u8::from(buttons.back()) << 3)
                | (u8::from(buttons.forward()) << 4);
            let captured = event.source() == Source::MouseRelative;
            if captured {
                pos = self.last_pos;
            }
            if action == MotionAction::HoverExit {
                self.raw.events.push(Event::PointerGone);
                return InputStatus::Handled;
            }
            engine.pointer(|stream| {
                let mut changed = false;
                let mut report = |xy: [f32; 2], raw: [f32; 2], wheel: f32| {
                    let relative = if captured {
                        Some(xy)
                    } else {
                        (raw != [0.; 2]).then_some(raw)
                    };
                    changed |= stream.report(device, xy, relative, mask, wheel);
                };
                for prev in p.history() {
                    report(
                        [prev.axis_value(Axis::X), prev.axis_value(Axis::Y)],
                        [
                            prev.axis_value(Axis::RelativeX),
                            prev.axis_value(Axis::RelativeY),
                        ],
                        0.,
                    );
                }
                report(
                    point,
                    [p.axis_value(Axis::RelativeX), p.axis_value(Axis::RelativeY)],
                    dy,
                );
                changed
            });
            self.raw.events.push(Event::PointerMoved(pos));
            self.buttons(device, mask, pos);
            self.last_pos = pos;
        } else {
            for p in event.pointers() {
                let id = p.pointer_id();
                let phase = match action {
                    MotionAction::Down | MotionAction::PointerDown
                        if p.pointer_index() == event.pointer_index() =>
                    {
                        TouchPhase::Start
                    }
                    MotionAction::Up | MotionAction::PointerUp
                        if p.pointer_index() == event.pointer_index() =>
                    {
                        TouchPhase::End
                    }
                    MotionAction::Move => TouchPhase::Move,
                    _ => continue,
                };
                let pos = Pos2::new(p.axis_value(Axis::X) / scale, p.axis_value(Axis::Y) / scale);
                if pos.is_finite() {
                    self.touch(device, id, phase, pos);
                }
            }
        }
        InputStatus::Handled
    }
    fn touch(&mut self, device: i32, id: i32, phase: TouchPhase, pos: Pos2) {
        self.raw.events.push(Event::Touch {
            device_id: TouchDeviceId(device as u64),
            id: TouchId(id as u64),
            phase,
            pos,
            force: None,
        });
        if self.contact.is_none() && phase == TouchPhase::Start {
            self.contact = Some((device, id));
        }
        if self.contact != Some((device, id)) {
            return;
        }
        self.last_pos = pos;
        match phase {
            TouchPhase::Start => {
                self.raw.events.push(Event::PointerMoved(pos));
                self.pointer_button(pos, PointerButton::Primary, true);
            }
            TouchPhase::Move => self.raw.events.push(Event::PointerMoved(pos)),
            TouchPhase::End | TouchPhase::Cancel => {
                self.pointer_button(pos, PointerButton::Primary, false);
                self.raw.events.push(Event::PointerGone);
                self.contact = None;
            }
        }
    }
    fn cancel_buttons(&mut self, id: i32) {
        if let Some(mask) = self.masks.get(&id).copied() {
            self.buttons(id, 0, Pos2::new(-10000., -10000.));
            self.masks.remove(&id);
            if mask & 1 != 0 && !self.masks.values().any(|v| v & 1 != 0) {
                self.cancel_mouse = true;
            }
        }
    }

    fn buttons(&mut self, id: i32, value: u8, pos: Pos2) {
        let merge = |map: &BTreeMap<i32, u8>| map.values().fold(0, |mask, v| mask | v);
        let previous = merge(&self.masks);
        self.masks.insert(id, value);
        let next = merge(&self.masks);
        for (i, key) in [
            PointerButton::Primary,
            PointerButton::Secondary,
            PointerButton::Middle,
            PointerButton::Extra1,
            PointerButton::Extra2,
        ]
        .into_iter()
        .enumerate()
        {
            let bit = 1 << i;
            if (previous ^ next) & bit != 0 {
                self.pointer_button(pos, key, next & bit != 0);
            }
        }
    }
}
