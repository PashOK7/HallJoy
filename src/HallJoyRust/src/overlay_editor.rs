//! Desktop overlay geometry in physical pixels. HSV stays unquantized while dragging.
#[path = "overlay_field.rs"]
mod field;
pub use field::Field;
#[path = "overlay_change.rs"]
mod change;
pub use change::{Control, halljoy_overlay_strengths_v1};
use super::Hue;
use crate::ui_scene::{Rect, scale};
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsv {
    pub hue: f64,
    pub saturation: f64,
    pub value: f64,
}
impl Hsv {
    pub fn from_rgb(rgb: u32) -> Self {
        let [_, r, g, b] = rgb.to_be_bytes().map(|n| f64::from(n) / 255.);
        let value = r.max(g).max(b);
        let delta = value - r.min(g).min(b);
        let sector = if delta == 0. {
            0.
        } else if value == r {
            (g - b) / delta
        } else if value == g {
            2. + (b - r) / delta
        } else {
            4. + (r - g) / delta
        };
        Self {
            hue: (60. * sector).rem_euclid(360.),
            saturation: if value > 0. { delta / value } else { 0. },
            value,
        }
    }
    pub fn rgb(self) -> u32 {
        let chroma = self.value * self.saturation;
        Hue::new(self.hue).pixel(chroma, self.value - chroma) & 0xffffff
    }
    pub fn markers(self, b: Regions) -> [[i32; 2]; 2] {
        let coord =
            |start: i32, len: i32, t: f64| start + (f64::from((len - 1).max(0)) * t).round() as i32;
        [
            [
                coord(b.sv.left, b.sv.width(), self.saturation),
                coord(b.sv.top, b.sv.height(), 1. - self.value),
            ],
            [
                b.hue.left,
                coord(b.hue.top, b.hue.height(), self.hue / 360.),
            ],
        ]
    }
}
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Regions {
    pub sv: Rect,
    pub hue: Rect,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_overlay_regions(rc: &Rect) -> Regions {
    let (x, y) = (rc.left + 1, rc.top + 1);
    let (r, b) = ((rc.right - 1).max(x), (rc.bottom - 1).max(y));
    let hue = ((b - y) * 16 / 100).clamp(12, 18).min((r - x) / 2);
    Regions {
        sv: Rect::new(x, y, (r - hue - 6).max(x), b),
        hue: Rect::new(r - hue, y, r, b),
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_overlay_drag(
    b: &Regions,
    state: &mut Hsv,
    x: i32,
    y: i32,
    hue: u32,
) -> u32 {
    let fraction = |p: i32, start: i32, len: i32| {
        (f64::from(p.saturating_sub(start)) / f64::from((len - 1).max(1))).clamp(0., 1.)
    };
    if hue != 0 {
        state.hue = 360. * fraction(y, b.hue.top, b.hue.height());
        if state.saturation <= 0.001 {
            state.saturation = 1.;
        }
        if state.value <= 0.001 {
            state.value = 1.;
        }
    } else {
        state.saturation = fraction(x, b.sv.left, b.sv.width());
        state.value = 1. - fraction(y, b.sv.top, b.sv.height());
    }
    state.rgb()
}
#[repr(C)]
pub struct ColorRow {
    pub preview: Rect,
    pub palette: Rect,
    pub label: Rect,
    pub hex: Rect,
    pub next: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_overlay_color_row(dpi: u32, x: i32, y: i32, width: i32) -> ColorRow {
    let s = |n| scale(dpi, n);
    let w = width.max(0);
    let gap = s(10);
    let side = s(34).min(w / 3);
    let hex = s(110);
    let field = s(96);
    let start = (side + gap).min(w);
    let inline = w >= start + s(180) + gap + s(34) + hex;
    let right = if inline {
        (w - s(34) - hex - 2 * gap).max(start + s(180))
    } else {
        w
    };
    let tx = if inline { right + gap } else { 0 };
    let ty = if inline { y } else { y + field + s(8) };
    let split = (tx + s(34)).min(w);
    ColorRow {
        preview: Rect::new(x, y, x + side, y + side),
        palette: Rect::new(x + start, y, x + right, y + field),
        label: Rect::new(x + tx, ty, x + split, ty + s(26)),
        hex: Rect::new(x + split, ty, x + (split + hex).min(w), ty + s(26)),
        next: (y + field).max(ty + s(26)) + s(14),
    }
}

/// Local coordinates relative to the first button. Measure all localized
/// variants before layout so that neither toggling nor copying moves the URL.
#[repr(C)]
pub struct Actions {
    pub toggle: Rect,
    pub open: Rect,
    pub address: Rect,
    pub multiline: u32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_overlay_actions(
    dpi: u32,
    width: i32,
    toggle: i32,
    open: i32,
    url: i32,
    copy: i32,
) -> Actions {
    let w = width.clamp(1, 1 << 24);
    let s = |v| scale(dpi, v);
    let button = |text: i32| text.saturating_add(s(22)).max(s(132)).min(w);
    let (a, b, g, h) = (button(toggle), button(open), s(10), s(30));
    let (x, y) = if a + g + b > w {
        (0, h + g)
    } else {
        (a + g, 0)
    };
    let text = url.saturating_add(copy).saturating_add(s(42));
    let (ax, ay) = if w - x - b - g < text.max(s(350)) {
        (0, y + h + g)
    } else {
        (x + b + g, y)
    };
    Actions {
        toggle: Rect::new(0, 0, a, h),
        open: Rect::new(x, y, x + b, y + h),
        address: Rect::new(ax, ay, w, ay + s(if w < text { 52 } else { 32 })),
        multiline: u32::from(w < text),
    }
}
#[repr(C)]
pub struct Fields {
    pub labels: [Rect; 3],
    pub controls: [Rect; 3],
    pub height: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_overlay_fields(
    dpi: u32,
    width: i32,
    port: i32,
    direction: i32,
    depth: i32,
) -> Fields {
    let w = width.clamp(1, 1 << 24);
    let s = |v| scale(dpi, v);
    let widths = [port.max(s(110)), direction.max(s(180)), depth.max(s(190))].map(|n| n.min(w));
    let stacked = widths.iter().sum::<i32>() + 2 * s(10) > w;
    let mut fields = Fields {
        labels: [Rect::default(); 3],
        controls: [Rect::default(); 3],
        height: 0,
    };
    let (mut x, mut y) = (0, 0);
    for (i, len) in widths.into_iter().enumerate() {
        fields.labels[i] = Rect::new(x, y, x + len, y + s(20));
        let top = y + s(20) + s(6);
        fields.height = top + s(26);
        fields.controls[i] = Rect::new(x, top, x + len, fields.height);
        if stacked {
            y = fields.height + s(8);
        } else {
            x += len + s(10);
        }
    }
    fields
}

#[cfg(test)]
#[test]
fn overlay_respects_content_width_at_each_wrap_boundary() {
    for dpi in [96, 120, 144, 168, 192, 240, 288] {
        let s = |v| scale(dpi, v);
        let boundary = s(110) + s(180) + s(190) + 2 * s(10);
        let wide = halljoy_overlay_fields(dpi, boundary, 0, 0, 0);
        assert_eq!(wide.labels[2].top, 0);
        assert_eq!(wide.controls[2].right, boundary);
        for w in [1, s(86), boundary - 1, boundary, s(1200)] {
            let f = halljoy_overlay_fields(dpi, w, 0, s(220), s(202));
            let a = halljoy_overlay_actions(dpi, w, s(156), s(200), s(219), s(148));
            for rect in f
                .labels
                .into_iter()
                .chain(f.controls)
                .chain([a.toggle, a.open, a.address])
            {
                assert!(rect.left >= 0 && rect.right <= w && rect.width() > 0);
            }
            assert!(a.address.intersect(a.open).width() == 0 || a.address.top >= a.open.bottom);
            assert!(a.open.intersect(a.toggle).width() == 0 || a.open.top >= a.toggle.bottom);
            assert_eq!(f.controls[2].bottom, f.height);
            if w <= boundary {
                assert!(f.labels[2].top > f.controls[1].bottom);
            } else {
                assert_eq!(a.address.top, 0);
                assert_eq!(f.labels[2].top, 0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fields_wrap_without_colliding() {
        for dpi in [96, 120, 144, 192, 288] {
            for width in 110..1350 {
                let row = halljoy_overlay_color_row(dpi, 13, 39, width);
                assert!(row.preview.right <= row.palette.left && row.palette.right <= 13 + width);
                assert!(row.palette.right <= row.label.left || row.palette.bottom <= row.label.top);
                assert!(
                    row.label.right <= row.hex.left
                        && row.hex.right <= 13 + width
                        && row.hex.bottom <= row.next
                );
            }
        }
    }
    #[test]
    fn drag_endpoints_and_color_memory() {
        for rgb in (0..=0xffffff).step_by(1031) {
            assert_eq!(Hsv::from_rgb(rgb).rgb(), rgb);
        }
        let b = halljoy_overlay_regions(&Rect::new(0, 0, 300, 96));
        let mut c = Hsv::from_rgb(0);
        assert_eq!(halljoy_overlay_drag(&b, &mut c, 0, 32, 1), 0x00ff00);
        assert_eq!(halljoy_overlay_drag(&b, &mut c, 400, 200, 0), 0);
        assert_eq!(halljoy_overlay_drag(&b, &mut c, 400, 0, 0), 0x00ff00);
        assert_eq!(halljoy_overlay_drag(&b, &mut c, 0, 200, 1), 0xff0000);
        assert_eq!(
            c.markers(b),
            [[b.sv.right - 1, 1], [b.hue.left, b.hue.bottom - 1]]
        );
    }
}
