//! Render the same moving page twice. The sharp copy omits just the page
//! filter. No dependence on a particular GPU's text rasterization or font.
use crate::desktop::egui::{
    Context, Event, Id, Modifiers, PointerButton, Pos2, RawInput, Rect, TexturesDelta, ViewportId,
    epaint::{ClippedPrimitive, Primitive},
    vec2,
};
use crate::desktop::{Tab, configure_context, isolated};

pub(super) const SIZE: [u32; 2] = [945, 737];

pub(super) fn exercise(
    mut render: impl FnMut(&[ClippedPrimitive], f32, &TexturesDelta) -> Vec<[u8; 4]>,
) {
    for (hz, scale) in [(60., 1.), (144., 1.25), (240., 1.5)] {
        let dir = isolated::Directory::new().unwrap();
        let mut app = dir.window().unwrap();
        let ctx = Context::default();
        configure_context(&ctx);
        app.tab = Tab::Remap;
        let dt: f64 = 1. / hz;
        let [w, h] = SIZE;
        let mut textures = TexturesDelta::default();
        let mut run = |t: f64, events| {
            let mut input = RawInput {
                time: Some(1. + t),
                predicted_dt: dt as f32,
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    vec2(w as f32, h as f32) / scale,
                )),
                events,
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let out = ctx.run(input, |ctx| app.draw(ctx));
            assert_eq!(out.pixels_per_point, scale);
            textures.append(out.textures_delta);
            ctx.tessellate(out.shapes, scale)
        };
        run(-2. * dt, vec![]);
        let tab = Tab::Configuration;
        let pos = ctx
            .read_response(Id::new(("halljoy-tab", tab as u8)))
            .unwrap()
            .rect
            .center();
        let click = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        run(-dt, vec![Event::PointerMoved(pos)]);
        run(0., vec![click(true)]);
        run(dt, vec![click(false)]);
        run(0.1 - dt, vec![]);
        let mut jobs = run(0.1, vec![]);
        assert!(app.tab == tab);
        let at = jobs
            .iter()
            .position(|j| matches!(j.primitive, Primitive::Callback(_)))
            .unwrap();
        let callback = jobs.remove(at);
        let bounds = callback.clip_rect;
        assert!(
            jobs.iter()
                .all(|j| matches!(j.primitive, Primitive::Mesh(_)))
        );
        // The same mesh and live texture IDs must survive both submissions.
        let release = TexturesDelta {
            set: vec![],
            free: std::mem::take(&mut textures.free),
        };
        let sharp = render(&jobs, scale, &textures);
        jobs.insert(at, callback);
        let blurred = render(&jobs, scale, &release);
        // Peak derivative of a one-page 200 ms smootherstep, half-frame
        // shutter, sigma 0.35 of the exposed distance, in physical pixels.
        let sigma = ((bounds.width() + 24.) * scale * 9.375 * 0.175 / hz as f32).min(48.);
        verify(&sharp, &blurred, bounds * scale, sigma);
    }
}

fn verify(sharp: &[[u8; 4]], blurred: &[[u8; 4]], clip: Rect, sigma: f32) {
    let [w, h] = SIZE.map(|d| d as usize);
    assert_eq!(sharp.len(), w * h);
    assert_eq!(sharp.len(), blurred.len());
    let [left, top, right, bottom] =
        [clip.left(), clip.top(), clip.right(), clip.bottom()].map(|px| px.round() as usize);
    assert!(top > 100 && right <= w && bottom <= h && bottom > top + 50);
    let radius = (sigma * 3.).ceil() as i32;
    let kernel = (-radius..=radius)
        .map(|d| (d, (-0.5 * (d as f32 / sigma).powi(2)).exp()))
        .collect::<Vec<_>>();
    let sum = kernel.iter().map(|(_, v)| v).sum::<f32>();
    let (mut n, mut changed, mut error, mut reference) = (0, 0, 0., 0.);
    for y in 0..h {
        let a = &sharp[y * w..(y + 1) * w];
        let b = &blurred[y * w..(y + 1) * w];
        if !(top..bottom).contains(&y) {
            assert!(a == b, "blur outside the page on row {y}");
            continue;
        }
        assert_eq!(&a[..left], &b[..left]);
        assert_eq!(&a[right..], &b[right..]);
        if (y - top) % 7 != 0 {
            continue;
        }
        for x in (left..right).step_by(5) {
            let mut expected = [0.; 3];
            for &(dx, weight) in &kernel {
                let col = (x as i32 + dx).clamp(left as i32, right as i32 - 1) as usize;
                for (v, &c) in expected.iter_mut().zip(&a[col]) {
                    *v += weight * f32::from(c);
                }
            }
            for (i, v) in expected.iter().enumerate() {
                let ideal = v / sum;
                let contrast = (ideal - f32::from(a[x][i])).abs();
                if contrast > 12. {
                    reference += contrast;
                    error += (ideal - f32::from(b[x][i])).abs();
                    changed += (a[x][i].abs_diff(b[x][i]) > 8) as usize;
                    n += 1;
                }
            }
        }
    }
    assert!(n > 250, "missing page content: {n} high-contrast samples");
    assert!(changed * 10 > n * 9, "insufficient blur: {changed}/{n}");
    assert!(
        error < 0.12 * reference,
        "blur error {error}/{reference}, sigma {sigma}"
    );
    println!(
        "TAB_PIXELS=PASS sigma={sigma:.2} samples={n} changed={changed} relative_error={:.4} outside=exact",
        error / reference
    );
}

#[test]
fn changed_atlas_during_motion() {
    use crate::desktop::egui::{FontDefinitions, Shape};
    let dir = isolated::Directory::new().unwrap();
    let mut app = dir.window().unwrap();
    let ctx = Context::default();
    configure_context(&ctx);
    app.language = halljoy_mapping::language::lookup("ja").unwrap();
    // With no attached device the help banner can reflow and invalidate
    // both layers on its own. Exercise the connected keyboard geometry.
    app.live.depths = Some([0.; halljoy_mapping::KEY_COUNT]);
    let mut text = 0;
    let mut stale = 0;
    let mut changed = 0;
    for (index, (tab, _)) in Tab::BASE[1..].iter().enumerate() {
        let start = 1. + index as f64;
        let mut frame = |offset, events| {
            let input = RawInput {
                time: Some(start + offset),
                predicted_dt: 1. / 60.,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(945., 904.))),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| app.draw(ctx))
        };
        let _ = frame(-0.04, vec![]);
        let pos = ctx
            .read_response(Id::new(("halljoy-tab", *tab as u8)))
            .unwrap()
            .rect
            .center();
        let click = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let _ = frame(-0.02, vec![Event::PointerMoved(pos), click(true)]);
        let _ = frame(0., vec![click(false)]);
        let old = frame(0.08, vec![]);
        // A language pack can arrive between two passes, with no change in DPI.
        ctx.set_fonts(if index % 2 == 0 {
            FontDefinitions::default()
        } else {
            crate::desktop::fonts::proportional_fonts(None)
        });
        let out = frame(0.10, vec![]);
        let bounds = app.pages.bounds.unwrap().0;
        assert!(app.tab == *tab);
        for entry in &old.shapes {
            if let Shape::Text(t) = &entry.shape
                && bounds
                    .intersect(entry.clip_rect)
                    .intersect(t.visual_bounding_rect())
                    .is_positive()
            {
                let fresh = ctx.fonts_mut(|f| f.layout_job((*t.galley.job).clone()));
                changed += usize::from(t.galley.rows != fresh.rows);
            }
        }
        for entry in &out.shapes {
            if let Shape::Text(t) = &entry.shape
                && bounds
                    .intersect(entry.clip_rect)
                    .intersect(t.visual_bounding_rect())
                    .is_positive()
                && !t.galley.text().trim().is_empty()
            {
                let fresh = ctx.fonts_mut(|f| f.layout_job((*t.galley.job).clone()));
                if t.galley.rows != fresh.rows {
                    stale += 1;
                }
                text += 1;
            }
        }
    }
    println!("MOTION_ATLAS actual={text} stale={stale} affected={changed}");
    crate::desktop::locale::use_language(0);
    assert!(text > 10 && changed > 0);
    assert_eq!(stale, 0);
}
