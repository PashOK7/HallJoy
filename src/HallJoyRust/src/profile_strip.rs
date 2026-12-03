use crate::ui_scene::{Rect, scale};

#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SelectorMode {
    #[default]
    Full,
    Compact,
    Icon,
}

#[repr(C)]
#[derive(Default)]
pub struct SelectorPlacement {
    bounds: Rect,
    mode: SelectorMode,
}

fn selector_height(tab_height: i32, dpi: u32) -> i32 {
    scale(dpi, 22).max(tab_height - scale(dpi, 2))
}

fn icon_width(height: i32, dpi: u32) -> i32 {
    height * 2 + scale(dpi, 4)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_profile_selector_place_v1(
    client_right: i32,
    last_tab: &Rect,
    dpi: u32,
    output: &mut SelectorPlacement,
) {
    let px = |value| scale(dpi, value);
    let tab_height = last_tab.height();
    let height = selector_height(tab_height, dpi);
    let room = client_right - last_tab.right - px(10);

    let (width, mode) = if room >= px(200) {
        (room.min(px(300)), SelectorMode::Full)
    } else if room >= px(130) {
        (room.min(px(180)), SelectorMode::Compact)
    } else {
        (icon_width(height, dpi), SelectorMode::Icon)
    };

    let right = client_right - px(2);
    let top = last_tab.top + (tab_height - height) / 2;
    *output = SelectorPlacement {
        bounds: Rect::new(right - width, top, right, top + height),
        mode,
    };
}

// Preserve the tab order across row changes and keep room for the profile
// controls on the last row. Only compress labels if no split fits at full width.
fn layout_tabs(
    width: i32,
    row_height: i32,
    dpi: u32,
    reserve_profile: bool,
    widths: &[i32],
    tabs: &mut [Rect],
) -> u32 {
    if widths.is_empty() {
        return 0;
    }
    let inset = scale(dpi, 2);
    let usable = (width - 2 * inset).max(0);
    let reserved = if reserve_profile {
        icon_width(selector_height(row_height, dpi), dpi) + scale(dpi, 4)
    } else {
        0
    };
    let last_row = (usable - reserved).max(0);
    let total: i32 = widths.iter().sum();
    let split = if total > last_row && widths.len() > 1 {
        (1..widths.len())
            .rev()
            .min_by_key(|&split| {
                let first: i32 = widths[..split].iter().sum();
                (first - usable).max(0) + (total - first - last_row).max(0)
            })
            .unwrap_or(0)
    } else {
        0
    };

    let place_row = |widths: &[i32], tabs: &mut [Rect], top: i32, available: i32| {
        let total: i32 = widths.iter().sum();
        let used = total.min(available);
        let mut measured = 0;
        let mut left = inset;
        for (&width, tab) in widths.iter().zip(tabs) {
            measured += width;
            let right = inset + measured * used / total.max(1);
            *tab = Rect::new(left, top, right, top + row_height);
            left = right;
        }
    };
    place_row(&widths[..split], &mut tabs[..split], inset, usable);
    let wrapped = split != 0;
    let top = inset + if wrapped { row_height } else { 0 };
    place_row(&widths[split..], &mut tabs[split..], top, last_row);
    1 + u32::from(wrapped)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_tabs_layout_v1(
    width: i32,
    row_height: i32,
    dpi: u32,
    reserve_profile: u32,
    widths: *const i32,
    tabs: *mut Rect,
    count: u32,
) -> u32 {
    if count == 0 || count > 16 || widths.is_null() || tabs.is_null() {
        return 0;
    }
    let widths = unsafe { std::slice::from_raw_parts(widths, count as usize) };
    let tabs = unsafe { std::slice::from_raw_parts_mut(tabs, count as usize) };
    layout_tabs(width, row_height, dpi, reserve_profile != 0, widths, tabs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_before_profile_overlap_and_fits_long_labels_in_two_rows() {
        let natural = [58, 98, 119, 110, 99, 62, 92];
        for dpi in [96, 120, 144, 192] {
            let px = |value| scale(dpi, value);
            let widths = natural.map(px);
            let mut tabs = [Rect::default(); 7];
            let mut placement = SelectorPlacement::default();
            for (width, rows) in [(1100, 1), (660, 2), (445, 2), (240, 2)] {
                assert_eq!(
                    layout_tabs(px(width), px(24), dpi, true, &widths, &mut tabs),
                    rows
                );
                halljoy_profile_selector_place_v1(px(width), &tabs[6], dpi, &mut placement);
                assert!(tabs[6].right < placement.bounds.left);
                for (i, tab) in tabs.iter().enumerate() {
                    assert!(tab.width() > 0 && tab.right <= px(width));
                    if width >= 445 {
                        assert_eq!(tab.width(), widths[i]);
                    }
                    if i > 0 && tabs[i - 1].top == tab.top {
                        assert_eq!(tabs[i - 1].right, tab.left);
                    }
                }
            }
        }
    }

    #[test]
    fn keeps_original_geometry_as_midi_tab_is_added_and_removed() {
        for dpi in [96, 120, 144, 192] {
            let px = |value| scale(dpi, value);
            let profiles = Rect::new(px(320), px(2), px(390), px(26));
            let midi = Rect::new(profiles.right, px(2), px(490), px(26));
            let mut placement = SelectorPlacement::default();

            for (client_right, expected_mode) in
                [(620, SelectorMode::Icon), (665, SelectorMode::Compact)]
            {
                let right = px(client_right);
                halljoy_profile_selector_place_v1(right, &profiles, dpi, &mut placement);
                assert_eq!(placement.mode, SelectorMode::Full);
                let before = placement.bounds;

                halljoy_profile_selector_place_v1(right, &midi, dpi, &mut placement);
                assert_eq!(placement.mode, expected_mode);
                assert_eq!(placement.bounds.right, before.right);
                assert_eq!(placement.bounds.top, before.top);
                assert_eq!(placement.bounds.height(), before.height());
                assert!(placement.bounds.left > before.left);
                assert!(placement.bounds.left >= midi.right);

                halljoy_profile_selector_place_v1(right, &profiles, dpi, &mut placement);
                assert_eq!(placement.bounds, before);
            }
        }
    }
}
