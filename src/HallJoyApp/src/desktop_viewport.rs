//! Desktop adapter for the shared HallJoy page camera and scroll controller.
use super::*;
use egui::{Id, LayerId, UiBuilder};
use halljoy_mapping::{page_scroll::PageScroll, ui_scene};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Pages {
    pub(super) selected: usize,
    /// Non-blocking hosts may render multiple attempts for one displayed frame.
    /// Keep the presentation interval separate from UI input and animation time.
    pub(super) presentation_seconds: f64,
    pub(super) scroll: [PageScroll; Tab::ALL.len()],
    snapshots: [Option<PageSnapshot>; Tab::ALL.len()],
    atlas_marker: Option<Arc<egui::Galley>>,
    pub(super) bounds: Option<(Rect, f32)>,
}

/// Recorded shapes hold IDs, not ownership. An evicted mask must stay alive
/// while a neighboring page is being drawn during a transition.
struct PageSnapshot {
    commands: egui::layers::PaintList,
    _textures: Vec<egui::TextureHandle>,
    reusable: bool,
}

impl PageSnapshot {
    fn new(ctx: &egui::Context, commands: egui::layers::PaintList) -> Self {
        use egui::{Shape, TextureHandle, TextureId};
        use std::collections::HashSet;
        fn collect(shape: &Shape, ids: &mut HashSet<TextureId>) {
            if let Shape::Vec(group) = shape {
                for child in group { collect(child, ids); }
            } else if let id @ TextureId::Managed(1..) = shape.texture_id() {
                ids.insert(id);
            }
        }
        let mut ids = HashSet::new();
        for entry in commands.all_entries() {
            collect(&entry.shape, &mut ids);
        }
        let manager = ctx.tex_manager();
        let mut retained = Vec::with_capacity(ids.len());
        let mut reusable = true;
        {
            let mut textures = manager.write();
            for id in ids {
                if textures.meta(id).is_some() {
                    textures.retain(id);
                    retained.push(TextureHandle::new(manager.clone(), id));
                } else {
                    // A non-cached image is valid only for the current egui pass.
                    reusable = false;
                }
            }
        }
        Self { commands, _textures: retained, reusable }
    }
}

pub(super) fn capture_layer(index: usize) -> LayerId {
    LayerId::new(egui::Order::Background, Id::new(("tab-capture", index)))
}

impl Pages {
    pub(super) fn clear(&mut self) {
        self.snapshots.fill_with(|| None);
        self.bounds = None;
        self.atlas_marker = None;
    }

    fn prepare(&mut self, ctx: &egui::Context, bounds: Rect, pixels: f32) {
        // Cached Text shapes contain UVs into Managed(0). Its ID survives
        // both a late font install and an atlas rebuild. epaint clears the
        // galley cache with the atlas, so keep one empty layout hot only
        // during motion. A hit does no glyph layout or texture allocation.
        let atlas = ctx.fonts_mut(|fonts| {
            let mut marker = egui::text::LayoutJob::default();
            marker.wrap.max_rows = 0;
            fonts.layout_job(marker)
        });
        if self.bounds != Some((bounds, pixels))
            || self.atlas_marker.as_ref().is_none_or(|prev| !Arc::ptr_eq(prev, &atlas))
        {
            self.snapshots.fill_with(|| None);
            self.bounds = Some((bounds, pixels));
            self.atlas_marker = Some(atlas);
        }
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
        let dt = dt.max(self.pages.presentation_seconds);
        let Some(frame) = self
            .tab_indicator
            .frame(now, dt, bounds.width() * pixels, 24.0 * pixels, self.order().len())
        else {
            if self.pages.bounds.is_some() {
                self.pages.clear();
            }
            self.draw_page(ui, bounds, self.tab, true);
            return;
        };
        self.pages.prepare(ui.ctx(), bounds, pixels);
        // The camera shows at most two pages. Discard offscreen snapshots and
        // their retained textures even if the user keeps changing tabs.
        for (index, snapshot) in self.pages.snapshots.iter_mut().enumerate() {
            if snapshot.is_some() && (!frame.visible_pages().any(|(i, _)| i == index)
                || snapshot.as_ref().is_some_and(|s| !s.reusable))
            {
                *snapshot = None;
            }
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
                let list = ui.ctx().graphics_mut(|g| std::mem::take(g.entry(layer)));
                self.pages.snapshots[index] = Some(PageSnapshot::new(ui.ctx(), list));
            }
            let commands = &self.pages.snapshots[index].as_ref().unwrap().commands;
            let shift = Vec2::new(x / pixels, 0.0);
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
                    out.add(clip, shape);
                }
            });
        }
        super::blur::paint(ui, bounds, frame.blur_sigma());
        // The last pointer move needs one more sharp frame even if the
        // cursor stops between tabs and the initial flight has finished.
        if self.tab_indicator.animating(now) || frame.blur_sigma() >= 0.5 {
            ui.ctx().request_repaint();
        }
    }

    // PageScroll reads raw input independently of egui's ScrollArea. Only
    // the front layer owns the wheel, touch gestures and scrollbar capture.
    fn page_covered(&self, ui: &egui::Ui, tab: Tab) -> bool {
        !ui.is_enabled()
            || self.secondary_dialog()
            || (tab == Tab::Profiles && self.browser.modal())
            || (tab == Tab::Remap && self.midi_confirm.is_some())
            || egui::Popup::is_any_open(ui.ctx())
            || ui.memory(|mem| !mem.allows_interaction(ui.layer_id()))
    }

    fn draw_page(&mut self, ui: &mut egui::Ui, bounds: Rect, tab: Tab, interactive: bool) {
        let pixels = ui.ctx().pixels_per_point();
        let dpi = (96.0 * pixels).round() as u32;
        let px = |value: f32| (value * pixels).round() as i32;
        let client = ui_scene::Rect::new(0, 0, px(bounds.width()), px(bounds.height()));
        let index = tab as usize;
        let now = ui.input(|i| i.time);
        // Check before AND after drawing. A dialog can open or close in
        // this input batch, while egui's modal layer describes the last pass.
        let covered = interactive && self.page_covered(ui, tab);
        if covered { self.pages.scroll[index].stop(); }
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
        let covered = covered || (interactive && self.page_covered(ui, tab));
        let scroll = &mut self.pages.scroll[index];
        let geometry = scroll.layout(client, height, dpi);
        if covered {
            scroll.stop();
        } else if interactive {
            let (pointer, pressed, down, wheel) = ui.input(|i| {
                let at = i.pointer.interact_pos().filter(|_| i.focused);
                (
                    at,
                    i.pointer.primary_pressed(),
                    i.pointer.primary_down(),
                    i.raw_scroll_delta.y,
                )
            });
            let inside = pointer.is_some_and(|p| bounds.contains(p));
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
            // Only pan a free part of the page. A slider, curve handle,
            // scroll thumb or draggable binding owns its entire gesture.
            if down && self.drag.is_none() && !ui.ctx().is_using_pointer() {
                let pan = ui.input(|i| {
                    let p = &i.pointer;
                    if i.any_touches() && p.is_decidedly_dragging()
                        && p.press_origin().is_some_and(|start| bounds.contains(start)) {
                        px(-p.delta().y)
                    } else { 0 }
                });
                scroll.pan(pan);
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

/// Verify the shared page recorder's lifetime and resize rules from the
/// shipping image. All texture management here is in memory.
#[cfg(not(target_os = "android"))]
pub(super) fn verify_cache() -> io::Result<()> {
    use egui::{ColorImage, Shape, TextureOptions};
    let ctx = egui::Context::default();
    let mut pages = Pages::default();
    let mut captures = 0;
    let mut frame = |width: f32, scale: f32, limit| {
        let input = egui::RawInput { max_texture_side: Some(limit), ..Default::default() };
        let _ = ctx.run(input, |ctx| {
            let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 240.));
            pages.prepare(ctx, bounds, scale);
            if pages.snapshots[0].is_none() {
                captures += 1;
                pages.snapshots[0] = Some(PageSnapshot::new(ctx, Default::default()));
            }
        });
        captures
    };
    for (index, width) in (704..=800).chain((704..800).rev()).enumerate() {
        for _ in 0..2 {
            if frame(width as f32, 1., 4096) != index + 1 {
                return Err(io::Error::other("Page recording reused at the wrong geometry"));
            }
        }
    }
    if frame(704., 1.5, 4096) != 194 || frame(704., 1.5, 2048) != 195
        || frame(704., 1.5, 2048) != 195 {
        return Err(io::Error::other("Stale page after a scale or font atlas change"));
    }
    let image = ctx.load_texture("page", ColorImage::filled([8, 8], Color32::WHITE), TextureOptions::LINEAR);
    let id = image.id();
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(8.));
    let shape = Shape::image(id, rect, Rect::from_min_max(Pos2::ZERO, pos(1., 1.)), Color32::WHITE);
    let mut list = egui::layers::PaintList::default();
    list.add(rect, Shape::Vec(vec![shape.clone(), shape]));
    let snapshot = PageSnapshot::new(&ctx, list.clone());
    if !snapshot.reusable || snapshot._textures.len() != 1 {
        return Err(io::Error::other("Could not retain cached texture exactly once"));
    }
    pages.snapshots[0] = Some(snapshot);
    drop(image);
    if ctx.tex_manager().read().meta(id).is_none() { return Err(io::Error::other("Released visible page")); }
    pages.clear();
    if ctx.tex_manager().read().meta(id).is_some() || PageSnapshot::new(&ctx, list).reusable {
        return Err(io::Error::other("Page retained a stale resource"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{ColorImage, Shape, TextureOptions};

    #[cfg(not(target_os = "android"))]
    #[test]
    fn disabled_page_and_modal_release_scrollbar_capture_and_ignore_raw_page_ticks() {
        use egui::{Event, Modifiers, MouseWheelUnit};
        let temp = isolated::Directory::new().unwrap();
        let mut app = temp.window().unwrap();
        let ctx = egui::Context::default();
        let bounds = Rect::from_min_size(pos(16., 16.), Vec2::new(560., 150.));
        let client = ui_scene::Rect::new(0, 0, 560, 150);
        let events = || vec![Event::PointerMoved(bounds.center()), Event::MouseWheel {
            unit: MouseWheelUnit::Page, delta: egui::vec2(0., -1.), modifiers: Modifiers::NONE,
        }];
        for disabled in [true, false] {
            if !disabled {
                let _ = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::Modal::new(Id::new("other-dialog")).show(ctx, |ui| { ui.label("Test"); });
                });
            }
            let scroll = &mut app.pages.scroll[Tab::Profiles as usize];
            let bar = scroll.layout(client, 860, 96);
            scroll.pointer(client, 96, Some((bar.thumb.left + 1, bar.thumb.top + 1)), true, true);
            assert!(scroll.captured());
            for _ in 0..2 {
                let _ = ctx.run(egui::RawInput { events: events(), ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if disabled { ui.disable(); }
                        app.draw_page(ui, bounds, Tab::Profiles, true);
                    });
                    if !disabled {
                        // A modal opened by the host after the page was painted.
                        egui::Modal::new(Id::new("other-dialog")).show(ctx, |ui| { ui.label("Test"); });
                    }
                });
                let scroll = &app.pages.scroll[Tab::Profiles as usize];
                assert!(!scroll.captured() && !scroll.moving());
            }
        }
    }

    #[test]
    fn page_cache_survives_frames_and_expires_with_the_atlas() {
        let ctx = egui::Context::default();
        let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(614., 220.));
        let mut pages = Pages::default();
        let mut captures = 0;
        let mut frame = |limit| {
            let input = egui::RawInput { max_texture_side: Some(limit), ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                pages.prepare(ctx, bounds, ctx.pixels_per_point());
                if pages.snapshots[0].is_none() {
                    captures += 1;
                    pages.snapshots[0] = Some(PageSnapshot::new(ctx, Default::default()));
                }
            });
            captures
        };
        assert_eq!(frame(4096), 1);
        for _ in 0..15 {
            assert_eq!(frame(4096), 1);
        }
        // Unchanged screen and DPI, same definitions, new texture storage.
        assert_eq!(frame(2048), 2);
        assert_eq!(frame(2048), 2);
        pages.clear();
        assert!(pages.atlas_marker.is_none());
    }

    #[test]
    fn captured_texture_outlives_eviction_but_not_the_page() {
        let ctx = egui::Context::default();
        let texture = ctx.load_texture("retained", ColorImage::filled([8, 8], Color32::WHITE), TextureOptions::LINEAR);
        let id = texture.id();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(8.));
        let image = Shape::image(id, rect, Rect::from_min_max(Pos2::ZERO, pos(1., 1.)), Color32::WHITE);
        let mut list = egui::layers::PaintList::default();
        list.add(rect, Shape::Vec(vec![image.clone(), image]));
        let snapshot = PageSnapshot::new(&ctx, list.clone());
        assert!(snapshot.reusable);
        assert_eq!(snapshot._textures.len(), 1);
        drop(texture);
        assert!(ctx.tex_manager().read().meta(id).is_some());
        let mut pages = Pages::default();
        pages.snapshots[0] = Some(snapshot);
        pages.clear();
        assert!(ctx.tex_manager().read().meta(id).is_none());
        assert!(!PageSnapshot::new(&ctx, list).reusable);
    }
}
