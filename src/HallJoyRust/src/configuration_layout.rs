use crate::ui_scene::{Rect, scale};

#[path = "curve_toolbar.rs"]
pub mod toolbar;
#[path = "lower_controls.rs"]
pub mod controls;

fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect::new(x, y, x + width, y + height)
}

#[repr(C)]
pub struct EditorLayout {
    pub unique: Rect,
    pub separate: Rect,
    pub separate_notice: Rect,
    pub invert: Rect,
    pub info: Rect,
    pub graph: Rect,
    pub weight: Rect,
    pub mode_label: Rect,
    pub preset_label: Rect,
    pub mode: Rect,
    pub preset: Rect,
    pub reset: Rect,
}

#[repr(C)]
pub struct EditorWidths {
    mode_label: i32,
    preset_label: i32,
    mode: i32,
    preset: i32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_editor_layout(
    dpi: u32,
    client_width: i32,
    header_offset: i32,
    graph_width: i32,
    extra_height: i32,
    widths: &EditorWidths,
) -> EditorLayout {
    let s = |px| scale(dpi, px);
    let margin = s(12);
    let label_y = s(252) - header_offset + extra_height;
    let reset_size = s(28);
    let gap = s(8);
    let label_gap = s(4);
    let group_gap = s(20);
    let available = (client_width - margin - s(21)).max(0);
    let mode_label_w = (widths.mode_label + label_gap).max(s(45));
    let preset_label_w = (widths.preset_label + label_gap).max(s(64));
    let mode_w = widths.mode.max(s(160));
    let preset_w = widths.preset.max(s(120));
    let preferred =
        mode_label_w + mode_w + group_gap + preset_label_w + preset_w + gap + reset_size;
    let stacked = preferred > available;
    let row_offset = if stacked { reset_size + gap } else { 0 };
    let right = margin + preferred.max(s(520)).min(available);
    let reset_x = (right - reset_size).max(margin);
    let mode_x = margin + mode_label_w.min(available.saturating_sub(s(28)).max(0));
    let mode_right = (mode_x + mode_w).min(right);
    let preset_label_x = if stacked {
        margin
    } else {
        mode_right + group_gap
    };
    let preset_right = (reset_x - gap).max(preset_label_x);
    let preset_x =
        (preset_label_x + preset_label_w).min((preset_right - s(28)).max(preset_label_x));
    let text_y = label_y + s(6);
    let preset_y = label_y + row_offset;
    EditorLayout {
        unique: rect(margin, s(12), s(520), s(26)),
        separate: Rect::new(margin, s(40), s(532), s(40) + s(26)),
        separate_notice: Rect::new(margin, s(40) + s(30), s(532), s(40) + s(56)),
        invert: rect(margin, s(40) - header_offset, s(520), s(26)),
        info: rect(margin, s(70) - header_offset, s(520), s(20)),
        graph: rect(
            margin,
            s(86) - header_offset,
            graph_width,
            s(160) + extra_height,
        ),
        weight: rect(
            margin,
            s(286) - header_offset + extra_height + row_offset,
            (client_width - 2 * margin).max(s(60)),
            s(20),
        ),
        mode_label: rect(margin, text_y, (mode_x - margin - label_gap).max(0), s(20)),
        preset_label: rect(
            preset_label_x,
            text_y + row_offset,
            (preset_x - preset_label_x - label_gap).max(0),
            s(20),
        ),
        mode: rect(mode_x, label_y, mode_right - mode_x, reset_size),
        preset: rect(preset_x, preset_y, preset_right - preset_x, reset_size),
        reset: rect(reset_x, preset_y, right - reset_x, reset_size),
    }
}

/// Vertical rhythm for hosts that lay out flowing controls. Measure from
/// the same edges as the Windows page, including fractional DPI rounding.
/// The adapter supplies the actual toolbar height (one or two rows).
pub struct KeyboardSpacing {
    pub after_graph: i32,
    pub after_toolbar: i32,
    pub after_hint: i32,
    pub between_checks: i32,
}

impl KeyboardSpacing {
    pub fn from_dpi(dpi: u32) -> Self {
        let s = |n| scale(dpi, n);
        let layout = halljoy_config_editor_layout(
            dpi, s(950), 0, s(520), 0,
            &EditorWidths { mode_label: 0, preset_label: 0, mode: 0, preset: 0 },
        );
        let threshold = crate::button_threshold_ui::halljoy_config_threshold_layout(dpi, 0, 0);
        Self {
            after_graph: layout.mode.top - layout.graph.bottom,
            after_toolbar: layout.weight.top - layout.reset.bottom,
            after_hint: threshold.label.top - layout.weight.bottom,
            between_checks: s(10),
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_header_offset(
    dpi: u32,
    compact: u32,
    separate_height: i32,
) -> i32 {
    if compact != 0 {
        scale(dpi, 28) - separate_height
    } else {
        -separate_height
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_curve_switch(row: &Rect) -> Rect {
    let height = (row.bottom - row.top) as f32;
    let width = (height * 1.55).clamp(36.0, 54.0).round() as i32;
    let height = (height * 0.78).clamp(18.0, 28.0).round() as i32;
    rect(
        row.left,
        row.top + (row.bottom - row.top - height) / 2,
        width,
        height,
    )
}

const TRANSLATED: u32 = 1;
const BLOCK_ENABLED: u32 = 2;
const SHORTCUT_SET: u32 = 4;
const SHORTCUT_ERROR: u32 = 8;
const PRIVILEGE_WARNING: u32 = 16;
const SPARK_VISIBLE: u32 = 32;
const STATUS_VISIBLE: u32 = 64;
const ONBOARD_VISIBLE: u32 = 128;

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Control {
    None,
    Snap,
    Priority,
    Block,
    AltTab,
    Shortcut,
    Clear,
    SparkMode,
    SparkRows,
    Slider,
    Onboard,
}

#[repr(C)]
pub struct LowerInput {
    dpi: u32,
    client_width: i32,
    header_offset: i32,
    extra_height: i32,
    threshold_height: i32,
    warning_height: i32,
    flags: u32,
}

#[repr(C)]
pub struct LowerLayout {
    snap: Rect,
    priority: Rect,
    block: Rect,
    sensitivity_label: Rect,
    sensitivity_slider: Rect,
    sensitivity_chip: Rect,
    block_allow: Rect,
    shortcut_label: Rect,
    shortcut: Rect,
    shortcut_clear: Rect,
    shortcut_error: Rect,
    block_rail: Rect,
    privilege: Rect,
    spark_mode_label: Rect,
    spark_mode: Rect,
    spark_rows_label: Rect,
    spark_rows: Rect,
    status: Rect,
    onboard: Rect,
    block_clip: Rect,
    block_extent: i32,
    content_bottom: i32,
    flags: u32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_warning_width(dpi: u32, client_width: i32) -> i32 {
    (client_width - scale(dpi, 28) - scale(dpi, 12)).max(scale(dpi, 80))
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_lower_layout(input: &LowerInput) -> LowerLayout {
    let s = |px| scale(input.dpi, px);
    let has = |flag| input.flags & flag != 0;
    let margin = s(12);
    let row_height = s(26);
    let step = row_height + s(10);
    let top = s(310) - input.header_offset + input.threshold_height + input.extra_height;
    let snap = rect(margin, top, s(416), row_height);
    let priority = rect(
        margin,
        top + step,
        s(if has(TRANSLATED) { 280 } else { 180 }),
        row_height,
    );
    let block = rect(margin, top + 2 * step, s(416), row_height);
    let sensitivity_label = rect(
        priority.right + s(14),
        priority.top,
        s(if has(TRANSLATED) { 132 } else { 72 }),
        row_height,
    );
    let sensitivity_slider = rect(
        sensitivity_label.right + s(8),
        priority.top,
        s(96),
        row_height,
    );
    let sensitivity_chip = rect(
        sensitivity_slider.right + s(8),
        priority.top,
        s(68),
        row_height,
    );
    let block_allow = rect(s(36), block.bottom + s(12), s(440), row_height);
    let shortcut = rect(s(154), block_allow.bottom + s(8), s(210), s(30));
    let block_space = if has(BLOCK_ENABLED) {
        s(88) + if has(SHORTCUT_ERROR) { s(34) } else { 0 }
    } else {
        0
    };
    let privilege = rect(
        margin,
        block.bottom + block_space + s(6),
        halljoy_config_warning_width(input.dpi, input.client_width),
        input.warning_height,
    );
    let warning_space = if has(PRIVILEGE_WARNING) {
        input.warning_height + s(12)
    } else {
        0
    };
    let spark_y = block.bottom + s(10) + block_space + warning_space;
    let spark_step = if has(SPARK_VISIBLE) { s(28) + s(10) } else { 0 };
    let spark_mode_label = rect(margin, spark_y, s(112), s(28));
    let spark_mode = rect(spark_mode_label.right + s(8), spark_y, s(188), s(28));
    let spark_rows_label = rect(spark_mode.right + s(16), spark_y, s(72), s(28));
    let spark_rows = rect(spark_rows_label.right + s(8), spark_y, s(116), s(28));
    let status = rect(margin, spark_y + spark_step, s(720), s(18));
    LowerLayout {
        snap,
        priority,
        block,
        sensitivity_label,
        sensitivity_slider,
        sensitivity_chip,
        block_allow,
        shortcut_label: Rect::new(s(36), shortcut.top, shortcut.left - s(8), shortcut.bottom),
        shortcut,
        shortcut_clear: rect(shortcut.right + s(8), shortcut.top, s(70), s(30)),
        shortcut_error: Rect::new(
            s(36),
            shortcut.bottom + s(6),
            s(720),
            shortcut.bottom + s(34),
        ),
        block_rail: Rect::new(
            s(20),
            block_allow.top,
            s(20),
            block.bottom + block_space - s(8),
        ),
        privilege,
        spark_mode_label,
        spark_mode,
        spark_rows_label,
        spark_rows,
        status,
        onboard: Rect::default(),
        block_clip: Rect::default(),
        block_extent: block_space,
        content_bottom: 0,
        flags: input.flags,
    }
}

// Native text measurement can wrap rows before we place the animated section.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_finish_lower_layout(layout: &mut LowerLayout, dpi: u32, reveal: f32) {
    let reveal = reveal.clamp(0.0, 1.0);
    let extent = (layout.block_extent as f32 * reveal).round() as i32;
    let slide = -(scale(dpi, 8) as f32 * (1.0 - reveal)).round() as i32;
    let shift = |rect: &mut Rect, amount| {
        rect.top += amount;
        rect.bottom += amount;
    };
    for rect in [
        &mut layout.block_allow, &mut layout.shortcut_label, &mut layout.shortcut,
        &mut layout.shortcut_clear, &mut layout.shortcut_error, &mut layout.block_rail,
    ] {
        shift(rect, slide);
    }
    for rect in [
        &mut layout.privilege, &mut layout.spark_mode_label, &mut layout.spark_mode,
        &mut layout.spark_rows_label, &mut layout.spark_rows, &mut layout.status,
    ] {
        shift(rect, extent - layout.block_extent);
    }

    layout.block_clip = Rect::new(0, layout.block.bottom, layout.shortcut_error.right, layout.block.bottom + extent);
    let has = |flag| layout.flags & flag != 0;
    let mut bottom = layout.block.bottom;
    if extent > 0 {
        let last_child = if has(SHORTCUT_ERROR) { layout.shortcut_error } else { layout.shortcut };
        bottom = bottom.max(last_child.bottom.min(layout.block_clip.bottom));
    }
    if has(PRIVILEGE_WARNING) {
        bottom = bottom.max(layout.privilege.bottom);
    }
    if has(SPARK_VISIBLE) {
        bottom = bottom.max(layout.spark_mode.bottom).max(layout.spark_rows.bottom);
    }
    if has(STATUS_VISIBLE) {
        bottom = bottom.max(layout.status.bottom);
    }
    if has(ONBOARD_VISIBLE) {
        let left = layout.snap.left;
        let width = (layout.status.right - left).max(0);
        layout.onboard = rect(left, bottom + scale(dpi, 8), width, scale(dpi, 26));
        bottom = layout.onboard.bottom;
    }
    layout.content_bottom = bottom + scale(dpi, 12);
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_lower_hit(layout: &LowerLayout, x: i32, y: i32) -> Control {
    let has = |flag| layout.flags & flag != 0;
    let block_child_visible = has(BLOCK_ENABLED) && layout.block_clip.contains(x, y);
    [
        (true, layout.snap, Control::Snap),
        (true, layout.priority, Control::Priority),
        (true, layout.block, Control::Block),
        (block_child_visible, layout.block_allow, Control::AltTab),
        (block_child_visible, layout.shortcut, Control::Shortcut),
        (
            block_child_visible && has(SHORTCUT_SET),
            layout.shortcut_clear,
            Control::Clear,
        ),
        (has(SPARK_VISIBLE), layout.spark_mode, Control::SparkMode),
        (has(SPARK_VISIBLE), layout.spark_rows, Control::SparkRows),
        (true, layout.sensitivity_slider, Control::Slider),
        (has(ONBOARD_VISIBLE), layout.onboard, Control::Onboard),
    ]
    .into_iter()
    .find(|(visible, rect, _)| *visible && rect.contains(x, y))
    .map_or(Control::None, |(_, _, control)| control)
}

const LKP_MIN: f32 = 0.02;
const LKP_MAX: f32 = 0.95;

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_sensitivity_to_slider(value: f32) -> i32 {
    let value = if value.is_finite() { value } else { LKP_MAX };
    let fraction = (LKP_MAX - value.clamp(LKP_MIN, LKP_MAX)) / (LKP_MAX - LKP_MIN);
    1 + (fraction * 99.0).round() as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_config_slider_to_sensitivity(position: i32) -> f32 {
    LKP_MAX - (position.clamp(1, 100) - 1) as f32 / 99.0 * (LKP_MAX - LKP_MIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flowing_editor_reaches_native_lower_rows_without_a_second_threshold_gap() {
        for dpi in [96, 110, 120, 144, 168, 192, 216, 240, 288] {
            let px = |n| scale(dpi, n);
            let spacing = KeyboardSpacing::from_dpi(dpi);
            for width in [340, 950] {
                for selected in [0, 1] {
                    let header = halljoy_config_header_offset(dpi, 1 - selected, px(26) * selected as i32);
                    let extra = px(72);
                    let plan = halljoy_config_editor_layout(dpi, px(width), header, px(300), extra,
                        &EditorWidths { mode_label: px(62), preset_label: px(75), mode: px(172), preset: px(140) });
                    assert_eq!(plan.graph.bottom + spacing.after_graph, plan.mode.top);
                    assert_eq!(plan.reset.bottom + spacing.after_toolbar, plan.weight.top);
                    let toolbar_wrap = plan.reset.top - plan.mode.top;
                    let threshold = crate::button_threshold_ui::halljoy_config_threshold_section_height(dpi, selected);
                    for height in [0, threshold, threshold + px(42)] {
                        let lower = halljoy_config_lower_layout(&LowerInput {
                            dpi, client_width: px(width), header_offset: header,
                            extra_height: extra + toolbar_wrap, threshold_height: height, warning_height: 0, flags: 0,
                        });
                        assert_eq!(plan.weight.bottom + spacing.after_hint + height, lower.snap.top);
                        assert_eq!(lower.snap.bottom + spacing.between_checks, lower.priority.top);
                        assert_eq!(lower.priority.bottom + spacing.between_checks, lower.block.top);
                    }
                }
            }
        }
    }

    #[test]
    fn editor_geometry_preserves_spacing_and_dpi_rounding() {
        for dpi in [96, 120, 144, 192, 240] {
            let s = |px| scale(dpi, px);
            let extra = s(20);
            let offset = halljoy_config_header_offset(dpi, 0, s(56));
            let widths = EditorWidths {
                mode_label: s(59),
                preset_label: s(83),
                mode: s(141),
                preset: s(122),
            };
            let editor = halljoy_config_editor_layout(dpi, s(860), offset, s(300), extra, &widths);
            assert_eq!(
                editor.graph,
                rect(s(12), s(86) + s(56), s(300), s(160) + extra)
            );
            assert_eq!(editor.weight.top, s(286) + s(56) + extra);
            assert!(editor.separate_notice.bottom <= editor.invert.top);
            assert_eq!(editor.mode.bottom, editor.preset.bottom);
            assert!(editor.mode.right <= editor.preset_label.left);
            assert!(editor.preset.right <= editor.reset.left);
            assert!(editor.mode_label.width() >= widths.mode_label);
            assert!(editor.preset_label.width() >= widths.preset_label);
            let narrow = halljoy_config_editor_layout(dpi, s(360), offset, s(300), extra, &widths);
            assert!(narrow.mode.bottom < narrow.preset.top);
            assert!(narrow.mode_label.width() >= widths.mode_label);
            assert!(narrow.preset_label.width() >= widths.preset_label);
            assert!(narrow.reset.right <= s(360) - s(21));
            assert_eq!(
                narrow.weight.top - editor.weight.top,
                narrow.preset.top - narrow.mode.top
            );
            let switch = halljoy_config_curve_switch(&editor.unique);
            assert!(switch.top >= editor.unique.top && switch.bottom <= editor.unique.bottom);
        }
    }

    #[test]
    fn onboard_row_only_occupies_space_when_available() {
        let mut input = LowerInput {
            dpi: 120,
            client_width: 540,
            header_offset: 35,
            extra_height: 25,
            threshold_height: 175,
            warning_height: 80,
            flags: BLOCK_ENABLED | SPARK_VISIBLE | STATUS_VISIBLE,
        };
        let mut hidden = halljoy_config_lower_layout(&input);
        halljoy_config_finish_lower_layout(&mut hidden, input.dpi, 1.0);
        input.flags |= ONBOARD_VISIBLE;
        let mut visible = halljoy_config_lower_layout(&input);
        halljoy_config_finish_lower_layout(&mut visible, input.dpi, 1.0);

        let row = visible.onboard;
        assert!(row.top > visible.status.bottom);
        assert!(visible.content_bottom > row.bottom);
        assert_eq!(hidden.content_bottom, hidden.status.bottom + scale(input.dpi, 12));
        assert_eq!(halljoy_config_lower_hit(&visible, row.left, row.top), Control::Onboard);
        assert_eq!(halljoy_config_lower_hit(&hidden, row.left, row.top), Control::None);
    }

    #[test]
    fn lower_layout_allocates_only_requested_sections_and_hits_the_rendered_rectangles() {
        let mut input = LowerInput {
            dpi: 120,
            client_width: 540,
            header_offset: 35,
            extra_height: 25,
            threshold_height: 175,
            warning_height: 80,
            flags: 0,
        };
        let mut base = halljoy_config_lower_layout(&input);
        halljoy_config_finish_lower_layout(&mut base, input.dpi, 0.0);
        assert_eq!(base.content_bottom, base.block.bottom + scale(input.dpi, 12));
        assert_eq!(base.snap.top, scale(120, 310) - 35 + 25 + 175);
        assert_eq!(base.status.top, base.block.bottom + scale(120, 10));
        for child in [base.block_allow, base.shortcut, base.shortcut_clear] {
            assert_eq!(halljoy_config_lower_hit(&base, child.left, child.top), Control::None);
        }
        input.flags = TRANSLATED
            | BLOCK_ENABLED
            | SHORTCUT_SET
            | SHORTCUT_ERROR
            | PRIVILEGE_WARNING
            | SPARK_VISIBLE
            | STATUS_VISIBLE;
        let mut layout = halljoy_config_lower_layout(&input);
        halljoy_config_finish_lower_layout(&mut layout, input.dpi, 1.0);
        assert!(layout.priority.width() > base.priority.width());
        assert_eq!(
            layout.privilege.width(),
            halljoy_config_warning_width(120, 540)
        );
        assert!(layout.spark_mode.top > layout.privilege.bottom);
        assert!(layout.status.top > layout.spark_rows.bottom);
        assert!(layout.content_bottom >= layout.status.bottom);
        for (row, control) in [
            (layout.snap, Control::Snap),
            (layout.priority, Control::Priority),
            (layout.block, Control::Block),
            (layout.block_allow, Control::AltTab),
            (layout.shortcut, Control::Shortcut),
            (layout.shortcut_clear, Control::Clear),
            (layout.spark_mode, Control::SparkMode),
            (layout.spark_rows, Control::SparkRows),
            (layout.sensitivity_slider, Control::Slider),
        ] {
            assert_eq!(
                halljoy_config_lower_hit(&layout, row.left, row.top),
                control
            );
            assert_ne!(
                halljoy_config_lower_hit(&layout, row.right, row.bottom),
                control
            );
        }
    }

    #[test]
    fn block_reveal_clips_hits_and_keeps_scroll_extent_tied_to_visible_rows() {
        let input = LowerInput {
            dpi: 96, client_width: 540, header_offset: 0, extra_height: 0,
            threshold_height: 0, warning_height: 0, flags: BLOCK_ENABLED,
        };
        let build = |reveal| {
            let mut layout = halljoy_config_lower_layout(&input);
            halljoy_config_finish_lower_layout(&mut layout, input.dpi, reveal);
            layout
        };
        let closed = build(0.0);
        let half = build(0.5);
        let open = build(1.0);
        assert_eq!(closed.content_bottom, closed.block.bottom + 12);
        assert_eq!(half.block_clip.height(), 44);
        assert_eq!(half.content_bottom, half.block_clip.bottom + 12);
        assert_eq!(open.content_bottom, open.shortcut.bottom + 12);
        assert_eq!(halljoy_config_lower_hit(&half, half.shortcut.left, half.shortcut.top + 8), Control::None);
        assert_eq!(halljoy_config_lower_hit(&open, open.shortcut.left, open.shortcut.top), Control::Shortcut);
    }

    #[test]
    fn sensitivity_slider_preserves_the_inverted_range_and_round_trips() {
        assert_eq!(halljoy_config_sensitivity_to_slider(LKP_MIN), 100);
        assert_eq!(halljoy_config_sensitivity_to_slider(LKP_MAX), 1);
        for position in 1..=100 {
            assert_eq!(
                halljoy_config_sensitivity_to_slider(halljoy_config_slider_to_sensitivity(
                    position
                )),
                position
            );
        }
    }
}
