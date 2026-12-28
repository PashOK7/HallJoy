//! Read-only, selectable license text. Same viewer for every window host.
use super::{egui, tr};
use std::io;

#[derive(Default)]
pub(super) struct Viewer {
    pages: Vec<(String, String)>,
    page: usize,
}

#[path = "desktop_resources.rs"]
mod resources;
use resources::{document, dependency_notices};

impl Viewer {
    // License files repeat across groups. Only layout the currently open
    // document. An index and numbered headings link each crate to its text.
    fn append(&mut self, extra: &str) {
        let mut start = 0;
        for end in extra
            .match_indices("\n## ")
            .map(|(i, _)| i + 1)
            .chain([extra.len()])
        {
            let body = &extra[start..end];
            let title = body
                .lines()
                .next()
                .unwrap_or("")
                .trim_start_matches('#')
                .trim();
            if !title.is_empty() {
                self.pages.push((title.to_owned(), body.to_owned()));
            }
            start = end;
        }
    }

    pub(super) fn open(&mut self) -> io::Result<()> {
        let notices = document(true)?;
        let license = document(false)?;
        if notices.trim().is_empty() || license.trim().is_empty() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let extra = dependency_notices()?;
        self.pages.clear();
        self.page = 0;
        self.pages.push((
            "HallJoy".into(),
            format!(
                "{}\n\n{}\n\n{}",
                notices.replace("\r\n", "\n"),
                tr("HallJoy license"),
                license.replace("\r\n", "\n")
            ),
        ));
        self.append(&extra);
        Ok(())
    }
    pub(super) fn visible(&self) -> bool {
        !self.pages.is_empty()
    }

    pub(super) fn draw(&mut self, ctx: &egui::Context) -> Option<(f32, f32)> {
        self.pages.get(self.page)?;
        #[cfg(not(target_os = "android"))]
        if !ctx.embed_viewports() {
            let mut result = None;
            let mut close = false;
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("halljoy-licenses"),
                egui::ViewportBuilder::default()
                    .with_title(tr("HallJoy licenses"))
                    .with_inner_size([820., 650.])
                    .with_min_inner_size([340., 300.]),
                |child, _| {
                    let escape = child.input(|i| i.key_pressed(egui::Key::Escape))
                        && !egui::Popup::is_any_open(child);
                    close |= escape || child.input(|i| i.viewport().close_requested());
                    egui::CentralPanel::default().show(child, |ui| {
                        let (pressed, content, viewport) = self.window_contents(ui);
                        close |= pressed;
                        result = Some((content, viewport));
                    });
                },
            );
            if close {
                self.pages.clear();
                ctx.request_repaint();
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            return result;
        }
        let bounds = ctx.content_rect().size() - egui::vec2(36., 36.);
        let width = bounds.x.clamp(100., 780.);
        let height = (bounds.y - if self.pages.len() > 1 { 108. } else { 74. }).clamp(60., 530.);
        let response = egui::Modal::new("halljoy-licenses".into()).show(ctx, |ui| {
            super::prepare_list_surface(ui, bounds.y);
            self.contents(ui, width, height)
        });
        if response.inner.0 || response.should_close() {
            self.pages.clear();
        }
        Some((response.inner.1, response.inner.2))
    }

    #[cfg(not(target_os = "android"))]
    fn window_contents(&mut self, ui: &mut egui::Ui) -> (bool, f32, f32) {
        let width = ui.available_width();
        let height = (ui.available_height() - if self.pages.len() > 1 { 108. } else { 74. }).max(60.);
        self.contents(ui, width, height)
    }

    fn contents(&mut self, ui: &mut egui::Ui, width: f32, height: f32) -> (bool, f32, f32) {
        ui.set_width(width);
        ui.heading(tr("HallJoy licenses"));
        ui.add_space(6.);
        if self.pages.len() > 1 {
            egui::ComboBox::from_id_salt("legal-sections")
                .width(width)
                .truncate()
                .selected_text(&self.pages[self.page].0)
                .show_ui(ui, |ui| {
                    ui.set_width((width - 18.).max(40.));
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    for (i, (title, _)) in self.pages.iter().enumerate() {
                        ui.selectable_value(&mut self.page, i, title)
                            .on_hover_text(title);
                    }
                });
            ui.add_space(6.);
        }
        let mut contents = self.pages[self.page].1.as_str();
        // TextEdit implements ReadOnly for &str. Keep selection and Ctrl+C.
        let scroll = egui::ScrollArea::vertical()
            .id_salt(("licenses-scroll", self.page))
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut contents)
                        .id(egui::Id::new(("license-document", self.page)))
                        .desired_rows(1)
                        .desired_width(f32::INFINITY),
                );
            });
        ui.add_space(6.);
        let close = ui
            .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_sized([width.min(98.), 26.], egui::Button::new(tr("Close")))
                    .clicked()
            })
            .inner;
        (close, scroll.content_size.y, scroll.inner_rect.height())
    }
}

#[cfg(not(target_os = "android"))]
pub(crate) fn verify() -> io::Result<()> {
    let mut view = Viewer::default();
    view.open()?;
    let ctx = egui::Context::default();
    let mut pages = vec![0];
    if view.pages.len() > 1 {
        if view.pages.len() < 3
            || !view.pages[1].1.contains("egui v")
            || !view.pages[2].1.starts_with("## 1. ")
        {
            return Err(io::Error::other("Incomplete dependency index"));
        }
        pages.push(1);
    }
    for page in pages {
        view.page = page;
        for size in [egui::vec2(1024., 768.), egui::vec2(340., 520.)] {
            let mut result = None;
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let first = ctx.run(raw.clone(), |ctx| {
                result = view.draw(ctx);
            });
            let output = ctx.run(raw, |ctx| {
                result = view.draw(ctx);
            });
            if first.shapes.is_empty()
                || output.shapes.is_empty()
                || !view.visible()
                || !result.is_some_and(|(content, viewport)| {
                    viewport > 0. && viewport < size.y && content > viewport
                })
            {
                return Err(io::Error::other(
                    "License viewer does not expose a scrollable document",
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn embedded_licenses_regain_space_when_the_window_grows() {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(true);
    let mut viewer = Viewer::default();
    viewer.pages.push(("Test".into(), "Read only\n".repeat(90)));
    for height in [340., 340., 768.] {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(840., height))),
            ..Default::default()
        };
        let mut viewport = 0.;
        let _ = ctx.run(raw, |ctx| viewport = viewer.draw(ctx).unwrap().1);
        assert_eq!(viewport, (height - 36. - 74.).min(530.));
    }
}

#[cfg(all(test, windows))]
#[test]
fn separate_license_viewport_handles_escape_and_system_close() {
    // The immediate renderer is thread-local. Don't replace another test host.
    std::thread::spawn(|| {
        use egui::{Context, RawInput, ViewportEvent, ViewportId, ViewportInfo};
        let ctx = Context::default();
        ctx.set_embed_viewports(false);
        let mode = std::rc::Rc::new(std::cell::Cell::new(0));
        let input = mode.clone();
        let id = ViewportId::from_hash_of("halljoy-licenses");
        Context::set_immediate_viewport_renderer(move |ctx, mut window| {
            assert_eq!(window.ids.this, id);
            assert_eq!(window.ids.parent, ViewportId::ROOT);
            let mut raw = RawInput {
                viewport_id: id,
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(340., 300.))),
                ..Default::default()
            };
            let mut info = ViewportInfo { parent: Some(ViewportId::ROOT), ..Default::default() };
            if input.get() == 1 {
                raw.events.push(egui::Event::Key {
                    key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            if input.get() == 2 { info.events.push(ViewportEvent::Close); }
            raw.viewports.insert(id, info);
            let frame = ctx.run(raw, |ctx| (window.viewport_ui_cb)(ctx));
            assert!(!frame.shapes.is_empty());
        });
        let mut viewer = Viewer::default();
        for action in [1, 2] {
            mode.set(0);
            viewer.pages.push(("Test".into(), "Read only\n".repeat(90)));
            let _ = ctx.run(RawInput::default(), |ctx| {
                let (total, height) = viewer.draw(ctx).unwrap();
                assert!(height > 0. && total > height);
            });
            assert!(viewer.visible());
            mode.set(action);
            let _ = ctx.run(RawInput::default(), |ctx| { viewer.draw(ctx); });
            assert!(!viewer.visible());
        }
    }).join().unwrap();
}

#[cfg(all(test, not(windows)))]
#[test]
fn license_viewer_scales_to_window() {
    verify().unwrap();
}

#[cfg(test)]
#[test]
fn license_pages_preserve_text_and_group_duplicate_terms() {
    let source = "# HallJoy Rust dependencies on Windows\n\n* example\n\n## 1. A, B\n\nMIT\n\n## 2. C\n\nTerms\n";
    let mut v = Viewer::default();
    v.append(source);
    assert_eq!(v.pages.len(), 3);
    assert_eq!(v.pages[1].0, "1. A, B");
    assert_eq!(
        v.pages
            .iter()
            .map(|(_, text)| text.as_str())
            .collect::<String>(),
        source
    );
}

#[test]
fn license_selection_is_copyable_but_never_editable() {
    use egui::{Context, Event, Key, Modifiers, OutputCommand, RawInput};
    let mut viewer = Viewer::default();
    let contents = "Пример ©\nExample terms and conditions\n".repeat(75);
    viewer.pages.push(("Document".to_owned(), contents.clone()));
    let ctx = Context::default();
    let draw = |v: &mut Viewer, events| ctx.run(RawInput {
        events,
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(460., 440.))),
        ..Default::default()
    }, |ctx| { v.draw(ctx); });
    for _ in 0..3 {
        draw(&mut viewer, vec![]);
    }
    let id = egui::Id::new(("license-document", 0usize));
    ctx.memory_mut(|m| m.request_focus(id));
    let out = draw(&mut viewer, vec![Event::Key {
        key: Key::A, physical_key: None, pressed: true, repeat: false,
        modifiers: Modifiers { ctrl: true, command: true, ..Default::default() },
    }, Event::Copy]);
    assert!(out.platform_output.commands.iter().any(|c| matches!(c, OutputCommand::CopyText(t) if t == &contents)));
    draw(&mut viewer, vec![Event::Paste("must not change".into()), Event::Cut]);
    assert_eq!(viewer.pages[0].1, contents);
    assert!(viewer.visible());
    draw(&mut viewer, vec![Event::Key {
        key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE,
    }]);
    assert!(!viewer.visible());
}
