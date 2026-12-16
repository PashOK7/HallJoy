//! Shared software drawing for application content.

use tiny_skia::{
    FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, PixmapMut, Rect, Stroke, Transform,
};

pub(super) fn fill(target: &mut PixmapMut<'_>, path: &Path, color: [u8; 4], clip: Option<Rect>) {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color[0], color[1], color[2], color[3]);
    let mask = clip.and_then(|clip| {
        let mut mask = Mask::new(target.width(), target.height())?;
        mask.fill_path(
            &PathBuilder::from_rect(clip),
            FillRule::Winding,
            false,
            Transform::identity(),
        );
        Some(mask)
    });
    target.fill_path(
        path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        mask.as_ref(),
    );
}

pub(super) fn stroke(target: &mut PixmapMut<'_>, path: &Path, color: [u8; 4], width: f32) {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color[0], color[1], color[2], color[3]);
    let stroke = Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    target.stroke_path(path, &paint, &stroke, Transform::identity(), None);
}

/// Match the radius clamp of the original rounded controls.
pub(super) fn rounded_rect(rect: Rect, radius: f32) -> Option<Path> {
    let radius = radius.clamp(0.0, rect.width().min(rect.height()) * 0.5);
    if radius == 0.0 {
        return Some(PathBuilder::from_rect(rect));
    }
    let (left, top, right, bottom) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let mut path = PathBuilder::new();
    path.move_to(left, top + radius);
    quarter_arc(&mut path, left + radius, top + radius, radius, 180, true);
    quarter_arc(&mut path, right - radius, top + radius, radius, 270, true);
    quarter_arc(&mut path, right - radius, bottom - radius, radius, 0, true);
    quarter_arc(&mut path, left + radius, bottom - radius, radius, 90, true);
    path.close();
    path.finish()
}


/// Append a clockwise or counterclockwise part of an ellipse in screen coordinates.
pub(super) fn ellipse_arc(
    path: &mut PathBuilder,
    center: [f32; 2],
    radius: [f32; 2],
    start: f32,
    sweep: f32,
) {
    let count = (sweep.abs() / 90.0).ceil() as u32;
    let step = (sweep / count as f32).to_radians();
    let unit = (step * 0.25).tan() * (4.0 / 3.0);
    let point = |angle: f32| {
        let (sin, cos) = angle.sin_cos();
        [center[0] + radius[0] * cos, center[1] + radius[1] * sin]
    };
    let tangent = |angle: f32| {
        let (sin, cos) = angle.sin_cos();
        [-radius[0] * sin, radius[1] * cos]
    };
    let mut angle = start.to_radians();
    let first = point(angle);
    path.line_to(first[0], first[1]);
    for _ in 0..count {
        let next = angle + step;
        let (a, b) = (point(angle), point(next));
        let (ta, tb) = (tangent(angle), tangent(next));
        path.cubic_to(
            a[0] + ta[0] * unit, a[1] + ta[1] * unit,
            b[0] - tb[0] * unit, b[1] - tb[1] * unit,
            b[0], b[1],
        );
        angle = next;
    }
}

/// Append a quarter circle, with angles in screen coordinates.
pub(super) fn quarter_arc(
    path: &mut PathBuilder,
    x: f32,
    y: f32,
    radius: f32,
    angle: i32,
    forward: bool,
) {
    const CUBIC: f32 = 0.552_284_8;
    const UNIT: [(f32, f32); 4] = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)];
    let start = angle / 90;
    let step = if forward { 1 } else { -1 };
    let (a, b) = UNIT[start.rem_euclid(4) as usize];
    let (c, d) = UNIT[(start + step).rem_euclid(4) as usize];
    let tangent = CUBIC * radius * step as f32;
    let (sx, sy) = (x + a * radius, y + b * radius);
    let (ex, ey) = (x + c * radius, y + d * radius);
    path.line_to(sx, sy);
    path.cubic_to(
        sx - b * tangent,
        sy + a * tangent,
        ex + d * tangent,
        ey - c * tangent,
        ex,
        ey,
    );
}
