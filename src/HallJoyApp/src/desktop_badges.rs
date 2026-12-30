//! The four visible slots are destinations. Keep poses by binding identity
//! so inserting, hiding or removing an earlier action never transfers a pose
//! to another pad or note. Coordinates are physical pixels local to the key.
use super::*;
use halljoy_mapping::ui_scene::Rect as Slot;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Id(pub usize, pub usize);

impl Id {
    pub fn from_drag(drag: Drag) -> Self {
        Self(drag.pad, drag.action)
    }

    pub fn glyph(self) -> RemovedGlyph {
        if self.1 >= MIDI_BASE {
            RemovedGlyph::Midi((self.1 - MIDI_BASE + 1) as u16)
        } else {
            RemovedGlyph::Gamepad { pad: self.0, action: self.1 }
        }
    }
}

/// A first plain drop can seed a future group. It has no shared travel
/// until a second member is present. Shift bindings remain independent.
pub(super) fn group_size(config: &halljoy_mapping::Configuration, action: usize, hid: u16) -> usize {
    use halljoy_mapping::COMPOUND_KEY;
    let Some(side) = config.sides.get(action) else { return 0; };
    if hid == 0 || !side.contains(&(hid | COMPOUND_KEY)) { return 0; }
    let count = side.iter().filter(|&&key| key & COMPOUND_KEY != 0 && key != COMPOUND_KEY).count();
    if count > 1 { count } else { 0 }
}

#[derive(Default)]
pub(super) struct Links {
    items: Vec<(Rect, Id, f32, f32)>,
    hovered: Option<Id>,
}

impl Links {
    pub fn add(&mut self, ui: &egui::Ui, id: Id, hid: u16, area: Rect, visible: bool,
               grouped: bool, hovered: bool, opacity: f32) {
        let show = ui.ctx().animate_bool_with_time(
            ui.id().with(("shared-travel", id.0, id.1, hid)), visible && grouped, 0.14,
        );
        if visible && show > 0. && opacity > 0. {
            if grouped && hovered { self.hovered = Some(id); }
            self.items.push((area, id, show, opacity));
        }
    }

    pub fn paint(self, ui: &egui::Ui) {
        // Defer the highlight until every hit has been resolved. Keys before
        // and after the hovered key light up together, even across rows.
        for (area, id, show, opacity) in self.items {
            let hot = ui.ctx().animate_bool_with_time(
                ui.id().with(("shared-hover", id.0, id.1)), self.hovered == Some(id), 0.12,
            );
            let p = ui.painter();
            let side = area.width().min(area.height());
            if side < 6. { continue; }
            let ink = Color32::from_rgb(99, 213, 255).gamma_multiply(show * opacity);
            if hot > 0. {
                for (width, strength) in [(5., 0.16), (1.5, 0.95)] {
                    p.circle_stroke(area.center(), side * 0.45,
                        Stroke::new(width, ink.gamma_multiply(hot * strength)));
                }
            }
            // Bottom right stays clear of the lower left digital dot and
            // the top right override gear. Follow the animated icon bounds.
            let r = (side * 0.21).clamp(4.5, 7.5).min(side * 0.38);
            let center = area.right_bottom() - Vec2::splat(r);
            let radius = r * (0.65 + show * 0.35 + hot * 0.08);
            p.circle(center, radius, Color32::from_rgb(12, 31, 45).gamma_multiply(show * opacity),
                Stroke::new(0.9, ink.gamma_multiply(0.75)));
            let stroke = Stroke::new((radius * 0.19).max(0.9), ink);
            let d = Vec2::new(radius * 0.26, -radius * 0.26);
            for end in [center - d, center + d] {
                p.circle_stroke(end, radius * 0.32, stroke);
            }
            p.line_segment([center - d, center + d], stroke);
        }
    }
}

#[cfg(test)]
#[test]
fn shared_travel_marks_only_actual_group_members_after_each_edit() {
    use halljoy_mapping::{Configuration, MASK_CHUNKS, SIDE_COUNT, remap_edit::halljoy_remap_edit_v1};
    for action in 0..SIDE_COUNT {
        let mut config = Configuration {
            sides: [[0; 8]; 10], button_masks: [[0; MASK_CHUNKS]; 15],
            snappy_joystick: 0, last_key_priority: 0, sensitivity: 1.,
        };
        let apply = |config: &mut Configuration, from, to, ctrl, shift| {
            halljoy_remap_edit_v1(config, action as u32, from, to, ctrl, shift);
        };
        apply(&mut config, 0, 4, false, false);
        apply(&mut config, 0, 5, false, true);
        assert_eq!(group_size(&config, action, 4), 0);
        apply(&mut config, 0, 6, true, false);
        assert_eq!([4, 5, 6].map(|key| group_size(&config, action, key)), [2, 0, 2]);
        apply(&mut config, 6, 7, true, false);
        assert_eq!([4, 5, 6, 7].map(|key| group_size(&config, action, key)), [3, 0, 3, 3]);
        assert_eq!(group_size(&config, SIDE_COUNT, 4), 0);
        apply(&mut config, 7, 0, false, false);
        apply(&mut config, 6, 0, false, false);
        assert_eq!(group_size(&config, action, 4), 0);
    }
}

#[derive(Clone, Copy)]
pub(super) struct Badge {
    pub id: Id,
    pose: DragPose,
}

impl Badge {
    pub fn bounds(self) -> Slot {
        let x = self.pose.x.round() as i32;
        let y = self.pose.y.round() as i32;
        let side = (self.pose.size.round() as i32).max(1);
        Slot::new(x, y, x + side, y + side)
    }
}

#[derive(Default)]
pub(super) struct Row {
    pub hid: u16,
    initialized: bool,
    visible: [Option<Badge>; 4],
}

impl Row {
    pub fn slot(&self, id: Id) -> Option<Slot> {
        self.visible.iter().flatten().find(|b| b.id == id).map(|b| b.bounds())
    }

    pub fn layout(
        &mut self,
        slots: &mut [Slot],
        ids: &[Id],
        dt: f32,
        mut landing: impl FnMut(Id) -> bool,
        mut exit: impl FnMut(Badge),
    ) -> bool {
        if slots.is_empty() && self.visible[0].is_none() {
            self.initialized = true;
            return false;
        }
        let mut old = self.visible;
        self.visible = [None; 4];
        let mut moving = false;
        for (i, (slot, &id)) in slots.iter_mut().zip(ids).enumerate() {
            let previous = old.iter_mut().find(|b| b.is_some_and(|b| b.id == id)).and_then(Option::take);
            let goal = DragPose {
                x: slot.left as f32, y: slot.top as f32, size: slot.width() as f32, padding: 0.075,
            };
            // Flying icons have their own screen-space motion. Keep their slots
            // reserved at the final size while the other badges reflow.
            let pose = if !self.initialized || landing(id) {
                goal
            } else {
                let from = previous.map_or(DragPose {
                    x: goal.x + goal.size * 0.5, y: goal.y + goal.size * 0.5,
                    size: 0., ..goal
                }, |b| b.pose);
                if from == goal { goal } else {
                    let step = remap_drop::halljoy_remap_step_drag(&from, &goal, dt, true);
                    moving |= step != goal;
                    step
                }
            };
            let badge = Badge { id, pose };
            *slot = badge.bounds();
            self.visible[i] = Some(badge);
        }
        for badge in old.into_iter().flatten() { exit(badge); }
        self.initialized = true;
        moving
    }
}

#[test]
fn surviving_badges_follow_identity_through_pick_cancel_sort_and_replacement() {
    let mut row = Row::default();
    let a = Id(0, 10);
    let b = Id(1, 10);
    let note = Id(0, MIDI_BASE + 30);
    let left = Slot::new(0, 10, 18, 28);
    let right = Slot::new(20, 10, 38, 28);
    let full = Slot::new(0, 0, 38, 38);
    let mut exits = Vec::new();
    let mut step = |ids: &[Id]| {
        let mut slots = if ids.len() == 1 { vec![full] } else { vec![left, right] };
        row.layout(&mut slots, ids, 0.016, |_| false, |b| exits.push(b.id));
        slots
    };
    assert_eq!(step(&[a, b]), [left, right]);
    let growing = step(&[b])[0];
    assert!(growing.left < right.left && growing.left > full.left);
    assert!(growing.width() > right.width() && growing.width() < full.width());
    let reversed = step(&[a, b])[1];
    assert!(reversed.width() < growing.width() && reversed.width() > right.width());
    for _ in 0..20 { step(&[b]); }
    assert_eq!(step(&[b]), [full]);
    let compact = step(&[b, note]);
    assert!(compact[0].width() < full.width() && compact[0].width() > left.width());
    assert!(compact[1].width() < right.width());
    for _ in 0..20 { step(&[b, note]); }
    assert_eq!(step(&[b, note]), [left, right]);
    assert!(step(&[note])[0].left > full.left);
    assert_eq!(exits, [a, a, b]);
}
