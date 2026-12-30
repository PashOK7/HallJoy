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

pub(super) fn backdrop(p: &egui::Painter, frame: Rect, graph: Rect) {
    let pixel = 1. / p.ctx().pixels_per_point();
    p.rect_filled(frame, 0., Color32::from_gray(16));
    p.rect(
        graph,
        0.,
        Color32::from_gray(28),
        Stroke::new(pixel, Color32::from_white_alpha(144)),
        egui::StrokeKind::Middle,
    );
    p.add(grid_mesh(graph, p.ctx().pixels_per_point()));
}

// One physical pixel per guide. Short antialiased dashes lost their
// coverage at some subpixel offsets, especially in the stationary view.
fn grid_mesh(graph: Rect, scale: f32) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    let pixel = 1. / scale;
    let edge = |value: f32| (value * scale - 0.5).round() / scale;
    for i in 1..4 {
        let pt = graph.min + graph.size() * (i as f32 / 4.);
        mesh.add_colored_rect(
            Rect::from_min_size(pos(graph.left(), edge(pt.y)), Vec2::new(graph.width(), pixel)),
            Color32::from_white_alpha(66),
        );
        mesh.add_colored_rect(
            Rect::from_min_size(pos(edge(pt.x), graph.top()), Vec2::new(pixel, graph.height())),
            Color32::from_white_alpha(36),
        );
    }
    mesh
}

#[test]
fn response_grid_preserves_one_pixel_guides_at_fractional_positions() {
    for scale in [1., 1.25, 1.5, 1.75, 2., 2.5] {
        for phase in [0., 0.1, 0.5, 0.99] {
            let g = Rect::from_min_size(pos(21.3 + phase, 96. + phase), Vec2::new(505.7, 145.6));
            let grid = grid_mesh(g, scale);
            assert_eq!(grid.indices.len(), 6 * 6);
            for (i, vertices) in grid.vertices.chunks_exact(4).enumerate() {
                let mut r = Rect::NOTHING;
                for v in vertices { r.extend_with(v.pos); }
                let (start, width) = if i % 2 == 0 { (r.top(), r.height()) } else { (r.left(), r.width()) };
                assert!((start * scale - (start * scale).round()).abs() < 0.001);
                assert!((width * scale - 1.).abs() < 0.001);
            }
        }
    }
}

pub(super) fn zones(p: &egui::Painter, graph: Rect, active: Rect) {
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
fn fill_sample(rgb:[u8; 3], fraction:f32) -> Color32 {
    use egui::ecolor::{gamma_u8_from_linear_f32 as encode, linear_f32_from_gamma_u8 as decode};
    // The reference blends the vertical 25..200 gradient in linear light.
    // Encode it for the renderer once and retain transparency over the grid.
    let alpha = (25. + 175. * fraction) / 255.;
    let surface = decode(28);
    let channels = rgb.map(|c| encode(surface + (decode(c) - surface) * alpha));
    let peak = channels.into_iter().max().unwrap() as f32;
    let a = ((peak - 28.) * 255. / (255. - 28.)).ceil() as u8;
    let bg = (28. * (1. - a as f32 / 255.)).round() as u8;
    let [r,g,b] = channels.map(|c| c.saturating_sub(bg).min(a));
    Color32::from_rgba_premultiplied(r,g,b,a)
}

fn gradient(ctx:&egui::Context, keyboard:bool, primary:[u8;4], secondary:[u8;4]) -> egui::TextureId {
    let key=egui::Id::new(("HallJoy response gradient",keyboard));
    if let Some(texture)=ctx.data(|data|data.get_temp::<egui::TextureHandle>(key)) {
        return texture.id();
    }
    // Two arbitrary hues, one 2 KiB texture. Vertical coordinates select
    // brightness and horizontal coordinates mix the two rendered palettes.
    let mut pixels=Vec::with_capacity(512);
    for row in 0..256 {
        for [r,g,b,_] in [primary,secondary] {
            pixels.push(fill_sample([r,g,b],row as f32 / 255.));
        }
    }
    let texture=ctx.load_texture("HallJoy response gradient",egui::ColorImage::new([2,256],pixels),
        egui::TextureOptions::LINEAR);
    let id=texture.id();
    ctx.data_mut(|data|data.insert_temp(key,texture));
    id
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
    let mix = move |v: Pos2| {
        tint.as_ref().map_or(0., |(m,t)| t.radial_mix(((v-*m)*scale).length_sq()))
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
    let mut mesh = egui::Mesh::with_texture(gradient(p.ctx(),keyboard,base,alt));
    let inverse_height = 1. / g.height().max(f32::EPSILON);
    mesh.vertices.reserve(path.len()*4);
    mesh.indices.reserve(path.len()*6);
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
                let height = ((g.bottom() - v.y) * inverse_height).clamp(0.,1.);
                let uv = pos(0.25 + 0.5 * mix(v), (0.5 + 255.*height) / 256.);
                mesh.vertices.push(egui::epaint::Vertex { pos:v, uv, color:Color32::WHITE });
            }
            if i > 0 {
                quad(&mut mesh, start + 2 * i as u32, 2);
            }
        }
    }
    paint.add(egui::Shape::mesh(mesh));
    paint.add(egui::Shape::line(
        path,
        egui::epaint::PathStroke::new_uv(3. / scale, move |_, pt| {
            let [r,g,b,_] = LiveTint::blend_pixel(base,alt,mix(pt));
            Color32::from_rgb(r,g,b)
        }),
    ));
}
pub(super) fn live(
    p: &egui::Painter,
    g: Rect,
    keyboard: bool,
    marker: Option<Pos2>,
    threshold: Option<threshold::Display>,
) {
    let px = 1. / p.ctx().pixels_per_point();
    if let Some(t) = threshold {
        for (height, opacity, ink) in [
            (t.press, t.alpha, Color32::from_rgb(140, 190, 255)),
            (t.release, t.red, threshold::RED),
        ] {
            if opacity <= 0. { continue; }
            let y = g.bottom() - height * g.height();
            dashed(p, pos(g.left(), y), pos(g.right(), y), ink.gamma_multiply(0.75 * opacity), 3.);
        }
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
}

pub(super) fn handles(
    p: &egui::Painter,
    handles: [Pos2; 4],
    curve: Definition,
    keyboard: bool,
) {
    let px = 1. / p.ctx().pixels_per_point();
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

#[test]
fn response_gradient_matches_reference_pixels_and_retains_the_grid() {
    for (row,expected) in [
        (447.,[192,129,17]),(475.,[171,114,20]),(495.,[150,100,22]),
        (515.,[128,87,24]),(535.,[98,69,26]),
    ] {
        let sample = fill_sample([255,170,0],(538.8 - row - 0.5) / 145.6);
        assert!(sample.a() < 255);
        let bg = (28. * (1. - sample.a() as f32/255.)).round() as u8;
        for (c,target) in sample.to_array().into_iter().zip(expected) {
            assert!(c.saturating_add(bg).abs_diff(target) <= 3,"{row}: {sample:?} over {bg}");
        }
    }
    for hue in [[88,166,255],[80,160,255],[255,170,0]] {
        let mut last = 0;
        for i in 0..=255 {
            let pixel=fill_sample(hue,i as f32/255.);
            assert!(pixel.a()>=last && pixel.a()<255);
            last=pixel.a();
        }
    }
}
