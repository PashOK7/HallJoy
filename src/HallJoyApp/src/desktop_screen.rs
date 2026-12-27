//! Native work areas, display scale and desktop coordinates. Window
//! placement, clamping, state and persistence are shared by all desktops.
use super::Rect;
#[cfg(windows)]
pub(super) use crate::os::desktop::work_areas;

pub(super) fn dpi(_area: Rect, fallback: i32) -> i32 {
    #[cfg(target_os = "linux")]
    if let Some(factor) = std::env::var("WINIT_X11_SCALE_FACTOR").ok()
        .and_then(|v| v.parse::<f32>().ok()).filter(|f| (0.5..=8.0).contains(f))
    {
        return (factor * 96.).round() as i32;
    }
    #[cfg(windows)]
    if let Some(value) = crate::os::desktop::dpi(_area) { return value; }
    fallback
}

pub(super) fn coordinate(value: i32, _from: i32, _to: i32) -> i32 {
    #[cfg(target_os = "macos")]
    { screen_coordinate(value, _from, _to) }
    #[cfg(not(target_os = "macos"))]
    { value }
}

pub(super) fn rescale(area: Rect, from: i32, to: i32) -> Rect {
    Rect {
        x: coordinate(area.x, from, to),
        y: coordinate(area.y, from, to),
        w: coordinate(area.w, from, to),
        h: coordinate(area.h, from, to),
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
pub(super) fn work_areas(dpi: i32) -> Option<Vec<Rect>> {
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
pub(super) fn work_areas(_dpi: i32) -> Option<Vec<Rect>> {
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
