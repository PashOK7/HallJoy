//! Window placement is global, independent of the active game profile.
//! The compositor owns placement on Wayland, but normal size still survives.
use super::{ProfileDocument, Store, egui};
use halljoy_mapping::window_placement::{DEFAULT, Rect, scale};
use std::io;
#[cfg(windows)]
use crate::os::desktop::work_areas;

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
            #[cfg(target_os = "macos")]
            x: screen_coordinate(self.rect.x, self.dpi, dpi),
            #[cfg(target_os = "macos")]
            y: screen_coordinate(self.rect.y, self.dpi, dpi),
            #[cfg(not(target_os = "macos"))]
            x: self.rect.x,
            #[cfg(not(target_os = "macos"))]
            y: self.rect.y,
        }
        .fit(&[limits])
    }

    pub(super) fn viewport(&mut self) -> egui::ViewportBuilder {
        let mut builder = egui::ViewportBuilder::default()
            .with_min_inner_size([400., 345.])
            .with_maximized(self.maximized);
        let mut r = self.rect;
        #[cfg(any(target_os = "linux", windows))]
        let mut dpi = self.dpi;
        #[cfg(target_os = "macos")]
        let dpi = self.dpi;
        if self.positioned
            && !crate::native_wayland()
            && let Some(areas) = work_areas(dpi)
            && !areas.is_empty()
        {
            let fit = r.fit(&areas);
            if let Some(area) = areas.into_iter().find(|a| a.intersection(fit) == Some(fit)) {
                #[cfg(target_os = "linux")]
                if let Some(factor) = std::env::var("WINIT_X11_SCALE_FACTOR")
                    .ok()
                    .and_then(|v| v.parse::<f32>().ok())
                    .filter(|f| (0.5..=8.0).contains(f))
                {
                    dpi = (factor * 96.).round() as i32;
                }
                #[cfg(windows)]
                if let Some(value) = crate::os::desktop::dpi(area) { dpi = value; }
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
                    #[cfg(target_os = "macos")]
                    let area = Rect {
                        x: screen_coordinate(area.x, guess, dpi),
                        y: screen_coordinate(area.y, guess, dpi),
                        w: screen_coordinate(area.w, guess, dpi),
                        h: screen_coordinate(area.h, guess, dpi),
                    };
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

    pub(super) fn save(self, store: &Store) -> io::Result<()> {
        if store.read_only() || store.root.join(".factory-reset").try_exists()? {
            return Ok(());
        }
        let mut doc = store.read("Default")?;
        if Self::read(&doc) == self {
            return Ok(());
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

// Cocoa reports a single logical desktop in points, including monitors
// left of or above the primary. Keep signs and zero when switching scale.
#[cfg(any(test, target_os = "macos"))]
fn screen_coordinate(value: i32, from: i32, to: i32) -> i32 {
    (f64::from(value) * f64::from(to) / f64::from(from)).round() as i32
}
#[test]
fn signed_screen_positions_preserve_cocoa_points() {
    assert_eq!(screen_coordinate(-1300, 96, 192), -2600);
    assert_eq!(screen_coordinate(0, 96, 192), 0);
    assert_eq!(screen_coordinate(-400, 192, 96), -200);
    assert_eq!(screen_coordinate(14520, 96, 192), 29040);
}

#[cfg(target_os = "macos")]
fn work_areas(dpi: i32) -> Option<Vec<Rect>> {
    let screens = objc2_app_kit::NSScreen::screens(objc2::MainThreadMarker::new()?);
    let primary_top = screens.firstObject()?.frame().size.height;
    let px = |pt: f64| (pt * f64::from(dpi) / 96.).round() as i32;
    Some((0..screens.count()).map(|i| {
        let r = screens.objectAtIndex(i).visibleFrame();
        Rect {
            x: px(r.origin.x),
            y: px(primary_top - r.origin.y - r.size.height),
            w: px(r.size.width),
            h: px(r.size.height),
        }
    }).collect())
}

// Read the X11 monitor list once at restore time. Never use a stale monitor
// position if a connection to the window manager cannot be established.
#[cfg(target_os = "linux")]
fn work_areas(_dpi: i32) -> Option<Vec<Rect>> {
    use x11rb::{
        connection::Connection,
        protocol::{
            randr::ConnectionExt as _,
            xproto::{AtomEnum, ConnectionExt as _},
        },
    };
    let (conn, index) = x11rb::connect(None).ok()?;
    let screen = &conn.setup().roots[index];
    let root = screen.root;
    let prop = |name: &[u8], start: u32, count: u32| -> Option<Vec<u32>> {
        let atom = conn.intern_atom(true, name).ok()?.reply().ok()?.atom;
        if atom == 0 {
            return None;
        }
        let result = conn
            .get_property(false, root, atom, AtomEnum::CARDINAL, start, count)
            .ok()?
            .reply()
            .ok()?;
        let values: Vec<_> = result.value32()?.collect();
        (values.len() == count as usize).then_some(values)
    };
    let desktop = prop(b"_NET_CURRENT_DESKTOP", 0, 1)
        .map(|p| p[0])
        .unwrap_or(0);
    let work = prop(b"_NET_WORKAREA", desktop.checked_mul(4)?, 4)
        .map(|p| Rect {
            x: p[0] as i32,
            y: p[1] as i32,
            w: p[2] as i32,
            h: p[3] as i32,
        })
        .filter(|r| r.w > 0 && r.h > 0);
    let mut areas = Vec::new();
    if let Some(reply) = conn
        .randr_get_monitors(root, true)
        .ok()
        .and_then(|r| r.reply().ok())
    {
        for m in reply.monitors {
            let bounds = Rect {
                x: m.x.into(),
                y: m.y.into(),
                w: m.width.into(),
                h: m.height.into(),
            };
            if bounds.w > 0 && bounds.h > 0 {
                areas.push(work.and_then(|w| w.intersection(bounds)).unwrap_or(bounds));
            }
        }
    }
    if areas.is_empty() {
        areas.push(work.unwrap_or(Rect {
            x: 0,
            y: 0,
            w: screen.width_in_pixels.into(),
            h: screen.height_in_pixels.into(),
        }));
    }
    Some(areas)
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
    result.save(&store).unwrap();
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
