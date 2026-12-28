//! Layout editor. Canvas coordinates are the 96 dpi units stored in LayoutPreset.
use super::*;
use super::prompts::{LayoutAnswer, Prompt};
use egui::{PointerButton, Ui, UiBuilder};
use halljoy_mapping::editor_canvas::{self as canvas, View};
use halljoy_mapping::editor_geometry::{self as geometry, Geometry, Guide};
use widgets::{fixed_button, label, measure};

#[derive(Clone, PartialEq)]
struct Draft {
    keys: Vec<Key>,
    selected: Option<usize>,
    gap: i32,
    automatic: bool,
}
impl Draft {
    fn hint(&self) -> &'static str {
        tr(if self.automatic {
            "Wheel: zoom  |  Right-drag: pan\nExact values use layout pixels."
        } else {
            "Drag rulers: guides  |  Alt: no snapping\nWheel: zoom  |  Right-drag: pan"
        })
    }

    fn arrange(&mut self) {
        crate::layouts::arrange(&mut self.keys, self.automatic, self.gap);
    }
    fn overflow(&self) -> bool {
        self.automatic && self.keys.iter().any(|k| !(0..=geometry::MAX_POSITION).contains(&k.rect[0]))
    }
}
#[derive(Clone, Copy)]
struct Camera {
    origin: Pos2,
    scale: f32,
    area: Rect,
}
impl Camera {
    fn fit(area: Rect, keys: &[Key]) -> Self {
        let size = keys.iter().fold(Vec2::new(1., 40.), |size, key| {
            let [x, y, w, h] = key.rect;
            size.max(Vec2::new((x + w) as f32, (y + h) as f32))
        });
        let v = canvas::halljoy_editor_fit(size.x + 24., size.y + 24., area.width(), area.height());
        Self {
            origin: area.min + Vec2::new(v.x, v.y) + Vec2::splat(12. * v.scale),
            scale: v.scale,
            area,
        }
    }
    fn zoom(&mut self, focus: Pos2, scale: f32) {
        let v = canvas::halljoy_editor_zoom(
            View {
                scale: self.scale,
                x: self.origin.x,
                y: self.origin.y,
            },
            focus.x,
            focus.y,
            scale / self.scale,
        );
        self.origin = pos(v.x, v.y);
        self.scale = v.scale;
    }
    fn rect(&self, key: &Key) -> Rect {
        let [x, y, w, h] = key.rect.map(|n| n as f32);
        Rect::from_min_size(
            self.origin + Vec2::new(x, y) * self.scale,
            Vec2::new(w, h) * self.scale,
        )
    }
    fn hit(&self, key: &Key, at: Pos2) -> bool {
        let d = (at - self.origin) / self.scale;
        key.contains(d.x, d.y)
    }
    fn edges(&self, key: &Key, at: Pos2, precise: bool) -> u8 {
        let r = self.rect(key);
        if !r.expand(4.).contains(at) {
            return 0;
        }
        let mut mask = 0;
        for a in 0..2 {
            let reach = (r.size()[a] * 0.25).min(5.);
            if (at[a] - r.min[a]).abs() <= reach && (a == 0 || precise) {
                mask |= 1 << (2 * a)
            } else if (at[a] - r.max[a]).abs() <= reach {
                mask |= 2 << (2 * a)
            }
        }
        mask
    }
}
#[derive(Clone, Copy)]
enum Gesture {
    Key {
        start: Pos2,
        original: [i32; 4],
        row: i32,
        notch: [i32; 2],
        edges: u8,
    },
    Pan {
        start: Pos2,
        origin: Pos2,
    },
    Line(usize, Option<i32>),
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum Intent {
    Save,
    Close,
    Switch(String),
    Create { name: String, brand: String },
    Delete(String),
    Reload,
    CloseMain,
    Exit,
}

pub(super) struct LayoutEdit {
    overlay: bool,
    name: String,
    source: usize,
    confirming: bool,
    question: Option<Prompt<LayoutAnswer>>,
    use_inline: bool,
    initial_name: String,
    pending: Option<Intent>,
    picker: layout_picker::Picker,
    error: Option<String>,
    draft: Draft,
    undo: Vec<Draft>,
    redo: Vec<Draft>,
    checkpoint: Option<Draft>,
    undo_field: Option<egui::Id>,
    conflicts: crate::layouts::checks::Conflicts,
    view: Option<Camera>,
    grid: Option<([usize; 2], View, images::Image)>,
    guides: Vec<Guide>,
    drag: Option<Gesture>,
    precise: bool,
    snap: bool,
    bind: Option<std::sync::Arc<halljoy_mapping::physical_binding::Capture>>,
    bind_message: Option<(&'static str, f64)>,
    generation: u64,
}
// Keep the default non-destructive without stealing focus after Tab.
fn prefer_cancel(ui: &Ui, others: &[&str]) {
    let cancel = ui.id().with("Cancel");
    ui.memory_mut(|m| {
        if !m.has_focus(cancel) && !others.iter().any(|key| m.has_focus(ui.id().with(key))) {
            m.request_focus(cancel);
        }
    });
}

impl LayoutEdit {
    pub(super) fn new(index: usize, catalog: &Catalog, overlay: bool) -> Self {
        let l = &catalog.items[index];
        let name = if layout_catalog::filename(&l.name).is_ok_and(|name| name == l.name) {
            l.name.clone()
        } else {
            let mut name = "Custom".to_owned();
            let mut n = 2;
            while catalog.index(&name).is_some() {
                name = format!("Custom {n}");
                n += 1;
            }
            name
        };
        Self {
            overlay,
            initial_name: name.clone(),
            error: None,
            name,
            source: index,
            pending: None,
            confirming: false,
            question: None,
            use_inline: false,
            picker: Default::default(),
            draft: Draft {
                keys: l.keys.clone(),
                selected: None,
                gap: l.options.gap,
                automatic: l.options.automatic,
            },
            undo: vec![],
            redo: vec![],
            checkpoint: None,
            undo_field: None,
            conflicts: Default::default(),
            view: None,
            grid: None,
            guides: vec![],
            drag: None,
            precise: l.keys.iter().any(|k| k.rect[1] != k.row * 46),
            snap: false,
            bind: None,
            bind_message: None,
            generation: 0,
        }
    }
    pub(super) fn window_title(&self, catalog: &Catalog) -> String {
        let mut title = format!("{} - {}", tr("HallJoy - Layout Editor"), catalog.items[self.source].label);
        if self.dirty(catalog) {
            title.push_str(" - ");
            title.push_str(tr("Unsaved changes"));
        }
        title
    }

    fn dirty(&self, catalog: &Catalog) -> bool {
        let saved = &catalog.items[self.source];
        self.name != self.initial_name || self.draft.gap != saved.options.gap
            || self.draft.automatic != saved.options.automatic || self.draft.keys != saved.keys
    }

    fn native_question(&mut self, ctx: &egui::Context) -> Option<LayoutAnswer> {
        let owner = ctx.data(|d| d.get_temp::<isize>(egui::Id::new("editor-owner"))).unwrap_or(0);
        if self.question.is_none() && owner != 0 && !self.use_inline {
            let question = if self.confirming { format!("{} «{}»?", locale::native("Replace"), self.name.trim()) }
                else { locale::native("Save changes to this layout?").to_owned() };
            let detail = if self.confirming { String::new() } else {
                format!("{}\n{}", self.name, locale::native("This layout is shared by HallJoy and Input Overlay."))
            };
            let save = if self.confirming { "Replace" } else { "Save changes" };
            self.question = prompts::layout(ctx, owner, self.confirming,
                ["HallJoy", &question, &detail, locale::native(save), locale::native("Discard changes"), locale::native("Cancel")]).ok();
            self.use_inline = self.question.is_none();
        }
        let answer = self.question.as_ref()?.poll()?;
        self.question = None;
        match answer {
            Ok(choice) => Some(choice),
            Err(_) => {
                self.use_inline = true;
                // Keep the original question for the embedded fallback.
                None::<LayoutAnswer>
            }
        }
    }

    fn answer(&mut self, choice: LayoutAnswer, replace: bool) -> Option<(Intent, bool)> {
        if self.confirming {
            self.confirming = false;
            (choice == LayoutAnswer::Save && replace).then_some((Intent::Save, true))
        } else {
            self.pending.take().filter(|_| choice != LayoutAnswer::Cancel)
                .map(|intent| (intent, choice == LayoutAnswer::Save))
        }
    }

    fn needs_decision(&self, catalog: &Catalog) -> bool {
        if let Some(Intent::Delete(name)) = &self.pending
            && name != &catalog.items[self.source].name
        {
            return false;
        }
        self.pending.is_some() && self.dirty(catalog)
    }

    fn request(&mut self, action: Intent) {
        if self.question.is_some() { return; }
        self.drag = None;
        self.bind = None;
        self.finish();
        self.confirming = false;
        if self.pending.is_none() || matches!(action, Intent::Exit | Intent::CloseMain) {
            self.pending = Some(action);
        }
    }

    #[cfg(target_os = "android")]
    pub(super) fn release_grid(&mut self) {
        self.grid = None;
    }

    pub(super) fn cancel_gesture(&mut self) {
        match self.drag.take() {
            Some(Gesture::Key { .. }) => {
                if let Some(before) = self.checkpoint.take() {
                    self.draft = before;
                }
            }
            Some(Gesture::Pan { origin, .. }) => {
                if let Some(view) = &mut self.view {
                    view.origin = origin;
                }
            }
            Some(Gesture::Line(index, Some(coord))) => {
                if let Some(guide) = self.guides.get_mut(index) {
                    guide.coord = coord;
                }
            }
            Some(Gesture::Line(index, None)) if index < self.guides.len() => {
                self.guides.remove(index);
            }
            _ => {}
        }
    }

    pub(super) fn window_close(&mut self) {
        if self.question.is_some() { return; }
        // A system close while a question is open targets the question.
        if self.confirming || self.pending.is_some() {
            self.confirming = false;
            self.pending = None;
        } else {
            self.request(Intent::Close);
        }
    }

    pub(super) fn on_layout_insert(&mut self, index: usize) {
        if self.source >= index {
            self.source += 1;
        }
        self.picker = Default::default();
    }

    fn select(&mut self, selected: Option<usize>) {
        self.bind = None;
        self.bind_message = None;
        self.undo_field = None;
        self.draft.selected = selected;
        self.generation += 1;
    }
    fn begin(&mut self) {
        if self.checkpoint.is_none() {
            self.checkpoint = Some(self.draft.clone());
        }
    }
    fn finish(&mut self) {
        self.finish_group(None);
    }
    // A continuous edit of one label is one undo operation. The numeric
    // inspector already commits on Enter or blur. Drags have a checkpoint.
    fn finish_group(&mut self, field: Option<egui::Id>) {
        if let Some(old) = self.checkpoint.take()
            && old != self.draft
        {
            if field.is_none() || field != self.undo_field {
                if self.undo.len() >= 64 {
                    self.undo.remove(0);
                }
                self.undo.push(old);
            }
            self.redo.clear();
        }
        self.undo_field = field;
    }
    fn history(&mut self, redo: bool) {
        self.finish();
        let (source, target) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(value) = source.pop() {
            target.push(std::mem::replace(&mut self.draft, value));
            self.select(self.draft.selected);
            self.drag = None;
        }
    }
    fn add(&mut self, copy: bool) {
        if self.draft.keys.len() >= 512 {
            return;
        }
        self.begin();
        let mut key = Key {
            label: "Key".into(),
            row: 0,
            packed_x: None,
            hid: 0,
            rect: [0, 0, 42, 40],
            notch: [0, 0],
        };
        if let Some(i) = self.draft.selected {
            let source = &self.draft.keys[i];
            if copy {
                key = source.clone();
            }
            key.rect[0] = (source.rect[0] + source.rect[2] + self.draft.gap).min(4000);
            key.rect[1] = source.rect[1];
            key.row = source.row;
            key.packed_x = None;
        } else {
            key.rect[1] = self
                .draft
                .keys
                .iter()
                .map(|k| k.rect[1] + k.rect[3] + 6)
                .max()
                .unwrap_or(0)
                .min(4000);
            key.row = (key.rect[1] / 46).min(20);
        }
        self.select(Some(self.draft.keys.len()));
        self.draft.keys.push(key);
        self.draft.arrange();
        self.finish();
        self.view = None;
    }
    fn guide_hit(&self, v: Camera, p: Pos2) -> Option<usize> {
        self.guides
            .iter()
            .position(|g| (v.origin[g.axis] + g.coord as f32 * v.scale - p[g.axis]).abs() <= 4.)
    }
    fn change_rect(
        &self, key: Geometry, delta: Vec2, edges: u8, scale: f32, bypass: bool,
    ) -> Geometry {
        let flags = u32::from(self.precise) * geometry::EXACT
            | u32::from(self.snap) * geometry::GRID | u32::from(bypass) * geometry::BYPASS;
        let mut target = [0; 2];
        for a in 0..2 {
            let far = edges & (2 << (a * 2)) != 0;
            let position = key.rect[a] + if far { key.rect[a+2] } else { 0 };
            target[a] = position.saturating_add(delta[a].round() as i32);
        }
        key.drag(target, u32::from(edges), flags, scale, &self.guides)
    }

    fn nudge(&mut self, rows: i32, dx: i32, dw: i32) {
        let Some(i) = self.draft.selected else { return };
        if dx != 0 && self.draft.overflow() { return; }
        let k = &self.draft.keys[i];
        let mut start = Geometry { rect: k.rect, row: k.row, notch: k.notch };
        if dx == 0 { start.rect[0] = k.packed_x.unwrap_or(k.rect[0]); }
        let next = start.nudge(rows, dx, dw, self.precise);
        if next == start { return; }
        self.begin();
        if dx != 0 { self.draft.automatic = false; }
        let k = &mut self.draft.keys[i];
        k.rect = next.rect;
        k.row = next.row;
        self.draft.arrange();
        self.finish();
    }

    fn keyboard(&mut self, ui: &Ui) {
        use egui::Key as K;
        if self.bind.is_some() || self.drag.is_some() || self.pending.is_some() || self.confirming
            || !ui.input(|i| i.focused) || ui.ctx().wants_keyboard_input() || egui::Popup::is_any_open(ui.ctx()) {
            return;
        }
        // Process multiple repeats in order, even when the desktop has
        // delivered them in a single redraw. Also accept physical [] on
        // non-US layouts without intercepting text being typed in fields.
        ui.input_mut(|input| input.events.retain(|event| {
            let egui::Event::Key { key, physical_key, pressed: true, modifiers, .. } = event else { return true; };
            if modifiers.alt { return true; }
            if modifiers.command {
                match key {
                    K::R => self.request(Intent::Reload),
                    K::Z => self.history(modifiers.shift),
                    K::Y => self.history(true),
                    _ => return true,
                }
            } else if self.draft.selected.is_some() && self.pending.is_none() {
                let step = if modifiers.shift { 4 } else { 1 };
                match physical_key.unwrap_or(*key) {
                    K::ArrowLeft => self.nudge(0, -step, 0),
                    K::ArrowRight => self.nudge(0, step, 0),
                    K::ArrowUp => self.nudge(-1, 0, 0),
                    K::ArrowDown => self.nudge(1, 0, 0),
                    K::OpenBracket | K::OpenCurlyBracket => self.nudge(0, 0, -step),
                    K::CloseBracket | K::CloseCurlyBracket => self.nudge(0, 0, step),
                    _ => return true,
                }
            } else { return true; }
            false
        }));
    }
    fn input(&mut self, ui: &Ui, response: &egui::Response, v: &mut Camera) {
        let p = ui.input(|i| i.pointer.clone());
        let Some(at) = p.interact_pos().or_else(|| p.latest_pos()) else {
            if (!p.any_down() || !ui.input(|i| i.focused)) && self.drag.take().is_some() {
                self.finish();
            }
            return;
        };
        if !ui.input(|i| i.focused) {
            self.drag = None;
            self.bind = None;
            self.finish();
            return;
        }
        let area = v.area;
        let inside = area.contains(at);
        let hovering = response.hovered() && self.drag.is_none();
        if hovering && inside {
            let y = ui.input_mut(|i| {
                i.smooth_scroll_delta = Vec2::ZERO;
                i.raw_scroll_delta.y
            });
            if y != 0. {
                v.zoom(at, v.scale * 1.15_f32.powf(y / 40.));
            }
        }
        let edges = if inside {
            self.draft
                .selected
                .map_or(0, |i| v.edges(&self.draft.keys[i], at, self.precise))
        } else {
            0
        };
        let line = if inside && edges == 0 {
            self.guide_hit(*v, at)
        } else {
            None
        };
        if hovering {
            let cursor = match edges {
                1 | 2 => CursorIcon::ResizeHorizontal,
                4 | 8 => CursorIcon::ResizeVertical,
                5 | 10 => CursorIcon::ResizeNwSe,
                6 | 9 => CursorIcon::ResizeNeSw,
                _ if line.is_some() => CursorIcon::Grab,
                _ if !inside => CursorIcon::Crosshair,
                _ if self.draft.keys.iter().any(|k| v.hit(k, at)) => CursorIcon::Move,
                _ => CursorIcon::Default,
            };
            ui.ctx().set_cursor_icon(cursor);
            if p.primary_pressed() {
                if !inside {
                    if self.guides.len() < 64 && (at.x < area.left()) != (at.y < area.top()) {
                        self.drag = Some(Gesture::Line(self.guides.len(), None));
                        self.guides.push(Guide {
                            axis: usize::from(at.y < area.top()),
                            coord: 0,
                        });
                    }
                } else if let Some(i) = line {
                    self.drag = Some(Gesture::Line(i, Some(self.guides[i].coord)));
                } else {
                    let hit = if edges != 0 {
                        self.draft.selected
                    } else {
                        self.draft.keys.iter().rposition(|k| v.hit(k, at))
                    };
                    self.select(hit);
                    if let Some(i) = hit && !self.draft.overflow() {
                        self.begin();
                        let k = &self.draft.keys[i];
                        self.drag = Some(Gesture::Key {
                            start: at,
                            original: k.rect,
                            row: k.row,
                            notch: k.notch,
                            edges,
                        });
                    }
                }
            } else if inside && p.button_pressed(PointerButton::Secondary) {
                self.drag = Some(Gesture::Pan {
                    start: at,
                    origin: v.origin,
                });
            }
        }
        if let Some(drag) = self.drag {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            let mut done = !p.primary_down();
            match drag {
                Gesture::Pan { start, origin } => {
                    done = !p.button_down(PointerButton::Secondary);
                    v.origin = origin + (at - start);
                    if done
                        && response.secondary_clicked()
                        && let Some(id) = line
                    {
                        self.guides.remove(id);
                    }
                }
                Gesture::Line(id, _) => {
                    let g = &mut self.guides[id];
                    g.coord = ((at[g.axis] - v.origin[g.axis]) / v.scale)
                        .round()
                        .clamp(0., 4600.) as i32;
                    if done && !inside {
                        self.guides.remove(id);
                    }
                }
                Gesture::Key {
                    start,
                    original,
                    row,
                    notch,
                    edges,
                } => {
                    if let Some(i) = self.draft.selected {
                        let initial = Geometry { rect: original, row, notch };
                        let next = if at == start { initial } else {
                            self.change_rect(initial, (at - start) / v.scale, edges,
                                v.scale, ui.input(|i| i.modifiers.alt))
                        };
                        if initial != next && self.draft.automatic {
                            self.draft.automatic = false;
                            self.draft.arrange();
                        }
                        self.draft.keys[i].row = next.row;
                        self.draft.keys[i].rect = next.rect;
                    }
                }
            }
            if done {
                self.drag = None;
                self.finish();
            }
        }
    }
    fn grid(&mut self, p: &egui::Painter, v: Camera) {
        let dpi = p.ctx().pixels_per_point();
        let delta = (v.origin - v.area.min) * dpi;
        let view = View {
            scale: v.scale * dpi,
            x: delta.x,
            y: delta.y,
        };
        let [w, h] = [v.area.width(), v.area.height()].map(|n| (n * dpi).round() as usize);
        if w == 0
            || h == 0
            || w.saturating_mul(h) > 16777216
        {
            p.rect_filled(v.area, 0., Color32::from_rgb(28, 28, 30));
            return;
        }
        if !self
            .grid
            .as_ref()
            .is_some_and(|(size, old, _)| *size == [w, h] && *old == view)
        {
            let mut data = vec![0; w * h];
            if !canvas::raster(
                &mut data,
                w,
                h,
                view,
                canvas::halljoy_editor_grid_style(view.scale),
            ) {
                return;
            }
            let pixels = data
                .into_iter()
                .map(|argb| {
                    let [_, r, g, b] = argb.to_be_bytes();
                    Color32::from_rgb(r, g, b)
                })
                .collect();
            let image = egui::ColorImage::new([w, h], pixels);
            let texture =
                images::Image::load(p.ctx(),"HallJoy layout grid",image,egui::TextureOptions::NEAREST);
            self.grid = Some(([w, h], view, texture));
        }
        if let Some((_, _, texture)) = &self.grid {
            texture.view().paint(p,v.area,Color32::WHITE);
        }
    }
    fn next_overlap(&mut self) {
        let Some(i) = self.conflicts.next(self.draft.selected) else { return };
        self.select(Some(i));
        if let Some(view) = &mut self.view {
            let bounds = view.rect(&self.draft.keys[i]);
            if !view.area.contains_rect(bounds) {
                view.origin += view.area.center() - bounds.center();
            }
        }
    }

    fn canvas(&mut self, ui: &mut Ui, size: Vec2, depths: Option<&[f32]>) {
        let (outer, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let area = Rect::from_min_max(outer.min + Vec2::splat(32.), outer.max);
        if area.width() < 8. || area.height() < 8. {
            self.conflicts.update(&self.draft.keys, self.initial_name == crate::layouts::checks::HERO_NAME);
            return;
        }
        let mut v = self
            .view
            .unwrap_or_else(|| Camera::fit(area, &self.draft.keys));
        if area != v.area {
            v.origin += area.center() - v.area.center();
            v.area = area;
        }
        self.input(ui, &response, &mut v);
        self.conflicts.update(&self.draft.keys, self.initial_name == crate::layouts::checks::HERO_NAME);
        self.view = Some(v);
        let p = ui.painter().with_clip_rect(ui.clip_rect().intersect(outer));
        p.rect_filled(outer, 0., PANEL);
        self.grid(&p, v);
        let px = 1. / ui.ctx().pixels_per_point();
        let mut step = 1;
        while step as f32 * v.scale < 8. {
            step *= 5;
        }
        for a in 0..2 {
            let first = ((area.min[a] - v.origin[a]) / v.scale / step as f32).ceil() as i32;
            let count = (area.size()[a] / v.scale / step as f32).ceil() as i32;
            for i in first..=first + count {
                let mut from = area.min;
                from[a] = v.origin[a] + (i * step) as f32 * v.scale;
                if from[a] > area.max[a] {
                    continue;
                }
                let mut tick = from;
                tick[1 - a] -= if i % 5 == 0 { 9. } else { 4. };
                p.line_segment([tick, from], Stroke::new(px, widgets::MUTED));
                if i % 5 == 0 {
                    let mut center = from;
                    center[1 - a] -= 20.;
                    let bounds = Rect::from_center_size(
                        center,
                        if a == 0 {
                            Vec2::new(40., 18.)
                        } else {
                            Vec2::new(30., 16.)
                        },
                    );
                    paint_caption(
                        &p,
                        bounds,
                        &(i * step).to_string(),
                        11.,
                        widgets::MUTED,
                        CENTER_CAPTION,
                    );
                }
            }
        }
        let p = p.with_clip_rect(p.clip_rect().intersect(area));
        for (i, key) in self.draft.keys.iter().enumerate() {
            let base = v.rect(key);
            let r = base.shrink2(Vec2::new(px.min(base.width() * 0.1), px.min(base.height() * 0.1)));
            if !p.clip_rect().intersects(r.expand(4. * px)) {
                continue;
            }
            let selected = Some(i) == self.draft.selected;
            let fill = if selected {
                ACCENT.gamma_multiply(0.82)
            } else {
                Color32::from_rgba_unmultiplied(48, 48, 52, 230)
            };
            let line = if selected {
                Stroke::new(2. * px, Color32::from_gray(245))
            } else if self.conflicts.contains(i) {
                Stroke::new(2. * px, Color32::from_rgb(255, 185, 65))
            } else {
                Stroke::new(px, Color32::from_gray(74))
            };
            if selected && matches!(self.drag, Some(Gesture::Key { .. })) {
                let guide = Stroke::new(px, ACCENT.gamma_multiply(130. / 255.));
                for x in [r.left(), r.right()] {
                    p.extend(egui::Shape::dashed_line(&[pos(x, area.top()), pos(x, area.bottom())], guide, 3.*px, 3.*px));
                }
                for y in [r.top(), r.bottom()] {
                    p.extend(egui::Shape::dashed_line(&[pos(area.left(), y), pos(area.right(), y)], guide, 3.*px, 3.*px));
                }
            }
            let mut caption = r;
            let depth = live_depth(depths, key.hid);
            let paint = |part: Rect| {
                p.rect_filled(part, 0., fill);
                if depth > 0.001 {
                    let end = (r.top() + depth * r.height()).min(part.bottom());
                    if end > part.top() {
                        p.rect_filled(Rect::from_min_max(part.min, pos(part.right(), end)), 0.,
                            ACCENT.gamma_multiply(140. / 255.));
                    }
                }
            };
            let notched = key.notch[0] > 0 && key.notch[1] > 0;
            let cut = r.min + Vec2::new(
                r.width() * key.notch[0] as f32 / key.rect[2] as f32,
                r.height() * key.notch[1] as f32 / key.rect[3] as f32,
            );
            if notched {
                paint(Rect::from_min_max(r.min, pos(r.right(), cut.y)));
                paint(Rect::from_min_max(cut, r.max));
                p.add(egui::Shape::closed_line(
                    vec![
                        r.min,
                        r.right_top(),
                        r.max,
                        pos(cut.x, r.bottom()),
                        cut,
                        pos(r.left(), cut.y),
                    ],
                    line,
                ));
                caption.min.x = cut.x;
            } else {
                paint(r);
                p.rect_stroke(r, 0., line, egui::StrokeKind::Inside);
            }
            if selected && r.width() >= 16.*px && r.height() >= 16.*px {
                for pt in [
                    r.left_top(),
                    r.center_top(),
                    r.right_top(),
                    r.left_center(),
                    r.right_center(),
                    r.left_bottom(),
                    r.center_bottom(),
                    r.right_bottom(),
                ] {
                    if (!self.precise && pt.y == r.top()) || (notched && pt.x == r.left() && pt.y >= cut.y) {
                        continue;
                    }
                    p.rect_filled(
                        Rect::from_center_size(pt, Vec2::splat(6. * px)),
                        0.,
                        widgets::TEXT,
                    );
                }
            }
            if caption.height() >= 9. && caption.width() >= 6. {
                let ink = if selected {
                    Color32::from_gray(12)
                } else {
                    widgets::TEXT
                };
                paint_caption(
                    &p,
                    caption.shrink(2.),
                    &key.label,
                    (13. * v.scale).clamp(8., 20.),
                    ink,
                    CENTER_CAPTION,
                );
            }
        }
        for g in &self.guides {
            let mut a = area.min;
            let mut b = area.max;
            a[g.axis] = v.origin[g.axis] + v.scale * g.coord as f32;
            b[g.axis] = a[g.axis];
            p.line_segment(
                [a, b],
                Stroke::new(px, Color32::from_rgba_unmultiplied(85, 190, 215, 170)),
            );
        }
    }
    fn inspector(&mut self, ui: &mut Ui, typing: &mut Vec<egui::Id>, depths: Option<&[f32]>) -> bool {
        let mut start = false;
        let now = ui.input(|i| i.time);
        let width = ui.available_width();
        if self.conflicts.pairs == 0 {
            label(ui, tr("Key properties"));
        } else {
            // Keep the header height stable while a numeric field is being dragged.
            let title = tr("Overlapping pairs: {0}").replace("{0}", &self.conflicts.pairs.to_string());
            let bounds = widgets::row(ui, 20.);
            if widgets::button(ui, bounds, "next_overlap", &title, true) {
                self.next_overlap();
                ui.ctx().request_repaint();
            }
        }
        let overflow = self.draft.overflow();
        if overflow {
            widgets::ink_label(ui, tr("Automatic spacing exceeds the editable range.\nReduce spacing before dragging keys."),
                Color32::LIGHT_RED);
        }
        if let Some(i) = self.draft.selected {
            let id = ui.id().with(("key-fields", self.generation));
            let key = &mut self.draft.keys[i];
            let before = key.clone();
            label(ui, tr("Label"));
            let label_field = fields::text_field(
                ui,
                typing,
                id.with("label"),
                &mut key.label,
                tr("Label"),
                width,
            );
            let mut hid = key.hid as i32;
            ui.horizontal_wrapped(|ui| {
                label(ui, "HID");
                fields::integer(ui, typing, id.with("hid"), &mut hid, 0..=65535);
            });
            key.hid = hid as u16;
            for (a, text) in [
                "X (px)",
                if self.precise { "Y (px)" } else { "Row" },
                "Width (px)",
                "Height (px)",
                "Inset",
                "Top arm",
            ]
            .into_iter()
            .enumerate()
            {
                ui.horizontal_wrapped(|ui| {
                    label(ui, tr(text));
                    if a == 1 && !self.precise {
                        let mut row = key.row + 1;
                        fields::integer(ui, typing, id.with((a, false)), &mut row, 1..=21);
                        if row - 1 != key.row {
                            key.rect[1] = (key.rect[1] + (row - 1 - key.row) * geometry::PITCH).clamp(0, 4000);
                            key.row = row - 1;
                        }
                    } else if a == 0 && overflow {
                        label(ui, key.rect[0].to_string());
                    } else if a < 4 {
                        let range=if a < 2 { 0..=4000 } else { geometry::resize_minimum(key.rect[a])..=600 };
                        fields::integer(
                            ui,
                            typing,
                            id.with((a, true)),
                            &mut key.rect[a],
                            range,
                        );
                    } else {
                        let max = key.rect[a - 2] - 1;
                        fields::integer(ui, typing, id.with(a), &mut key.notch[a - 4], 0..=max);
                        key.notch[a - 4] = key.notch[a - 4].min(max);
                    }
                });
            }
            if ui.add_enabled_ui(depths.is_some(), |ui| {
                fixed_button(ui, if self.bind.is_some() {
                    "Press Physical Key..."
                } else { "Bind Physical Key" }, width, 30.)
            }).inner {
                if self.bind.take().is_some() {
                    self.bind_message = Some(("Bind cancelled.", now + 1.2));
                } else {
                    start = true;
                    self.bind_message = None;
                }
            }
            if self.bind.is_some() && (depths.is_none() || ui.input(|i| i.key_pressed(egui::Key::Escape))) {
                self.bind = None;
                self.bind_message = Some(("Bind cancelled.", now + 1.2));
            }
            if let Some(next) = self.bind.as_ref().and_then(|ticket| ticket.get()) {
                self.bind = None;
                let message = if next != 0 {
                    key.hid = next;
                    "Key assigned. Press it to test."
                } else { "Bind cancelled." };
                self.bind_message = Some((message, now + 1.2));
            }
            if self.bind.is_some() || start {
                label(ui, tr("Waiting for key press..."));
            } else if let Some((text, until)) = self.bind_message && now < until {
                label(ui, tr(text));
                ui.ctx().request_repaint_after(Duration::from_secs_f64(until - now));
            } else if key.hid == 0 {
                label(ui, tr("No physical key assigned"));
            } else {
                let pct = (live_depth(depths, key.hid) * 1000.).round() as u32 / 10;
                label(ui, tr("Key assigned  |  Press depth: %u%%")
                    .replace("%u", &pct.to_string()).replace("%%", "%"));
            }
            if *key != before && self.drag.is_none() {
                let group = (key.label != before.label && label_field.has_focus()).then_some(label_field.id);
                let manual_x = key.rect[0] != before.rect[0];
                let mut old = self.draft.clone();
                old.keys[i] = before;
                self.checkpoint = Some(old);
                if manual_x { self.draft.automatic = false; }
                self.draft.arrange();
                self.finish_group(group);
            }
            if !label_field.has_focus() { self.undo_field = None; }
            ui.horizontal_wrapped(|ui| {
                if fixed_button(ui, "Duplicate", 84., 30.) {
                    self.add(true);
                }
                if ui
                    .add_enabled_ui(self.draft.keys.len() > 1, |ui| {
                        fixed_button(ui, "Delete Selected", 84., 30.)
                    })
                    .inner
                {
                    self.begin();
                    self.draft.keys.remove(i);
                    self.select(Some(i.min(self.draft.keys.len() - 1)));
                    self.draft.arrange();
                    self.finish();
                }
            });
        } else {
            label(
                ui,
                tr(
                    "Select a key on the canvas to edit it.\n\nDrag to move it, or enter exact dimensions here.",
                ),
            );
        }
        ui.add_space(8.);
        label(ui, tr("Canvas & spacing"));
        if fixed_button(
            ui,
            if self.precise {
                "Vertical: exact pixels"
            } else {
                "Vertical: keyboard rows"
            },
            width,
            30.,
        ) {
            self.precise = !self.precise;
        }
        if fixed_button(
            ui,
            if self.snap {
                "Snap to 8 px: On"
            } else {
                "Snap to 8 px: Off"
            },
            width,
            30.,
        ) {
            self.snap = !self.snap;
        }
        if fixed_button(
            ui,
            if self.draft.automatic {
                "Auto spacing: On"
            } else {
                "Auto spacing: Off"
            },
            width,
            30.,
        ) {
            self.begin();
            self.draft.automatic = !self.draft.automatic;
            self.draft.arrange();
            self.finish();
        }
        let mut gap = self.draft.gap;
        ui.add_enabled_ui(self.draft.automatic, |ui| {
            ui.horizontal_wrapped(|ui| {
                label(ui, tr("Uniform gap"));
                fields::integer(ui, typing, ui.id().with("uniform-gap"), &mut gap, 0..=120);
            });
        });
        if gap != self.draft.gap {
            self.begin();
            self.draft.gap = gap;
            self.draft.arrange();
            self.finish();
        }
        start
    }
}

fn live_depth(depths: Option<&[f32]>, hid: u16) -> f32 {
    if hid == 0 { return 0.; }
    depths.and_then(|d| d.get(usize::from(hid))).copied()
        .filter(|v| v.is_finite()).unwrap_or_default().clamp(0., 1.)
}
impl App {
    // A session query cannot wait for an interactive save/discard choice.
    // Use the ordinary collision checks and atomic writer. Keep the editor
    // and its pending intent intact if the draft cannot be saved.
    #[cfg(not(target_os = "android"))]
    pub(super) fn prepare_logoff(&mut self, ctx: &egui::Context) -> io::Result<()> {
        self.store.flush()?;
        if let Some(edit) = self.edit.as_mut() {
            edit.cancel_gesture();
            let dirty = edit.dirty(&self.catalog);
            self.resolve_editor(ctx, Intent::Close, dirty)?;
        }
        // A failed placement update alone must not veto an OS logoff.
        if let Err(error) = self.save_session() {
            self.result(Err(error));
        }
        Ok(())
    }

    pub(super) fn confirm_editor_exit(&mut self, ctx: &egui::Context, force_exit: bool) -> bool {
        let Some(edit) = &mut self.edit else { return false; };
        if edit.question.is_some() { return true; }
        if !edit.dirty(&self.catalog) {
            self.edit = None;
            return false;
        }
        edit.request(if force_exit { Intent::Exit } else { Intent::CloseMain });
        ctx.send_viewport_cmd_to(egui::ViewportId::from_hash_of("halljoy-layout-editor"),
            egui::ViewportCommand::Focus);
        ctx.request_repaint();
        true
    }

    fn resolve_editor(&mut self, ctx: &egui::Context, intent: Intent, save: bool) -> io::Result<()> {
        let Some(mut edit) = self.edit.take() else { return Ok(()); };
        let original = self.catalog.items[edit.source].name.clone();
        let overlay = edit.overlay;
        if save {
            let mut layout = self.catalog.items[edit.source].clone();
            layout.keys.clone_from(&edit.draft.keys);
            layout.options.automatic = edit.draft.automatic;
            layout.options.gap = edit.draft.gap;
            let name = edit.name.trim().to_owned();
            let replace = name == original;
            let result = if replace {
                self.replace_layout(edit.source, &layout)
            } else {
                self.insert_layout(&layout, &name).map(|_| ())
            };
            if let Err(error) = result {
                self.edit = Some(edit);
                return Err(error);
            }
            let Some(index) = self.catalog.index(&name) else {
                self.edit = Some(edit);
                return Err(invalid("Layout is no longer available."));
            };
            edit.source = index;
            edit.initial_name = name.clone();
            edit.name = name;
            edit.bind = None;
            edit.picker = Default::default();
        }
        match intent {
            Intent::Save => self.edit = Some(edit),
            Intent::Close => {}
            Intent::Create { name, brand } => {
                // A discarded draft must not leak into a newly created preset.
                let mut copy = self.catalog.items[edit.source].clone();
                copy.brand = brand;
                match self.insert_layout(&copy, &name) {
                    Ok(index) => self.edit = Some(LayoutEdit::new(index, &self.catalog, overlay)),
                    Err(error) => {
                        self.edit = Some(edit);
                        return Err(error);
                    }
                }
            }
            Intent::Delete(name) => {
                let removed = match self.delete_layout(&name) {
                    Ok(index) => index,
                    Err(error) => {
                        self.edit = Some(edit);
                        return Err(error);
                    }
                };
                if removed == edit.source {
                    let next = removed.min(self.catalog.items.len() - 1);
                    self.edit = Some(LayoutEdit::new(next, &self.catalog, overlay));
                } else {
                    if edit.source > removed { edit.source -= 1; }
                    edit.picker = Default::default();
                    self.edit = Some(edit);
                }
            }
            Intent::Switch(name) => {
                if let Some(index) = self.catalog.index(&name) {
                    self.edit = Some(LayoutEdit::new(index, &self.catalog, overlay));
                } else {
                    self.edit = Some(edit);
                    return Err(invalid("Layout is no longer available."));
                }
            }
            Intent::Reload => {
                let current = &self.catalog.items[edit.source];
                if let Some(source) = &current.disk {
                    let path = self.store.root.join(halljoy_mapping::profile_files::LAYOUTS_DIR).join(&source.file);
                    match Layout::load(&path) {
                        Ok(loaded) => {
                            self.catalog.items[edit.source] = loaded;
                            self.catalog_changed(edit.source == self.layout);
                        }
                        Err(error) => {
                            self.edit = Some(edit);
                            return Err(error);
                        }
                    }
                }
                self.edit = Some(LayoutEdit::new(edit.source, &self.catalog, overlay));
            }
            Intent::CloseMain | Intent::Exit => {
                self.shell.exiting = intent == Intent::Exit;
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
            }
        }
        self.notice = None;
        ctx.request_repaint();
        Ok(())
    }

    fn finish_editor_action(&mut self, ctx: &egui::Context, intent: Intent, write: bool) {
        let result = self.resolve_editor(ctx, intent, write);
        if let Some(editor) = &mut self.edit {
            editor.error = result.as_ref().err().map(|e| e.to_string());
        }
        self.result(result);
        ctx.request_repaint();
    }

    pub(super) fn layout_editor(&mut self, ui: &mut Ui) {
        let locked = self.locked_layout();
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        let mut save = false;
        if edit.confirming || edit.pending.is_some() {
            ui.disable();
        }
        if !ui.input(|i| i.focused) {
            edit.bind = None;
        }
        edit.keyboard(ui);
        let mut close = false;
        if let Some(action) = edit.picker.editor(ui, &mut self.typing, &self.catalog, edit.source, locked) {
            use layout_picker::Action;
            match action {
                Action::Select(name) => {
                    if self.catalog.index(&name).is_some_and(|next| next != edit.source) {
                        edit.request(Intent::Switch(name));
                    }
                }
                Action::Create { name, brand } => edit.request(Intent::Create { name, brand }),
                Action::Delete(name) => edit.request(Intent::Delete(name)),
            }
        }
        if let Some(error) = &edit.error {
            widgets::ink_label(ui, error, Color32::LIGHT_RED);
        }
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled_ui(!edit.undo.is_empty(), |ui| {
                    fixed_button(ui, "Undo", 64., 32.)
                })
                .inner
            {
                edit.history(false);
            }
            if ui
                .add_enabled_ui(!edit.redo.is_empty(), |ui| {
                    fixed_button(ui, "Redo", 64., 32.)
                })
                .inner
            {
                edit.history(true);
            }
            if fixed_button(ui, "Fit to window", 102., 32.) {
                edit.view = None;
            }
            if fixed_button(ui, "Add Key", 88., 32.) {
                edit.add(false);
            }
            save = ui.add_enabled_ui(edit.dirty(&self.catalog), |ui| {
                fixed_button(ui, "Save Changes", 116., 32.)
            }).inner;
            close = fixed_button(ui, "Cancel", 82., 32.);
            Self::field(ui, &mut self.typing, &mut edit.name, "Custom layout name");
        });
        if let Some((_, text)) = &self.notice {
            widgets::ink_label(ui, text, Color32::LIGHT_RED);
        }
        ui.add_space(10.);
        let w = ui.available_width();
        let inspector = (2. * measure(ui, tr("Delete Selected")).max(measure(ui, tr("Duplicate")))
            + 52.)
            .max(264.)
            .min((w / 2.).max(264.));
        let stacked = w < inspector + 270.;
        let size = Vec2::new(
            if stacked { w } else { w - inspector - 24. },
            if stacked {
                260.
            } else {
                (ui.available_height().min(ui.ctx().content_rect().height()) - 56.).max(490.)
            },
        );
        let (_, outer) = ui.allocate_space(Vec2::new(w, size.y));
        let mut canvas =
            ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(outer.min, size)));
        let depths = self.live.depths.as_ref().map(|d| d.as_slice());
        edit.canvas(&mut canvas, size, depths);
        let start = if stacked {
            edit.inspector(ui, &mut self.typing, depths)
        } else {
            let mut side = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(
                pos(outer.right() - inspector, outer.top()),
                outer.max,
            )));
            let start = edit.inspector(&mut side, &mut self.typing, depths);
            ui.expand_to_include_rect(side.min_rect());
            start
        };
        if start && edit.draft.selected.is_some() {
            let extended = edit.draft.keys.iter().map(|key| key.hid).filter(|&key| key >= 256).collect();
            match self.engine.bind_physical(extended) {
                Ok(ticket) => edit.bind = Some(ticket),
                Err(_) => edit.bind_message = Some(("Bind cancelled.", ui.input(|i| i.time) + 1.2)),
            }
            ui.ctx().request_repaint();
        }
        ui.horizontal_wrapped(|ui| {
            widgets::ink_label(ui, edit.draft.hint(), widgets::MUTED);
            if let Some(view) = &mut edit.view {
                label(ui, format!("{:.0}%", view.scale * 100.));
                if fixed_button(ui, "100%", 80., 30.) {
                    view.zoom(view.area.center(), 1.);
                }
            }
            if fixed_button(ui, "Reload saved", inspector, 30.) {
                edit.request(Intent::Reload);
            }
            label(ui, tr(if edit.dirty(&self.catalog) { "Unsaved changes" } else { "All changes saved" }));
        });
        let original = &self.catalog.items[edit.source];
        let replace = edit.name.trim() == original.name;
        if close { edit.request(Intent::Close); }
        if save && replace && edit.pending.is_none() {
            edit.confirming = true;
            save = false;
        }
        let mut resolve = None;
        if edit.confirming || edit.needs_decision(&self.catalog) {
            let mut answer = edit.native_question(ui.ctx());
            if edit.question.is_some() { return; }
            if answer.is_none() && edit.confirming {
                let prompt = egui::Modal::new(egui::Id::new("overwrite-layout")).show(ui.ctx(), |ui| {
                    label(ui, format!("{} «{}»?", tr("Replace"), original.name));
                    ui.horizontal_wrapped(|ui| {
                        prefer_cancel(ui, &["Replace"]);
                        if fixed_button(ui, "Replace", 100., 28.) { answer = Some(LayoutAnswer::Save); }
                        if fixed_button(ui, "Cancel", 100., 28.) { answer = Some(LayoutAnswer::Cancel); }
                    });
                });
                if prompt.should_close() { answer = Some(LayoutAnswer::Cancel); }
            } else if answer.is_none() {
                let prompt = egui::Modal::new(egui::Id::new("layout-unsaved")).show(ui.ctx(), |ui| {
                    ui.set_max_width((ui.ctx().content_rect().width() - 48.).clamp(100., 512.));
                    label(ui, tr("Save changes to this layout?"));
                    label(ui, &edit.name);
                    label(ui, tr("This layout is shared by HallJoy and Input Overlay."));
                    ui.horizontal_wrapped(|ui| {
                        prefer_cancel(ui, &["Save changes", "Discard changes"]);
                        if fixed_button(ui, "Save changes", 152., 32.) { answer = Some(LayoutAnswer::Save); }
                        if fixed_button(ui, "Discard changes", 168., 32.) { answer = Some(LayoutAnswer::Discard); }
                        if fixed_button(ui, "Cancel", 136., 32.) { answer = Some(LayoutAnswer::Cancel); }
                    });
                });
                if prompt.should_close() { answer = Some(LayoutAnswer::Cancel); }
            }
            if let Some(choice) = answer {
                resolve = edit.answer(choice, replace);
                ui.ctx().request_repaint();
            }
        } else if edit.pending.is_some() {
            resolve = edit.pending.take().map(|action| (action, false));
        } else if save {
            resolve = Some((Intent::Save, true));
        }
        if let Some((action, write)) = resolve {
            self.finish_editor_action(ui.ctx(), action, write);
        }
    }
}
#[cfg(test)]
pub(super) fn exercise_editor(app: &mut App, ctx: &egui::Context) {
    // The test already has a saved custom layout externally modified by
    // another program. Do not lose that change or a dirty inspector draft.
    let index = app.catalog.index("AA Overlay").unwrap();
    let path = app.store.root.join("layouts/AA Overlay.ini");
    let disk = Layout::file_bytes(&path).unwrap();
    for overlay in [false, true] {
        let mut candidate = LayoutEdit::new(index, &app.catalog, overlay);
        let clean = candidate.window_title(&app.catalog);
        assert!(clean.contains(&app.catalog.items[index].label));
        candidate.draft.keys[0].label = "Draft".to_owned();
        assert_eq!(candidate.window_title(&app.catalog), format!("{clean} - {}", tr("Unsaved changes")));
        candidate.window_close();
        candidate.window_close();
        assert!(candidate.pending.is_none());
        assert_eq!(candidate.draft.keys[0].label, "Draft");
        candidate.window_close();
        app.edit = Some(candidate);
        let draw = |app: &mut App, events| {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(420., 380.))),
                events, ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.layout_editor(ui));
            });
        };
        for key in [egui::Key::Escape, egui::Key::Enter] {
            for _ in 0..3 { draw(app, vec![]); }
            assert!(app.edit.as_ref().unwrap().pending.is_some());
            draw(app, vec![egui::Event::Key { key, physical_key: None, pressed: true,
                repeat: false, modifiers: egui::Modifiers::NONE }]);
            let current = app.edit.as_mut().expect("cancel keeps the editor");
            assert!(current.pending.is_none(), "close dialog handled {key:?}");
            assert_eq!(current.draft.keys[0].label, "Draft");
            assert_eq!(Layout::file_bytes(&path).unwrap(), disk);
            current.window_close();
        }
    }
    let mut edit = LayoutEdit::new(index, &app.catalog, true);
    edit.draft.keys[0].label = "Uncommitted".into();
    edit.window_close();
    assert_eq!(edit.pending, Some(Intent::Close));
    app.edit = Some(edit);
    assert!(app.confirm_editor_exit(ctx, false));
    assert_eq!(app.edit.as_mut().unwrap().pending.take(), Some(Intent::CloseMain));
    assert!(app.confirm_editor_exit(ctx, true));
    assert_eq!(app.edit.as_mut().unwrap().pending.take(), Some(Intent::Exit));
    assert!(app.resolve_editor(ctx, Intent::Exit, true).is_err());
    assert_eq!(app.edit.as_ref().unwrap().draft.keys[0].label, "Uncommitted");
    assert_eq!(Layout::file_bytes(&path).unwrap(), disk);
    assert!(!app.shell.exiting);
    app.resolve_editor(ctx, Intent::Reload, false).unwrap();
    let edit = app.edit.as_mut().unwrap();
    assert!(!edit.dirty(&app.catalog));
    assert_eq!(edit.draft.keys[0].label, "Overlay only");
    edit.draft.keys[0].label = "Saved through editor".into();
    app.resolve_editor(ctx, Intent::Save, true).unwrap();
    assert_eq!(Layout::load(&path).unwrap().keys[0].label, "Saved through editor");
    let edit = app.edit.as_mut().unwrap();
    assert!(!edit.dirty(&app.catalog));
    // Saving a new earlier name reorders the catalog. Resolve the intended
    // next layout by name, never by its previous array index.
    edit.name = "AAA Copy".into();
    edit.draft.keys[0].label = "Independent".into();
    app.resolve_editor(ctx, Intent::Switch("ZZ Main".into()), true).unwrap();
    let edit = app.edit.as_ref().unwrap();
    assert_eq!(edit.source, app.catalog.index("ZZ Main").unwrap());
    assert_eq!(app.catalog.items[app.layout].name, "ZZ Main");
    assert_eq!(app.catalog.items[app.catalog.index("AAA Copy").unwrap()].keys[0].label, "Independent");
    assert_eq!(Layout::load(&path).unwrap().keys[0].label, "Saved through editor");
    assert!(!app.confirm_editor_exit(ctx, false));
    assert!(app.edit.is_none());
}

#[cfg(test)]
mod tests {
    use super::*;
    fn layout() -> Catalog {
        Catalog {
            warnings: vec![],
            items: vec![Layout {
                disk: None,
                options: Default::default(),
                name: "Original".into(),
                label: "Original".into(),
                brand: "Other".into(),
                keys: vec![Key {
                    label: "Enter".into(),
                    hid: 40,
                    row: 1,
                    packed_x: None,
                    rect: [46, 46, 54, 86],
                    notch: [10, 40],
                }],
            }],
        }
    }
    #[cfg(not(target_os = "android"))]
    #[test]
    fn logoff_keeps_an_unsaved_draft_on_conflict_and_retries_without_a_prompt() {
        let temp = isolated::Directory::new().unwrap();
        let mut app = temp.window().unwrap();
        let ctx = egui::Context::default();
        let base = app.catalog.items[app.layout].clone();
        let first = app.insert_layout(&base, "First keyboard").unwrap();
        let mut edit = LayoutEdit::new(first, &app.catalog, true);
        edit.name = base.name.clone();
        edit.draft.keys[0].label = "Changed".to_string();
        edit.request(Intent::Reload);
        app.edit = Some(edit);
        assert!(app.prepare_logoff(&ctx).is_err());
        let draft = app.edit.as_mut().unwrap();
        assert_eq!(draft.draft.keys[0].label, "Changed");
        assert_eq!(draft.pending, Some(Intent::Reload));
        assert!(draft.question.is_none());
        draft.name = "Logoff copy".into();
        app.prepare_logoff(&ctx).unwrap();
        assert!(app.edit.is_none());
        let path = temp.path.join(halljoy_mapping::profile_files::LAYOUTS_DIR);
        let saved = Layout::load(&path.join("Logoff copy.ini")).unwrap();
        assert_eq!(saved.keys[0].label, "Changed");
        let unchanged = Layout::load(&path.join("First keyboard.ini")).unwrap();
        assert_eq!(unchanged.keys[0].label, base.keys[0].label);
        assert_eq!(app.catalog.items[app.layout].name, base.name);
        // Repeated end messages must not save a new override for a clean editor.
        let count = std::fs::read_dir(&path).unwrap().count();
        app.edit = Some(LayoutEdit::new(app.layout, &app.catalog, false));
        app.prepare_logoff(&ctx).unwrap();
        app.prepare_logoff(&ctx).unwrap();
        assert!(app.edit.is_none());
        assert_eq!(std::fs::read_dir(path).unwrap().count(), count);
    }

    #[test]
    fn overlap_navigation_pans_without_editing_the_layout() {
        let mut catalog = layout();
        let other = catalog.items[0].keys[0].clone();
        catalog.items[0].keys.push(other);
        let mut edit = LayoutEdit::new(0, &catalog, false);
        edit.view = Some(Camera {
            origin: pos(-700., -400.),
            scale: 1.,
            area: Rect::from_min_size(pos(0., 0.), Vec2::new(300., 200.)),
        });
        edit.conflicts.update(&edit.draft.keys, false);
        for i in [0, 1, 0] {
            edit.next_overlap();
            assert_eq!(edit.draft.selected, Some(i));
            let view = edit.view.unwrap();
            assert!(view.area.contains_rect(view.rect(&edit.draft.keys[i])));
            assert!(!edit.dirty(&catalog));
            assert!(edit.undo.is_empty());
        }
    }

    #[test]
    fn editor_hints_follow_spacing_and_undo() {
        let mut edit = LayoutEdit::new(0, &layout(), false);
        edit.draft.automatic = false;
        let manual = tr("Drag rulers: guides  |  Alt: no snapping\nWheel: zoom  |  Right-drag: pan");
        assert_eq!(edit.draft.hint(), manual);
        edit.begin();
        edit.draft.automatic = true;
        edit.finish();
        assert_eq!(edit.draft.hint(), tr("Wheel: zoom  |  Right-drag: pan\nExact values use layout pixels."));
        edit.history(false);
        assert_eq!(edit.draft.hint(), manual);
    }

    #[test]
    fn native_prompt_keeps_the_original_intent_on_repeated_close() {
        let mut edit = LayoutEdit::new(0, &layout(), true);
        edit.request(Intent::Reload);
        edit.question = Some(Prompt::answered(LayoutAnswer::Cancel));
        edit.request(Intent::Exit);
        edit.window_close();
        assert_eq!(edit.pending, Some(Intent::Reload));
        assert_eq!(edit.native_question(&egui::Context::default()), Some(LayoutAnswer::Cancel));
        assert!(edit.question.is_none());
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn editor_copy_preserves_consumers_and_factory_edits_round_trip() {
        let temp = isolated::Directory::new().unwrap();
        let mut app = temp.window().unwrap();
        let ctx = egui::Context::default();
        let main = app.catalog.items[app.layout].name.clone();
        let auto = automatic_layout(&app.document);
        let source = app.catalog.index(layouts::DEFAULT).unwrap();
        let mut edit = LayoutEdit::new(source, &app.catalog, false);
        edit.name = "AAA Copy".into();
        edit.draft.keys[0].label = "One".into();
        app.edit = Some(edit);
        app.resolve_editor(&ctx, Intent::Save, true).unwrap();
        let copy = app.catalog.index("AAA Copy").unwrap();
        assert_eq!(app.edit.as_ref().unwrap().source, copy);
        assert_eq!(app.catalog.items[app.layout].name, main);
        assert_eq!(automatic_layout(&app.document), auto);
        app.set_overlay_layout("AAA Copy").unwrap();

        let source = app.catalog.index(layouts::DEFAULT).unwrap();
        let mut edit = LayoutEdit::new(source, &app.catalog, true);
        assert_eq!(edit.name, layouts::DEFAULT);
        edit.draft.keys[0].label = "Two".into();
        app.edit = Some(edit);
        app.resolve_editor(&ctx, Intent::Save, true).unwrap();
        assert_eq!(app.store.read("Default").unwrap()
            .get("InputOverlay", "LayoutPresetName"), Some("AAA Copy"));
        let saved = Catalog::load(&app.store.root.join("layouts")).unwrap();
        for (name, label) in [("AAA Copy", "One"), (layouts::DEFAULT, "Two")] {
            assert_eq!(saved.items[saved.index(name).unwrap()].keys[0].label, label);
        }
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn catalog_actions_resolve_only_the_affected_draft_and_keep_exact_identities() {
        let temp = isolated::Directory::new().unwrap();
        let mut app = temp.window().unwrap();
        let ctx = egui::Context::default();
        let base = app.catalog.items[app.layout].clone();
        app.install_layout(&base, "ZZ Main", false).unwrap();
        let mut other = base.clone();
        other.brand = "A".into();
        other.keys[0].label = "Saved".into();
        app.install_layout(&other, "AA Overlay", true).unwrap();
        let source = app.catalog.index("AA Overlay").unwrap();
        let mut edit = LayoutEdit::new(source, &app.catalog, true);
        edit.draft.keys[0].label = "Discard".into();
        let create = Intent::Create { name: "CC Clone".into(), brand: "Custom".into() };
        edit.request(create.clone());
        assert!(edit.needs_decision(&app.catalog));
        edit.pending.take();
        app.edit = Some(edit);
        app.resolve_editor(&ctx, create, false).unwrap();
        let copy = &app.catalog.items[app.edit.as_ref().unwrap().source];
        assert_eq!((&*copy.name, &*copy.brand, &*copy.keys[0].label), ("CC Clone", "Custom", "Saved"));
        assert_eq!(app.overlay.layout_name(), "AA Overlay");
        assert_eq!(app.catalog.items[app.layout].name, "ZZ Main");

        let path = app.store.root.join(halljoy_mapping::profile_files::LAYOUTS_DIR);
        let file = path.join("AA Overlay.ini");
        let saved = Layout::file_bytes(&file).unwrap();
        let edit = app.edit.as_mut().unwrap();
        edit.draft.keys[0].label = "Keep".into();
        let delete = Intent::Delete("AA Overlay".into());
        edit.request(delete.clone());
        assert!(!edit.needs_decision(&app.catalog));
        edit.pending.take();
        // Keep even external changes to fields this version doesn't know.
        let mut external = saved.clone();
        external.extend_from_slice(b"\n;external\n");
        store::write(&file, &external, true).unwrap();
        assert!(app.resolve_editor(&ctx, delete.clone(), false).is_err());
        assert_eq!(Layout::file_bytes(&file).unwrap(), external);
        assert_eq!(app.overlay.layout_name(), "AA Overlay");
        store::write(&file, &saved, true).unwrap();
        app.resolve_editor(&ctx, delete, false).unwrap();
        assert!(!file.exists());
        assert!(path.join("backups").read_dir().unwrap()
            .any(|entry| Layout::file_bytes(&entry.unwrap().path()).unwrap() == saved));
        assert_eq!(app.overlay.layout_name(), "");
        let edit = app.edit.as_mut().unwrap();
        assert_eq!(edit.source, app.catalog.index("CC Clone").unwrap());
        assert_eq!(edit.draft.keys[0].label, "Keep");
        assert!(edit.dirty(&app.catalog));
        let delete = Intent::Delete("CC Clone".into());
        edit.request(delete.clone());
        assert!(edit.needs_decision(&app.catalog));
        edit.pending.take();
        app.resolve_editor(&ctx, delete, false).unwrap();
        let edit = app.edit.as_ref().unwrap();
        assert!(!edit.dirty(&app.catalog));
        assert!(app.catalog.index("CC Clone").is_none());
        let global = app.store.read("Default").unwrap();
        assert_eq!(global.get("KeyboardLayout", "PresetName"), Some("ZZ Main"));
        assert_eq!(global.get("InputOverlay", "LayoutPresetName"), Some(""));
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn layout_deletion_respects_live_match_fallback_and_named_profile() {
        let temp = isolated::Directory::new().unwrap();
        let mut app = temp.window().unwrap();
        let name = layouts::DEFAULT;
        let mut doc = app.document.clone();
        doc.set("KeyboardLayout", "Automatic", 1);
        doc.set("KeyboardLayout", "PresetName", name);
        app.save_layout(doc).unwrap();
        app.live.layout = Some(name);
        app.remember_layout(Some(name));
        assert!(app.delete_layout(name).is_err());
        app.live.layout = None;
        app.store.create("Race", &ProfileDocument::default()).unwrap();
        app.activate("Race".into()).unwrap();
        app.remember_layout(Some(name));
        app.set_overlay_layout(name).unwrap();
        app.delete_layout(name).unwrap();
        assert!(app.catalog.index(name).is_none());
        assert!(app.observed_layout.is_none());
        assert!(app.layout < app.catalog.items.len());
        assert!(automatic_layout(&app.document));
        assert_eq!(app.active, "Race");
        let global = app.store.read("Default").unwrap();
        assert_ne!(global.get("KeyboardLayout", "PresetName"), Some(name));
        assert_ne!(global.get("KeyboardLayout", "LastAutomaticPreset"), Some(name));
        assert_eq!(global.get("InputOverlay", "LayoutPresetName"), Some(""));
        assert!(app.delete_layout(name).is_err());
        let next = Catalog::load(&app.store.root.join(halljoy_mapping::profile_files::LAYOUTS_DIR)).unwrap();
        assert!(next.index(name).is_some());
        app.catalog.items.truncate(1);
        let last = app.catalog.items[0].name.clone();
        assert!(app.delete_layout(&last).is_err());
    }

    #[test]
    fn interrupted_gestures_leave_keys_guides_and_undo_intact() {
        let catalog = layout();
        let mut e = LayoutEdit::new(0, &catalog, false);
        e.select(Some(0));
        e.begin();
        let key = e.draft.keys[0].clone();
        e.drag = Some(Gesture::Key {
            start: Pos2::ZERO, original: key.rect, row: key.row, notch: key.notch, edges: 0,
        });
        e.draft.keys[0].rect[0] += 15;
        e.cancel_gesture();
        assert_eq!(e.draft.keys[0].rect, key.rect);
        assert!(e.checkpoint.is_none() && e.undo.is_empty());
        e.guides.push(Guide { axis: 0, coord: 12 });
        e.drag = Some(Gesture::Line(0, Some(4)));
        e.cancel_gesture();
        assert_eq!(e.guides[0].coord, 4);
        e.guides.push(Guide { axis: 1, coord: 16 });
        e.drag = Some(Gesture::Line(1, None));
        e.cancel_gesture();
        assert_eq!(e.guides.len(), 1);
    }

    #[test]
    fn editing_label_groups_until_blur_and_resets_after_undo() {
        let catalog = layout();
        let mut e = LayoutEdit::new(0, &catalog, false);
        e.select(Some(0));
        let field = Some(egui::Id::new("label"));
        for ch in ['A', 'B', 'C'] {
            e.begin();
            e.draft.keys[0].label.push(ch);
            e.finish_group(field);
        }
        assert_eq!(e.undo.len(), 1);
        let first = e.draft.keys.clone();
        e.finish();
        e.begin();
        e.draft.keys[0].label.push('D');
        e.finish_group(field);
        e.history(false);
        assert_eq!(e.draft.keys, first);
        e.history(false);
        assert_eq!(e.draft.keys, catalog.items[0].keys);
        e.history(true);
        assert_eq!(e.draft.keys, first);
        e.begin();
        e.draft.keys[0].label.push('X');
        e.finish_group(field);
        assert!(e.redo.is_empty());
        e.history(false);
        assert_eq!(e.draft.keys, first);
    }

    #[test]
    fn keyboard_nudges_follow_windows_rows_and_ignore_fields_and_popups() {
        use egui::{Event, Key as K, Modifiers as M};
        let catalog = layout();
        let mut e = LayoutEdit::new(0, &catalog, false);
        e.select(Some(0));
        let ctx = egui::Context::default();
        let key = |k, physical, modifiers| Event::Key {
            key: k, physical_key: physical, pressed: true, repeat: false, modifiers,
        };
        let frame = |e: &mut LayoutEdit, events, editing| {
            let _ = ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut label = String::new();
                    let field = ui.text_edit_singleline(&mut label);
                    if editing { field.request_focus(); } else { field.surrender_focus(); }
                    e.keyboard(ui);
                });
            });
        };
        frame(&mut e, vec![
            key(K::ArrowRight, None, M::SHIFT),
            key(K::ArrowDown, None, M::NONE),
            key(K::X, Some(K::OpenBracket), M::SHIFT)
        ], false);
        assert_eq!(e.draft.keys[0].rect, [50, 92, 50, 86]);
        assert_eq!(e.draft.keys[0].row, 2);
        frame(&mut e, vec![key(K::ArrowLeft, None, M::NONE)], true);
        assert_eq!(e.draft.keys[0].rect[0], 50);
        frame(&mut e, vec![key(K::Z, None, M::COMMAND)], false);
        assert_eq!(e.draft.keys[0].rect[2], 54);
        e.precise = true;
        frame(&mut e, vec![key(K::ArrowUp, None, M::NONE)], false);
        assert_eq!(e.draft.keys[0].rect[1], 91);
        assert_eq!(e.draft.keys[0].row, 2);
        frame(&mut e, vec![key(K::R, None, M::COMMAND)], false);
        assert_eq!(e.pending, Some(Intent::Reload));
        frame(&mut e, vec![key(K::ArrowRight, None, M::NONE)], false);
        assert_eq!(e.draft.keys[0].rect[0], 50);
    }

    #[test]
    fn spacing_overflow_does_not_collapse_other_keys_on_nudge() {
        let catalog = layout();
        let mut e = LayoutEdit::new(0, &catalog, false);
        e.draft.keys[0].rect[0] = 3990;
        e.select(Some(0));
        e.draft.automatic = true;
        e.draft.arrange();
        e.add(true);
        assert!(e.draft.overflow());
        let keys = e.draft.keys.clone();
        let mut manual = e.draft.clone();
        manual.automatic = false;
        manual.arrange();
        for (m, auto) in manual.keys.iter().zip(&keys) {
            assert_eq!(m.rect[0], auto.packed_x.unwrap());
            assert!(m.packed_x.is_none());
        }
        e.nudge(0, 1, 0);
        assert_eq!(e.draft.keys, keys);
        e.nudge(0, 0, -4);
        assert_eq!(e.draft.keys[1].rect[2], 50);
        assert!(e.draft.automatic);
        e.history(false);
        assert_eq!(e.draft.keys, keys);
        e.history(false);
        assert!(!e.draft.overflow());
    }

    #[test]
    fn canvas_camera_snapping_shape_and_history() {
        let catalog = layout();
        let mut e = LayoutEdit::new(0, &catalog, false);
        let mut v = Camera::fit(
            Rect::from_min_size(Pos2::ZERO, Vec2::new(640., 360.)),
            &e.draft.keys,
        );
        let k = &e.draft.keys[0];
        let at = v.rect(k).center();
        v.zoom(at, 2.25);
        assert!((v.rect(k).center() - at).length() < 0.001);
        assert!(!v.hit(k, v.rect(k).left_bottom() + Vec2::new(2., -2.)));
        assert!(v.hit(k, at));
        assert_eq!(v.edges(k, v.rect(k).right_top(), true), 6);
        assert_eq!(v.edges(k, v.rect(k).right_top(), false), 2);
        let initial = Geometry { rect: k.rect, row: k.row, notch: k.notch };
        assert_eq!(
            e.change_rect(initial, Vec2::splat(900.), 1, 1., false).rect,
            [82, 46, 18, 86]
        );
        e.guides.push(Guide {
            axis: 0,
            coord: 120,
        });
        assert_eq!(
            e.change_rect(initial, Vec2::new(72., 32.), 0, 1., false).rect,
            [120, 92, 54, 86]
        );
        assert_eq!(
            e.change_rect(initial, Vec2::new(72., 32.), 0, 1., true).rect,
            [118, 92, 54, 86]
        );
        e.select(Some(0));
        e.add(true);
        assert_eq!(e.draft.keys.len(), 2);
        e.history(false);
        assert_eq!(e.draft.keys, catalog.items[0].keys);
        e.history(true);
        assert_eq!(e.draft.selected, Some(1));
        e.draft.automatic = true;
        e.draft.gap = 12;
        e.draft.arrange();
        assert_eq!(e.draft.keys[1].rect[0], 112);
    }
    #[test]
    fn pointer_drag_is_one_change_and_does_not_mutate_source() {
        let catalog = layout();
        let mut edit = LayoutEdit::new(0, &catalog, true);
        let ctx = egui::Context::default();
        let frame = |edit: &mut LayoutEdit, events| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(810., 580.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| edit.canvas(ui, Vec2::new(700., 460.), None));
                },
            );
        };
        frame(&mut edit, vec![]);
        let v = edit.view.unwrap();
        let texture = edit.grid.as_ref().unwrap().2.ids();
        let from = v.rect(&edit.draft.keys[0]).center();
        let to = from + Vec2::new(13., 46.) * v.scale;
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Default::default(),
        };
        frame(
            &mut edit,
            vec![egui::Event::PointerMoved(from), button(from, true)],
        );
        frame(
            &mut edit,
            vec![egui::Event::PointerMoved(from.lerp(to, 0.5))],
        );
        frame(
            &mut edit,
            vec![egui::Event::PointerMoved(to), button(to, false)],
        );
        assert_eq!(edit.draft.keys[0].rect, [59, 92, 54, 86]);
        assert_eq!(texture, edit.grid.as_ref().unwrap().2.ids());
        assert_eq!(edit.undo.len(), 1);
        edit.history(false);
        assert_eq!(edit.draft.keys, catalog.items[0].keys);
        assert_eq!(catalog.items[0].keys[0].rect, [46, 46, 54, 86]);
    }
}
