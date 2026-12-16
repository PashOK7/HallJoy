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

    fn retarget(&self, elapsed: f64, target: f64) -> Self {
        let (start, mut initial_speed) = self.sample(elapsed);
        let distance = target - start;
        if distance * initial_speed > 0.0 {
            // The forward speed bound makes the new curve monotone. Keep speed
            // in the other direction so a reversal turns smoothly.
            let limit = 2.5 * distance.abs() / DURATION;
            initial_speed = initial_speed.clamp(-limit, limit);
        }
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
        }
    }
}

impl Indicator {
    /// Programmatic changes (initial page, restored session) have no outgoing view.
    pub fn reset(&mut self, selected: usize) {
        *self = Self::default();
        self.motion.target = selected as f64;
    }

    pub fn frame(&self, now: f64, dt: f64, width: f32, gap: f32, count: usize) -> Option<Frame> {
        let elapsed = now - self.started;
        (elapsed < self.motion.duration).then(|| Frame::plan(
            &self.motion, elapsed, dt, width, width + gap.clamp(0.0, width * 0.125), count as i32,
        ))
    }

    pub fn position(&mut self, now: f64, selected: usize) -> Option<f32> {
        let target = selected as f64;
        let elapsed = now - self.started;
        if self.motion.target != target {
            self.motion = self.motion.retarget(elapsed, target);
            self.started = now;
            return Some(self.motion.start as f32);
        }
        (elapsed < self.motion.duration).then(|| self.motion.sample(elapsed).0 as f32)
    }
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

impl Frame {
    pub fn visible_pages(&self) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.pages[..self.draw_count as usize].iter().map(|p| (p.index as usize, p.x))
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
        let (position, speed) = motion.sample(elapsed);
        let frame_seconds = frame_seconds.clamp(1.0 / 240.0, 1.0 / 30.0);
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
