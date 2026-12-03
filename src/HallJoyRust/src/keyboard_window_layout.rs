use crate::ui_scene::{Rect, scale};
use std::mem::size_of;

#[repr(C)]
pub struct KeyboardWindowLayout {
    banner: Rect,
    tabs: Rect,
    resize_pages: u32,
}

impl KeyboardWindowLayout {
    fn new(
        client: Rect,
        keyboard_bottom: i32,
        banner_height: i32,
        dpi: u32,
        visible_pages: u32,
    ) -> Self {
        let inset = scale(dpi, 12);
        let width = (client.width() - scale(dpi, 24)).max(10);
        let banner_top = keyboard_bottom + scale(dpi, 8);
        let banner_bottom = banner_top + banner_height;
        let tab_top = if banner_height > 0 {
            banner_bottom + scale(dpi, 8)
        } else {
            keyboard_bottom + inset
        };
        let tab_height = (client.height() - tab_top - inset).max(10);
        Self {
            banner: Rect::new(inset, banner_top, inset + width, banner_bottom),
            tabs: Rect::new(inset, tab_top, inset + width, tab_top + tab_height),
            resize_pages: visible_pages,
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_keyboard_window_layout_v1(
    client: &Rect,
    keyboard_bottom: i32,
    banner_height: i32,
    dpi: u32,
    visible_pages: u32,
    layout: &mut KeyboardWindowLayout,
) {
    *layout =
        KeyboardWindowLayout::new(*client, keyboard_bottom, banner_height, dpi, visible_pages);
}

#[repr(C)]
pub struct KeyTransform {
    dpi: u32,
    scale: f32,
    x: i32,
    y: i32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_keyboard_canvas_bounds_v1(
    client: &Rect,
    keyboard: &Rect,
    mouse: &Rect,
    dpi: u32,
    bounds: &mut Rect,
) {
    let edge = |last: i32, limit: i32| (last + scale(dpi, 4)).clamp(1, limit.max(1));
    *bounds = Rect::new(
        0,
        0,
        edge(keyboard.right.max(mouse.right), client.right),
        edge(keyboard.bottom.max(mouse.bottom), client.bottom),
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_keyboard_key_rect_v1(
    transform: &KeyTransform,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    bounds: &mut Rect,
) {
    let to_client = |value: i32| {
        // Match Win32 MulDiv's rounding for negative custom layout coordinates.
        let physical = scale(transform.dpi, value.abs()) * value.signum();
        (f64::from(physical) * f64::from(transform.scale)).round() as i32
    };
    let left = transform.x + to_client(x);
    let top = transform.y + to_client(y);
    *bounds = Rect::new(
        left,
        top,
        left + to_client(width).max(8),
        top + to_client(height).max(8),
    );
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct KeyHitRegion {
    bounds: Rect,
    notch_x: i32,
    notch_y: i32,
    hid: u32,
}

impl KeyHitRegion {
    fn contains(self, x: i32, y: i32) -> bool {
        self.bounds.contains(x, y)
            && (self.notch_x == 0
                || x >= self.bounds.left + self.notch_x
                || y < self.bounds.top + self.notch_y)
    }

    fn distance_squared(self, x: i32, y: i32, follow_contour: bool) -> u64 {
        fn distance(bounds: Rect, x: i32, y: i32) -> u64 {
            let dx = u64::from(x.abs_diff(x.clamp(bounds.left, bounds.right)));
            let dy = u64::from(y.abs_diff(y.clamp(bounds.top, bounds.bottom)));
            (dx * dx).saturating_add(dy * dy)
        }
        if !follow_contour || self.notch_x == 0 {
            return distance(self.bounds, x, y);
        }
        let top = Rect {
            bottom: self.bounds.top + self.notch_y,
            ..self.bounds
        };
        let right = Rect {
            left: self.bounds.left + self.notch_x,
            ..self.bounds
        };
        distance(top, x, y).min(distance(right, x, y))
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_keyboard_hit_region_v1(
    bounds: &Rect,
    nominal_width: i32,
    nominal_height: i32,
    notch_width: i32,
    notch_height: i32,
    hid: u32,
    region: &mut KeyHitRegion,
) {
    *region = KeyHitRegion {
        bounds: *bounds,
        hid,
        ..KeyHitRegion::default()
    };
    if notch_width > 0 && nominal_width > 0 && nominal_height > 0 {
        let scale_notch = |notch, extent: i32, nominal| {
            (f64::from(notch) * f64::from(extent) / f64::from(nominal)).round() as i32
        };
        let width = bounds.width();
        let height = bounds.height();
        if width > 1 && height > 1 {
            region.notch_x = scale_notch(notch_width, width, nominal_width).clamp(1, width - 1);
            region.notch_y = scale_notch(notch_height, height, nominal_height).clamp(1, height - 1);
        }
    }
}

fn hit_test(regions: &[KeyHitRegion], x: i32, y: i32, snap_px: i32, palette_drop: bool) -> usize {
    if snap_px < 0 {
        // Later-painted keys and mouse slots sit above earlier keys.
        return regions
            .iter()
            .rposition(|key| key.contains(x, y))
            .unwrap_or(regions.len());
    }

    let threshold = (snap_px as u64).pow(2);
    regions
        .iter()
        .enumerate()
        .filter(|(_, key)| {
            key.hid != 0 && key.bounds.left < key.bounds.right && key.bounds.top < key.bounds.bottom
        })
        .map(|(index, key)| (index, key.distance_squared(x, y, palette_drop)))
        .min_by_key(|&(index, distance)| {
            let tie = if palette_drop {
                regions.len() - index
            } else {
                index
            };
            (distance, tie)
        })
        .filter(|&(_, distance)| distance <= threshold)
        .map_or(regions.len(), |(index, _)| index)
}

/// # Safety
/// For a nonempty input, regions must point to count initialized entries
/// that stay readable for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_keyboard_hit_test_v1(
    regions: *const KeyHitRegion,
    count: usize,
    x: i32,
    y: i32,
    snap_px: i32,
    palette_drop: u32,
) -> usize {
    if count == 0 || regions.is_null() || count > isize::MAX as usize / size_of::<KeyHitRegion>() {
        return count;
    }
    let regions = unsafe { std::slice::from_raw_parts(regions, count) };
    hit_test(regions, x, y, snap_px, palette_drop != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_hits_use_the_cutout_edges_and_frontmost_key() {
        let enter = KeyHitRegion {
            bounds: Rect::new(0, 0, 40, 60),
            notch_x: 9,
            notch_y: 28,
            hid: 40,
        };
        let beside = KeyHitRegion {
            bounds: Rect::new(0, 29, 8, 50),
            hid: 0,
            ..KeyHitRegion::default()
        };
        let front = KeyHitRegion {
            bounds: Rect::new(28, 4, 45, 22),
            hid: 5,
            ..KeyHitRegion::default()
        };
        let keys = [enter, beside, front];
        assert_eq!(hit_test(&keys, 8, 28, -1, false), keys.len());
        assert_eq!(hit_test(&keys, 9, 28, -1, false), 0);
        assert_eq!(hit_test(&keys, 7, 29, -1, false), 1);
        assert_eq!(hit_test(&keys, 28, 4, -1, false), 2);
        assert_eq!(hit_test(&keys, 40, 59, -1, false), keys.len());
        assert_eq!(hit_test(&keys, 3, 5, -1, false), 0);
    }

    #[test]
    fn snapping_keeps_the_two_existing_drop_rules() {
        let enter = KeyHitRegion {
            bounds: Rect::new(0, 0, 40, 60),
            notch_x: 10,
            notch_y: 28,
            hid: 40,
        };
        let beside = KeyHitRegion {
            bounds: Rect::new(-8, 29, 0, 60),
            hid: 4,
            ..KeyHitRegion::default()
        };
        let keys = [enter, beside];
        assert_eq!(hit_test(&keys, 2, 45, 4, true), 1);
        assert_eq!(hit_test(&keys, 2, 45, 4, false), 0);
        assert_eq!(hit_test(&keys, -14, 45, 4, true), keys.len());
        let overlap = [beside, beside];
        assert_eq!(hit_test(&overlap, -8, 45, 4, true), 1);
        assert_eq!(hit_test(&overlap, -8, 45, 4, false), 0);
    }

    #[test]
    fn canvas_only_follows_the_preview_and_mouse_panel_bounds() {
        let keyboard = Rect::new(12, 8, 905, 248);
        let mut frame = Rect::default();
        for width in [940, 1000, 1200, 1650] {
            let client = Rect::new(0, 0, width, 800);
            halljoy_keyboard_canvas_bounds_v1(&client, &keyboard, &Rect::default(), 96, &mut frame);
            assert_eq!(frame, Rect::new(0, 0, 909, 252));
        }
        let client = Rect::new(0, 0, 1200, 800);
        let mouse = Rect::new(1032, 18, 1188, 270);
        halljoy_keyboard_canvas_bounds_v1(&client, &keyboard, &mouse, 96, &mut frame);
        assert_eq!(frame, Rect::new(0, 0, 1192, 274));
    }

    #[test]
    fn key_rects_preserve_rounding_and_minimum_click_area() {
        let transform = KeyTransform {
            dpi: 120,
            scale: 0.5,
            x: 15,
            y: 10,
        };
        let mut bounds = Rect::default();
        halljoy_keyboard_key_rect_v1(&transform, -2, 4, 10, 4, &mut bounds);
        assert_eq!(bounds, Rect::new(13, 13, 21, 21));
    }

    #[test]
    fn original_banner_gap_and_tab_dimensions_follow_dpi() {
        let client = Rect::new(0, 0, 960, 720);
        let hidden = KeyboardWindowLayout::new(client, 210, 0, 96, 0b0010);
        assert_eq!(hidden.tabs, Rect::new(12, 222, 948, 708));
        assert_eq!(hidden.resize_pages, 0b0010);
        let shown = KeyboardWindowLayout::new(client, 210, 54, 144, 0b0010);
        assert_eq!(shown.banner, Rect::new(18, 222, 942, 276));
        assert_eq!(shown.tabs, Rect::new(18, 288, 942, 702));
        assert_eq!(shown.resize_pages, 0b0010);
    }

    #[test]
    fn keeps_minimum_size_and_allows_no_visible_pages() {
        let layout = KeyboardWindowLayout::new(Rect::new(0, 0, 20, 32), 90, 0, 120, 0);
        assert_eq!((layout.tabs.width(), layout.tabs.height()), (10, 10));
        assert_eq!(layout.resize_pages, 0);
    }
}
