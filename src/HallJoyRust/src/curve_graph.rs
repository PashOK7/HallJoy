const SMOOTH_STEPS: usize = 220;
const RANGE_STEPS: usize = 160;
const MORPH_POINTS: usize = 260;
const EDIT_GAP: f32 = 0.01;
const START: u32 = 1;
const END: u32 = 2;
const FIRST_CONTROL: u32 = 3;
const SECOND_CONTROL: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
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
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn project(self, point: Point) -> Point {
        Point {
            x: self.x + unit(point.x) * self.width,
            y: (self.y + self.height) - unit(point.y) * self.height,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
pub struct Definition {
    pub points: [Point; 4],
    pub weights: [f32; 2],
    pub linear: u32,
    pub invert: u32,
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

impl Plan {
    pub fn output_range(&self) -> [f32; 2] {
        [self.range.min, self.range.max]
    }

    pub fn points(&self) -> &[Point] {
        &self.points[..self.count as usize]
    }
}

impl Definition {
    #[cfg(any(windows, test, feature = "portable-hid-catalog"))]
    pub fn keyboard_sample(&self, raw: f32) -> f32 {
        RuntimeCurve::new(*self).apply(raw)
    }

    pub fn plot(&self, bounds: Bounds, morph: Option<&Morph>) -> Plan {
        build_plan(self, bounds, morph)
    }

    pub fn handles(&self, bounds: Bounds) -> [Point; 4] {
        handle_positions(self, bounds)
    }

    pub fn hit(&self, bounds: Bounds, cursor: Point, radius: f32) -> u32 {
        hit_handle(self, bounds, cursor, radius)
    }

    pub fn drag(&mut self, bounds: Bounds, cursor: Point, target: u32) -> bool {
        drag_handle(self, bounds, cursor, target)
    }

    pub fn adjust_weight(&mut self, target: u32, delta: i32) -> bool {
        scroll_weight(self, target, delta)
    }
}

#[repr(C)]
pub struct Morph {
    pub from: Definition,
    pub to: Definition,
    pub fraction: f32,
}

fn unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

pub(crate) fn rational_weight(value: f32) -> f32 {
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

pub(crate) struct Curve {
    points: [Point; 4],
    sampling: Sampling,
}

impl Curve {
    pub(crate) fn new(definition: &Definition) -> Self {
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

    pub(crate) fn y_at(&self, x: f32) -> f32 {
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
            Sampling::Smooth(weights) => self.smooth_y_at(x, weights, 24),
        }
    }
    fn smooth_y_at(&self, x: f32, weights: [f32; 2], iterations: usize) -> f32 {
        let mut low = 0.0;
        let mut high = 1.0;
        for _ in 0..iterations {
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

#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
pub(crate) fn keyboard_definition(mut definition: Definition) -> Definition {
    let points = &mut definition.points;
    points[0].x = unit(points[0].x).min(0.99);
    points[3].x = unit(points[3].x).max(points[0].x + 0.01).min(1.0);
    points[1].x = unit(points[1].x).clamp(points[0].x, points[3].x - 0.001);
    points[2].x = unit(points[2].x).clamp(points[1].x, points[3].x);
    for point in points {
        point.y = unit(point.y);
    }
    definition.weights = definition.weights.map(unit);
    definition
}

#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
pub struct RuntimeCurve {
    curve: Curve,
    invert: bool,
}

#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
impl RuntimeCurve {
    pub fn new(definition: Definition) -> Self {
        let definition = keyboard_definition(definition);
        Self { curve: Curve::new(&definition), invert: definition.invert != 0 }
    }

    pub fn apply(&self, raw: f32) -> f32 {
        let raw = unit(raw);
        let x = if self.invert { 1.0 - raw } else { raw };
        let [start, first, second, end] = self.curve.points;
        if x == 0.0 || x < start.x {
            return 0.0;
        }
        if x > end.x {
            return end.y;
        }
        match self.curve.sampling {
            Sampling::Linear(_) => {
                let (left, right) = if x <= first.x {
                    (start, first)
                } else if x <= second.x {
                    (first, second)
                } else {
                    (second, end)
                };
                let width = right.x - left.x;
                if width < 1e-6 {
                    right.y
                } else {
                    left.interpolate(right, ((x - left.x) / width).clamp(0.0, 1.0)).y
                }
            }
            Sampling::Smooth(weights) => {
                if x <= start.x { start.y }
                else if x >= end.x { end.y }
                else { self.curve.smooth_y_at(x, weights, 18) }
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

pub fn marker(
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

fn interpolate_definition(from: &Definition, to: &Definition, fraction: f32) -> Definition {
    let fraction = unit(fraction);
    if fraction == 0.0 {
        return *from;
    }
    if fraction == 1.0 {
        return *to;
    }
    Definition {
        points: std::array::from_fn(|i| from.points[i].interpolate(to.points[i], fraction)),
        weights: std::array::from_fn(|i| from.weights[i] + (to.weights[i] - from.weights[i]) * fraction),
        ..*to
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_curve_graph_interpolate(
    from: &Definition,
    to: &Definition,
    fraction: f32,
    out: &mut Definition,
) {
    *out = interpolate_definition(from, to, fraction);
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

fn handle_positions(definition: &Definition, bounds: Bounds) -> [Point; 4] {
    definition.points.map(|point| bounds.project(point))
}

fn hit_handle(definition: &Definition, bounds: Bounds, cursor: Point, radius: f32) -> u32 {
    let [start, first, second, end] = handle_positions(definition, bounds);
    // Endpoints win when handles overlap, as in the original editor.
    for (target, point) in [
        (START, start),
        (END, end),
        (FIRST_CONTROL, first),
        (SECOND_CONTROL, second),
    ] {
        let dx = point.x - cursor.x;
        let dy = point.y - cursor.y;
        if dx * dx + dy * dy <= radius * radius {
            return target;
        }
    }
    0
}

fn control_gap(start: f32, end: f32) -> f32 {
    EDIT_GAP.min((end - start).max(0.0) / 3.0)
}

fn limit_controls(definition: &mut Definition) {
    let [start, first, second, end] = &mut definition.points;
    let low = unit(start.x);
    let high = unit(end.x).max(low);
    let gap = control_gap(low, high);
    let first_min = low + gap;
    let second_max = high - gap;
    first.x = first.x.clamp(first_min, (second_max - gap).max(first_min));
    second.x = second.x.clamp((first.x + gap).min(second_max), second_max);
}

fn drag_handle(definition: &mut Definition, bounds: Bounds, cursor: Point, target: u32) -> bool {
    if bounds.width <= 1.0 || bounds.height <= 1.0 || !matches!(target, START..=SECOND_CONTROL) {
        return false;
    }
    let x = unit((cursor.x - bounds.x) / bounds.width);
    let y = unit(((bounds.y + bounds.height) - cursor.y) / bounds.height);
    let before = definition.points;
    let [start, first, second, end] = &mut definition.points;
    let gap = control_gap(start.x, end.x);
    match target {
        START => {
            *start = Point {
                x: x.min((end.x - EDIT_GAP).max(0.0)),
                y,
            }
        }
        END => {
            *end = Point {
                x: x.max((start.x + EDIT_GAP).min(1.0)),
                y,
            }
        }
        FIRST_CONTROL => {
            *first = Point {
                x: x.min(second.x - gap),
                y,
            }
        }
        SECOND_CONTROL => {
            *second = Point {
                x: x.max(first.x + gap),
                y,
            }
        }
        _ => return false,
    }
    limit_controls(definition);
    definition.points != before
}

fn scroll_weight(definition: &mut Definition, target: u32, delta: i32) -> bool {
    let weight = match target {
        FIRST_CONTROL => &mut definition.weights[0],
        SECOND_CONTROL => &mut definition.weights[1],
        _ => return false,
    };
    if delta == 0 {
        return false;
    }
    *weight = unit(*weight + (0.05 * delta as f32) / 120.0);
    true
}

// The Windows editor passes valid definitions and writable output buffers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_editor_handles(
    definition: *const Definition,
    bounds: Bounds,
    out: *mut [Point; 4],
) {
    unsafe { out.write(handle_positions(&*definition, bounds)) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_editor_hit(
    definition: *const Definition,
    bounds: Bounds,
    cursor: Point,
    radius: f32,
) -> u32 {
    hit_handle(unsafe { &*definition }, bounds, cursor, radius)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_editor_drag(
    definition: *mut Definition,
    bounds: Bounds,
    cursor: Point,
    target: u32,
) -> u32 {
    drag_handle(unsafe { &mut *definition }, bounds, cursor, target) as u32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_editor_wheel(
    definition: *mut Definition,
    target: u32,
    delta: i32,
) -> u32 {
    scroll_weight(unsafe { &mut *definition }, target, delta) as u32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_curve_editor_limit_controls(definition: *mut Definition) {
    limit_controls(unsafe { &mut *definition });
}

pub struct LiveTint {
    pub radius: f32,
    radius_squared: f32,
    inverse_radius_squared: f32,
    strength: f32,
}

impl LiveTint {
    const MAX_RADIUS: usize = 54;
    pub const MAX_DIAMETER: usize = Self::MAX_RADIUS * 2 + 1;

    pub fn new(input: f32, plot_height: f32) -> Option<Self> {
        if !input.is_finite() || input <= 0.05 || !(plot_height > 0.0 && plot_height.is_finite()) {
            return None;
        }
        let t = ((input - 0.05) / (0.15 - 0.05)).clamp(0.0, 1.0);
        let radius = (plot_height * 0.29).clamp(20.0, Self::MAX_RADIUS as f32);
        let radius_squared = radius * radius;
        Some(Self {
            radius,
            radius_squared,
            inverse_radius_squared: radius_squared.recip(),
            strength: t * t * (3.0 - 2.0 * t),
        })
    }

    pub fn radial_mix(&self, distance_squared: f32) -> f32 {
        if distance_squared >= self.radius_squared {
            return 0.0;
        }
        // Start fading at the center. The cubic tail approaches zero with a flat slope.
        let falloff = 1.0 - distance_squared * self.inverse_radius_squared;
        self.strength * falloff * falloff * falloff
    }

    pub fn blend_pixel(mut base: [u8; 4], alternate: [u8; 4], mix: f32) -> [u8; 4] {
        if mix == 1.0 {
            base[..3].copy_from_slice(&alternate[..3]);
        } else if mix != 0.0 && base[..3] != alternate[..3] {
            for i in 0..3 {
                let from = f32::from(base[i]);
                base[i] = (from + (f32::from(alternate[i]) - from) * mix).round() as u8;
            }
        }
        base
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_tint_ramps_between_five_and_fifteen_percent_and_blends_both_palettes() {
        let amber = [4, 150, 210, 255];
        let blue = [200, 145, 75, 255];
        assert!(LiveTint::new(0.049, 160.0).is_none());
        assert!(LiveTint::new(0.05, 160.0).is_none());
        let partial = LiveTint::new(0.10, 160.0).unwrap();
        let full = LiveTint::new(0.15, 160.0).unwrap();
        let beyond = LiveTint::new(0.9, 160.0).unwrap();
        assert_eq!(full.radius, (160.0_f32 * 0.145) * 2.0);
        assert_eq!(full.radial_mix(0.0), 1.0);
        let near_center = full.radial_mix(8.0_f32.powi(2) + 10.0_f32.powi(2));
        assert!(near_center > 0.7 && near_center < 0.9);
        assert_eq!(beyond.radial_mix(0.0), 1.0);
        let middle_mix = full.radial_mix((full.radius * 0.5).powi(2));
        assert!(middle_mix > 0.40 && middle_mix < 0.45);
        let edge_mix = full.radial_mix((full.radius * 0.7).powi(2));
        assert!(edge_mix > 0.10 && edge_mix < 0.15);
        let outer_mix = full.radial_mix((full.radius * 0.9).powi(2));
        assert!(outer_mix > 0.0 && outer_mix < 0.01);
        assert_eq!(full.radial_mix(full.radius.powi(2)), 0.0);
        assert_eq!(full.radial_mix(34.0_f32.powi(2) * 2.0), 0.0);

        assert_eq!(LiveTint::blend_pixel(amber, blue, full.radial_mix(0.0)), blue);
        assert_eq!(LiveTint::blend_pixel(blue, amber, full.radial_mix(0.0)), amber);
        let partial_center = LiveTint::blend_pixel(amber, blue, partial.radial_mix(0.0));
        assert!(partial_center[0] < blue[0] && partial_center[0] > amber[0]);
        assert_eq!(LiveTint::blend_pixel(amber, blue, 0.0), amber);
        let backdrop = [25, 25, 25, 0];
        assert_eq!(LiveTint::blend_pixel(backdrop, backdrop, edge_mix), backdrop);
    }

    #[test]
    fn editor_uses_painted_handle_centres_and_endpoint_priority() {
        let mut curve = definition(0);
        let handles = handle_positions(&curve, VIEW);
        for (index, target) in [START, FIRST_CONTROL, SECOND_CONTROL, END]
            .into_iter()
            .enumerate()
        {
            assert_eq!(hit_handle(&curve, VIEW, handles[index], 10.0), target);
        }
        let start = handles[0];
        let offset = |dx| Point {
            x: start.x + dx,
            y: start.y,
        };
        assert_eq!(hit_handle(&curve, VIEW, offset(10.0), 10.0), START);
        assert_eq!(hit_handle(&curve, VIEW, offset(10.5), 10.0), 0);
        curve.points[1] = curve.points[0];
        curve.points[2] = curve.points[3];
        assert_eq!(hit_handle(&curve, VIEW, handles[0], 10.0), START);
        assert_eq!(hit_handle(&curve, VIEW, handles[3], 10.0), END);
    }

    #[test]
    fn editor_keeps_controls_ordered_in_narrow_spans() {
        let mut curve = definition(1);
        let bottom_right = VIEW.project(Point { x: 1.0, y: 0.0 });
        let top_left = VIEW.project(Point { x: 0.0, y: 1.0 });
        assert!(drag_handle(&mut curve, VIEW, bottom_right, START));
        assert_eq!(curve.points[0].x, 0.99);
        assert_eq!(curve.points[0].y, 0.0);
        assert!(!drag_handle(&mut curve, VIEW, bottom_right, START));
        for target in [FIRST_CONTROL, SECOND_CONTROL, END] {
            drag_handle(&mut curve, VIEW, top_left, target);
            assert!(curve.points.windows(2).all(|p| p[0].x <= p[1].x));
        }
        let collapsed = Bounds { width: 1.0, ..VIEW };
        assert!(!drag_handle(&mut curve, collapsed, top_left, START));
        assert!(!drag_handle(&mut curve, VIEW, top_left, 0));
        assert_eq!(curve.linear, 1);
    }

    #[test]
    fn editor_wheel_uses_signed_fractional_detents_and_clamps() {
        let mut curve = definition(0);
        assert!(scroll_weight(&mut curve, FIRST_CONTROL, 60));
        assert!(scroll_weight(&mut curve, SECOND_CONTROL, -120));
        assert_eq!(curve.weights, [0.025, 0.95]);
        assert!(!scroll_weight(&mut curve, START, 120));
        assert!(!scroll_weight(&mut curve, SECOND_CONTROL, 0));
        assert!(scroll_weight(&mut curve, FIRST_CONTROL, -120));
        assert!(scroll_weight(&mut curve, SECOND_CONTROL, 240));
        assert_eq!(curve.weights, [0.0, 1.0]);
    }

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
    fn reset_preview_interpolates_handle_positions_and_weights() {
        let mut from = definition(0);
        let mut to = from;
        from.points[1].y = 0.0;
        to.points[1].y = 0.5;
        from.weights[0] = 0.5;
        to.weights[0] = 1.0;
        let halfway = interpolate_definition(&from, &to, halljoy_curve_graph_ease(125, 250));
        assert_eq!(halfway.points[1].y, 0.25);
        assert_eq!(halfway.weights[0], 0.75);
        assert_eq!(interpolate_definition(&from, &to, 0.0).points[1].y, from.points[1].y);
        assert_eq!(interpolate_definition(&from, &to, 1.0).points[1].y, to.points[1].y);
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
