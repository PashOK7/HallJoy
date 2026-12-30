use crate::mouse_preview::{self, MousePreviewLayout};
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

pub const KEY_MARGIN: i32 = 12;
pub const KEY_MIN_DIM: i32 = 18;

#[repr(C)]
pub struct KeyTransform {
    pub dpi: u32,
    pub scale: f32,
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
pub struct PreviewMetrics {
    pub transform: KeyTransform,
    pub width: i32,
    pub height: i32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_keyboard_preview_metrics_v1(
    client: &Rect,
    dpi: u32,
    rightmost_key: i32,
    lowest_key: i32,
    mouse_visible: bool,
) -> PreviewMetrics {
    preview_metrics(
        *client,
        dpi,
        rightmost_key,
        lowest_key,
        if mouse_visible { 1.0 } else { 0.0 },
    )
}

fn preview_metrics(
    client: Rect,
    dpi: u32,
    rightmost_key: i32,
    lowest_key: i32,
    mouse_progress: f32,
) -> PreviewMetrics {
    let px = |value| scale(dpi, value);
    let base_width = px(2 * KEY_MARGIN + rightmost_key.max(1)).max(1);
    let base_height = px(KEY_MARGIN + lowest_key.max(40)).max(1);
    let reserved = (px(176) as f32 * mouse_progress).round() as i32;
    let available_width = (client.width().max(1) - 2 * px(12) - reserved).max(1);
    let available_height = (client.height().max(1) - px(8) - px(12) - px(170)).max(1);
    let scale = (available_width as f32 / base_width as f32)
        .min(available_height as f32 / base_height as f32)
        .clamp(0.01, 1.0);
    let extent = |value: i32| (f64::from(value) * f64::from(scale)).round().max(1.0) as i32;
    let height = extent(base_height);
    PreviewMetrics {
        transform: KeyTransform {
            dpi,
            scale,
            x: px(12),
            y: px(8).min((client.height().max(1) - px(12) - height).max(0)),
        },
        width: extent(base_width),
        height,
    }
}

#[repr(C)]
pub struct PreviewSurface {
    pub metrics: PreviewMetrics,
    pub housing: Rect,
    pub mouse: MousePreviewLayout,
    pub bottom: i32,
    minimum_bottom: i32,
    maximum_bottom: i32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_keyboard_preview_surface_v1(
    client: &Rect,
    dpi: u32,
    key_extent: &Rect,
    mouse_progress: f32,
    surface: &mut PreviewSurface,
) {
    *surface = preview_surface(*client, dpi, *key_extent, mouse_progress);
}

const HOUSING_PAD: f32 = 6.0;
const PREVIEW_GAP: f32 = 12.0;

fn preview_extent(transform: &KeyTransform, value: f32) -> i32 {
    (f64::from(value) * f64::from(transform.dpi) / 96.0 * f64::from(transform.scale)).round()
        as i32
}

pub fn preview_surface(client: Rect, dpi: u32, keys: Rect, mouse_progress: f32) -> PreviewSurface {
    let mouse_progress = mouse_progress.clamp(0.0, 1.0);
    let key_width = keys.width().max(1) as f32;
    let key_height = keys.height().max(1) as f32;
    let housing_width = key_width + 2.0 * HOUSING_PAD;
    let housing_height = key_height + 2.0 * HOUSING_PAD;
    let mouse_height = (housing_height * 0.9).min(mouse_preview::HEIGHT as f32);
    let mouse_width = mouse_height * mouse_preview::WIDTH as f32 / mouse_preview::HEIGHT as f32;
    let margin_top = scale(dpi, 8);
    let available_height = (client.height() - margin_top - scale(dpi, 182)).max(1);
    // Leave room for rounding the separate pixel bounds and keep the original
    // maximum physical key size, even if the window is unusually wide.
    let available_width = (client.width() - 3).max(1);
    let dpi_scale = dpi.max(1) as f32 / 96.0;
    let scale_at = |fraction: f32| {
        let span = housing_width + 2.0 * PREVIEW_GAP + fraction * (PREVIEW_GAP + mouse_width);
        (available_width as f32 / (span * dpi_scale))
            .min(available_height as f32 / (housing_height * dpi_scale))
            .min(1.0)
    };
    let mut transform = KeyTransform {
        dpi,
        scale: scale_at(mouse_progress),
        x: 0,
        y: 0,
    };
    let px = |value| preview_extent(&transform, value);
    let pad = px(HOUSING_PAD);
    let gap = px(PREVIEW_GAP);
    let width = px(key_width).max(1) + 2 * pad;
    let height = px(key_height).max(1) + 2 * pad;
    let drawn_width = px(mouse_width * mouse_progress);
    let drawn_height = px(mouse_height * mouse_progress);
    let inner_gap = px(PREVIEW_GAP * mouse_progress);
    let left = client.left + gap;
    let top = client.top + margin_top;
    let housing = Rect::new(left, top, left + width, top + height);
    let mouse_left = housing.right + inner_gap;
    let mouse_top = top + (height - drawn_height) / 2;
    let body = Rect::new(
        mouse_left,
        mouse_top,
        mouse_left + drawn_width,
        mouse_top + drawn_height,
    );
    // Surface keys are measured from the first logical key, just inside the case.
    transform.x = left + pad;
    transform.y = top + pad;

    let endpoint_bottom = |fraction| {
        let endpoint = KeyTransform {
            dpi,
            scale: scale_at(fraction),
            x: 0,
            y: 0,
        };
        let px = |value| preview_extent(&endpoint, value);
        top + px(key_height).max(1) + 2 * px(HOUSING_PAD)
    };
    PreviewSurface {
        metrics: PreviewMetrics { transform, width, height },
        housing,
        mouse: mouse_preview::layout_in_body(body),
        bottom: housing.bottom,
        minimum_bottom: endpoint_bottom(1.0),
        maximum_bottom: endpoint_bottom(0.0),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_keyboard_surface_key_rect_v1(
    transform: &KeyTransform,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    bounds: &mut Rect,
) {
    let px = |v| preview_extent(transform, v as f32);
    let left = px(x) + transform.x;
    let top = px(y) + transform.y;
    *bounds = Rect::new(
        left,
        top,
        (px(x + width) + transform.x).max(left + 1),
        (px(y + height) + transform.y).max(top + 1),
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_keyboard_canvas_bounds_v1(
    client: &Rect,
    keyboard: &Rect,
    mouse: &Rect,
    dpi: u32,
    bounds: &mut Rect,
) {
    let edge = |last: i32, limit: i32| (last + scale(dpi, crate::preview_glow::HALO)).clamp(1, limit.max(1));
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
    pub bounds: Rect,
    pub notch_x: i32,
    pub notch_y: i32,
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

/// Transform the inner corner as an absolute edge, just like the adjacent
/// keys. Scaling a fraction of an already rounded height can drift by 1 px.
pub fn surface_key_region(
    transform: &KeyTransform,
    [x, y, w, h]: [i32; 4],
    [cut, step]: [i32; 2],
    hid: u32,
) -> KeyHitRegion {
    let mut bounds = Rect::default();
    halljoy_keyboard_surface_key_rect_v1(
        transform, x, y, w.max(KEY_MIN_DIM), h.max(KEY_MIN_DIM), &mut bounds,
    );
    let mut region = KeyHitRegion { bounds, hid, ..KeyHitRegion::default() };
    if cut > 0 && step > 0 && bounds.width() > 1 && bounds.height() > 1 {
        if w < KEY_MIN_DIM || h < KEY_MIN_DIM {
            // Tiny custom keys are enlarged. Preserve their proportional cut.
            halljoy_keyboard_hit_region_v1(&bounds, w, h, cut, step, hid, &mut region);
        } else {
            let px = |v| preview_extent(transform, v as f32);
            region.notch_x = (transform.x + px(x + cut) - bounds.left).clamp(1, bounds.width() - 1);
            region.notch_y = (transform.y + px(y + step) - bounds.top).clamp(1, bounds.height() - 1);
        }
    }
    region
}

pub fn hit_test(
    regions: &[KeyHitRegion],
    x: i32,
    y: i32,
    snap_px: i32,
    palette_drop: bool,
) -> usize {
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
    fn iso_shoulder_and_hit_area_follow_the_row_at_fractional_scales() {
        for dpi in [96, 120, 144, 168, 192] {
            for percent in 45..=175 {
                let t = KeyTransform { dpi, scale: percent as f32 / 100.0, x: 7, y: 13 };
                let enter = surface_key_region(&t, [560, 42, 60, 80], [11, 38], 40);
                let upper = surface_key_region(&t, [519, 42, 38, 38], [0, 0], 48);
                let lower = surface_key_region(&t, [530, 84, 38, 38], [0, 0], 50);
                let edge = upper.bounds.bottom;
                assert_eq!(enter.bounds.top + enter.notch_y, edge);
                assert_eq!(enter.bounds.bottom, lower.bounds.bottom);
                assert!(enter.contains(enter.bounds.left, edge - 1));
                assert!(!enter.contains(enter.bounds.left, edge));
                assert!(enter.contains(enter.bounds.left + enter.notch_x, edge));
            }
        }
    }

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
    fn one_scale_fits_the_left_aligned_keyboard_and_mouse() {
        for keys in [Rect::new(0, 0, 894, 270), Rect::new(-8, 4, 540, 204)] {
            let nominal_case_height = keys.height() as f32 + 2.0 * HOUSING_PAD;
            let nominal_mouse_height = (nominal_case_height * 0.9).min(mouse_preview::HEIGHT as f32);
            for dpi in [96, 120, 144, 192, 288] {
                for height in [260, 440, 900] {
                    let mut previous_width = 0;
                    for width in [240, 280, 360, 600, 900, 1100, 1650, 2400] {
                        let client = Rect::new(0, 0, scale(dpi, width), scale(dpi, height));
                        let open = preview_surface(client, dpi, keys, 1.0);
                        let transform = &open.metrics.transform;
                        let pad = preview_extent(transform, HOUSING_PAD);
                        let gap = preview_extent(transform, PREVIEW_GAP);
                        assert_eq!(open.housing.left, client.left + gap);
                        assert_eq!(open.housing.right + gap, open.mouse.body.left);
                        assert!(open.mouse.body.right + gap <= client.right);
                        assert_eq!(open.mouse.body.height(), preview_extent(transform, nominal_mouse_height));
                        assert!(open.mouse.body.width() >= previous_width);
                        previous_width = open.mouse.body.width();

                        let mut first = Rect::default();
                        let mut last = Rect::default();
                        halljoy_keyboard_surface_key_rect_v1(transform, 0, 0, 38, 40, &mut first);
                        halljoy_keyboard_surface_key_rect_v1(
                            transform, keys.width() - 38, keys.height() - 40, 38, 40, &mut last,
                        );
                        assert_eq!(open.housing.left + pad, first.left);
                        assert_eq!(open.housing.top + pad, first.top);
                        assert_eq!(open.housing.right - pad, last.right);
                        assert_eq!(open.housing.bottom - pad, last.bottom);
                        assert!(open.mouse.body.intersect(open.housing).width() == 0);
                        assert!(open.mouse.body.bottom <= open.bottom);
                        for slot in open.mouse.slots {
                            assert_eq!(slot.intersect(open.mouse.body), slot);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn widening_past_the_preview_size_adds_space_to_the_right() {
        let keys = Rect::new(0, 0, 894, 270);
        let client = Rect::new(0, 0, 1200, 800);
        let wide = Rect::new(0, 0, 1800, 800);
        for progress in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let normal = preview_surface(client, 96, keys, progress);
            let expanded = preview_surface(wide, 96, keys, progress);
            assert_eq!(expanded.housing, normal.housing);
            assert_eq!(expanded.mouse.body, normal.mouse.body);
            assert_eq!(expanded.mouse.slots, normal.mouse.slots);
        }
    }

    #[test]
    fn keyboard_and_tabs_follow_every_intermediate_mouse_position() {
        let keys = Rect::new(0, 0, 894, 270);
        for dpi in [96, 144, 192] {
            for width in [240, 360, 600, 900, 1100, 1650] {
                let client = Rect::new(0, 0, scale(dpi, width), scale(dpi, 600));
                let closed = preview_surface(client, dpi, keys, 0.0);
                assert_eq!(closed.mouse.body, Rect::default());
                let mut previous = closed;
                for step in 1..=64 {
                    let surface = preview_surface(client, dpi, keys, step as f32 / 64.0);
                    assert!(surface.bottom <= previous.bottom);
                    assert!(surface.metrics.transform.scale <= previous.metrics.transform.scale);
                    assert!(surface.minimum_bottom <= surface.bottom);
                    assert!(surface.bottom <= surface.maximum_bottom);
                    if surface.mouse.body.width() > 0 {
                        assert!(surface.mouse.body.left >= surface.housing.right);
                        assert!(surface.mouse.body.right <= client.right);
                    }
                    previous = surface;
                }
            }
        }
    }

    #[test]
    fn canvas_only_follows_the_preview_and_mouse_panel_bounds() {
        let keyboard = Rect::new(12, 8, 905, 248);
        let mut frame = Rect::default();
        for width in [940, 1000, 1200, 1650] {
            let client = Rect::new(0, 0, width, 800);
            halljoy_keyboard_canvas_bounds_v1(&client, &keyboard, &Rect::default(), 96, &mut frame);
            assert_eq!(frame, Rect::new(0, 0, 913, 256));
        }
        let client = Rect::new(0, 0, 1200, 800);
        let mouse = Rect::new(1032, 18, 1188, 270);
        halljoy_keyboard_canvas_bounds_v1(&client, &keyboard, &mouse, 96, &mut frame);
        assert_eq!(frame, Rect::new(0, 0, 1196, 278));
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
