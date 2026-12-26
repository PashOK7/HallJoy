//! Window placement is global, independent of the active game profile.
//! The compositor owns placement on Wayland, but normal size still survives.
use super::{ProfileDocument, Store, egui};
use halljoy_mapping::window_placement::{DEFAULT, Rect, scale};
use std::io;
#[path = "desktop_screen.rs"]
mod screen;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Placement {
    rect: Rect,
    dpi: i32,
    positioned: bool,
    maximized: bool,
    // Monitor chosen in the original desktop coordinate space and estimated
    // startup DPI. The first frame supplies the actual scale and frame insets.
    restore: Option<(Rect, i32)>,
}
impl Default for Placement {
    fn default() -> Self {
        Self {
            rect: DEFAULT,
            dpi: 96,
            positioned: false,
            maximized: false,
            restore: None,
        }
    }
}

impl Placement {
    pub(super) fn read(doc: &ProfileDocument) -> Self {
        let number = |key| doc.get("Window", key).and_then(|v| v.parse::<i32>().ok());
        let Some((w, h)) = number("Width")
            .zip(number("Height"))
            .filter(|(w, h)| (1..=10000).contains(w) && (1..=10000).contains(h))
        else {
            return Self::default();
        };
        let dpi = number("Dpi")
            .filter(|d| (48..=768).contains(d))
            .unwrap_or(96);
        let point = number("PosX").zip(number("PosY")).filter(|(x, y)| {
            number("PlacementVersion") == Some(2)
                && (-100000..=100000).contains(x)
                && (-100000..=100000).contains(y)
        });
        let (x, y) = point.unwrap_or_default();
        Self {
            rect: Rect { x, y, w, h },
            dpi,
            positioned: point.is_some(),
            maximized: number("Maximized") == Some(1),
            restore: None,
        }
    }
    fn restore_rect(&self, area: Rect, dpi: i32, frame: (i32, i32)) -> Rect {
        let limits = Rect {
            w: (area.w - frame.0).max(1),
            h: (area.h - frame.1).max(1),
            ..area
        };
        Rect {
            w: scale(self.rect.w, self.dpi, dpi),
            h: scale(self.rect.h, self.dpi, dpi),
            x: screen::coordinate(self.rect.x, self.dpi, dpi),
            y: screen::coordinate(self.rect.y, self.dpi, dpi),
        }
        .fit(&[limits])
    }

    pub(super) fn viewport(&mut self) -> egui::ViewportBuilder {
        let mut builder = egui::ViewportBuilder::default()
            .with_min_inner_size([400., 345.])
            .with_maximized(self.maximized);
        let mut r = self.rect;
        let mut dpi = self.dpi;
        if self.positioned
            && !crate::native_wayland()
            && let Some(areas) = screen::work_areas(dpi)
            && !areas.is_empty()
        {
            let fit = r.fit(&areas);
            if let Some(area) = areas.into_iter().find(|a| a.intersection(fit) == Some(fit)) {
                dpi = screen::dpi(area, dpi);
                r = self.restore_rect(area, dpi, (0, 0));
                if !self.maximized {
                    self.restore = Some((area, dpi));
                }
                let px = dpi as f32 / 96.;
                builder = builder.with_position([r.x as f32 / px, r.y as f32 / px]);
            }
        }
        let px = dpi as f32 / 96.;
        builder.with_inner_size([r.w as f32 / px, r.h as f32 / px])
    }

    pub(super) fn observe(&mut self, ctx: &egui::Context) {
        let mut correction = None;
        ctx.input(|i| {
            let v = i.viewport();
            if v.minimized == Some(true) || v.fullscreen == Some(true) {
                return;
            }
            if let Some(maximized) = v.maximized {
                self.maximized = maximized;
            }
            if self.maximized {
                self.restore = None;
                return;
            }
            let bounds = v.inner_rect.unwrap_or_else(|| i.viewport_rect());
            // egui coordinates include user zoom. Only the monitor scale
            // belongs in a persisted DPI that will be used on the next launch.
            let px = i.pixels_per_point();
            let dpi = (v.native_pixels_per_point.unwrap_or(px) * 96.).round() as i32;
            let (w, h) = (
                (bounds.width() * px).round() as i32,
                (bounds.height() * px).round() as i32,
            );
            if !(48..=768).contains(&dpi) || !(1..=10000).contains(&w) || !(1..=10000).contains(&h)
            {
                return;
            }
            let mut r = Rect { w, h, ..self.rect };
            let restore = self.restore.take();
            if let Some(outer) = v.outer_rect {
                r.x = (outer.left() * px).round() as i32;
                r.y = (outer.top() * px).round() as i32;
                self.positioned = true;
                if let Some((area, guess)) = restore {
                    let frame = (
                        ((outer.width() * px).round() as i32 - w).max(0),
                        ((outer.height() * px).round() as i32 - h).max(0),
                    );
                    let area = screen::rescale(area, guess, dpi);
                    let target = self.restore_rect(area, dpi, frame);
                    // Do not repeatedly fight a tiling window manager or a user
                    // moving the window. Only correct our own startup estimate.
                    if guess != dpi || target != self.restore_rect(area, dpi, (0, 0)) {
                        correction = Some((r, target, px));
                    }
                }
            }
            self.rect = r;
            self.dpi = dpi;
        });
        if let Some((actual, target, px)) = correction {
            if actual.w != target.w || actual.h != target.h {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                    target.w as f32 / px,
                    target.h as f32 / px,
                )));
            }
            if actual.x != target.x || actual.y != target.y {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                    target.x as f32 / px,
                    target.y as f32 / px,
                )));
            }
        }
    }

    pub(super) fn save(self, store: &Store, last_layout: Option<&str>) -> io::Result<()> {
        if store.read_only() || store.root.join(".factory-reset").try_exists()? {
            return Ok(());
        }
        let mut doc = store.read("Default")?;
        let layout = last_layout.filter(|name| doc.get("KeyboardLayout", "LastAutomaticPreset") != Some(*name));
        if let Some(name) = layout {
            doc.set("KeyboardLayout", "LastAutomaticPreset", name);
        }
        if Self::read(&doc) == self {
            return if layout.is_some() { store.save("Default", &doc) } else { Ok(()) };
        }
        let r = self.rect;
        for (key, n) in [
            ("Width", r.w),
            ("Height", r.h),
            ("Dpi", self.dpi),
            ("Maximized", self.maximized as i32),
        ] {
            doc.set("Window", key, &n.to_string());
        }
        if self.positioned {
            doc.set("Window", "PlacementVersion", "2");
            doc.set("Window", "PosX", &r.x.to_string());
            doc.set("Window", "PosY", &r.y.to_string());
        }
        store.save("Default", &doc)
    }
}

#[test]
fn normal_window_survives_maximize_minimize_and_profile_switch() {
    let root = std::env::temp_dir().join(format!("halljoy-placement-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let store = Store::at(root.clone()).unwrap();
    let mut doc = ProfileDocument::default();
    doc.set("Window", "Language", "ru");
    doc.set("Main", "ActiveGlobalProfile", "Race");
    store.save("Default", &doc).unwrap();
    let mut result = Placement::read(&doc);
    let ctx = egui::Context::default();
    for (max, min, width) in [
        (false, false, 740.),
        (true, false, 1920.),
        (false, true, 0.),
    ] {
        let mut input = egui::RawInput::default();
        let v = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
        v.maximized = Some(max);
        v.minimized = Some(min);
        let r = egui::Rect::from_min_size(egui::pos2(-1020., 50.), egui::vec2(width, 610.));
        v.outer_rect = Some(r);
        v.inner_rect = Some(r);
        let _ = ctx.run(input, |ctx| result.observe(ctx));
    }
    assert!(result.maximized);
    assert_eq!(
        result.rect,
        Rect {
            x: -1020,
            y: 50,
            w: 740,
            h: 610
        }
    );
    result.save(&store, None).unwrap();
    let saved = store.read("Default").unwrap();
    assert_eq!(Placement::read(&saved), result);
    assert_eq!(saved.get("Window", "Language"), Some("ru"));
    assert_eq!(saved.get("Main", "ActiveGlobalProfile"), Some("Race"));
    drop(store);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn scaled_restore_respects_physical_origin_frame_and_monitor_bounds() {
    let area = Rect {
        x: 0,
        y: 0,
        w: 1650,
        h: 1050,
    };
    let mut p = Placement {
        rect: Rect {
            x: 51,
            y: 69,
            w: 1080,
            h: 790,
        },
        positioned: true,
        restore: Some((area, 96)),
        ..Default::default()
    };
    let target = p.restore_rect(area, 120, (0, 0));
    assert_eq!(
        target,
        Rect {
            x: 51,
            y: 62,
            w: 1350,
            h: 988
        }
    );
    let ctx = egui::Context::default();
    for once in [true, false] {
        let mut input = egui::RawInput::default();
        let v = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
        v.native_pixels_per_point = Some(1.25);
        let origin = egui::pos2(51., 69.);
        v.outer_rect = Some(egui::Rect::from_min_size(origin, egui::vec2(1088., 814.4)));
        v.inner_rect = Some(egui::Rect::from_min_size(origin, egui::vec2(1080., 790.4)));
        let output = ctx.run(input, |ctx| p.observe(ctx));
        let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
        assert_eq!(
            commands.iter().any(|cmd| matches!(cmd,
                egui::ViewportCommand::OuterPosition(at) if
                (at.x * 1.25).round() == 51. && (at.y * 1.25).round() == 32.
            )),
            once,
            "{commands:?}"
        );
    }
    p.rect.x = -1500;
    p.rect.y = -10;
    let left = Rect {
        x: -1920,
        y: -100,
        w: 1920,
        h: 1080,
    };
    let r = p.restore_rect(left, 96, (8, 24));
    assert_eq!((r.x, r.y), (-1500, -10));
    assert_eq!((r.w, r.h), (1080, 790));
}

#[test]
fn egui_zoom_is_not_the_screen_dpi() {
    let mut p = Placement::default();
    let ctx = egui::Context::default();
    ctx.set_zoom_factor(1.5);
    let mut input = egui::RawInput::default();
    let v = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
    v.native_pixels_per_point = Some(1.);
    let r = egui::Rect::from_min_size(egui::pos2(50., 30.), egui::vec2(600., 400.));
    v.inner_rect = Some(r);
    v.outer_rect = Some(r);
    let _ = ctx.run(input, |ctx| p.observe(ctx));
    assert_eq!(p.dpi, 96);
    assert_eq!(
        p.rect,
        Rect {
            x: 75,
            y: 45,
            w: 900,
            h: 600
        }
    );
}
