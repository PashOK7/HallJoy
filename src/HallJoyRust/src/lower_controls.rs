//! Measurements come from the host font. The same geometry drives drawing,
//! hit tests, scroll extent and section animation at every display scale.
use super::*;

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct LabelWidths {
    pub snap: i32,
    pub block: i32,
    pub allow: i32,
    pub priority: i32,
    pub sensitivity: i32,
    pub shortcut: i32,
    pub clear: i32,
    pub spark_mode: i32,
    pub spark_rows: i32,
}

fn shift(r: &mut Rect, amount: i32) {
    r.top += amount;
    r.bottom += amount;
}

fn bounded(x: i32, width: i32, right: i32, y: i32, h: i32) -> Rect {
    Rect::new(x.min(right), y, (x + width.max(0)).min(right), y + h)
}

pub struct SparkLayout {
    pub mode_label: Rect,
    pub mode: Rect,
    pub rows_label: Rect,
    pub rows: Rect,
    pub next: i32,
}

pub fn spark(dpi: u32, width: i32, mode_text: i32, row_text: i32) -> SparkLayout {
    let px = |n| scale(dpi, n);
    let gap = px(8);
    let width = width.max(1);
    let height = px(28);
    let label_width = |text: i32, minimum: i32| {
        // Keep the drop-down reachable even in a very narrow translated window.
        (text + px(4)).max(px(minimum)).min((width - gap - px(84)).max(0))
    };
    let mode_w = label_width(mode_text, 112);
    let rows_w = label_width(row_text, 72);
    let wrap = mode_w + px(188) + rows_w + px(116) + 4 * gap > width;
    let mode_label = rect(0, 0, mode_w, height);
    let mode = bounded(mode_w + gap, px(188), width, 0, height);
    let row_x = if wrap { 0 } else { mode.right + 2 * gap };
    let row_y = if wrap { px(38) } else { 0 };
    let rows_label = rect(row_x, row_y, rows_w, height);
    let rows = bounded(rows_label.right + gap, px(116), width, row_y, height);
    SparkLayout { mode_label, mode, rows_label, rows, next: rows.bottom + px(10) }
}

pub struct PriorityLayout {
    pub priority: Rect,
    pub label: Rect,
    pub slider: Rect,
    pub chip: Rect,
}

pub fn priority(dpi: u32, width: i32, title: i32, sensitivity: i32) -> PriorityLayout {
    let px = |n| scale(dpi, n);
    let gap = px(8);
    let width = width.max(1);
    let h = px(26);
    let priority = rect(0, 0, px(180).max(title).min(width), h);
    let label_w = px(72).max(sensitivity + px(4)).min((width - px(68) - 2*gap - px(32)).max(0));
    let wrap = priority.right + px(14) + label_w + px(96) + px(68) + 2*gap > width;
    let x = if wrap { 0 } else { priority.right + px(14) };
    let y = if wrap { px(36) } else { 0 };
    let label = rect(x, y, label_w, h);
    let slider_w = px(96).min(width - label.right - px(68) - 2*gap);
    let slider = bounded(label.right + gap, slider_w, width, y, h);
    let chip = bounded(slider.right + gap, px(68), width, y, h);
    PriorityLayout { priority, label, slider, chip }
}

fn placed(mut r: Rect, left: i32, top: i32) -> Rect {
    r.left += left;
    r.right += left;
    shift(&mut r, top);
    r
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_fit_lower_v1(
    l: &mut LowerLayout, dpi: u32, width: i32, text: &LabelWidths,
) {
    let px = |n| scale(dpi, n);
    let left = l.snap.left;
    let right = (width - px(21)).max(left + 1);
    let gap = px(8);
    let p = priority(dpi, right - left, text.priority, text.sensitivity);
    let base = l.priority.top;
    l.priority = placed(p.priority, left, base);
    l.sensitivity_label = placed(p.label, left, base);
    l.sensitivity_slider = placed(p.slider, left, base);
    l.sensitivity_chip = placed(p.chip, left, base);
    for r in [
        &mut l.block, &mut l.block_allow, &mut l.shortcut_label, &mut l.shortcut,
        &mut l.shortcut_clear, &mut l.shortcut_error, &mut l.block_rail, &mut l.privilege,
        &mut l.spark_mode_label, &mut l.spark_mode, &mut l.spark_rows_label,
        &mut l.spark_rows, &mut l.status,
    ] {
        shift(r, p.label.top);
    }
    for (r, w) in [(&mut l.snap, text.snap), (&mut l.block, text.block), (&mut l.block_allow, text.allow)] {
        r.right = r.right.max(r.left + w).min(right);
    }
    l.shortcut_error.right = right;
    l.status.right = right;
    if l.flags & BLOCK_ENABLED != 0 {
        let start = l.shortcut_label.left;
        let clear_w = px(70).max(text.clear);
        let label_w = px(110).max(text.shortcut + px(4));
        let wrap = start + label_w + gap + px(128) + gap + clear_w > right;
        let rise = if wrap { px(34) } else { 0 };
        l.shortcut_label = bounded(start, label_w, right, l.shortcut_label.top, l.shortcut_label.height());
        let x = if wrap { start } else { l.shortcut_label.right + gap };
        let clear_x = (x + px(210) + gap).min(right - clear_w);
        l.shortcut = bounded(x, clear_x - gap - x, right, l.shortcut.top + rise, l.shortcut.height());
        l.shortcut_clear = bounded(clear_x.max(x), clear_w, right, l.shortcut_clear.top + rise, l.shortcut_clear.height());
        l.block_rail.bottom += rise;
        l.block_extent += rise;
        for r in [&mut l.shortcut_error, &mut l.privilege, &mut l.spark_mode_label, &mut l.spark_mode,
                  &mut l.spark_rows_label, &mut l.spark_rows, &mut l.status] {
            shift(r, rise);
        }
    }
    if l.flags & SPARK_VISIBLE != 0 {
        let rows = spark(dpi, right - left, text.spark_mode, text.spark_rows);
        let base = l.spark_mode_label.top;
        l.spark_mode_label = placed(rows.mode_label, left, base);
        l.spark_mode = placed(rows.mode, left, base);
        l.spark_rows_label = placed(rows.rows_label, left, base);
        l.spark_rows = placed(rows.rows, left, base);
        shift(&mut l.status, rows.rows.top);
    }
}

/// Flowing hosts already placed Block Bound Keys. Translate the native
/// rectangle plan to the bottom left of that row, with the same reveal.
pub fn keyboard_shortcut(
    dpi: u32, width: i32, keep: i32, keep_width: i32, label: i32, clear: i32, feedback: i32,
) -> crate::settings_pages::MouseShortcutLayout {
    let px = |n| scale(dpi, n);
    let client = width + px(12) + px(21);
    let text = LabelWidths {
        allow: keep_width + px(34), shortcut: label, clear: clear + px(18),
        ..Default::default()
    };
    let mut lower = halljoy_config_lower_layout(&LowerInput {
        dpi, client_width: client, header_offset: 0, extra_height: 0,
        threshold_height: 0, warning_height: 0, flags: BLOCK_ENABLED,
    });
    halljoy_config_fit_lower_v1(&mut lower, dpi, client, &text);
    let local = |r| placed(r, -lower.block.left, -lower.block.bottom);
    let mut check = local(lower.block_allow);
    let more = (keep + px(6) - check.height()).max(0);
    check.bottom += more;
    let top = check.top + (check.height() - keep) / 2;
    let below = |r| placed(local(r), 0, more);
    let mut error = below(lower.shortcut_error);
    error.bottom = error.top + feedback;
    let set = below(lower.shortcut);
    crate::settings_pages::MouseShortcutLayout {
        keep: check,
        text: Rect::new((check.left + px(28)).min(check.right), top, check.right, top + keep),
        label: below(lower.shortcut_label),
        set,
        clear: below(lower.shortcut_clear),
        error,
        next: if feedback > 0 { error.bottom } else { set.bottom },
        inline: i32::from(lower.shortcut.top == lower.shortcut_label.top),
    }
}

#[test]
fn flowing_keyboard_shortcuts_match_the_fitted_page() {
    for dpi in [96, 120, 144, 192, 240] {
        let p = |n| scale(dpi, n);
        for w in [208, 316, 555, 872] {
            let below = keyboard_shortcut(dpi, p(w), p(16), p(181), p(124), p(62), 0);
            let wrapped = keyboard_shortcut(dpi, p(w), p(42), p(280), p(124), p(62), p(40));
            assert_eq!(below.keep.top, p(12));
            assert_eq!(below.set.bottom, below.next);
            assert_eq!(wrapped.error.height(), p(40));
            assert_eq!(wrapped.next, wrapped.error.bottom);
            assert!(wrapped.keep.bottom <= wrapped.label.top);
            assert!(wrapped.label.bottom <= wrapped.set.top || wrapped.label.right <= wrapped.set.left);
            assert!(wrapped.set.right <= wrapped.clear.left && wrapped.clear.right <= p(w));
            assert!(wrapped.set.width() > 0);
        }
    }
}

#[test]
fn lower_fit_tracks_wrapping_animation_and_hits_at_all_scales() {
    for dpi in [96, 120, 144, 168, 192, 240, 288] {
        let px = |n| scale(dpi, n);
        for width in [218, 350, 554, 640, 1010] {
            let client_width = px(width);
            let text = LabelWidths {
                priority: px(222), sensitivity: px(142), shortcut: px(220),
                spark_mode: px(205), spark_rows: px(110), ..Default::default()
            };
            for stage in [0.0, 0.5, 1.0] {
                let mut l = halljoy_config_lower_layout(&LowerInput {
                    dpi, client_width, header_offset: 0, extra_height: 0, threshold_height: 0,
                    warning_height: px(42), flags: BLOCK_ENABLED | SPARK_VISIBLE | STATUS_VISIBLE
                        | PRIVILEGE_WARNING | ONBOARD_VISIBLE | SHORTCUT_SET,
                });
                halljoy_config_fit_lower_v1(&mut l, dpi, client_width, &text);
                halljoy_config_finish_lower_layout(&mut l, dpi, stage);
                assert!(l.spark_mode.width() >= px(84));
                assert!(l.spark_rows.width() >= px(84));
                assert!(l.spark_mode.left >= l.spark_mode_label.right);
                assert!(l.spark_rows.left >= l.spark_rows_label.right);
                assert!(l.spark_rows.right <= client_width - px(21));
                assert!(l.spark_mode.bottom <= l.spark_rows_label.top || l.spark_mode.right <= l.spark_rows_label.left);
                assert!(l.status.top >= l.spark_rows.bottom);
                assert!(l.onboard.top >= l.status.bottom && l.content_bottom > l.onboard.bottom);
                assert!(l.sensitivity_slider.width() >= px(32));
                for (r, expected) in [(l.spark_mode, Control::SparkMode), (l.spark_rows, Control::SparkRows)] {
                    assert_eq!(halljoy_config_lower_hit(&l, r.left+1, r.top+1), expected);
                }
            }
        }
    }
}
