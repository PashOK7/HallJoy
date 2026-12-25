use crate::ui_scene::{Rect, scale};

const DOWN: u8 = 0;
const MOVE: u8 = 1;
const UP: u8 = 2;
const VISIBLE: u8 = 1;
const CAPTURED: u8 = 2;

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThresholdAction {
    Ignore,
    Begin,
    Update,
    Commit,
    Toggle,
    Cancel,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThresholdFinish {
    None,
    Commit,
    Restore,
    Discard,
}

#[repr(C)]
pub struct ThresholdLayout {
    pub label: Rect,
    pub slider: Rect,
    pub toggle_row: Rect,
    pub hint: Rect,
}

impl ThresholdLayout {
    /// Move the shared section to the start of the available content.
    /// Hosts measure the translated captions with their own font metrics.
    pub fn local(mut self, width: i32) -> Self {
        let x = self.label.left;
        let y = self.label.top;
        for r in [&mut self.label, &mut self.slider, &mut self.toggle_row, &mut self.hint] {
            r.left -= x;
            r.right = width.max(1);
            r.top -= y;
            r.bottom -= y;
        }
        self
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_threshold_fit_v1(
    layout: &mut ThresholdLayout, right: i32, label_height: i32, hint_height: i32,
) -> i32 {
    let extra = (label_height - layout.label.height()).max(0);
    layout.label.right = right;
    layout.label.bottom += extra;
    for r in [&mut layout.slider, &mut layout.toggle_row, &mut layout.hint] {
        r.right = right;
        r.top += extra;
        r.bottom += extra;
    }
    let hint = (hint_height - layout.hint.height()).max(0);
    layout.hint.bottom += hint;
    extra + hint
}

pub const MIN: i32 = 1;
pub const MAX: i32 = 1000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Setting {
    pub ticks: i32,
    pub individual: bool,
}

impl Setting {
    pub fn read(doc: &crate::gamepad_profile::ProfileDocument, key: Option<u16>) -> Self {
        let number = |section, field: &str, default| {
            doc.get(section, field).and_then(|v| v.parse::<i32>().ok()).unwrap_or(default)
        };
        let local = key.filter(|&k| k != 0 && number("KeyDeadzone", &format!("{k}_ButtonUse"), 0) != 0);
        let ticks = match local {
            Some(k) => number("KeyDeadzone", &format!("{k}_ButtonThreshold"), 100),
            None => number("Input", "ButtonPressThreshold", 100),
        };
        Self { ticks: ticks.clamp(MIN, MAX), individual: local.is_some() }
    }

    /// The absolute per-key threshold has no dependency on the curve override.
    pub fn assign(doc: &mut crate::gamepad_profile::ProfileDocument, key: Option<u16>, ticks: i32) {
        let ticks = ticks.clamp(MIN, MAX);
        if let Some(k) = key.filter(|&k| k != 0) {
            doc.set("KeyDeadzone", &format!("{k}_ButtonThreshold"), ticks);
            doc.set("KeyDeadzone", &format!("{k}_ButtonUse"), 1);
        } else {
            doc.set("Input", "ButtonPressThreshold", ticks);
        }
    }

    pub fn toggle(doc: &mut crate::gamepad_profile::ProfileDocument, key: u16, enabled: bool) {
        if key == 0 { return; }
        if enabled {
            // Mirror the Windows toggle. Re-enabling starts from the current
            // global value instead of reviving an obsolete local threshold.
            let global = Self::read(doc, None);
            Self::assign(doc, Some(key), global.ticks);
        } else {
            doc.set("KeyDeadzone", &format!("{key}_ButtonUse"), 0);
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub struct ThresholdDrag {
    revision: u64,
    original: f32,
    hid: u16,
    original_override: u8,
    active: u8,
}

#[repr(C)]
pub struct ThresholdPointer {
    revision: u64,
    x: i32,
    y: i32,
    hid: u16,
    event: u8,
    flags: u8,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_threshold_layout(
    dpi: u32,
    vertical_offset: i32,
    selected: u32,
) -> ThresholdLayout {
    let scaled = |px| scale(dpi, px);
    let row = |top, height| {
        Rect::new(
            scaled(12),
            scaled(top) + vertical_offset,
            scaled(532),
            scaled(top + height) + vertical_offset,
        )
    };
    ThresholdLayout {
        label: row(310, 22),
        slider: row(340, 24),
        toggle_row: row(374, 24),
        hint: if selected != 0 {
            row(402, 20)
        } else {
            row(368, 18)
        },
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_threshold_section_height(dpi: u32, selected: u32) -> i32 {
    scale(dpi, if selected != 0 { 116 } else { 80 })
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_threshold_pointer(
    layout: &ThresholdLayout,
    toggle: &Rect,
    drag: &ThresholdDrag,
    input: &ThresholdPointer,
) -> ThresholdAction {
    let visible = input.flags & VISIBLE != 0;
    if drag.active != 0 {
        if drag.revision != input.revision
            || drag.hid != input.hid
            || input.flags & CAPTURED == 0
            || !visible
        {
            return ThresholdAction::Cancel;
        }
        return match input.event {
            MOVE => ThresholdAction::Update,
            UP => ThresholdAction::Commit,
            _ => ThresholdAction::Ignore,
        };
    }

    if !visible || input.event != DOWN {
        return ThresholdAction::Ignore;
    }
    let inside = |r: Rect| r.contains(input.x, input.y);
    if input.hid != 0 && inside(*toggle) {
        ThresholdAction::Toggle
    } else if inside(layout.slider) {
        ThresholdAction::Begin
    } else {
        ThresholdAction::Ignore
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_threshold_finish(
    drag: &mut ThresholdDrag,
    current_revision: u64,
    commit: u32,
) -> ThresholdFinish {
    if std::mem::take(&mut drag.active) == 0 {
        ThresholdFinish::None
    } else if drag.revision != current_revision {
        ThresholdFinish::Discard
    } else if commit != 0 {
        ThresholdFinish::Commit
    } else {
        ThresholdFinish::Restore
    }
}

#[cfg(test)]
mod tests {
    use super::Setting as Control;
    #[test]
    fn threshold_toggle_and_drag_do_not_touch_curves_or_other_keys() {
        use crate::gamepad_profile::ProfileDocument;
        let mut d = ProfileDocument::default();
        d.set("KeyDeadzone", "4_Use", 1);
        Control::assign(&mut d, None, 435);
        Control::assign(&mut d, Some(4), 2);
        Control::assign(&mut d, Some(7), 552);
        Control::toggle(&mut d, 4, false);
        assert_eq!(Control::read(&d, Some(4)), Control { ticks: 435, individual: false });
        assert_eq!(d.get("KeyDeadzone", "4_ButtonThreshold"), Some("2"));
        Control::toggle(&mut d, 4, true);
        assert_eq!(Control::read(&d, Some(4)), Control { ticks: 435, individual: true });
        Control::toggle(&mut d, 4, false);
        Control::assign(&mut d, Some(4), 0);
        let d = ProfileDocument::parse(&d.serialize()).unwrap();
        assert_eq!(Control::read(&d, Some(4)).ticks, 1);
        assert_eq!(Control::read(&d, Some(7)).ticks, 552);
        assert_eq!(Control::read(&d, None).ticks, 435);
        assert!(d.keyboard_override(4));
        assert!(!d.keyboard_override(7));
    }

    #[test]
    fn narrow_caption_and_hint_extend_the_shared_section() {
        for dpi in [96,120,144,192] {
            let mut l = super::halljoy_config_threshold_layout(dpi, -160, 1).local(160);
            let before = l.hint.bottom;
            let h = l.label.height();
            let hint = l.hint.height();
            let extra = super::halljoy_config_threshold_fit_v1(&mut l, 160, h + 15, hint + 19);
            assert_eq!(extra, 34);
            assert_eq!(l.hint.bottom, before+34);
            assert_eq!(l.label.top, 0);
            assert!(l.label.bottom < l.slider.top && l.slider.bottom < l.toggle_row.top);
            assert_eq!(l.slider.left, 0);
            assert_eq!(l.slider.right, 160);
        }
    }
    use super::*;

    #[test]
    fn layout_keeps_edge_scaling_and_content_offset() {
        for dpi in [96, 120, 144, 192] {
            let layout = halljoy_config_threshold_layout(dpi, -29, 1);
            assert_eq!(layout.label.right, scale(dpi, 532));
            assert_eq!(layout.slider.top, scale(dpi, 340) - 29);
            assert_eq!(layout.slider.bottom, scale(dpi, 364) - 29);
            assert_eq!(layout.toggle_row.top, scale(dpi, 374) - 29);
            assert_eq!(layout.hint.bottom, scale(dpi, 422) - 29);
            let global = halljoy_config_threshold_layout(dpi, -29, 0);
            assert_eq!(global.hint.bottom, scale(dpi, 386) - 29);
            for (row, selected) in [(global.hint, 0), (layout.hint, 1)] {
                let next_row =
                    layout.label.top + halljoy_config_threshold_section_height(dpi, selected);
                assert!(row.bottom <= next_row);
            }
        }
    }

    #[test]
    fn pointer_starts_only_inside_visible_controls_and_drags_past_them() {
        let layout = halljoy_config_threshold_layout(96, 0, 1);
        let toggle = Rect::new(12, 376, 48, 398);
        let idle = ThresholdDrag::default();
        let pointer = |hid, event, flags, x, y| ThresholdPointer {
            revision: 5,
            x,
            y,
            hid,
            event,
            flags,
        };
        let resolve =
            |drag, input| halljoy_config_threshold_pointer(&layout, &toggle, drag, &input);
        assert_eq!(
            resolve(&idle, pointer(4, DOWN, VISIBLE, 12, 340)),
            ThresholdAction::Begin
        );
        assert_eq!(
            resolve(&idle, pointer(4, DOWN, VISIBLE, 532, 340)),
            ThresholdAction::Ignore
        );
        assert_eq!(
            resolve(&idle, pointer(0, DOWN, VISIBLE, 510, 318)),
            ThresholdAction::Ignore
        );
        assert_eq!(
            resolve(&idle, pointer(4, DOWN, VISIBLE, 20, 380)),
            ThresholdAction::Toggle
        );
        assert_eq!(
            resolve(&idle, pointer(0, DOWN, VISIBLE, 20, 380)),
            ThresholdAction::Ignore
        );
        assert_eq!(
            resolve(&idle, pointer(4, DOWN, 0, 20, 344)),
            ThresholdAction::Ignore
        );

        let drag = ThresholdDrag {
            active: 1,
            revision: 5,
            hid: 4,
            ..idle
        };
        assert_eq!(
            resolve(&drag, pointer(4, MOVE, VISIBLE | CAPTURED, -30, 60)),
            ThresholdAction::Update
        );
        assert_eq!(
            resolve(&drag, pointer(4, UP, VISIBLE | CAPTURED, 600, 700)),
            ThresholdAction::Commit
        );
        assert_eq!(
            resolve(&drag, pointer(7, MOVE, VISIBLE | CAPTURED, 300, 344)),
            ThresholdAction::Cancel
        );
        assert_eq!(
            resolve(&drag, pointer(4, MOVE, VISIBLE, 300, 344)),
            ThresholdAction::Cancel
        );
        assert_eq!(
            resolve(&drag, pointer(4, MOVE, CAPTURED, 300, 344)),
            ThresholdAction::Cancel
        );
    }

    #[test]
    fn finishing_restores_only_the_same_profile_and_preserves_original_value() {
        let session = || ThresholdDrag {
            active: 1,
            revision: 17,
            hid: 4,
            original: 0.37017,
            original_override: 0,
        };
        let mut drag = session();
        assert_eq!(
            halljoy_config_threshold_finish(&mut drag, 17, 0),
            ThresholdFinish::Restore
        );
        assert_eq!(
            (drag.hid, drag.original, drag.original_override),
            (4, 0.37017, 0)
        );
        assert_eq!(
            halljoy_config_threshold_finish(&mut drag, 17, 0),
            ThresholdFinish::None
        );
        assert_eq!(
            halljoy_config_threshold_finish(&mut session(), 17, 1),
            ThresholdFinish::Commit
        );
        assert_eq!(
            halljoy_config_threshold_finish(&mut session(), 18, 0),
            ThresholdFinish::Discard
        );
        assert_eq!(
            halljoy_config_threshold_finish(&mut session(), 18, 1),
            ThresholdFinish::Discard
        );
    }
}
