//! Pointer-transparent preview of a concrete layout. Only the normal picker
//! click can change the active keyboard, overlay scene or editor document.
use super::*;

pub(in crate::desktop) fn list_height(ui: &egui::Ui, available: f32) -> f32 {
    // Leave room above or below a wide popup, even in a short viewport.
    available.min((ui.ctx().content_rect().height() - 166.).max(60.))
}

fn placement(screen: Rect, menu: Rect) -> Option<Rect> {
    let safe = screen.shrink(6.);
    let gap = 9.;
    let right = safe.right() - menu.right() - gap;
    let left = menu.left() - safe.left() - gap;
    let above = menu.top() - safe.top() - gap;
    let below = safe.bottom() - menu.bottom() - gap;
    let side = right.max(left);
    let vertical = above.max(below);
    let beside = side >= 300. || (vertical < 114. && side >= 170.);
    let w = 366_f32.min(if beside { side } else { safe.width() });
    let h = 156_f32.min(if beside { safe.height() } else { vertical });
    if w < 100. || h < 42. { return None; }
    let origin = if beside {
        let x = if right >= left { menu.right() + gap } else { menu.left() - gap - w };
        pos(x, menu.top().clamp(safe.top(), (safe.bottom() - h).max(safe.top())))
    } else {
        let y = if below >= above { menu.bottom() + gap } else { menu.top() - gap - h };
        pos((menu.center().x - w * 0.5).clamp(safe.left(), (safe.right() - w).max(safe.left())), y)
    };
    Some(Rect::from_min_size(origin, Vec2::new(w, h)))
}

fn extent(layout: &Layout) -> Rect {
    layout.keys.iter().fold(Rect::NOTHING, |bounds, key| {
        let [x, y, w, h] = key.rect;
        bounds.union(Rect::from_min_size(pos(x as f32, y as f32), Vec2::new(w as f32, h as f32)))
    })
}

pub(in crate::desktop) fn show(ui: &egui::Ui, layout: Option<&Layout>) {
    let Some(layout) = layout else { return };
    let ctx = ui.ctx();
    let Some(card) = placement(ctx.content_rect(), ui.min_rect()) else { return };
    let bounds = extent(layout);
    if !bounds.is_positive() { return; }
    let id = ui.id().with("layout-preview");
    let now = ui.input(|i| i.time);
    let frame = ctx.cumulative_frame_nr();
    let item = id.with(&layout.name);
    let (fresh, start) = ui.data_mut(|data| {
        let old = data.get_temp::<(egui::Id, u64, bool, f64)>(id);
        let fresh = old.is_none_or(|(_, last, _, _)| frame > last + 1);
        let (appear, start) = match old {
            Some((prior, _, appear, start)) if !fresh && prior == item => (appear, start),
            _ => (fresh, now),
        };
        data.insert_temp(id, (item, frame, appear, start));
        (appear, start)
    });
    let t = ((now - start) as f32 / 0.14).clamp(0., 1.);
    let ease = 1. - (1. - t).powi(3);
    if t < 1. { ctx.request_repaint(); }
    let px = ctx.pixels_per_point();
    let mut painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, id));
    if fresh { painter.multiply_opacity(ease); }
    let card = card.translate(Vec2::new(0., if fresh { 3. * (1. - ease) } else { 0. }));
    painter.rect_filled(card.expand(3.), 11., Color32::from_black_alpha(58));
    painter.rect(card, 8., Color32::from_rgb(28, 29, 33),
        Stroke::new(1. / px, Color32::from_rgb(79, 87, 100)), egui::StrokeKind::Inside);
    let mut body = card.shrink(10.);
    if body.height() >= 70. {
        let title = Rect::from_min_size(body.min, Vec2::new(body.width(), 18.));
        paint_caption(&painter, title, &layout.label, 13., widgets::TEXT, FIT_CAPTION);
        body.min.y += 25.;
    }
    let zoom = (body.width() / bounds.width()).min(body.height() / bounds.height())
        .min(1.5) * (0.975 + 0.025 * ease);
    let origin = body.center() - bounds.size() * (zoom * 0.5);
    painter.multiply_opacity(0.65 + 0.35 * ease);
    for key in &layout.keys {
        let [x, y, w, h] = key.rect;
        let at = origin + (pos(x as f32, y as f32) - bounds.min) * zoom;
        let cap = Rect::from_min_size(at, Vec2::new(w as f32, h as f32) * zoom);
        let color = if key.hid == 40 { ACCENT.gamma_multiply(0.85) }
            else { Color32::from_rgb(68, 72, 81) };
        let corner = (cap.height() * 0.14).min(3.);
        let [nx, ny] = key.notch;
        let mut label = cap;
        if nx > 0 && ny > 0 {
            let cut = cap.min + Vec2::new(nx as f32, ny as f32) * zoom;
            painter.rect_filled(Rect::from_min_max(cap.min, pos(cap.right(), cut.y)), corner, color);
            painter.rect_filled(Rect::from_min_max(pos(cut.x, cut.y - corner), cap.max), corner, color);
            label.min.x = cut.x;
        } else {
            painter.rect_filled(cap, corner, color);
        }
        let em = (label.height() * 0.55).min(14.);
        if em >= 7. && (key.label.chars().count() as f32 * em * 0.58) < label.width() - 1. {
            fonts::paint_key_label(&painter, label, &key.label, em, px);
        }
    }
    #[cfg(test)]
    ui.data_mut(|data| data.insert_temp(egui::Id::new("test-layout-preview"), layout.name.clone()));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_preview_avoids_the_list_in_wide_and_narrow_windows() {
        for (w, h, x, y, mw, mh) in [
            (340., 400., 8., 50., 324., 224.),
            (820., 550., 205., 200., 580., 320.),
            (920., 450., 560., 60., 250., 320.),
            (620., 650., 20., 80., 340., 200.),
            (350., 310., 10., 78., 330., 144.),
        ] {
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(w,h));
            let menu = Rect::from_min_size(pos(x,y), Vec2::new(mw,mh));
            let card = placement(screen, menu).unwrap();
            assert!(screen.contains_rect(card));
            assert!(!card.expand(5.).intersects(menu));
        }
    }
}
