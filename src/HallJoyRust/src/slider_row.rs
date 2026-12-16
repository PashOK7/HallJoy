//! Pixel layout shared by the Windows custom pages and the Linux desktop.
//! The host supplies measured text in the same physical pixels as the viewport.
use crate::ui_scene::{scale, Rect};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct SliderRow {
    pub label: Rect,
    pub slider: Rect,
    pub value: Rect,
    pub next_y: i32,
    pub stacked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Standard,
    Effect,
    Sensitivity,
    OverlayStyle,
    OverlayInterval,
}

impl SliderRow {
    pub fn layout(origin: [i32; 2], width: i32, dpi: u32, text: [i32; 2], kind: Kind) -> Self {
        let [x, y] = origin;
        let px = |n| scale(dpi, n);
        let compact = kind == Kind::Sensitivity;
        let width = width.max(0).min(if compact { px(520) } else { i32::MAX });
        let height = px(28);
        let extra = match kind {
            Kind::Standard => 0,
            Kind::Effect => px(34),
            Kind::Sensitivity | Kind::OverlayStyle => px(8),
            Kind::OverlayInterval => 0,
        };
        let measured = text[0].saturating_add(extra);
        let interval = kind == Kind::OverlayInterval;
        let label = if kind == Kind::OverlayStyle {
            px(180).min(width - px(74).min(width / 3) - 2 * px(10) - px(140)).max(measured)
        } else if compact {
            measured
        } else {
            (width / 3).clamp(px(130), px(180)).max(measured)
        }.clamp(0, width);
        let value = if compact { px(64).min(width / 4) }
            else if interval { px(86).min(width / 2) }
            else { px(74).min(width / 3) };
        let gap = if compact { 0 } else { px(10).min(width / 4) };
        let stacked = interval || width - label - value - 2 * gap < px(90);
        let label_height = if interval { text[1].max(px(20)) }
            else if stacked { text[1].max(height) } else { height };
        let track_x = if stacked { x } else { x + label + gap };
        let track_y = if stacked { y + label_height + px(4) } else { y };
        let end = x + width;
        let bleed = if compact { 0 } else { px(1) };
        Self {
            label: Rect::new(x, y, if stacked { end } else { x + label }, y + label_height),
            slider: Rect::new(track_x, track_y, end - value - gap, track_y + height),
            value: Rect::new(end - value, track_y - bleed, end, track_y + height + bleed),
            next_y: track_y + height + px(6),
            stacked,
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_overlay_slider_v1(
    x: i32, y: i32, width: i32, dpi: u32, label_width: i32, wrapped_height: i32,
    interval: bool, out: &mut SliderRow,
) {
    let kind = if interval { Kind::OverlayInterval } else { Kind::OverlayStyle };
    *out = SliderRow::layout([x, y], width, dpi, [label_width, wrapped_height], kind);
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_slider_row_v1(
    x: i32, y: i32, width: i32, dpi: u32, label_width: i32, wrapped_height: i32,
    checkbox: bool, compact: bool, out: &mut SliderRow,
) {
    let kind = if checkbox { Kind::Effect } else if compact { Kind::Sensitivity } else { Kind::Standard };
    *out = SliderRow::layout([x, y], width, dpi, [label_width, wrapped_height], kind);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_mouse_overlay_and_sensitivity_geometry() {
        let row = SliderRow::layout([14, 30], 700, 96, [120, 0], Kind::Standard);
        assert_eq!(row.label, Rect::new(14, 30, 194, 58));
        assert_eq!(row.slider, Rect::new(204, 30, 630, 58));
        assert_eq!(row.value, Rect::new(640, 29, 714, 59));
        assert_eq!(row.next_y, 64);
        let effect = SliderRow::layout([14, 30], 700, 96, [190, 0], Kind::Effect);
        assert_eq!(effect.label.width(), 224);
        let sens = SliderRow::layout([0, 0], 800, 96, [92, 0], Kind::Sensitivity);
        assert_eq!(sens.slider, Rect::new(100, 0, 456, 28));
        assert_eq!(sens.value, Rect::new(456, 0, 520, 28));
    }

    #[test]
    fn overlay_style_and_refresh_match_windows_reference() {
        let row = SliderRow::layout([0, 0], 600, 96, [60, 0], Kind::OverlayStyle);
        assert_eq!(row.label, Rect::new(0, 0, 180, 28));
        assert_eq!(row.slider, Rect::new(190, 0, 516, 28));
        let refresh = SliderRow::layout([0, 0], 600, 96, [150, 0], Kind::OverlayInterval);
        assert_eq!(refresh.label, Rect::new(0, 0, 600, 20));
        assert_eq!(refresh.slider, Rect::new(0, 24, 504, 52));
        assert_eq!(refresh.value, Rect::new(514, 23, 600, 53));
    }

    #[test]
    fn long_translations_wrap_before_the_track_and_keep_hit_boxes_separate() {
        for dpi in [96, 120, 144, 192, 288] {
            for kind in [Kind::Standard, Kind::Effect, Kind::Sensitivity, Kind::OverlayStyle, Kind::OverlayInterval] {
                for width in [0, 1, 120, 210, 334, 600, 1100] {
                    let width = scale(dpi, width);
                    let row = SliderRow::layout([5, -12], width, dpi, [scale(dpi, 330), scale(dpi, 59)], kind);
                    assert!(row.value.right <= width + 5);
                    assert!(row.slider.left >= 5 && row.slider.right <= row.value.left);
                    assert!(row.stacked || row.label.right <= row.slider.left);
                    assert!(row.next_y >= row.value.bottom);
                    if row.stacked {
                        assert!(row.label.bottom <= row.value.top);
                        assert_eq!(row.label.height(), scale(dpi, 59));
                    }
                }
            }
        }
    }
}
