use crate::ui_scene::Rect;

type IconRects = [Rect; 4];

pub fn key_outline(bounds: Rect, notch_x: i32, notch_y: i32) -> [[i32; 2]; 6] {
    [
        [bounds.left, bounds.top],
        [bounds.right, bounds.top],
        [bounds.right, bounds.bottom],
        [bounds.left + notch_x, bounds.bottom],
        [bounds.left + notch_x, bounds.top + notch_y],
        [bounds.left, bounds.top + notch_y],
    ]
}

#[cfg(windows)]
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_key_outline_points_v1(
    bounds: &Rect,
    notch_x: i32,
    notch_y: i32,
    out: &mut [[i32; 2]; 6],
) {
    *out = key_outline(*bounds, notch_x, notch_y);
}

#[derive(Default)]
#[repr(C)]
pub struct KeyPaintPlan {
    pub inner: Rect,
    hover: Rect,
    inner_inset: i32,
    hover_inset: i32,
    pub whole_rows: f32,
    pub partial_row: f32,
    pub label_px: i32,
    pub icon_count: i32,
    pub icons: IconRects,
}

fn inset(rect: Rect, pixels: i32) -> Rect {
    Rect::new(
        rect.left + pixels,
        rect.top + pixels,
        rect.right - pixels,
        rect.bottom - pixels,
    )
}

fn dpi_px(dpi: u32, px: i32) -> i32 {
    // All callers pass positive UI sizes. Match MulDiv rounding.
    ((i64::from(px) * i64::from(dpi) + 48) / 96) as i32
}

fn icon_rects(
    key: Rect,
    notch_x: i32,
    dpi: u32,
    size_px: i32,
    count: i32,
    out: &mut IconRects,
) -> i32 {
    let count = count.clamp(0, 4);
    if count == 0 {
        return 0;
    }
    let area = inset(
        Rect::new(key.left + notch_x, key.top, key.right, key.bottom),
        1,
    );
    let (width, height) = (area.width(), area.height());
    if width <= 10 || height <= 10 {
        return 0;
    }
    let base = dpi_px(dpi, size_px).clamp(8, width.min(height));
    let gap = dpi_px(dpi, 2).clamp(1, 5);
    let square = |x, y, size| Rect::new(x, y, x + size, y + size);

    if count == 1 {
        out[0] = square(
            (area.left + area.right - base) / 2,
            (area.top + area.bottom - base) / 2,
            base,
        );
        return 1;
    }

    let cell_w = (width - gap) / 2;
    let cell_h = if count == 2 {
        height
    } else {
        (height - gap) / 2
    };
    let size = base.min(cell_w.min(cell_h));
    let x = area.left + (cell_w - size) / 2;
    let y = area.top + (cell_h - size) / 2;
    let row_2 = y + cell_h + gap;
    out[0] = square(x, y, size);
    out[1] = square(x + cell_w + gap, y, size);
    match count {
        3 => out[2] = square(area.left + (width - size) / 2, row_2, size),
        4 => {
            out[2] = square(x, row_2, size);
            out[3] = square(x + cell_w + gap, row_2, size);
        }
        _ => {}
    }
    count
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_key_icon_rects_v1(
    key: &Rect,
    notch_x: i32,
    dpi: u32,
    size_px: i32,
    count: i32,
    out: &mut IconRects,
) -> i32 {
    icon_rects(*key, notch_x, dpi, size_px, count, out)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_key_paint_plan_v1(
    key: &Rect,
    notch_x: i32,
    notch_y: i32,
    dpi: u32,
    icon_px: i32,
    count: i32,
    depth: f32,
    out: &mut KeyPaintPlan,
) {
    let inner_inset = if notch_x == 0 {
        3
    } else {
        3.min((notch_y - 1) / 2)
            .min((key.width() - notch_x - 1) / 2)
            .max(0)
    };
    let inner = inset(*key, inner_inset);
    let hover_inset = inner_inset.min(2);
    let mut whole_rows = 0.0;
    let mut partial_row = 0.0;
    if depth > 0.0 {
        let top = inner.top as f32;
        // Split the analog edge into solid rows and one row at its coverage.
        let bottom = top + (inner.bottom - inner.top) as f32 * depth;
        let rows = bottom - top;
        whole_rows = rows.floor();
        partial_row = rows - whole_rows;
    }
    let mut icons = [Rect::default(); 4];
    let icon_count = icon_rects(*key, notch_x, dpi, icon_px, count, &mut icons);
    *out = KeyPaintPlan {
        inner,
        hover: inset(*key, hover_inset),
        inner_inset,
        hover_inset,
        whole_rows,
        partial_row,
        label_px: dpi_px(dpi, 12).clamp(8, 40),
        icon_count,
        icons,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_binding_icons_fit_inside_a_short_mouse_button() {
        let bounds = Rect::new(10, 20, 29, 36);
        let mut icons = [Rect::default(); 4];
        assert_eq!(
            halljoy_key_icon_rects_v1(&bounds, 0, 96, 24, 4, &mut icons),
            4
        );
        let inner = inset(bounds, 1);
        for icon in icons {
            assert!(icon.height() > 0 && icon.width() > 0);
            assert_eq!(icon.intersect(inner), icon);
        }
    }

    #[test]
    fn iso_icon_hit_layout_excludes_the_notch_and_keeps_slot_order() {
        let key = Rect::new(0, 0, 66, 86);
        let mut icons = [Rect::default(); 4];
        assert_eq!(
            halljoy_key_icon_rects_v1(&key, 12, 144, 16, 3, &mut icons),
            3
        );
        assert_eq!(
            icons[..3],
            [
                Rect::new(13, 9, 37, 33),
                Rect::new(40, 9, 64, 33),
                Rect::new(27, 52, 51, 76),
            ]
        );
        assert_eq!(
            halljoy_key_icon_rects_v1(&Rect::new(0, 0, 12, 30), 0, 96, 16, 4, &mut icons),
            0
        );
    }
}
