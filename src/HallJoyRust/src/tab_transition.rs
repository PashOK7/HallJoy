const DURATION: f64 = 0.20;
const SHUTTER: f64 = 0.5;
const MAX_BLUR_SIGMA: f32 = 48.0;

#[repr(C)]
pub struct Motion {
    start: f64,
    initial_speed: f64,
    target: f64,
    duration: f64,
}

impl Motion {
    fn sample(&self, elapsed: f64) -> (f64, f64) {
        if self.duration <= 0.0 || elapsed >= self.duration {
            return (self.target, 0.0);
        }

        // Quintic Hermite with zero endpoint acceleration. The second term
        // preserves the current velocity when a click changes the destination.
        let s = (elapsed / self.duration).clamp(0.0, 1.0);
        let s2 = s * s;
        let s3 = s2 * s;
        let s4 = s3 * s;
        let s5 = s4 * s;
        let distance = self.target - self.start;
        let tangent = self.duration * self.initial_speed;
        let position = self.start
            + distance * (10.0 * s3 - 15.0 * s4 + 6.0 * s5)
            + tangent * (s - 6.0 * s3 + 8.0 * s4 - 3.0 * s5);
        let velocity = (distance * (30.0 * s2 - 60.0 * s3 + 30.0 * s4)
            + tangent * (1.0 - 18.0 * s2 + 32.0 * s3 - 15.0 * s4))
            / self.duration;
        (position, velocity)
    }

    fn sample_in_strip(&self, elapsed: f64, count: usize) -> (f64, f64) {
        let speed = self.initial_speed;
        if speed == 0.0 || elapsed >= self.duration {
            return self.sample(elapsed);
        }
        let distance = self.target - self.start;
        if speed * distance > 0.0 {
            let limit = 2.5 * distance / self.duration;
            if speed.abs() <= limit.abs() {
                return self.sample(elapsed);
            }
            // A nearby target needs faster braking. Clamping velocity alone
            // would make the shutter collapse on this click. Use the fastest
            // monotone quintic and reparameterize time by
            // u = t / sqrt(r² + (1-r²)t²). Its initial slope is 1/r,
            // acceleration starts at zero and u(1)=1. Use du/dt for blur.
            let r = limit / speed;
            let t = (elapsed / self.duration).max(0.0);
            let scale = (r * r + (1.0 - r * r) * t * t).sqrt();
            let bounded = Self {
                initial_speed: limit,
                ..*self
            };
            let (position, velocity) = bounded.sample(elapsed / scale);
            return (position, velocity * (r / scale).powi(2) / scale);
        }
        // On reversal the inherited velocity can carry the camera past
        // either end. Its Hermite term t(1-t)^3(1+3t) peaks at 16/81
        // when t=1/3. Shorten only this term if it could exceed the room
        // available. The initial slope is unchanged and the carry ends at
        // rest with zero acceleration. Travel to the target still takes 200 ms.
        let room = if speed < 0.0 {
            self.start
        } else {
            count.saturating_sub(1) as f64 - self.start
        };
        let duration = (81.0 / 16.0) * room.max(0.0) / speed.abs();
        if duration >= self.duration {
            return self.sample(elapsed);
        }
        let travel = Self {
            initial_speed: 0.0,
            ..*self
        }
        .sample(elapsed);
        let carry = Self {
            start: 0.0,
            initial_speed: speed,
            target: 0.0,
            duration,
        }
        .sample(elapsed);
        (travel.0 + carry.0, travel.1 + carry.1)
    }

    // Keep the original v1 reference host's forward speed convention.
    fn retarget(&self, elapsed: f64, target: f64) -> Self {
        let mut next = Self::from_sample(self.sample(elapsed), target);
        let distance = target - next.start;
        if distance * next.initial_speed > 0.0 {
            let limit = 2.5 * distance.abs() / DURATION;
            next.initial_speed = next.initial_speed.clamp(-limit, limit);
        }
        next
    }

    fn from_sample((start, initial_speed): (f64, f64), target: f64) -> Self {
        Self {
            start,
            initial_speed,
            target,
            duration: DURATION,
        }
    }
}

/// Retargetable tab-indicator motion for a host that draws its own page viewport.
pub struct Indicator {
    motion: Motion,
    started: f64,
    // Time and extra displacement (pages) from changing the endpoint
    // during this held frame. The flight already accounts for its own speed.
    held: Option<(f64, f64)>,
}

impl Default for Indicator {
    fn default() -> Self {
        Self {
            motion: Motion {
                start: 0.0,
                initial_speed: 0.0,
                target: 0.0,
                duration: 0.0,
            },
            started: 0.0,
            held: None,
        }
    }
}

impl Indicator {
    /// Programmatic changes (initial page, restored session) have no outgoing view.
    pub fn reset(&mut self, selected: usize) {
        *self = Self::default();
        self.motion.target = selected as f64;
    }

    pub fn held(&self) -> bool {
        self.held.is_some()
    }

    pub fn animating(&self, now: f64) -> bool {
        now - self.started < self.motion.duration
    }

    /// Fly to the press once, then follow the cursor exactly. Updating the
    /// endpoint must not restart the clock on every pointer event.
    pub fn hold(&mut self, now: f64, cursor: f32, count: usize) -> f32 {
        let target = f64::from(cursor).clamp(0., count.saturating_sub(1) as f64);
        let from = self.motion.sample_in_strip(now - self.started, count);
        if !self.held() {
            self.motion = Motion::from_sample(from, target);
            if from == (target, 0.) {
                self.motion.duration = 0.;
            }
            self.started = now;
        }
        self.motion.target = target;
        let position = self.motion.sample_in_strip(now - self.started, count).0;
        // A repeated UI pass at the same timestamp must use the same shutter.
        let previous = self.held.filter(|&(at, _)| at == now).map_or(0., |(_, d)| d);
        self.held = Some((now, previous + (position - from.0)));
        position as f32
    }

    pub fn frame(&self, now: f64, dt: f64, width: f32, gap: f32, count: usize) -> Option<Frame> {
        let elapsed = now - self.started;
        (self.held() || elapsed < self.motion.duration).then(|| {
            let (position, mut speed) = self.motion.sample_in_strip(elapsed, count);
            if let Some((at, distance)) = self.held && at == now {
                speed += distance / exposure_interval(dt);
            }
            Frame::at(
                &self.motion,
                elapsed,
                (position, speed),
                dt,
                width,
                width + gap.clamp(0.0, width * 0.125),
                count as i32,
            )
        })
    }

    pub fn position(&mut self, now: f64, selected: usize, count: usize) -> Option<f32> {
        self.held = None;
        let target = selected as f64;
        let elapsed = now - self.started;
        if self.motion.target != target {
            self.motion = Motion::from_sample(self.motion.sample_in_strip(elapsed, count), target);
            self.started = now;
            return Some(self.motion.start as f32);
        }
        (elapsed < self.motion.duration)
            .then(|| self.motion.sample_in_strip(elapsed, count).0 as f32)
    }
}

#[test]
fn cursor_motion_exposes_one_frame_and_stops_sharp_at_any_refresh_rate() {
    for hz in [60., 144., 240.] {
        let dt = 1. / hz;
        let mut camera = Indicator::default();
        camera.hold(0., 0., 7);
        let sample = |camera: &mut Indicator, now: f64, cursor| {
            assert_eq!(camera.hold(now, cursor, 7), cursor);
            camera.frame(now, dt, 800., 24., 7).unwrap().blur_sigma()
        };
        let expected = 0.125 * 824. * 0.175;
        for (frame, cursor) in [(1., 0.125), (2., 0.25), (3., 0.125)] {
            let now = dt * frame;
            assert!((sample(&mut camera, now, cursor) - expected).abs() < 0.001);
            assert!((sample(&mut camera, now, cursor) - expected).abs() < 0.001);
        }
        assert_eq!(sample(&mut camera, dt * 4., 0.125), 0.);
        assert_eq!(sample(&mut camera, dt * 5., 5.), MAX_BLUR_SIGMA);
        assert!(camera.position(dt * 6., 5, 7).is_none());
    }
}

#[test]
fn held_camera_stays_fractional_and_snaps_from_the_presented_position() {
    let mut camera = Indicator::default();
    assert_eq!(camera.hold(1., 1., 7), 0.);
    let mid = camera.hold(1.1, 1., 7);
    assert!((mid - 0.5).abs() < 0.001);
    for (time, cursor) in [(1.3, 1.25), (1.31, 2.5), (1.32, 1.5), (4., 1.5)] {
        assert_eq!(camera.hold(time, cursor, 7), cursor);
        assert!(!camera.animating(time));
    }
    let frame = camera.frame(4., 0.016, 800., 24., 7).unwrap();
    assert_eq!(frame.visible_pages().collect::<Vec<_>>(), [(1, -412.), (2, 412.)]);
    assert_eq!(frame.blur_sigma(), 0.);
    assert_eq!(camera.position(4., 2, 7), Some(1.5));
    assert!(!camera.held());
    assert!((camera.position(4.1, 2, 7).unwrap() - 1.75).abs() < 0.001);
    assert!(camera.frame(4.21, 0.016, 800., 24., 7).is_none());
    assert_eq!(camera.hold(5., 2., 7), 2.);
    assert_eq!(camera.hold(5.01, 2.125, 7), 2.125);
    camera.reset(1);
    assert!(!camera.held());
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct DrawPage {
    index: i32,
    x: f32,
}

#[derive(Default)]
#[repr(C)]
pub struct Frame {
    position: f64,
    blur_sigma: f32,
    complete: u32,
    capture_first: i32,
    capture_last: i32,
    prefetch_start: i32,
    prefetch_step: i32,
    draw_count: u32,
    pages: [DrawPage; 2],
}

fn exposure_interval(seconds: f64) -> f64 {
    seconds.clamp(1.0 / 240.0, 1.0 / 30.0)
}

impl Frame {
    pub fn visible_pages(&self) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.pages[..self.draw_count as usize]
            .iter()
            .map(|p| (p.index as usize, p.x))
    }

    pub fn blur_sigma(&self) -> f32 {
        self.blur_sigma
    }

    fn plan(
        motion: &Motion,
        elapsed: f64,
        frame_seconds: f64,
        width: f32,
        stride: f32,
        page_count: i32,
    ) -> Self {
        // Preserve the original v1 reference host's unbounded motion ABI.
        Self::at(
            motion,
            elapsed,
            motion.sample(elapsed),
            frame_seconds,
            width,
            stride,
            page_count,
        )
    }

    fn at(
        motion: &Motion,
        elapsed: f64,
        (position, speed): (f64, f64),
        frame_seconds: f64,
        width: f32,
        stride: f32,
        page_count: i32,
    ) -> Self {
        let frame_seconds = exposure_interval(frame_seconds);
        let exposure = speed.abs() * f64::from(stride) * frame_seconds * SHUTTER;
        let floor = position.floor() as i32;
        let ceil = position.ceil() as i32;
        let final_page = (page_count - 1).max(0);
        let forward = motion.target >= position;
        let mut frame = Self {
            position,
            blur_sigma: ((exposure * 0.35) as f32).min(MAX_BLUR_SIGMA),
            complete: u32::from(elapsed >= motion.duration),
            capture_first: floor.clamp(0, final_page),
            capture_last: ceil.clamp(0, final_page),
            prefetch_start: if forward { ceil } else { floor },
            prefetch_step: if forward { 1 } else { -1 },
            ..Self::default()
        };
        if width <= 0.0 || page_count <= 0 {
            return frame;
        }

        // Spacing is at least one viewport width, so only two successive
        // pages can intersect it. Offsets intentionally stay fractional.
        for index in (floor - 1).max(0)..=(ceil + 1).min(final_page) {
            let x = ((f64::from(index) - position) * f64::from(stride)) as f32;
            if x >= width || x + width <= 0.0 {
                continue;
            }
            let Some(page) = frame.pages.get_mut(frame.draw_count as usize) else {
                break;
            };
            *page = DrawPage { index, x };
            frame.draw_count += 1;
        }
        frame
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_tab_motion_retarget_v1(
    current: &Motion,
    elapsed: f64,
    target: f64,
    next: &mut Motion,
) {
    *next = current.retarget(elapsed, target);
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_tab_motion_frame_v1(
    motion: &Motion,
    elapsed: f64,
    frame_seconds: f64,
    width: f32,
    stride: f32,
    page_count: i32,
    frame: &mut Frame,
) {
    *frame = Frame::plan(motion, elapsed, frame_seconds, width, stride, page_count);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from_rest() -> Motion {
        Motion {
            start: 0.0,
            target: 5.0,
            initial_speed: 0.0,
            duration: DURATION,
        }
    }

    #[test]
    fn retarget_keeps_continuity_and_limits_forward_overshoot() {
        let motion = from_rest();
        let elapsed = DURATION * 0.4;
        let (position, speed) = motion.sample(elapsed);
        let reverse = motion.retarget(elapsed, 1.0);
        assert_eq!(reverse.sample(0.0).0, position);
        assert!((reverse.sample(0.0).1 - speed).abs() < 1e-10);
        assert!(reverse.sample(DURATION / 20.0).0 > position);
        assert_eq!(reverse.sample(DURATION), (1.0, 0.0));

        let near = motion.retarget(DURATION / 2.0, 2.7);
        let mut previous = near.start;
        for i in 1..=1000 {
            let position = near.sample(DURATION * f64::from(i) / 1000.0).0;
            assert!(position >= previous - 1e-12 && position <= 2.7 + 1e-12);
            previous = position;
        }
    }

    #[test]
    fn reversing_near_either_edge_never_exposes_the_end_of_the_strip() {
        for count in [7, 8] {
            let last = count - 1;
            for origin in [0, last] {
                let edge = last - origin;
                let next = if origin == 0 { last - 1 } else { 1 };
                for ms in [144, 149, 156, 177, 198] {
                    let click = f64::from(ms) / 1000.;
                    let mut tabs = Indicator::default();
                    tabs.reset(origin);
                    tabs.position(0., edge, count);
                    let before = tabs.motion.sample(click);
                    tabs.position(click, next, count);
                    assert!(before.1 * (next as f64 - before.0) < 0.);
                    let after = tabs.motion.sample_in_strip(0., count);
                    assert_eq!(before.0, after.0);
                    assert!((before.1 - after.1).abs() < 1e-10);
                    for i in 0..200 {
                        let time = click + f64::from(i) / 1000.;
                        let header = tabs.position(time, next, count).unwrap();
                        let frame = tabs.frame(time, 1. / 144., 917., 24., count).unwrap();
                        assert_eq!(header, frame.position as f32);
                        assert!((0.0..=last as f32).contains(&header));
                        let width: f32 = frame
                            .visible_pages()
                            .map(|(_, x)| (x + 917.).min(917.) - x.max(0.))
                            .sum();
                        assert!(width >= 917. - 24. - 0.001, "only {width} pixels covered");
                    }
                    assert_eq!(
                        tabs.motion.sample_in_strip(DURATION, count),
                        (next as f64, 0.)
                    );
                }
            }
        }
    }

    #[test]
    fn approaching_a_nearby_target_preserves_speed_without_overshoot() {
        for count in [7, 8] {
            let last = count - 1;
            for origin in [0, last] {
                let edge = last - origin;
                let next = if origin == 0 { last - 1 } else { 1 };
                for ms in [130, 133, 138, 139] {
                    let mut tabs = Indicator::default();
                    tabs.reset(origin);
                    tabs.position(0., edge, count);
                    let click = f64::from(ms) / 1000.;
                    let (mut previous, speed) = tabs.motion.sample(click);
                    let direction = speed.signum();
                    assert!(direction * (next as f64 - previous) > 0.);
                    tabs.position(click, next, count);
                    let (start, rate) = tabs.motion.sample_in_strip(0., count);
                    assert_eq!(previous, start);
                    assert!((rate - speed).abs() < 1e-10);
                    let sample = |t| tabs.motion.sample_in_strip(t, count);
                    assert!(((sample(1e-8).0 - start) / 1e-8 - speed).abs() < 1e-4);
                    for i in 1..1000 {
                        let time = DURATION * f64::from(i) / 1000.;
                        let (x, v) = sample(time);
                        let measured = (sample(time + 1e-7).0 - sample(time - 1e-7).0) / 2e-7;
                        assert!((measured - v).abs() < 1e-4);
                        assert!((x - previous) * direction >= -1e-12 && v * direction >= -1e-10);
                        assert!((x - next as f64) * direction <= 1e-12);
                        previous = x;
                    }
                    assert_eq!(sample(DURATION), (next as f64, 0.));
                }
            }
        }
    }

    #[test]
    fn an_interrupted_turn_uses_the_same_position_and_exposure_as_the_viewport() {
        let mut tabs = Indicator::default();
        for (now, index) in [(0., 7), (0.144, 6), (0.16, 0), (0.18, 5), (0.28, 1)] {
            let previous = tabs.frame(now, 1. / 240., 840., 24., 8);
            let header = tabs.position(now, index, 8).unwrap();
            let current = tabs.frame(now, 1. / 240., 840., 24., 8).unwrap();
            assert_eq!(header, current.position as f32);
            if let Some(previous) = previous {
                assert_eq!(previous.position, current.position);
                assert!((previous.blur_sigma() - current.blur_sigma()).abs() < 1e-4);
            }
        }
        assert!(tabs.frame(0.481, 1. / 240., 840., 24., 8).is_none());
    }

    #[test]
    fn frames_draw_fractional_pages_and_finish_sharp() {
        let motion = from_rest();
        let middle = Frame::plan(&motion, DURATION / 2.0, 1.0 / 60.0, 400.0, 424.0, 6);
        assert_eq!(middle.position, 2.5);
        assert_eq!(
            (
                middle.capture_first,
                middle.capture_last,
                middle.prefetch_start,
                middle.prefetch_step
            ),
            (2, 3, 3, 1)
        );
        assert_eq!(middle.draw_count, 2);
        assert_eq!((middle.pages[0].index, middle.pages[0].x), (2, -212.0));
        assert_eq!((middle.pages[1].index, middle.pages[1].x), (3, 212.0));
        assert!(middle.blur_sigma > 0.5 && middle.complete == 0);

        let last = Frame::plan(&motion, DURATION, 1.0 / 60.0, 400.0, 424.0, 6);
        assert_eq!(
            (last.complete, last.blur_sigma, last.draw_count),
            (1, 0.0, 1)
        );
        assert_eq!((last.pages[0].index, last.pages[0].x), (5, 0.0));
    }
}
