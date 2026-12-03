use crate::ui_scene::Rect;

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct BoxF {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl From<Rect> for BoxF {
    fn from(rect: Rect) -> Self {
        Self {
            x: rect.left as f32,
            y: rect.top as f32,
            width: (rect.right - rect.left) as f32,
            height: (rect.bottom - rect.top) as f32,
        }
    }
}

#[derive(Clone, Copy, Default)]
#[repr(u32)]
enum Shape {
    #[default]
    Rounded,
    Ellipse,
    Line,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Command {
    shape: Shape,
    bounds: BoxF,
    radius: f32,
    fill: u32,
    stroke: u32,
    stroke_width: f32,
}

fn rounded(bounds: BoxF, radius: f32, fill: u32, stroke: u32, stroke_width: f32) -> Command {
    Command {
        shape: Shape::Rounded,
        bounds,
        radius,
        fill,
        stroke,
        stroke_width,
    }
}

#[derive(Clone, Copy, Default)]
#[repr(u32)]
enum CaptionAlign {
    #[default]
    None,
    Left,
    Center,
}

#[derive(Default)]
#[repr(C)]
struct Caption {
    bounds: Rect,
    color: u32,
    align: CaptionAlign,
}

#[derive(Default)]
#[repr(C)]
pub struct PaintPlan {
    count: u32,
    commands: [Command; 3],
    caption: Caption,
}

impl PaintPlan {
    fn push(&mut self, command: Command) {
        self.commands[self.count as usize] = command;
        self.count += 1;
    }
}

#[repr(C)]
pub struct Theme {
    background: u32,
    border: u32,
    accent: u32,
    text: u32,
    muted: u32,
}

impl Theme {
    fn caption(&self, bounds: Rect, align: CaptionAlign, enabled: bool) -> Caption {
        Caption {
            bounds,
            color: if enabled { self.text } else { self.muted },
            align,
        }
    }
}

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}

fn argb(color: u32, alpha: u32) -> u32 {
    (alpha << 24) | ((color & 0xff) << 16) | (color & 0xff00) | ((color >> 16) & 0xff)
}

fn face(rect: Rect, radius: f32, fill: u32, border: u32, alpha: u32) -> Command {
    let mut bounds = BoxF::from(rect);
    bounds.x += 0.5;
    bounds.y += 0.5;
    bounds.width -= 1.0;
    bounds.height -= 1.0;
    rounded(bounds, radius, argb(fill, alpha), argb(border, alpha), 1.0)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_round_box_plan_v1(
    bounds: &Rect,
    fill: u32,
    border: u32,
    radius: f32,
    alpha: u32,
    out: &mut PaintPlan,
) {
    *out = PaintPlan::default();
    out.push(face(*bounds, radius, fill, border, alpha));
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_button_plan_v1(
    bounds: &Rect,
    theme: &Theme,
    hot: bool,
    pressed: bool,
    enabled: bool,
    chip: bool,
    out: &mut PaintPlan,
) {
    let fill = if pressed {
        rgb(42, 42, 44)
    } else if hot {
        rgb(40, 40, 42)
    } else {
        theme.background
    };
    let radius = if chip { 10.0 } else { 3.0 };
    let alpha = if enabled { 255 } else { 150 };
    *out = PaintPlan::default();
    out.push(face(*bounds, radius, fill, theme.border, alpha));
    out.caption = theme.caption(*bounds, CaptionAlign::Center, enabled);
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_checkbox_plan_v1(
    bounds: &Rect,
    theme: &Theme,
    dpi: u32,
    checked: bool,
    enabled: bool,
    out: &mut PaintPlan,
) {
    let scale = |px| ((i64::from(dpi) * px + 48) / 96) as i32;
    let height = bounds.bottom - bounds.top;
    let side = (height - 6).min(scale(18));
    let box_rect = Rect::new(
        bounds.left + 1,
        bounds.top + (height - side) / 2,
        bounds.left + 1 + side,
        bounds.top + (height + side) / 2,
    );
    let (fill, border) = if checked {
        (theme.accent, theme.accent)
    } else {
        (theme.background, theme.border)
    };
    let alpha = if enabled { 255 } else { 150 };
    *out = PaintPlan::default();
    out.push(face(box_rect, 2.0, fill, border, alpha));

    if checked {
        let line = |x1, y1, x2, y2| Command {
            shape: Shape::Line,
            bounds: BoxF {
                x: x1 as f32,
                y: y1 as f32,
                width: (x2 - x1) as f32,
                height: (y2 - y1) as f32,
            },
            stroke: 0xffffffff,
            stroke_width: 2.0,
            ..Command::default()
        };
        let joint_x = box_rect.left + side / 2 - 1;
        let joint_y = box_rect.bottom - side / 4;
        out.push(line(
            box_rect.left + side / 4,
            box_rect.top + side / 2,
            joint_x,
            joint_y,
        ));
        out.push(line(
            joint_x,
            joint_y,
            box_rect.right - side / 5,
            box_rect.top + side / 4,
        ));
    }
    out.caption = theme.caption(
        Rect::new(
            box_rect.right + scale(8),
            bounds.top,
            bounds.right,
            bounds.bottom,
        ),
        CaptionAlign::Left,
        enabled,
    );
}

fn slider_span(bounds: Rect) -> (i32, i32) {
    let height = bounds.bottom - bounds.top;
    let pad = (height / 3).clamp(8, 14);
    let left = bounds.left + pad;
    let width = (bounds.right - pad - left).max(1);
    (left, width)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_slider_plan_v1(
    bounds: &Rect,
    accent: u32,
    border: u32,
    minimum: i32,
    maximum: i32,
    value: i32,
    out: &mut PaintPlan,
) {
    let (left, width) = slider_span(*bounds);
    let height = bounds.bottom - bounds.top;
    let center = (bounds.top + bounds.bottom) / 2;
    let track_height = (height / 5).clamp(6, 10);
    let range = (i64::from(maximum) - i64::from(minimum)).max(0);
    let progress =
        (i64::from(value) - i64::from(minimum)).clamp(0, range) as f32 / range.max(1) as f32;

    let track = BoxF {
        x: left as f32,
        y: (center - track_height / 2) as f32,
        width: width as f32,
        height: track_height as f32,
    };
    let radius = track.height * 0.5;
    let progress_width = track.width * progress;
    *out = PaintPlan::default();
    out.push(rounded(
        track,
        radius,
        argb(rgb(55, 55, 55), 255),
        argb(border, 255),
        1.0,
    ));
    if progress > 0.0 {
        let fill = BoxF {
            width: progress_width,
            ..track
        };
        out.push(rounded(fill, radius, argb(accent, 255), 0, 0.0));
    }

    let knob_x = track.x + progress_width;
    let knob_radius = (height as f32 * 0.22).clamp(7.0, 12.0);
    let diameter = knob_radius * 2.0;
    out.push(Command {
        shape: Shape::Ellipse,
        bounds: BoxF {
            x: knob_x - knob_radius,
            y: center as f32 - knob_radius,
            width: diameter,
            height: diameter,
        },
        fill: argb(rgb(235, 235, 235), 255),
        stroke: argb(rgb(15, 15, 15), 220),
        stroke_width: 1.5,
        ..Command::default()
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_slider_value_v1(
    bounds: &Rect,
    minimum: i32,
    maximum: i32,
    x: i32,
) -> i32 {
    let (left, width) = slider_span(*bounds);
    let delta = i64::from(x) - i64::from(left);
    let t = (delta as f64 / f64::from(width)).clamp(0.0, 1.0);
    let range = (i64::from(maximum) - i64::from(minimum)).max(0);
    (i64::from(minimum) + (t * range as f64).round() as i64) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_render_and_pointer_share_the_range_and_endpoints() {
        let bounds = Rect::new(0, 0, 126, 40);
        let mut plan = PaintPlan::default();
        for (x, expected) in [(0, -50), (13, -50), (63, 0), (113, 50), (126, 50)] {
            let value = halljoy_page_slider_value_v1(&bounds, -50, 50, x);
            assert_eq!(value, expected);
            halljoy_page_slider_plan_v1(&bounds, 0, 0, -50, 50, value, &mut plan);
            let knob = plan.commands[(plan.count - 1) as usize].bounds;
            assert_eq!(knob.x + knob.width * 0.5, x.clamp(13, 113) as f32);
        }

        let narrow = Rect::new(3, -7, 11, 25);
        assert_eq!(halljoy_page_slider_value_v1(&narrow, 1, 1000, 13), 1);
        assert_eq!(halljoy_page_slider_value_v1(&narrow, 1, 1000, 14), 1000);
        assert_eq!(halljoy_page_slider_value_v1(&narrow, 4, 4, 14), 4);
    }
}
