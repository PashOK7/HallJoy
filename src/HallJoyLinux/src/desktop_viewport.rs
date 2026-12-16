//! Desktop adapter for the shared HallJoy page camera and scroll controller.
use super::*;
use egui::{Id, LayerId, UiBuilder};
use halljoy_mapping::{page_scroll::PageScroll, ui_scene};

#[derive(Default)]
pub(super) struct Pages {
    pub(super) selected: usize,
    pub(super) scroll: [PageScroll; Tab::ALL.len()],
    snapshots: [Option<egui::layers::PaintList>; Tab::ALL.len()],
    pub(super) bounds: Option<(Rect, f32)>,
}

pub(super) fn capture_layer(index: usize) -> LayerId {
    LayerId::new(egui::Order::Background, Id::new(("tab-capture", index)))
}

impl Pages {
    pub(super) fn clear(&mut self) {
        self.snapshots.fill_with(|| None);
        self.bounds = None;
    }
}

impl App {
    pub(super) fn viewport(&mut self, ui: &mut egui::Ui) {
        let bounds = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        if !bounds.is_positive() {
            return;
        }
        let pixels = ui.ctx().pixels_per_point();
        let (now, dt) = ui.input(|i| (i.time, f64::from(i.stable_dt)));
        let Some(frame) = self
            .tab_indicator
            .frame(now, dt, bounds.width(), 24.0, self.order().len())
        else {
            if self.pages.bounds.is_some() {
                self.pages.clear();
            }
            self.draw_page(ui, bounds, self.tab, true);
            return;
        };
        if self.pages.bounds != Some((bounds, pixels)) {
            self.pages.clear();
            self.pages.bounds = Some((bounds, pixels));
        }
        for (index, x) in frame.visible_pages() {
            if self.pages.snapshots[index].is_none() {
                // Capture only when a page first intersects the viewport. Keep popups,
                // typing focus and pointer capture out of the moving layers.
                let layer = capture_layer(index);
                let mut capture = ui.new_child(
                    UiBuilder::new()
                        .id_salt(("snapshot", index))
                        .layer_id(layer)
                        .max_rect(bounds)
                        .disabled(),
                );
                capture.set_opacity(1.0);
                let before = self.typing.len();
                self.draw_page(&mut capture, bounds, self.order()[index].0, false);
                self.typing.truncate(before);
                drop(capture);
                self.pages.snapshots[index] =
                    Some(ui.ctx().graphics_mut(|g| std::mem::take(g.entry(layer))));
            }
            let commands = self.pages.snapshots[index].as_ref().unwrap();
            let sigma = frame.blur_sigma();
            let shift = Vec2::new(x, 0.0);
            let visible = bounds.intersect(bounds.translate(shift));
            ui.ctx().graphics_mut(|graphics| {
                let out = graphics.entry(ui.layer_id());
                for entry in commands.all_entries() {
                    let clip = entry.clip_rect.translate(shift).intersect(visible);
                    if !clip.is_positive() {
                        continue;
                    }
                    let mut shape = entry.shape.clone();
                    shape.translate(shift);
                    if sigma > 0.5 {
                        // Bounded horizontal shutter approximation for the vector backend.
                        for sign in [-1.0, 1.0] {
                            let mut edge = shape.clone();
                            edge.translate(Vec2::new(sign * sigma * 0.6, 0.0));
                            let opacity = (sigma * 0.08).min(0.18);
                            egui::epaint::shape_transform::adjust_colors(&mut edge, move |color| {
                                if *color != Color32::PLACEHOLDER {
                                    *color = color.gamma_multiply(opacity);
                                }
                            });
                            out.add(clip, edge);
                        }
                    }
                    out.add(clip, shape);
                }
            });
        }
        ui.ctx().request_repaint();
    }

    fn draw_page(&mut self, ui: &mut egui::Ui, bounds: Rect, tab: Tab, interactive: bool) {
        let pixels = ui.ctx().pixels_per_point();
        let dpi = (96.0 * pixels).round() as u32;
        let px = |value: f32| (value * pixels).round() as i32;
        let client = ui_scene::Rect::new(0, 0, px(bounds.width()), px(bounds.height()));
        let index = tab as usize;
        let now = ui.input(|i| i.time);
        let y = self.pages.scroll[index].offset(now);
        // Shared card renderers already include their internal padding.
        let (left, top, right) = match tab {
            Tab::Remap | Tab::Tester => (4., -3., 2.),
            Tab::Configuration => (16., 9., 23.),
            Tab::Overlay => (20., 13., 46.),
            Tab::Global | Tab::Mouse => (20., 13., 40.),
            Tab::Midi => (16., 6., 28.),
            Tab::Profiles => (20., 13., 25.),
        };
        let content = Rect::from_min_max(
            bounds.min + Vec2::new(left, top - y as f32 / pixels),
            pos((bounds.right() - right).max(bounds.left() + left), bounds.bottom()),
        );
        let mut page = ui.new_child(UiBuilder::new().id_salt(("page", index)).max_rect(content));
        page.set_clip_rect(bounds);
        match tab {
            Tab::Remap => self.remap(&mut page),
            Tab::Configuration => self.configuration(&mut page),
            Tab::Mouse => self.mouse_panel(&mut page),
            Tab::Midi => self.midi_settings(&mut page),
            Tab::Tester => self.tester(&mut page),
            Tab::Global => self.global(&mut page),
            Tab::Overlay => self.overlay_panel(&mut page),
            Tab::Profiles => self.profiles(&mut page),
        }
        let height = px(page.min_rect().height() + top);
        let scroll = &mut self.pages.scroll[index];
        let geometry = scroll.layout(client, height, dpi);
        if interactive {
            let (pointer, pressed, down, wheel) = ui.input(|i| {
                let at = i.pointer.interact_pos().filter(|_| i.focused);
                (
                    at,
                    i.pointer.primary_pressed(),
                    i.pointer.primary_down(),
                    i.raw_scroll_delta.y,
                )
            });
            let popup = egui::Popup::is_any_open(ui.ctx());
            let inside = pointer.is_some_and(|p| bounds.contains(p)) && !popup;
            if inside && wheel != 0.0 && !ui.input(|i| i.modifiers.ctrl || i.modifiers.command) {
                let distance = ui.input(|i| {
                    i.events
                        .iter()
                        .map(|event| match event {
                            egui::Event::MouseWheel { unit, delta, .. } => {
                                -delta.y
                                    * match unit {
                                        egui::MouseWheelUnit::Line => 44.0,
                                        egui::MouseWheelUnit::Point => 1.0,
                                        egui::MouseWheelUnit::Page => bounds.height(),
                                    }
                            }
                            _ => 0.0,
                        })
                        .sum::<f32>()
                });
                scroll.wheel(i64::from(px(distance)), now);
            }
            if scroll.captured() || (inside && pressed) {
                let point = pointer.map(|p| (px(p.x - bounds.left()), px(p.y - bounds.top())));
                scroll.pointer(client, dpi, point, pressed && inside, down);
            }
            if scroll.moving() || scroll.offset(now) != y {
                ui.ctx().request_repaint();
            }
        }
        if geometry.max_offset > 0 && geometry.track.height() > 0 {
            let rect = |r: ui_scene::Rect| {
                let pt = |x, y| bounds.min + Vec2::new(x as f32, y as f32) / pixels;
                Rect::from_min_max(pt(r.left, r.top), pt(r.right, r.bottom))
            };
            let painter = ui.painter_at(bounds);
            painter.rect_filled(rect(geometry.track), 4.0, Color32::from_gray(40));
            let ink = if scroll.captured() {
                ACCENT
            } else {
                Color32::from_rgb(70, 145, 218)
            };
            painter.rect_filled(rect(geometry.thumb), 4.0, ink);
        }
    }
}
