//! Mouse motion mapped to a stick by speed or accumulated displacement.

use std::collections::VecDeque;

const WINDOW_US: u64 = 25_000;
const LIMIT: usize = 512;
const COUNTS_PER_SECOND_AT_FULL_STICK: f64 = 32767.0 / 2.048;

use crate::curve_graph::{Curve, Definition, Point};

const SCALE: i32 = 1000;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MouseCurve {
    start_x: i32,
    start_y: i32,
    first_x: i32,
    first_y: i32,
    second_x: i32,
    second_y: i32,
    end_x: i32,
    end_y: i32,
    first_weight: i32,
    second_weight: i32,
    linear: i32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mouse_restore_curve_v1(curve: &mut MouseCurve, mode: i32) {
    curve.linear = i32::from(mode != 0);
    if mode < 0 {
        // Legacy profiles stored the inner points relative to the start.
        let absolute = |start: i32, relative: i32| {
            let start = start.clamp(0, SCALE);
            start + (relative.clamp(0, SCALE) * (SCALE - start) + SCALE / 2) / SCALE
        };
        curve.first_x = absolute(curve.start_x, curve.first_x);
        curve.first_y = absolute(curve.start_y, curve.first_y);
        curve.second_x = absolute(curve.start_x, curve.second_x);
        curve.second_y = absolute(curve.start_y, curve.second_y);
    }
}

impl Default for MouseCurve {
    fn default() -> Self {
        Self {
            start_x: 0,
            start_y: 0,
            first_x: 333,
            first_y: 333,
            second_x: 667,
            second_y: 667,
            end_x: SCALE,
            end_y: SCALE,
            first_weight: SCALE,
            second_weight: SCALE,
            linear: 1,
        }
    }
}

impl MouseCurve {
    pub fn definition(self) -> Definition {
        let start = unit(self.start_x).min(0.999);
        let end = unit(self.end_x).max(start + 0.001).min(1.0);
        let first = unit(self.first_x).clamp(start, end);
        Definition {
            points: [
                Point {
                    x: start,
                    y: unit(self.start_y),
                },
                Point {
                    x: first,
                    y: unit(self.first_y),
                },
                Point {
                    x: unit(self.second_x).clamp(first, end),
                    y: unit(self.second_y),
                },
                Point {
                    x: end,
                    y: unit(self.end_y),
                },
            ],
            weights: [unit(self.first_weight), unit(self.second_weight)],
            linear: u32::from(self.linear != 0),
            invert: 0,
        }
    }

    pub fn from_definition(definition: &Definition) -> Self {
        let [start, first, second, end] = definition.points;
        let milli = |value: f32| (value.clamp(0.0, 1.0) * SCALE as f32).round() as i32;
        Self {
            start_x: milli(start.x),
            start_y: milli(start.y),
            first_x: milli(first.x),
            first_y: milli(first.y),
            second_x: milli(second.x),
            second_y: milli(second.y),
            end_x: milli(end.x),
            end_y: milli(end.y),
            first_weight: milli(definition.weights[0]),
            second_weight: milli(definition.weights[1]),
            linear: definition.linear as i32,
        }
    }

    #[cfg(test)]
    fn from_milli(start_x: i32, start_y: i32) -> Self {
        let offset = |start, factor| start + ((SCALE - start) * factor + SCALE / 2) / SCALE;
        Self {
            start_x: start_x.min(SCALE - 1),
            start_y,
            first_x: offset(start_x, 333),
            first_y: offset(start_y, 333),
            second_x: offset(start_x, 667),
            second_y: offset(start_y, 667),
            ..Self::default()
        }
    }
}

fn unit(value: i32) -> f32 {
    value.clamp(0, SCALE) as f32 / SCALE as f32
}

struct ResponseCurve {
    settings: MouseCurve,
    curve: Curve,
    start: f64,
    end: f64,
    end_y: f64,
    identity: bool,
}

impl ResponseCurve {
    fn new(settings: MouseCurve) -> Self {
        let definition = settings.definition();
        let [start, _, _, end] = definition.points;
        Self {
            settings,
            start: f64::from(start.x),
            end: f64::from(end.x),
            end_y: f64::from(end.y),
            identity: definition.points.iter().all(|p| p.x == p.y)
                && start.x == 0.0
                && end.x == 1.0,
            curve: Curve::new(&definition),
        }
    }

    fn apply(&self, axes: [f64; 2]) -> [f64; 2] {
        let input = major(axes);
        if input <= self.start {
            return [0.0; 2];
        }
        // Keep the unbounded fast-motion target available to the temporal
        // filters when the curve reaches the original full scale.
        if self.identity || (input >= 1.0 && self.end == 1.0 && self.end_y == 1.0) {
            return axes;
        }
        let output = f64::from(self.curve.y_at(input.min(1.0) as f32));
        axes.map(|value| (value / input) * output)
    }
}

fn major(axes: [f64; 2]) -> f64 {
    axes[0].abs().max(axes[1].abs())
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_mouse_curve_definition_v1(curve: &MouseCurve, out: &mut Definition) {
    *out = curve.definition();
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_mouse_curve_store_v1(curve: &mut MouseCurve, definition: &Definition) {
    *curve = MouseCurve::from_definition(definition);
}

#[derive(Clone, Copy, PartialEq)]
pub struct MouseSpeedSettings {
    pub sensitivity: f32,
    pub smoothing_ms: u32,
    pub return_ms: u32,
    pub hold_position: bool,
    pub curve: MouseCurve,
}

impl Default for MouseSpeedSettings {
    fn default() -> Self {
        Self {
            sensitivity: 1.0,
            smoothing_ms: 0,
            return_ms: 0,
            hold_position: false,
            curve: MouseCurve::default(),
        }
    }
}

#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
#[derive(Clone, Copy, PartialEq)]
pub struct MouseStickSettings {
    pub enabled: bool,
    pub right_stick: bool,
    pub speed: MouseSpeedSettings,
}

#[cfg(any(windows, test, feature = "portable-hid-catalog"))]
impl MouseStickSettings {
    pub fn enabled_in(document: &crate::gamepad_profile::ProfileDocument) -> bool {
        document
            .get("Main", "MouseToStickEnabled")
            .and_then(|value| value.parse::<i32>().ok())
            .is_some_and(|value| value != 0)
    }

    const CURVE_FIELDS: [(&'static str, i32); 11] = [
        ("MouseCurveStartX", 0),
        ("MouseCurveStartY", 0),
        ("MouseCurveFirstX", 333),
        ("MouseCurveFirstY", 333),
        ("MouseCurveSecondX", 667),
        ("MouseCurveSecondY", 667),
        ("MouseCurveEndX", 1000),
        ("MouseCurveEndY", 1000),
        ("MouseCurveFirstWeight", 1000),
        ("MouseCurveSecondWeight", 1000),
        ("MouseCurveLinear", -1),
    ];

    pub fn read(document: &crate::gamepad_profile::ProfileDocument) -> Self {
        Self::from_fields(|key| document.get("Main", key))
    }

    pub(crate) fn from_fields<'a>(get: impl Fn(&str) -> Option<&'a str>) -> Self {
        let field = |key, fallback| {
            get(key)
                .and_then(|value| value.parse::<i32>().ok())
                .unwrap_or(fallback)
        };
        let [
            start_x,
            start_y,
            first_x,
            first_y,
            second_x,
            second_y,
            end_x,
            end_y,
            first_weight,
            second_weight,
            mode,
        ] = Self::CURVE_FIELDS.map(|(key, default)| field(key, default));
        let mut curve = MouseCurve {
            start_x,
            start_y,
            first_x,
            first_y,
            second_x,
            second_y,
            end_x,
            end_y,
            first_weight,
            second_weight,
            linear: i32::from(mode != 0),
        };
        halljoy_mouse_restore_curve_v1(&mut curve, mode);
        Self {
            enabled: field("MouseToStickEnabled", 0) != 0,
            right_stick: field("MouseToStickTarget", 1) > 0,
            speed: MouseSpeedSettings {
                sensitivity: field("MouseToStickSensitivity", SCALE).clamp(100, 8000) as f32
                    / SCALE as f32,
                smoothing_ms: field("MouseSpeedSmoothingMs", 0).clamp(0, 100) as u32,
                return_ms: field("MouseSpeedReturnMs", 0).clamp(0, 2000) as u32,
                hold_position: field("MouseStickHold", 0) != 0,
                curve: MouseCurve::from_definition(&curve.definition()),
            },
        }
    }

    pub fn write(self, document: &mut crate::gamepad_profile::ProfileDocument) {
        let speed = self.speed;
        document.set("Main", "MouseToStickEnabled", u8::from(self.enabled));
        document.set("Main", "MouseToStickTarget", u8::from(self.right_stick));
        document.set(
            "Main",
            "MouseToStickSensitivity",
            (speed.sensitivity * SCALE as f32).round() as i32,
        );
        document.set("Main", "MouseSpeedSmoothingMs", speed.smoothing_ms);
        document.set("Main", "MouseSpeedReturnMs", speed.return_ms);
        document.set("Main", "MouseStickHold", u8::from(speed.hold_position));
        let c = speed.curve;
        for ((key, _), value) in Self::CURVE_FIELDS.into_iter().zip([
            c.start_x,
            c.start_y,
            c.first_x,
            c.first_y,
            c.second_x,
            c.second_y,
            c.end_x,
            c.end_y,
            c.first_weight,
            c.second_weight,
            c.linear,
        ]) {
            document.set("Main", key, value);
        }
    }

    pub fn route(self) -> (bool, bool) {
        (self.right_stick, self.speed.hold_position)
    }
}

#[derive(Clone, Copy)]
struct Motion {
    start: u64,
    end: u64,
    counts: [f64; 2],
}

pub struct MouseSpeed {
    recent: VecDeque<Motion>,
    last_tick: Option<u64>,
    hold_position: bool,
    relative_gain: f64,
    totals: [f64; 2],
    speed: [f64; 2],
    output: [f64; 2],
    response_curve: ResponseCurve,
    motion: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Stick {
    pub x: f32,
    pub y: f32,
}

impl Default for MouseSpeed {
    fn default() -> Self {
        Self {
            recent: VecDeque::with_capacity(LIMIT),
            last_tick: None,
            hold_position: false,
            relative_gain: 1.0,
            totals: [0.0; 2],
            speed: [0.0; 2],
            output: [0.0; 2],
            response_curve: ResponseCurve::new(MouseCurve::default()),
            motion: [0.0; 3],
        }
    }
}

impl MouseSpeed {
    pub fn motion(&self) -> [f32; 3] {
        self.motion
    }

    pub fn is_settling(&self) -> bool {
        !self.recent.is_empty() || (!self.hold_position && self.output != [0.0; 2])
    }

    pub fn clear(&mut self) {
        self.recent.clear();
        self.last_tick = None;
        self.relative_gain = 1.0;
        self.totals = [0.0; 2];
        self.speed = [0.0; 2];
        self.output = [0.0; 2];
        self.motion = [0.0; 3];
    }

    fn remove_first(&mut self) {
        if let Some(sample) = self.recent.pop_front() {
            for (total, counts) in self.totals.iter_mut().zip(sample.counts) {
                *total -= counts;
            }
        }
        if self.recent.is_empty() {
            self.totals = [0.0; 2];
        }
    }

    pub fn sample(
        &mut self,
        now_us: u64,
        [dx, dy]: [i32; 2],
        settings: MouseSpeedSettings,
    ) -> Stick {
        let MouseSpeedSettings {
            sensitivity,
            smoothing_ms,
            return_ms,
            hold_position,
            curve,
        } = settings;
        if self.hold_position != hold_position || self.last_tick.is_some_and(|last| now_us < last) {
            self.clear();
            self.hold_position = hold_position;
        }
        let prior = self.last_tick.replace(now_us);
        let start = prior.unwrap_or(now_us);
        let filter_elapsed = prior.map_or(1000, |time| now_us - time);
        while self
            .recent
            .front()
            .is_some_and(|entry| now_us - entry.end >= WINDOW_US)
        {
            self.remove_first();
        }

        let delta = [f64::from(dx), -f64::from(dy)];
        let moving = dx != 0 || dy != 0;
        let relative_interval = if hold_position && moving {
            self.recent.back().map(|sample| now_us - sample.end)
        } else {
            None
        };
        if moving {
            if self.recent.len() == LIMIT {
                self.remove_first();
            }
            // Spread the counts over the interval in which the engine received them.
            // If that interval spans a stall, only one window's share can contribute.
            let elapsed = now_us - start;
            let share = if elapsed > WINDOW_US {
                WINDOW_US as f64 / elapsed as f64
            } else {
                1.0
            };
            // Displacement mode measures speed without cancelling opposite directions.
            let counts = if hold_position {
                [major(delta) * share, 0.0]
            } else {
                delta.map(|axis| axis * share)
            };
            self.recent.push_back(Motion {
                start: now_us - elapsed.min(WINDOW_US),
                end: now_us,
                counts,
            });
            for (total, value) in self.totals.iter_mut().zip(counts) {
                *total += value;
            }
        }

        let mut counts = self.totals;
        if let Some(first) = self.recent.front() {
            let outside = now_us.saturating_sub(WINDOW_US).saturating_sub(first.start);
            if outside > 0 {
                let fraction = outside as f64 / (first.end - first.start) as f64;
                for (value, oldest) in counts.iter_mut().zip(first.counts) {
                    *value -= oldest * fraction;
                }
            }
        }
        let sensitivity = if sensitivity.is_finite() {
            f64::from(sensitivity.clamp(0.1, 8.0))
        } else {
            1.0
        };
        let gain = sensitivity * 1_000_000.0 / WINDOW_US as f64 / COUNTS_PER_SECOND_AT_FULL_STICK;
        let smoothing = response(filter_elapsed, smoothing_ms.min(100));
        // Shape the measured motion before either timing filter, so release
        // can decay all the way to zero even with a nonzero minimum.
        if self.response_curve.settings != curve {
            self.response_curve = ResponseCurve::new(curve);
        }
        let input = counts.map(|count| count * gain);
        let requested = self.response_curve.apply(input);
        self.motion = [
            (major(counts) * 1_000_000.0 / WINDOW_US as f64) as f32,
            major(input).min(1.0) as f32,
            major(requested).min(1.0) as f32,
        ];
        if hold_position {
            if moving && input[0] > 0.0 {
                let curve_gain = requested[0] / input[0];
                // Smooth the response gain while moving. No filtered motion is
                // carried into later ticks, so the stick stops with the mouse.
                self.relative_gain = match relative_interval {
                    Some(elapsed) if curve_gain > 0.0 =>
                        self.relative_gain + (curve_gain - self.relative_gain) *
                            response(elapsed, smoothing_ms.min(100)),
                    _ => curve_gain,
                };
                for (value, step) in self.output.iter_mut().zip(delta) {
                    *value = (*value + step * gain * self.relative_gain).clamp(-1.0, 1.0);
                }
            }
            return Stick { x: self.output[0] as f32, y: self.output[1] as f32 };
        }
        for (speed, target) in self.speed.iter_mut().zip(requested) {
            *speed += (target - *speed) * smoothing;
        }
        if requested == [0.0; 2] && self.speed[0].abs().max(self.speed[1].abs()) < 1e-6 {
            self.speed = [0.0; 2];
        }
        let target = fit_stick(self.speed);
        self.output = if return_ms == 0 {
            target
        } else {
            return_to_center(
                self.output,
                target,
                response(filter_elapsed, return_ms.min(2000)),
            )
        };
        if target == [0.0; 2] && self.output[0].abs().max(self.output[1].abs()) < 1e-6 {
            self.output = [0.0; 2];
        }
        Stick {
            x: self.output[0] as f32,
            y: self.output[1] as f32,
        }
    }
}

fn fit_stick(axes: [f64; 2]) -> [f64; 2] {
    // Limit both axes by the same factor to keep direction at full deflection.
    let scale = axes[0].abs().max(axes[1].abs()).max(1.0);
    axes.map(|value| value / scale)
}

fn return_to_center(previous: [f64; 2], target: [f64; 2], fraction: f64) -> [f64; 2] {
    let desired = target[0].hypot(target[1]);
    let current = previous[0].hypot(previous[1]);
    if desired >= current {
        return target;
    }
    if desired == 0.0 {
        return previous.map(|axis| axis * (1.0 - fraction));
    }
    // Ease only the length. Movement takes the current direction immediately.
    let length = desired + (current - desired) * (1.0 - fraction);
    fit_stick(target.map(|axis| (axis / desired) * length))
}

fn response(elapsed_us: u64, time_ms: u32) -> f64 {
    if time_ms == 0 {
        1.0
    } else {
        -(-(elapsed_us as f64) / (1000.0 * f64::from(time_ms))).exp_m1()
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_mouse_speed_new_v1() -> *mut MouseSpeed {
    Box::into_raw(Box::new(MouseSpeed::default()))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_mouse_speed_destroy_v1(state: *mut MouseSpeed) {
    if !state.is_null() {
        // SAFETY: the owner disposes of a live pointer from the constructor once.
        drop(unsafe { Box::from_raw(state) });
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_mouse_speed_reset_v1(state: *mut MouseSpeed) {
    // SAFETY: the caller holds exclusive access to a live state, or passes null.
    if let Some(state) = unsafe { state.as_mut() } {
        state.clear();
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_mouse_speed_sample_v6(
    state: *mut MouseSpeed,
    now_us: u64,
    dx: i32,
    dy: i32,
    sensitivity: f32,
    smoothing_ms: u32,
    return_ms: u32,
    hold_position: bool,
    curve: &MouseCurve,
    motion: &mut [f32; 3],
) -> Stick {
    // SAFETY: the caller holds exclusive access to a live state, or passes null.
    if let Some(state) = unsafe { state.as_mut() } {
        let stick = state.sample(
            now_us,
            [dx, dy],
            MouseSpeedSettings {
                sensitivity,
                smoothing_ms,
                return_ms,
                hold_position,
                curve: *curve,
            },
        );
        *motion = state.motion;
        stick
    } else {
        *motion = [0.0; 3];
        Stick::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_uses_windows_mouse_fields_and_keeps_legacy_curve_shape() {
        use crate::gamepad_profile::ProfileDocument;

        let mut document = ProfileDocument::default();
        assert!(!MouseStickSettings::read(&document).enabled);
        for (key, value) in [
            ("MouseToStickEnabled", 1),
            ("MouseToStickTarget", 0),
            ("MouseToStickSensitivity", 1750),
            ("MouseSpeedSmoothingMs", 80),
            ("MouseSpeedReturnMs", 350),
            ("MouseStickHold", 1),
            ("MouseCurveStartX", 100),
            ("MouseCurveStartY", 200),
            ("MouseCurveFirstX", 500),
            ("MouseCurveFirstY", 500),
        ] {
            document.set("Main", key, value);
        }
        let settings = MouseStickSettings::read(&document);
        assert!(settings.enabled);
        assert!(!settings.right_stick);
        assert!(settings.speed.hold_position);
        assert_eq!(settings.speed.sensitivity, 1.75);
        assert_eq!(settings.speed.smoothing_ms, 80);
        assert_eq!(settings.speed.return_ms, 350);
        assert_eq!(settings.speed.curve.first_x, 550);
        assert_eq!(settings.speed.curve.first_y, 600);
        settings.write(&mut document);
        let round_trip = ProfileDocument::profile(&document.bundle().unwrap(), None).unwrap();
        assert_eq!(round_trip.get("Main", "MouseCurveLinear"), Some("1"));
        assert!(settings == MouseStickSettings::read(&round_trip));
    }

    fn near(value: f32, expected: f32, tolerance: f32) {
        assert!(
            (value - expected).abs() <= tolerance,
            "{value} != {expected}"
        );
    }

    #[test]
    fn stable_motion_at_various_mouse_and_engine_polling_rates() {
        for (engine, mouse) in [(100, 1000), (1000, 8000), (4000, 1000), (16_667, 1000)] {
            let mut state = MouseSpeed::default();
            let step = |at: u64| ((at / mouse) * mouse * 8000 / 1_000_000) as i32;
            state.sample(100_000, [0, 0], MouseSpeedSettings::default());
            let mut now = 100_000 + engine;
            let mut measurements = 0;
            let mut total = 0.0;
            while now < 600_000 {
                let delta = step(now) - step(now - engine);
                let out = state.sample(now, [delta, delta], MouseSpeedSettings::default());
                if now >= 200_000 {
                    assert!(out.x > 0.40, "{engine} us, {mouse} us: {out:?}");
                    near(out.y, -out.x, 0.0001);
                    total += out.x;
                    measurements += 1;
                }
                now += engine;
            }
            near(total / measurements as f32, 0.5, 0.01);
        }
    }

    #[test]
    fn starts_on_first_burst_reverses_and_recenters() {
        let mut state = MouseSpeed::default();
        assert_eq!(
            state.sample(100_000, [800, -800], MouseSpeedSettings::default()),
            Stick { x: 1.0, y: 1.0 }
        );
        assert_eq!(
            state.sample(101_000, [-1600, 1600], MouseSpeedSettings::default()),
            Stick { x: -1.0, y: -1.0 }
        );
        assert_eq!(
            state.sample(126_000, [0, 0], MouseSpeedSettings::default()),
            Stick::default()
        );
        state.sample(127_000, [800, 0], MouseSpeedSettings::default());
        state.clear();
        assert_eq!(
            state.sample(128_000, [0, 0], MouseSpeedSettings::default()),
            Stick::default()
        );
    }

    #[test]
    fn partial_intervals_and_stalls_preserve_the_rate() {
        let mut state = MouseSpeed::default();
        state.sample(100_000, [0, 0], MouseSpeedSettings::default());
        let stalled = state.sample(200_000, [800, 0], MouseSpeedSettings::default());
        near(stalled.x, 0.5, 0.001);
        let halfway = state.sample(212_500, [0, 0], MouseSpeedSettings::default());
        near(halfway.x, 0.25, 0.001);
        assert_eq!(
            state.sample(225_000, [0, 0], MouseSpeedSettings::default()),
            Stick::default()
        );
    }

    #[test]
    fn relative_motion_accumulates_and_stops_without_a_tail() {
        let hold = MouseSpeedSettings { hold_position: true, return_ms: 100, ..Default::default() };
        let mut state = MouseSpeed::default();
        let initial = state.sample(100_000, [160, 80], hold);
        near(initial.x, 0.4, 0.001);
        near(initial.y, -0.2, 0.001);
        let slower = state.sample(120_000, [20, 0], hold);
        assert!(slower.x > initial.x);
        assert_eq!(slower.y, initial.y);
        assert_eq!(state.sample(121_000, [0, 0], hold), slower);
        assert_eq!(state.sample(600_000, [0, 0], hold), slower);
        assert_eq!(state.motion, [0.0; 3]);
        let reversed = state.sample(601_000, [-40, 0], hold);
        near(reversed.x, 0.35, 0.001);
        assert_eq!(reversed.y, initial.y);
        assert_eq!(state.sample(1_201_000, [0, 0], MouseSpeedSettings::default()), Stick::default());
        state.sample(1_202_000, [300, 0], hold);
        state.clear();
        assert_eq!(state.sample(1_300_000, [0, 0], hold), Stick::default());
    }

    #[test]
    fn relative_motion_clamps_each_axis_and_retreats_immediately_from_an_edge() {
        let hold = MouseSpeedSettings { hold_position: true, ..Default::default() };
        let mut state = MouseSpeed::default();
        let edge = state.sample(100_000, [1600, -100], hold);
        assert_eq!(edge.x, 1.0);
        near(edge.y, 0.25, 0.001);
        let back = state.sample(101_000, [-20, 0], hold);
        near(back.x, 0.95, 0.001);
        assert_eq!(back.y, edge.y);
    }

    #[test]
    fn relative_motion_applies_curves_and_sensitivity_without_coasting() {
        let hold = MouseSpeedSettings {
            hold_position: true,
            smoothing_ms: 50,
            sensitivity: 2.0,
            curve: MouseCurve::from_milli(200, 150),
            ..Default::default()
        };
        let mut state = MouseSpeed::default();
        assert_eq!(state.sample(100_000, [4, 0], hold), Stick::default());
        let shaped = state.sample(130_000, [66, -22], hold);
        assert!(shaped.x > 0.0 && shaped.y > 0.0);
        near(shaped.x, shaped.y * 3.0, 0.0001);
        let next = state.sample(134_000, [10, 0], hold);
        assert!(next.x > shaped.x);
        assert_eq!(next.y, shaped.y);
        assert_eq!(state.sample(135_000, [0, 0], hold), next);
        assert_eq!(state.sample(175_000, [0, 0], hold), next);

        let plain = MouseSpeedSettings { hold_position: true, ..Default::default() };
        let mut batched = MouseSpeed::default();
        let once = batched.sample(100_000, [100, 0], plain);
        let mut split = MouseSpeed::default();
        for tick in 0..9 {
            split.sample(100_000 + tick * 8_000, [10, 0], plain);
        }
        let accumulated = split.sample(172_000, [10, 0], plain);
        near(once.x, accumulated.x, 0.00001);
    }

    #[test]
    fn circular_motion_keeps_direction_with_return_enabled() {
        for direction in [-1.0_f64, 1.0] {
            let mut plain = MouseSpeed::default();
            let mut returning = MouseSpeed::default();
            for frame in 0..720 {
                let angle = direction * f64::from(frame) * std::f64::consts::TAU / 240.0;
                let speed = if frame % 240 < 120 { 31.0 } else { 6.0 };
                let dx = (angle.cos() * speed).round() as i32;
                let dy = (angle.sin() * speed).round() as i32;
                let time = 100_000 + frame as u64 * 1000;
                let requested = plain.sample(time, [dx, dy], MouseSpeedSettings::default());
                let actual = returning.sample(
                    time,
                    [dx, dy],
                    MouseSpeedSettings {
                        return_ms: 250,
                        ..Default::default()
                    },
                );
                let dot = requested.x * actual.x + requested.y * actual.y;
                let cross = requested.x * actual.y - requested.y * actual.x;
                assert!(
                    dot > 0.0 && cross.abs() <= 0.00001 * dot,
                    "frame {frame}: requested={requested:?}, actual={actual:?}"
                );
                assert!(actual.x.abs() <= 1.0 && actual.y.abs() <= 1.0);
            }
        }
    }

    #[test]
    fn smoothing_and_direction_preserving_return() {
        let mut state = MouseSpeed::default();
        state.sample(100_000, [0, 0], MouseSpeedSettings::default());
        let initial = state.sample(
            110_000,
            [400, -200],
            MouseSpeedSettings {
                smoothing_ms: 50,
                ..Default::default()
            },
        );
        near(initial.x, 1.0 - (-0.2f32).exp(), 0.0001);
        near(initial.y, initial.x / 2.0, 0.0001);
        state.clear();
        state.sample(
            100_000,
            [0, 0],
            MouseSpeedSettings {
                return_ms: 100,
                ..Default::default()
            },
        );
        assert_eq!(
            state.sample(
                110_000,
                [800, -800],
                MouseSpeedSettings {
                    return_ms: 100,
                    ..Default::default()
                }
            ),
            Stick { x: 1.0, y: 1.0 }
        );
        let falls = state.sample(
            135_000,
            [-800, 0],
            MouseSpeedSettings {
                return_ms: 100,
                ..Default::default()
            },
        );
        near(falls.x, -1.0, 0.0001);
        near(falls.y, 0.0, 0.0001);
        let tail = state.sample(
            235_000,
            [0, 0],
            MouseSpeedSettings {
                return_ms: 100,
                ..Default::default()
            },
        );
        near(tail.x, -(-1.0f32).exp(), 0.0001);
        near(tail.y, 0.0, 0.0001);
        state.clear();
        assert_eq!(
            state.sample(
                236_000,
                [0, 0],
                MouseSpeedSettings {
                    smoothing_ms: 50,
                    return_ms: 100,
                    ..Default::default()
                }
            ),
            Stick::default()
        );
    }

    #[test]
    fn saturation_and_shrinking_deflection_keep_the_requested_direction() {
        let mut state = MouseSpeed::default();
        let capped = state.sample(100_000, [800, -200], MouseSpeedSettings::default());
        near(capped.x, 1.0, 0.0001);
        near(capped.y, 0.25, 0.0001);

        let fraction = 1.0 - (-0.1_f64).exp();
        let shrinking = return_to_center([0.8, 0.0], [0.0, -0.2], fraction);
        near(shrinking[0] as f32, 0.0, 0.0001);
        near(
            shrinking[1] as f32,
            -(0.2 + 0.6 * (1.0 - fraction)) as f32,
            0.0001,
        );
    }

    #[test]
    fn uses_same_smooth_and_linear_response_as_the_keyboard_graph() {
        let start = MouseCurve {
            start_x: 150,
            start_y: 100,
            end_x: 850,
            end_y: 900,
            first_x: 300,
            first_y: 130,
            second_x: 550,
            second_y: 800,
            first_weight: 500,
            second_weight: 500,
            ..Default::default()
        };
        let mut mouse = MouseSpeed::default();
        for linear in [0, 1] {
            let settings = MouseCurve { linear, ..start };
            let definition = settings.definition();
            let from_keyboard_graph = Curve::new(&definition);
            assert_eq!(MouseCurve::from_definition(&definition), settings);
            let curve = ResponseCurve::new(settings);
            for input in [0.01_f64, 0.2, 0.3, 0.6, 0.85, 0.9, 1.5] {
                let expected = if input < 0.15 {
                    0.0
                } else {
                    from_keyboard_graph.y_at(input as f32)
                };
                let axes = curve.apply([input, -input * 0.5]);
                near(axes[0] as f32, expected, 1e-6);
                near(axes[1] as f32, -expected * 0.5, 1e-6);
            }
            mouse.clear();
            let stick = mouse.sample(
                100_000,
                [160, -80],
                MouseSpeedSettings {
                    curve: settings,
                    ..Default::default()
                },
            );
            near(mouse.motion[0], 6400.0, 0.01);
            near(mouse.motion[1], 0.4, 0.0001);
            near(stick.x, mouse.motion[2], 0.0001);
            near(stick.y, stick.x / 2.0, 0.0001);
        }
        let smooth = ResponseCurve::new(MouseCurve { linear: 0, ..start });
        let linear = ResponseCurve::new(start);
        assert!((smooth.apply([0.3, 0.0])[0] - linear.apply([0.3, 0.0])[0]).abs() > 0.04);
    }

    #[test]
    fn response_curve_preserves_angle_for_deadzone_and_compensation() {
        let deadzone = ResponseCurve::new(MouseCurve::from_milli(200, 0));
        assert_eq!(deadzone.apply([0.19, -0.15]), [0.0, 0.0]);
        let out = deadzone.apply([0.6, -0.3]);
        near(out[0] as f32, 0.5, 0.001);
        near(out[1] as f32, -0.25, 0.0001);

        let compensation = ResponseCurve::new(MouseCurve::from_milli(0, 250));
        assert_eq!(compensation.apply([0.0, 0.0]), [0.0, 0.0]);
        let out = compensation.apply([-0.01, 0.02]);
        near(out[0] as f32, -0.1325, 0.0001);
        near(out[1] as f32, 0.265, 0.0001);
        let extreme = ResponseCurve::new(MouseCurve {
            start_x: 999,
            start_y: 1000,
            ..Default::default()
        });
        assert_eq!(extreme.apply([0.9989, 0.5]), [0.0, 0.0]);
        assert_eq!(extreme.apply([1.0, 0.7]), [1.0, 0.7]);
    }

    #[test]
    fn curve_edits_apply_without_reset_and_compensation_reaches_neutral() {
        let mut state = MouseSpeed::default();
        let base = MouseSpeedSettings::default();
        let out = state.sample(100_000, [4, -2], base);
        near(out.x, 0.01, 0.0001);
        let compensated = MouseSpeedSettings {
            curve: MouseCurve::from_milli(0, 200),
            ..base
        };
        let out = state.sample(101_000, [0, 0], compensated);
        near(out.x, 0.208, 0.0001);
        near(out.y, 0.104, 0.0001);
        let timed = MouseSpeedSettings {
            smoothing_ms: 20,
            return_ms: 30,
            ..compensated
        };
        let after_release = state.sample(125_000, [0, 0], timed);
        assert!(after_release.x > 0.0 && after_release.x < 0.2);
        near(after_release.y, after_release.x / 2.0, 0.0001);
        assert_eq!(state.sample(1_000_000, [0, 0], timed), Stick::default());
    }
}
