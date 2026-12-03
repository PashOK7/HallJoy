const SMOOTH_STEPS: usize = 220;
const RANGE_STEPS: usize = 160;
const MORPH_POINTS: usize = 260;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Point {
    x: f32,
    y: f32,
}

impl Point {
    fn interpolate(self, to: Self, t: f32) -> Self {
        Self {
            x: self.x + (to.x - self.x) * t,
            y: self.y + (to.y - self.y) * t,
        }
    }

    fn distance(self, to: Self) -> f32 {
        let x = to.x - self.x;
        let y = to.y - self.y;
        (x * x + y * y).sqrt()
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Bounds {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Bounds {
    fn project(self, point: Point) -> Point {
        Point {
            x: self.x + unit(point.x) * self.width,
            y: (self.y + self.height) - unit(point.y) * self.height,
        }
    }
}

#[repr(C)]
pub struct Definition {
    points: [Point; 4],
    weights: [f32; 2],
    linear: u32,
    invert: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Range {
    min: f32,
    max: f32,
}

#[repr(C)]
pub struct Plan {
    range: Range,
    count: u32,
    points: [Point; MORPH_POINTS],
}

#[repr(C)]
pub struct Morph {
    from: Definition,
    to: Definition,
    fraction: f32,
}

fn unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn rational_weight(value: f32) -> f32 {
    let value = unit(value);
    if value == 1.0 {
        200.0
    } else {
        (value / (1.0 - value)).powf(1.2).min(200.0)
    }
}

enum Sampling {
    Linear([f32; 3]),
    Smooth([f32; 2]),
}

struct Curve {
    points: [Point; 4],
    sampling: Sampling,
}

impl Curve {
    fn new(definition: &Definition) -> Self {
        let points = definition.points.map(|point| Point {
            x: unit(point.x),
            y: unit(point.y),
        });
        let sampling = if definition.linear != 0 {
            let [start, first, second, end] = points;
            Sampling::Linear([
                start.distance(first),
                first.distance(second),
                second.distance(end),
            ])
        } else {
            Sampling::Smooth(definition.weights.map(rational_weight))
        };
        Self { points, sampling }
    }

    fn smooth_point(&self, t: f32, weights: [f32; 2]) -> Point {
        let u = 1.0 - t;
        let a = u * u * u;
        let b = (3.0 * u * u * t) * weights[0];
        let c = (3.0 * u * t * t) * weights[1];
        let d = t * t * t;
        let denominator = (a + b + c + d).max(1e-8);
        let [start, first, second, end] = self.points;
        Point {
            x: (a * start.x + b * first.x + c * second.x + d * end.x) / denominator,
            y: (a * start.y + b * first.y + c * second.y + d * end.y) / denominator,
        }
    }

    fn sample(&self, t: f32) -> Point {
        match self.sampling {
            Sampling::Smooth(weights) => self.smooth_point(t, weights),
            Sampling::Linear(lengths) => {
                let total = lengths[0] + lengths[1] + lengths[2];
                if total < 1e-6 {
                    return self.points[0];
                }
                let mut distance = t * total;
                for (index, length) in lengths.into_iter().enumerate() {
                    if length > 1e-6 && (distance <= length || index == 2) {
                        return self.points[index]
                            .interpolate(self.points[index + 1], distance / length);
                    }
                    distance -= length;
                }
                self.points[3]
            }
        }
    }

    fn range(&self) -> Range {
        let mut range = Range { min: 1.0, max: 0.0 };
        let mut include = |y: f32| {
            let y = unit(y);
            range.min = range.min.min(y);
            range.max = range.max.max(y);
        };
        match self.sampling {
            Sampling::Linear(_) => self.points.iter().for_each(|point| include(point.y)),
            Sampling::Smooth(weights) => {
                for step in 0..=RANGE_STEPS {
                    include(
                        self.smooth_point(step as f32 / RANGE_STEPS as f32, weights)
                            .y,
                    );
                }
            }
        }
        range
    }

    fn y_at(&self, x: f32) -> f32 {
        let [start, mut first, mut second, end] = self.points;
        if x <= start.x {
            return start.y;
        }
        if x >= end.x {
            return end.y;
        }
        match self.sampling {
            Sampling::Linear(_) => {
                first.x = first.x.clamp(start.x, end.x);
                second.x = second.x.clamp(first.x, end.x);
                let (left, right) = if x <= first.x {
                    (start, first)
                } else if x <= second.x {
                    (first, second)
                } else {
                    (second, end)
                };
                if right.x <= left.x + 1e-5 {
                    left.y
                } else {
                    left.interpolate(right, (x - left.x) / (right.x - left.x)).y
                }
            }
            Sampling::Smooth(weights) => {
                let mut low = 0.0;
                let mut high = 1.0;
                for _ in 0..24 {
                    let mid = 0.5 * (low + high);
                    if self.smooth_point(mid, weights).x < x {
                        low = mid;
                    } else {
                        high = mid;
                    }
                }
                unit(self.smooth_point(0.5 * (low + high), weights).y)
            }
        }
    }
}

fn build_plan(definition: &Definition, bounds: Bounds, morph: Option<&Morph>) -> Plan {
    let mut plan = Plan {
        range: Range { min: 1.0, max: 0.0 },
        count: 0,
        points: [Point::default(); MORPH_POINTS],
    };
    if let Some(morph) = morph {
        let from = Curve::new(&morph.from);
        let to = Curve::new(&morph.to);
        let fraction = unit(morph.fraction);
        plan.count = MORPH_POINTS as u32;
        for (index, screen) in plan.points.iter_mut().enumerate() {
            let t = index as f32 / (MORPH_POINTS - 1) as f32;
            let point = from.sample(t).interpolate(to.sample(t), fraction);
            let y = unit(point.y);
            plan.range.min = plan.range.min.min(y);
            plan.range.max = plan.range.max.max(y);
            *screen = bounds.project(point);
        }
    } else {
        let curve = Curve::new(definition);
        plan.range = curve.range();
        let count = if definition.linear != 0 {
            for (screen, point) in plan.points.iter_mut().zip(curve.points) {
                *screen = bounds.project(point);
            }
            curve.points.len()
        } else {
            for (step, screen) in plan.points[..=SMOOTH_STEPS].iter_mut().enumerate() {
                *screen = bounds.project(curve.sample(step as f32 / SMOOTH_STEPS as f32));
            }
            SMOOTH_STEPS + 1
        };
        plan.count = count as u32;
    }
    plan
}

fn marker(
    definition: &Definition,
    bounds: Bounds,
    morph: Option<&Morph>,
    raw: f32,
    output: f32,
) -> Point {
    let raw = unit(raw);
    let x = if definition.invert != 0 {
        1.0 - raw
    } else {
        raw
    };
    let mut y = output.clamp(0.0, 1.0);
    if !y.is_finite() || (y >= 0.9995 && x < unit(definition.points[3].x) - 0.0005) {
        let curve_y = if let Some(morph) = morph {
            let from = Curve::new(&morph.from).y_at(x);
            let to = Curve::new(&morph.to).y_at(x);
            from + (to - from) * unit(morph.fraction)
        } else {
            Curve::new(definition).y_at(x)
        };
        y = if y.is_finite() {
            y.min(curve_y)
        } else {
            curve_y
        };
    }
    bounds.project(Point { x, y })
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_curve_graph_ease(elapsed_ms: u32, duration_ms: u32) -> f32 {
    let t = if duration_ms == 0 {
        1.0
    } else {
        (elapsed_ms as f32 / duration_ms as f32).min(1.0)
    };
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_graph_range(definition: *const Definition, out: *mut Range) {
    // The adapter provides a definition and a writable range for this call.
    let range = Curve::new(unsafe { &*definition }).range();
    unsafe { out.write(range) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_graph_plan(
    definition: *const Definition,
    bounds: Bounds,
    morph: *const Morph,
    out: *mut Plan,
) {
    // A null morph selects the stationary curve.
    let plan = build_plan(unsafe { &*definition }, bounds, unsafe { morph.as_ref() });
    unsafe { out.write(plan) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_graph_marker(
    definition: *const Definition,
    bounds: Bounds,
    morph: *const Morph,
    raw: f32,
    output: f32,
    out: *mut Point,
) {
    let point = marker(
        unsafe { &*definition },
        bounds,
        unsafe { morph.as_ref() },
        raw,
        output,
    );
    unsafe { out.write(point) };
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: Bounds = Bounds {
        x: 8.0,
        y: 12.0,
        width: 400.0,
        height: 100.0,
    };

    fn definition(linear: u32) -> Definition {
        Definition {
            points: [
                Point { x: 0.0, y: 0.0 },
                Point { x: 0.2, y: 0.8 },
                Point { x: 0.8, y: 0.2 },
                Point { x: 1.0, y: 1.0 },
            ],
            weights: [0.0, 1.0],
            linear,
            invert: 0,
        }
    }

    #[test]
    fn stationary_and_morph_paths_keep_sampling_and_viewport_coordinates() {
        let smooth = definition(0);
        let linear = definition(1);
        let flat = build_plan(&linear, VIEW, None);
        let bezier = build_plan(&smooth, VIEW, None);
        assert_eq!(flat.count, 4);
        assert_eq!(bezier.count, 221);
        assert_eq!((flat.points[0].x, flat.points[0].y), (8.0, 112.0));
        assert_eq!((flat.points[3].x, flat.points[3].y), (408.0, 12.0));
        let animated = build_plan(
            &smooth,
            VIEW,
            Some(&Morph {
                from: linear,
                to: definition(0),
                fraction: 0.5,
            }),
        );
        assert_eq!(animated.count, 260);
        assert_eq!((animated.range.min, animated.range.max), (0.0, 1.0));
        assert_eq!(
            (animated.points[259].x, animated.points[259].y),
            (408.0, 12.0)
        );
        assert_eq!(halljoy_curve_graph_ease(50, 100), 0.5);
        assert_eq!(halljoy_curve_graph_ease(150, 100), 1.0);
    }

    #[test]
    fn marker_preserves_backend_output_and_corrects_early_saturation() {
        let mut curve = definition(1);
        let ordinary = marker(&curve, VIEW, None, 0.25, 0.4);
        assert_eq!((ordinary.x, ordinary.y), (108.0, 72.0));
        let rounded = marker(&curve, VIEW, None, 0.8, 1.0);
        assert_eq!((rounded.x, rounded.y), (328.0, 92.0));
        curve.invert = 1;
        let inverted = marker(&curve, VIEW, None, 0.0, 1.0);
        assert_eq!((inverted.x, inverted.y), (408.0, 12.0));
        let missing = marker(&curve, VIEW, None, 0.5, f32::NAN);
        assert!((missing.y - 62.0).abs() < 0.001);
    }
}
