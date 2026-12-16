//! Window placement is global, independent of the active game profile.
//! The compositor owns placement on Wayland, but normal size still survives.
use super::{ProfileDocument, Store, egui};
use halljoy_mapping::window_placement::{DEFAULT, Rect, scale};
use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Placement {
    rect: Rect,
    dpi: i32,
    positioned: bool,
    maximized: bool,
}
impl Default for Placement {
    fn default() -> Self {
        Self {
            rect: DEFAULT,
            dpi: 96,
            positioned: false,
            maximized: false,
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
        }
    }
    pub(super) fn viewport(self) -> egui::ViewportBuilder {
        let mut builder = egui::ViewportBuilder::default()
            .with_min_inner_size([400., 345.])
            .with_maximized(self.maximized);
        let mut r = self.rect;
        if self.positioned
            && std::env::var_os("WAYLAND_DISPLAY").is_none()
            && std::env::var_os("WAYLAND_SOCKET").is_none()
            && let Some(areas) = work_areas()
            && !areas.is_empty()
        {
            r = r.fit(&areas);
            let px = self.dpi as f32 / 96.;
            builder = builder.with_position([r.x as f32 / px, r.y as f32 / px]);
        }
        builder.with_inner_size([
            scale(r.w, self.dpi, 96) as f32,
            scale(r.h, self.dpi, 96) as f32,
        ])
    }

    pub(super) fn observe(&mut self, ctx: &egui::Context) {
        ctx.input(|i| {
            let v = i.viewport();
            if v.minimized == Some(true) || v.fullscreen == Some(true) {
                return;
            }
            if let Some(maximized) = v.maximized {
                self.maximized = maximized;
            }
            if self.maximized {
                return;
            }
            let bounds = v.inner_rect.unwrap_or_else(|| i.viewport_rect());
            let px = i.pixels_per_point();
            let dpi = (px * 96.).round() as i32;
            let (w, h) = (
                (bounds.width() * px).round() as i32,
                (bounds.height() * px).round() as i32,
            );
            if !(48..=768).contains(&dpi) || !(1..=10000).contains(&w) || !(1..=10000).contains(&h)
            {
                return;
            }
            let mut r = Rect { w, h, ..self.rect };
            if let Some(outer) = v.outer_rect {
                r.x = (outer.left() * px).round() as i32;
                r.y = (outer.top() * px).round() as i32;
                self.positioned = true;
            }
            self.rect = r;
            self.dpi = dpi;
        });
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

// Read the X11 monitor list once at restore time. Never use a stale monitor
// position if a connection to the window manager cannot be established.
fn work_areas() -> Option<Vec<Rect>> {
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
