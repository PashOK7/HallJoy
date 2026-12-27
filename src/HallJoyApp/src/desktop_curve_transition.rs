//! Selection fades retain geometry only. Live input and hit testing always
//! belong to the newly selected binding, including on the very first frame.
use super::*;
use halljoy_mapping::curve_graph::Plan;

pub(super) struct Picture {
    pub graph: Rect,
    pub displayed: Definition,
    pub plan: Plan,
}

impl Picture {
    pub(super) fn paint(
        &self,
        painter: &egui::Painter,
        siblings: &[Vec<Point>],
        keyboard: bool,
        marker: Option<Pos2>,
        strength: f32,
    ) {
        let active = plot::region(self.graph, &self.plan, &self.displayed);
        plot::zones(painter, self.graph, active);
        for points in siblings {
            plot::sibling(painter, self.graph, points);
        }
        plot::curve(painter, self.graph, active, &self.plan, keyboard, marker, strength);
    }

    pub(super) fn handles(&self, painter: &egui::Painter, keyboard: bool) {
        let g = self.graph;
        let bounds = GraphBounds::new(g.left(), g.top(), g.width(), g.height());
        let positions = self.displayed.handles(bounds).map(|p| pos(p.x, p.y));
        plot::handles(painter, positions, self.displayed, keyboard);
    }
}

struct Layer {
    picture: Picture,
    siblings: Vec<Vec<Point>>,
    opacity: f32,
}

#[derive(Default)]
pub(super) struct BindingFade {
    layers: Vec<Layer>,
    started: f64,
    scale: f32,
}

impl BindingFade {
    pub(super) fn clear(&mut self) {
        self.layers.clear();
    }

    pub(super) fn advance(&mut self, now: f64, graph: Rect, scale: f32) -> f32 {
        let Some(last) = self.layers.last() else { return 1. };
        let t = ((now - self.started) / 0.220).clamp(0., 1.) as f32;
        if t >= 1. || graph != last.picture.graph || self.scale != scale {
            self.clear();
            return 1.;
        }
        t * t * (3. - 2. * t)
    }

    pub(super) fn switch(
        &mut self,
        now: f64,
        scale: f32,
        picture: Picture,
        siblings: Vec<Vec<Point>>,
    ) {
        let opacity = self.advance(now, picture.graph, scale);
        for old in &mut self.layers {
            old.opacity *= 1. - opacity;
        }
        self.layers.retain(|layer| layer.opacity >= 1. / 255.);
        if opacity >= 1. / 255. {
            self.layers.push(Layer { picture, siblings, opacity });
        }
        // An interrupted transition starts at the displayed composition.
        // Bound memory even under repeated synthetic clicks at high rates.
        const MAX_LAYERS: usize = 8;
        if self.layers.len() > MAX_LAYERS {
            if let Some((i, _)) = self.layers.iter().enumerate()
                .min_by(|(_, a), (_, b)| a.opacity.total_cmp(&b.opacity))
            {
                self.layers.remove(i);
            }
            let total = self.layers.iter().map(|l| l.opacity).sum::<f32>();
            for layer in &mut self.layers {
                layer.opacity /= total;
            }
        }
        self.started = now;
        self.scale = scale;
    }

    pub(super) fn paint_previous(&self, painter: &egui::Painter, t: f32, handles: bool) {
        for old in &self.layers {
            let mut p = painter.clone();
            p.multiply_opacity(old.opacity * (1. - t));
            if handles {
                old.picture.handles(&p, true);
            } else {
                old.picture.paint(&p, &old.siblings, true, None, 0.);
            }
        }
    }
}

#[test]
fn action_fade_tracks_rapid_reselection_and_cancels_on_resize() {
    let mut fade = BindingFade::default();
    let g = Rect::from_min_size(pos(20., 30.), Vec2::new(500., 150.));
    let picture = |x| {
        let mut displayed = ProfileDocument::default().keyboard_curve(None).unwrap();
        displayed.points[0].x = x;
        let plan = displayed.plot(GraphBounds::new(20., 30., 500., 150.), None);
        Picture { graph: g, displayed, plan }
    };
    fade.switch(1., 1., picture(0.1), vec![]);
    assert_eq!(fade.advance(1., g, 1.), 0.);
    assert_eq!(fade.advance(1.11, g, 1.), 0.5);
    fade.switch(1.11, 1., picture(0.25), vec![]);
    assert_eq!(fade.advance(1.11, g, 1.), 0.);
    assert_eq!(fade.layers.len(), 2);
    for (l, x) in fade.layers.iter().zip([0.1, 0.25]) {
        assert_eq!(l.picture.displayed.points[0].x, x);
        assert_eq!(l.opacity, 0.5);
    }
    assert_eq!(fade.advance(1.33, g, 1.), 1.);
    assert!(fade.layers.is_empty());
    for i in 0..300 {
        fade.switch(2. + f64::from(i) * 0.01, 1., picture(0.1), vec![]);
        assert!(fade.layers.len() <= 8);
    }
    assert_eq!(fade.advance(5., g.shrink(1.), 1.), 1.);
    assert!(fade.layers.is_empty());
    fade.switch(6., 1., picture(0.2), vec![]);
    assert_eq!(fade.advance(6., g, 1.5), 1.);
}
