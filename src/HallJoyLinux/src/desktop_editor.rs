//! Layout editor. Canvas coordinates are the 96 dpi units stored in LayoutPreset.
use super::*;
use egui::{PointerButton, Ui, UiBuilder};
use halljoy_mapping::editor_canvas::{self as canvas, View};
use widgets::{fixed_button, label, measure};

#[derive(Clone, PartialEq)]
struct Draft {
    keys: Vec<Key>,
    selected: Option<usize>,
    gap: i32,
    automatic: bool,
}
impl Draft {
    fn arrange(&mut self) {
        if !self.automatic {
            return;
        }
        let mut order: Vec<_> = (0..self.keys.len()).collect();
        order.sort_by_key(|&i| (self.keys[i].rect[1] / 46, self.keys[i].rect[0]));
        // Compute the row before applying it, so an oversized row never wraps.
        let rows: Vec<_> = self.keys.iter().map(|k| k.rect[1] / 46).collect();
        for row in order.chunk_by(|&a, &b| rows[a] == rows[b]) {
            let mut x = self.keys[row[0]].rect[0];
            let end = x + row[..row.len() - 1]
                .iter()
                .map(|&i| self.keys[i].rect[2] + self.gap)
                .sum::<i32>();
            if end > 4000 {
                continue;
            }
            for &i in row {
                self.keys[i].rect[0] = x;
                x += self.keys[i].rect[2] + self.gap;
            }
        }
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
struct Guide {
    axis: usize,
    coord: i32,
}
#[derive(Clone, Copy)]
enum Gesture {
    Key {
        start: Pos2,
        original: [i32; 4],
        notch: [i32; 2],
        edges: u8,
    },
    Pan {
        start: Pos2,
        origin: Pos2,
    },
    Line(usize),
}
pub(super) struct LayoutEdit {
    overlay: bool,
    name: String,
    source: usize,
    confirming: bool,
    picker: layout_picker::Picker,
    draft: Draft,
    undo: Vec<Draft>,
    redo: Vec<Draft>,
    checkpoint: Option<Draft>,
    view: Option<Camera>,
    grid: Option<([usize; 2], View, egui::TextureHandle)>,
    guides: Vec<Guide>,
    drag: Option<Gesture>,
    precise: bool,
    snap: bool,
    bind: Option<Vec<bool>>,
    generation: u64,
}
impl LayoutEdit {
    pub(super) fn new(index: usize, catalog: &Catalog, overlay: bool) -> Self {
        let l = &catalog.items[index];
        let mut name = format!("{} - Custom", l.label.replace('/', "-"));
        if store::name(&name).is_err() {
            name = "Custom".to_owned()
        }
        let mut n = 2;
        let prefix = name.clone();
        while catalog.index(&name).is_some() {
            name = format!("{prefix} {n}");
            n += 1;
        }
        if !l.built_in() && store::name(&l.name).is_ok() { name.clone_from(&l.name); }
        Self {
            overlay,
            name,
            source: index,
            confirming: false,
            picker: Default::default(),
            draft: Draft {
                keys: l.keys.clone(),
                selected: None,
                gap: 8,
                automatic: false,
            },
            undo: vec![],
            redo: vec![],
            checkpoint: None,
            view: None,
            grid: None,
            guides: vec![],
            drag: None,
            precise: l.keys.iter().any(|k| k.rect[1] % 46 != 0),
            snap: false,
            bind: None,
            generation: 0,
        }
    }
    pub(super) fn on_layout_insert(&mut self, index: usize) {
        if self.source >= index {
            self.source += 1;
        }
    }

    fn select(&mut self, selected: Option<usize>) {
        self.bind = None;
        self.draft.selected = selected;
        self.generation += 1;
    }
    fn begin(&mut self) {
        if self.checkpoint.is_none() {
            self.checkpoint = Some(self.draft.clone());
        }
    }
    fn finish(&mut self) {
        if let Some(old) = self.checkpoint.take()
            && old != self.draft
        {
            if self.undo.len() >= 64 {
                self.undo.remove(0);
            }
            self.undo.push(old);
            self.redo.clear();
        }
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
        } else {
            key.rect[1] = self
                .draft
                .keys
                .iter()
                .map(|k| k.rect[1] + k.rect[3] + 6)
                .max()
                .unwrap_or(0)
                .min(4000);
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
        &self,
        mut rect: [i32; 4],
        delta: Vec2,
        edges: u8,
        scale: f32,
        bypass: bool,
    ) -> [i32; 4] {
        for a in 0..2 {
            let start = rect[a];
            let size = rect[a + 2];
            let far = start + size;
            let d = delta[a].round() as i32;
            let side = (edges >> (2 * a)) & 3;
            if edges != 0 && side == 0 {
                continue;
            }
            let step = if a == 1 && !self.precise && side == 0 {
                46
            } else if self.snap && !bypass {
                8
            } else {
                1
            };
            let mut x = (if side == 2 { far } else { start }) + d;
            let row_offset = if step == 46 { start % 46 } else { 0 };
            x = (((x - row_offset) as f32 / step as f32).round() as i32) * step + row_offset;
            let unsnapped = x;
            let mut best = (6. / scale).min(8.);
            if !bypass {
                let size = if side == 0 { size } else { 0 };
                for g in self.guides.iter().filter(|g| g.axis == a) {
                    for offset in [0, size, size / 2] {
                        if offset == size / 2 && size % 2 != 0 {
                            continue;
                        }
                        let candidate = g.coord - offset;
                        let distance = (candidate - unsnapped).abs() as f32;
                        if distance <= best
                            && (0..=if side == 0 { 4000 } else { 4600 }).contains(&candidate)
                            && (step != 46 || (candidate - row_offset) % 46 == 0)
                        {
                            x = candidate;
                            best = distance;
                        }
                    }
                }
            }
            match side {
                1 => {
                    rect[a] = x.clamp((far - 600).max(0), (far - 18).min(4000));
                    rect[a + 2] = far - rect[a];
                }
                2 => rect[a + 2] = (x - start).clamp(18, 600),
                _ => {
                    rect[a] = x.clamp(row_offset, if step == 46 { row_offset + 920 } else { 4000 })
                }
            }
        }
        rect
    }
    fn input(&mut self, ui: &Ui, response: &egui::Response, v: &mut Camera) {
        let p = ui.input(|i| i.pointer.clone());
        let Some(at) = p.interact_pos().or_else(|| p.latest_pos()) else {
            if !p.any_down() || !ui.input(|i| i.focused) {
                self.drag = None;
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
                        self.drag = Some(Gesture::Line(self.guides.len()));
                        self.guides.push(Guide {
                            axis: usize::from(at.y < area.top()),
                            coord: 0,
                        });
                    }
                } else if let Some(i) = line {
                    self.drag = Some(Gesture::Line(i));
                } else {
                    let hit = if edges != 0 {
                        self.draft.selected
                    } else {
                        self.draft.keys.iter().rposition(|k| v.hit(k, at))
                    };
                    self.select(hit);
                    if let Some(i) = hit {
                        self.begin();
                        let k = &self.draft.keys[i];
                        self.drag = Some(Gesture::Key {
                            start: at,
                            original: k.rect,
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
                Gesture::Line(id) => {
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
                    notch,
                    edges,
                } => {
                    if let Some(i) = self.draft.selected {
                        let mut change = if at == start {
                            original
                        } else {
                            self.change_rect(
                                original,
                                (at - start) / v.scale,
                                edges,
                                v.scale,
                                ui.input(|i| i.modifiers.alt),
                            )
                        };
                        for a in 0..2 {
                            if change[a + 2] <= notch[a] {
                                change[a + 2] = notch[a] + 1;
                                if edges & (1 << (2 * a)) != 0 {
                                    change[a] = original[a] + original[a + 2] - change[a + 2];
                                }
                            }
                        }
                        if original != change {
                            self.draft.automatic = false;
                        }
                        self.draft.keys[i].rect = change;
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
            || w.max(h) > p.ctx().input(|i| i.max_texture_side)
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
                p.ctx()
                    .load_texture("HallJoy layout grid", image, egui::TextureOptions::NEAREST);
            self.grid = Some(([w, h], view, texture));
        }
        if let Some((_, _, texture)) = &self.grid {
            p.image(
                texture.id(),
                v.area,
                Rect::from_min_max(Pos2::ZERO, pos(1., 1.)),
                Color32::WHITE,
            );
        }
    }
    fn canvas(&mut self, ui: &mut Ui, size: Vec2) {
        let (outer, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let area = Rect::from_min_max(outer.min + Vec2::splat(32.), outer.max);
        if area.width() < 8. || area.height() < 8. {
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
            let r = v.rect(key);
            if !p.clip_rect().intersects(r) {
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
            } else {
                Stroke::new(px, Color32::from_gray(74))
            };
            let mut caption = r;
            if key.notch[0] > 0 && key.notch[1] > 0 {
                let cut = r.min + Vec2::new(key.notch[0] as f32, key.notch[1] as f32) * v.scale;
                p.rect_filled(Rect::from_min_max(r.min, pos(r.right(), cut.y)), 0., fill);
                p.rect_filled(Rect::from_min_max(cut, r.max), 0., fill);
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
                p.rect(r, 0., fill, line, egui::StrokeKind::Inside);
            }
            if selected {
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
    fn inspector(&mut self, ui: &mut Ui, typing: &mut Vec<egui::Id>, depths: Option<&[f32]>) {
        let width = ui.available_width();
        if let Some(i) = self.draft.selected {
            let id = ui.id().with(("key-fields", self.generation));
            let key = &mut self.draft.keys[i];
            let before = key.clone();
            label(ui, tr("Label"));
            fields::text_field(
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
                        let mut row = key.rect[1] / 46;
                        fields::integer(ui, typing, id.with(a), &mut row, 0..=20);
                        if row != key.rect[1] / 46 {
                            key.rect[1] = row * 46;
                        }
                    } else if a < 4 {
                        fields::integer(
                            ui,
                            typing,
                            id.with(a),
                            &mut key.rect[a],
                            if a < 2 { 0..=4000 } else { 18..=600 },
                        );
                    } else {
                        let max = key.rect[a - 2] - 1;
                        fields::integer(ui, typing, id.with(a), &mut key.notch[a - 4], 0..=max);
                        key.notch[a - 4] = key.notch[a - 4].min(max);
                    }
                });
            }
            if ui
                .add_enabled_ui(depths.is_some(), |ui| {
                    fixed_button(
                        ui,
                        if self.bind.is_some() {
                            "Cancel"
                        } else {
                            "Bind Physical Key"
                        },
                        width,
                        30.,
                    )
                })
                .inner
            {
                self.bind = if self.bind.is_some() {
                    None
                } else {
                    depths.map(|d| d.iter().map(|&x| x > 0.1).collect())
                }
            }
            if let (Some(wait), Some(d)) = (&mut self.bind, depths) {
                if let Some((id, _)) = d
                    .iter()
                    .enumerate()
                    .skip(1)
                    .find(|&(j, &x)| x >= 0.5 && !wait[j])
                {
                    key.hid = id as u16;
                    self.bind = None;
                } else {
                    for (held, &x) in wait.iter_mut().zip(d) {
                        if x < 0.1 {
                            *held = false;
                        }
                    }
                    ui.ctx().request_repaint();
                }
            } else if depths.is_none() {
                self.bind = None;
            }
            if *key != before && self.drag.is_none() {
                let mut old = self.draft.clone();
                old.keys[i] = before;
                self.checkpoint = Some(old);
                self.draft.arrange();
                self.finish();
            }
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
                    self.select(None);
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
        ui.horizontal_wrapped(|ui| {
            label(ui, tr("Uniform gap"));
            fields::integer(ui, typing, ui.id().with("uniform-gap"), &mut gap, 0..=120);
        });
        if gap != self.draft.gap {
            self.begin();
            self.draft.gap = gap;
            self.draft.arrange();
            self.finish();
        }
    }
}
impl App {
    pub(super) fn replace_custom_layout(&mut self, index: usize, layout: &Layout, overlay: bool) -> io::Result<()> {
        let old = &self.catalog.items[index];
        if old.built_in() || layout.name != old.name {
            return Err(invalid(tr("Choose a different layout name.")));
        }
        let name = store::name(&old.name)?.to_owned();
        let directory = self.store.root.join("layouts");
        let file = directory.join(format!("{name}.ini"));
        let original = std::fs::read(&file)?;
        let current = Layout::load(&file)?;
        if !std::fs::symlink_metadata(&file)?.is_file()
            || old.keys != current.keys || old.brand != current.brand || old.name != current.name {
            return Err(invalid(tr("Layout changed on disk. Reload it before saving.")));
        }
        let backup = directory.join("backups").join(format!("{name}-{}.ini",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()));
        store::write(&backup, &original, false)?;
        if std::fs::read(&file)? != original {
            return Err(invalid(tr("Layout changed on disk. Reload it before saving.")));
        }
        layout.save(&file, true)?;
        let saved = Layout::load(&file)?;
        if saved.keys != layout.keys || saved.name != name {
            return Err(invalid("Layout verification failed."));
        }
        self.catalog.items[index] = saved;
        self.preview_cache = Default::default();
        self.key_motion.clear();
        self.overlay.invalidate();
        self.layout_picker = Default::default();
        self.overlay.picker = Default::default();
        if overlay { self.set_overlay_layout(&name)?; } else { self.layout_choice(&name)?; }
        self.edit = None;
        Ok(())
    }

    pub(super) fn layout_editor(&mut self, ui: &mut Ui) {
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        let mut save = false;
        if !ui.input(|i| i.focused) {
            edit.bind = None;
        }
        if !ui.ctx().wants_keyboard_input() && edit.drag.is_none() {
            if let Some(redo) = ui.input(|i| {
                if !i.modifiers.command {
                    None
                } else if i.key_pressed(egui::Key::Z) {
                    Some(i.modifiers.shift)
                } else if i.key_pressed(egui::Key::Y) {
                    Some(true)
                } else {
                    None
                }
            }) {
                edit.history(redo);
            }
        }
        let mut close = false;
        let selected = edit.picker.show(
            ui,
            &mut self.typing,
            &self.catalog,
            Some(edit.source),
            false,
        );
        if let Some(next) = selected.and_then(|n| self.catalog.index(&n))
            && next != edit.source
        {
            *edit = LayoutEdit::new(next, &self.catalog, edit.overlay);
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
            save = fixed_button(ui, "Save Changes", 116., 32.);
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
        edit.canvas(&mut canvas, size);
        let depths = self.live.depths.as_ref().map(|d| d.as_slice());
        if stacked {
            edit.inspector(ui, &mut self.typing, depths);
        } else {
            let mut side = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(
                pos(outer.right() - inspector, outer.top()),
                outer.max,
            )));
            edit.inspector(&mut side, &mut self.typing, depths);
            ui.expand_to_include_rect(side.min_rect());
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(view) = &mut edit.view {
                label(ui, format!("{:.0}%", view.scale * 100.));
                if fixed_button(ui, "100%", 80., 30.) {
                    view.zoom(view.area.center(), 1.);
                }
            }
            if fixed_button(ui, "Reload saved", inspector, 30.) {
                *edit = LayoutEdit::new(edit.source, &self.catalog, edit.overlay);
            }
        });
        let original = &self.catalog.items[edit.source];
        let replace = !original.built_in() && edit.name.trim() == original.name;
        if save && replace {
            edit.confirming = true;
            save = false;
        }
        if edit.confirming {
            let confirmation = egui::Modal::new(egui::Id::new("overwrite-layout")).show(ui.ctx(), |ui| {
                label(ui, format!("{} «{}»?", tr("Replace"), original.name));
                ui.horizontal(|ui| {
                    if fixed_button(ui, "Replace", 100., 28.) {
                        save = replace;
                        edit.confirming = false;
                    }
                    if fixed_button(ui, "Cancel", 100., 28.) { edit.confirming = false; }
                });
            });
            if confirmation.should_close() { edit.confirming = false; }
        }
        if close {
            self.edit = None;
            self.notice = None;
        } else if save {
            let mut layout = self.catalog.items[edit.source].clone();
            layout.keys.clone_from(&edit.draft.keys);
            let name = edit.name.clone();
            let overlay = edit.overlay;
            let index = edit.source;
            let result = if replace {
                self.replace_custom_layout(index, &layout, overlay)
            } else {
                self.install_layout(&layout, &name, overlay)
            };
            self.result(result);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn layout() -> Catalog {
        Catalog {
            warnings: vec![],
            items: vec![Layout {
                name: "Original".into(),
                label: "Original".into(),
                brand: "Other".into(),
                keys: vec![Key {
                    label: "Enter".into(),
                    hid: 40,
                    rect: [46, 46, 54, 86],
                    notch: [10, 40],
                }],
            }],
        }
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
        assert_eq!(
            e.change_rect(k.rect, Vec2::splat(900.), 1, 1., false),
            [82, 46, 18, 86]
        );
        e.guides.push(Guide {
            axis: 0,
            coord: 120,
        });
        assert_eq!(
            e.change_rect(k.rect, Vec2::new(72., 32.), 0, 1., false),
            [120, 92, 54, 86]
        );
        assert_eq!(
            e.change_rect(k.rect, Vec2::new(72., 32.), 0, 1., true),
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
                        .show(ctx, |ui| edit.canvas(ui, Vec2::new(700., 460.)));
                },
            );
        };
        frame(&mut edit, vec![]);
        let v = edit.view.unwrap();
        let texture = edit.grid.as_ref().unwrap().2.id();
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
        assert_eq!(texture, edit.grid.as_ref().unwrap().2.id());
        assert_eq!(edit.undo.len(), 1);
        edit.history(false);
        assert_eq!(edit.draft.keys, catalog.items[0].keys);
        assert_eq!(catalog.items[0].keys[0].rect, [46, 46, 54, 86]);
    }
}
