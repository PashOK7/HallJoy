//! Desktop response curves. Tint is confined to the active fill and line.
//! Only the neighbourhood of the live sample needs additional vertices.
use super::*;
use halljoy_mapping::curve_graph::{Definition, LiveTint, Plan, Point};

pub(super) fn inner(frame: Rect, scale: f32) -> Rect {
    let pad = (frame.width().min(frame.height()) * scale * 0.045).clamp(5., 11.) / scale;
    frame.shrink(pad.min(frame.width().min(frame.height()) * 0.4))
}

fn dashed(p: &egui::Painter, a: Pos2, b: Pos2, color: Color32, dash: f32) {
    let pixel = 1. / p.ctx().pixels_per_point();
    p.add(egui::Shape::dashed_line(
        &[a, b],
        Stroke::new(pixel, color),
        dash * pixel,
        pixel,
    ));
}

pub(super) fn backdrop(p: &egui::Painter, frame: Rect, graph: Rect, active: Rect) {
    let pixel = 1. / p.ctx().pixels_per_point();
    p.rect_filled(frame, 0., Color32::from_gray(16));
    p.rect(
        graph,
        0.,
        Color32::from_gray(28),
        Stroke::new(pixel, Color32::from_white_alpha(144)),
        egui::StrokeKind::Middle,
    );
    for i in 1..4 {
        let pt = graph.min + graph.size() * (i as f32 / 4.);
        let grid = Color32::from_white_alpha(76);
        dashed(
            p,
            pos(graph.left(), pt.y),
            pos(graph.right(), pt.y),
            grid,
            1.,
        );
        dashed(
            p,
            pos(pt.x, graph.top()),
            pos(pt.x, graph.bottom()),
            grid,
            1.,
        );
    }
    for (a, b) in [
        (graph.min, pos(active.left(), graph.bottom())),
        (pos(active.right(), graph.top()), graph.max),
        (graph.min, pos(graph.right(), active.top())),
        (pos(graph.left(), active.bottom()), graph.max),
    ] {
        if b.x > a.x && b.y > a.y {
            p.rect_filled(
                Rect::from_min_max(a, b),
                0.,
                Color32::from_rgba_unmultiplied(200, 200, 200, 84),
            );
        }
    }
}

pub(super) fn region(g: Rect, plan: &Plan, curve: &Definition) -> Rect {
    let [low, high] = plan.output_range();
    Rect::from_two_pos(
        pos(
            g.left() + g.width() * curve.points[0].x,
            g.bottom() - g.height() * low,
        ),
        pos(
            g.left() + g.width() * curve.points[3].x,
            g.bottom() - g.height() * high,
        ),
    )
}

pub(super) fn sibling(p: &egui::Painter, g: Rect, points: &[Point]) {
    let points: Vec<_> = points
        .iter()
        .map(|pt| g.min + Vec2::new(pt.x * g.width(), pt.y * g.height()))
        .collect();
    if points.len() < 2 {
        return;
    }
    let floor = points.iter().map(|pt| pt.y).fold(g.top(), f32::max);
    let mut mesh = egui::Mesh::default();
    for (i, &pt) in points.iter().enumerate() {
        for v in [pt, pos(pt.x, floor)] {
            let alpha = (6. + 42. * (g.bottom() - v.y) / g.height()).round() as u8;
            mesh.colored_vertex(v, Color32::from_rgba_unmultiplied(255, 170, 0, alpha));
        }
        if i > 0 {
            quad(&mut mesh, (2 * i) as u32, 2);
        }
    }
    p.add(egui::Shape::mesh(mesh));
    p.add(egui::Shape::line(
        points,
        Stroke::new(
            1.35 / p.ctx().pixels_per_point(),
            Color32::from_rgba_unmultiplied(255, 190, 85, 75),
        ),
    ));
}
fn quad(mesh: &mut egui::Mesh, i: u32, step: u32) {
    mesh.add_triangle(i - step, i - step + 1, i);
    mesh.add_triangle(i, i - step + 1, i + 1);
}
pub(super) fn curve(
    p: &egui::Painter,
    g: Rect,
    active: Rect,
    plan: &Plan,
    keyboard: bool,
    marker: Option<Pos2>,
    input: f32,
) {
    let scale = p.ctx().pixels_per_point();
    let clip = if active.width() * scale < 1. || active.height() * scale < 1. {
        g
    } else {
        active
    };
    let paint = p.with_clip_rect(clip);
    let base = if keyboard {
        [255, 170, 0, 255]
    } else {
        [88, 166, 255, 255]
    };
    let alt = if keyboard {
        [80, 160, 255, 255]
    } else {
        [255, 170, 0, 255]
    };
    let tint = marker.and_then(|m| LiveTint::new(input, g.height() * scale).map(|t| (m, t)));
    let (center, r) = tint
        .as_ref()
        .map_or((g.min, 0.), |(m, t)| (*m, t.radius / scale));
    let color = move |v: Pos2, a: u8| {
        let mixed = if let Some((m, t)) = &tint {
            let d = (v - *m) * scale;
            LiveTint::blend_pixel(base, alt, t.radial_mix(d.length_sq()))
        } else {
            base
        };
        Color32::from_rgba_unmultiplied(mixed[0], mixed[1], mixed[2], a)
    };
    let mut path: Vec<Pos2> = Vec::with_capacity(plan.points().len() + 40);
    for point in plan.points() {
        let next = pos(point.x, point.y);
        if r > 0.
            && let Some(&prev) = path.last()
        {
            let delta: Vec2 = next - prev;
            let len = delta.length();
            let step = 3. / scale;
            if len > step {
                let distance = (center - prev).dot(delta) / len;
                let mut d = (distance - r).max(step);
                let end = (distance + r).min(len);
                while d < end {
                    path.push(prev + delta * (d / len));
                    d += step;
                }
            }
        }
        path.push(next);
    }
    let mut mesh = egui::Mesh::default();
    // Quads on either side of the tint share straight vertical edges.
    for pair in path.windows(2) {
        let [a, b] = [pair[0], pair[1]];
        let near = r > 0.
            && a.x.min(b.x) < center.x + r
            && a.x.max(b.x) > center.x - r
            && a.y.min(b.y) < center.y + r;
        let steps = if near {
            ((clip.bottom() - a.y.min(b.y)) * scale / 3.)
                .ceil()
                .clamp(1., 48.) as usize
        } else {
            1
        };
        let start = mesh.vertices.len() as u32;
        for i in 0..=steps {
            for mut v in [a, b] {
                v.y += (clip.bottom() - v.y) * (i as f32 / steps as f32);
                let alpha = (79. + 140. * (g.bottom() - v.y) / g.height()).round() as u8;
                mesh.colored_vertex(v, color(v, alpha));
            }
            if i > 0 {
                quad(&mut mesh, start + 2 * i as u32, 2);
            }
        }
    }
    paint.add(egui::Shape::mesh(mesh));
    paint.add(egui::Shape::line(
        path,
        egui::epaint::PathStroke::new_uv(3. / scale, move |_, pt| color(pt, 255)),
    ));
}
pub(super) fn foreground(
    p: &egui::Painter,
    g: Rect,
    handles: [Pos2; 4],
    curve: Definition,
    keyboard: bool,
    marker: Option<Pos2>,
    threshold: Option<f32>,
) {
    let px = 1. / p.ctx().pixels_per_point();
    if let Some(t) = threshold {
        let y = g.bottom() - t * g.height();
        dashed(
            p,
            pos(g.left(), y),
            pos(g.right(), y),
            Color32::from_rgba_unmultiplied(140, 190, 255, 190),
            3.,
        );
    }
    if let Some(pt) = marker {
        dashed(
            p,
            pos(pt.x, g.top()),
            pos(pt.x, g.bottom()),
            Color32::from_white_alpha(70),
            1.,
        );
        dashed(
            p,
            pos(g.left(), pt.y),
            pos(g.right(), pt.y),
            Color32::from_white_alpha(60),
            1.,
        );
        p.circle(
            pt,
            5.6 * px,
            if keyboard {
                ACCENT
            } else {
                Color32::from_rgb(255, 170, 0)
            },
            Stroke::new(1.5 * px, Color32::from_gray(20)),
        );
        p.circle_filled(pt, 3.2 * px, Color32::WHITE);
    }
    let [r, g, b] = if keyboard {
        [226, 175, 92]
    } else {
        [119, 170, 226]
    };
    for (end, control, weight) in [(0, 1, curve.weights[0]), (3, 2, curve.weights[1])] {
        let alpha = (212. + 32. * weight.clamp(0., 1.)).round() as u8;
        p.add(egui::Shape::dashed_line(
            &[handles[end], handles[control]],
            Stroke::new(1.7 * px, Color32::from_rgba_unmultiplied(r, g, b, alpha)),
            6.2 * px,
            3.6 * px,
        ));
    }
    for i in [0, 3] {
        p.circle(
            handles[i],
            5. * px,
            Color32::WHITE,
            Stroke::new(px, Color32::BLACK),
        );
    }
    for i in [1, 2] {
        let rim = if keyboard {
            Color32::from_rgb(241, 196, 115)
        } else {
            Color32::from_rgb(151, 196, 241)
        };
        let core = if keyboard {
            Color32::from_rgb(54, 40, 25)
        } else {
            Color32::from_rgb(25, 40, 54)
        };
        p.circle(handles[i], 3.85 * px, core, Stroke::new(1.6 * px, rim));
    }
}
