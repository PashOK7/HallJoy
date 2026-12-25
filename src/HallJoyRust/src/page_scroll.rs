use crate::ui_scene::{Rect, scale};

const WHEEL_DELTA: i32 = 120;
const SCROLL_WHEEL: u32 = 1;
const SCROLL_PRESS: u32 = 2;
const SCROLL_MOVE: u32 = 3;
const SCROLL_RELEASE: u32 = 4;
const SCROLL_CAPTURE_LOST: u32 = 5;
const WHEEL_DURATION_SECONDS: f64 = 0.120;

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_scroll_wheel_distance_v1(
    delta: i32,
    step: i32,
    remainder: &mut i32,
) -> i64 {
    let wheel = i64::from(*remainder) + i64::from(delta);
    *remainder = (wheel % i64::from(WHEEL_DELTA)) as i32;
    -(wheel / i64::from(WHEEL_DELTA)) * i64::from(step.max(1))
}

#[derive(Default)]
#[repr(C)]
pub struct WheelMotion {
    started_at: f64,
    start: i32,
    target: i32,
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_scroll_wheel_retarget_v1(
    motion: &mut WheelMotion,
    shown: i32,
    max_offset: i32,
    distance: i64,
    now: f64,
) {
    // Continue toward the queued destination on repeated input. A reversal
    // starts from the pixels currently shown, so it responds immediately.
    let remaining = i64::from(motion.target) - i64::from(shown);
    let same_direction = remaining.signum() == distance.signum();
    let base = if same_direction { motion.target } else { shown };
    let target = i64::from(base)
        .saturating_add(distance)
        .clamp(0, i64::from(max_offset)) as i32;
    if target != motion.target || !same_direction {
        *motion = WheelMotion {
            started_at: now,
            start: shown,
            target,
        };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_scroll_wheel_sample_v1(
    motion: &WheelMotion,
    max_offset: i32,
    now: f64,
) -> i32 {
    let elapsed = (now - motion.started_at) / WHEEL_DURATION_SECONDS;
    let remaining = 1.0 - elapsed.clamp(0.0, 1.0);
    let target = motion.target.clamp(0, max_offset);
    let start = motion.start.clamp(0, max_offset);
    let tail = f64::from(start - target) * remaining * remaining * remaining;
    target + tail.round() as i32
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Effect {
    Ignore,
    Handled,
    Offset,
    Capture,
    ReleaseCapture,
    Repaint,
}

#[repr(C)]
pub struct Viewport {
    client: Rect,
    content_height: i32,
    offset: i32,
    dpi: u32,
}

#[repr(C)]
pub struct Geometry {
    pub track: Rect,
    pub thumb: Rect,
    pub max_offset: i32,
}

#[derive(Default)]
#[repr(C)]
pub struct State {
    dragging: u32,
    grab_y: i32,
    thumb_height: i32,
    start_max_offset: i32,
    wheel_remainder: i32,
}

#[repr(C)]
pub struct Input {
    event: u32,
    x: i32,
    y: i32,
    wheel_delta: i32,
    wheel_step: i32,
}

impl Viewport {
    fn max_offset(&self) -> i32 {
        (self.content_height - self.client.height()).max(0)
    }

    fn set_offset(&mut self, offset: i64) -> Effect {
        let next = offset.clamp(0, i64::from(self.max_offset())) as i32;
        if self.offset == next {
            return Effect::Handled;
        }
        self.offset = next;
        Effect::Offset
    }

    fn track(&self) -> Rect {
        let margin = scale(self.dpi, 7);
        let width = scale(self.dpi, 8);
        Rect::new(
            self.client.right - margin - width,
            self.client.top + margin,
            self.client.right - margin,
            self.client.bottom - margin,
        )
    }

    fn geometry(&self) -> Geometry {
        let track = self.track();
        let max_offset = self.max_offset();
        let mut thumb = track;
        let track_height = track.height();
        if max_offset > 0 && track_height > 0 {
            let view = self.client.height().max(1);
            let proportional = (i64::from(view) * i64::from(track_height)
                / i64::from(self.content_height.max(view))) as i32;
            let height = proportional.clamp(scale(self.dpi, 36).min(track_height), track_height);
            let travel = track_height - height;
            let fraction = f64::from(self.offset.clamp(0, max_offset)) / f64::from(max_offset);
            thumb.top += (fraction * f64::from(travel)).round() as i32;
            thumb.bottom = thumb.top + height;
        }
        Geometry {
            track,
            thumb,
            max_offset,
        }
    }

    fn input(&mut self, state: &mut State, input: &Input) -> Effect {
        match input.event {
            SCROLL_WHEEL => {
                let distance = halljoy_page_scroll_wheel_distance_v1(
                    input.wheel_delta,
                    input.wheel_step,
                    &mut state.wheel_remainder,
                );
                if distance == 0 {
                    return Effect::Handled;
                }
                self.set_offset(i64::from(self.offset) + distance)
            }
            SCROLL_PRESS => {
                let geometry = self.geometry();
                if geometry.max_offset == 0 || !geometry.track.contains(input.x, input.y) {
                    return Effect::Ignore;
                }
                if geometry.thumb.contains(input.x, input.y) {
                    state.dragging = 1;
                    state.grab_y = input.y - geometry.thumb.top;
                    state.thumb_height = geometry.thumb.height();
                    state.start_max_offset = geometry.max_offset;
                    return Effect::Capture;
                }
                let page = (self.client.height() - scale(self.dpi, 48)).max(1);
                let delta = if input.y < geometry.thumb.top {
                    -page
                } else {
                    page
                };
                self.set_offset(i64::from(self.offset) + i64::from(delta))
            }
            SCROLL_MOVE if state.dragging != 0 => {
                let track = self.track();
                let travel = track.height() - state.thumb_height;
                if travel <= 0 {
                    // A shorter track cannot represent this captured thumb.
                    return Effect::Handled;
                }
                let position = (input.y - state.grab_y - track.top).clamp(0, travel);
                let fraction = f64::from(position) / f64::from(travel);
                self.set_offset((fraction * f64::from(state.start_max_offset)).round() as i64)
            }
            SCROLL_RELEASE | SCROLL_CAPTURE_LOST if state.dragging != 0 => {
                state.dragging = 0;
                if input.event == SCROLL_RELEASE {
                    Effect::ReleaseCapture
                } else {
                    Effect::Repaint
                }
            }
            _ => Effect::Ignore,
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_scroll_geometry_v1(viewport: &Viewport, geometry: &mut Geometry) {
    *geometry = viewport.geometry();
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_scroll_input_v1(
    viewport: &mut Viewport,
    state: &mut State,
    input: &Input,
) -> u32 {
    viewport.input(state, input) as u32
}

/// Persistent scroll state for a page, in physical pixels.
#[derive(Default)]
pub struct PageScroll {
    capture: State,
    motion: WheelMotion,
    shown: i32,
    limit: i32,
}

impl PageScroll {
    pub fn offset(&mut self, now: f64) -> i32 {
        self.shown = halljoy_page_scroll_wheel_sample_v1(&self.motion, self.limit, now);
        self.shown
    }

    pub fn moving(&self) -> bool {
        self.shown != self.motion.target
    }

    pub fn captured(&self) -> bool {
        self.capture.dragging != 0
    }

    pub fn wheel(&mut self, distance: i64, now: f64) {
        if distance != 0 && !self.captured() {
            halljoy_page_scroll_wheel_retarget_v1(&mut self.motion, self.shown, self.limit, distance, now);
        }
    }

    /// Track a finger one-to-one. Wheel inertia must not pull the page back
    /// after a direction change or after the last contact leaves the screen.
    pub fn pan(&mut self, distance: i32) {
        if distance != 0 && !self.captured() {
            self.shown = self.shown.saturating_add(distance).clamp(0, self.limit);
            self.stop();
        }
    }

    pub fn layout(&mut self, client: Rect, content_height: i32, dpi: u32) -> Geometry {
        let mut view = Viewport { client, content_height, offset: self.shown, dpi };
        let limit = view.max_offset();
        if self.limit != limit {
            self.limit = limit;
            self.motion.start = self.motion.start.min(limit);
            self.motion.target = self.motion.target.min(limit);
            self.shown = self.shown.min(limit);
            view.offset = self.shown;
            self.capture = State::default();
        }
        view.geometry()
    }

    pub fn pointer(&mut self, client: Rect, dpi: u32, at: Option<(i32, i32)>, pressed: bool, down: bool) {
        let (x, y) = at.unwrap_or_default();
        let event = if at.is_none() { SCROLL_CAPTURE_LOST }
            else if pressed { SCROLL_PRESS }
            else if !down { SCROLL_RELEASE }
            else { SCROLL_MOVE };
        let mut view = Viewport {
            client, content_height: self.limit + client.height(), offset: self.shown, dpi,
        };
        let input = Input { event, x, y, wheel_delta: 0, wheel_step: 0 };
        if matches!(view.input(&mut self.capture, &input), Effect::Offset | Effect::Capture) {
            self.shown = view.offset;
            self.motion = WheelMotion { started_at: 0.0, start: self.shown, target: self.shown };
        }
    }

    pub fn stop(&mut self) {
        self.capture = State::default();
        self.motion = WheelMotion { started_at: 0.0, start: self.shown, target: self.shown };
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pan_cancels_wheel_motion_and_tracks_both_limits() {
        let mut page = PageScroll::default();
        page.layout(Rect::new(0, 0, 300, 240), 920, 160);
        page.wheel(190, 1.);
        let y = page.offset(1.02);
        assert!(y > 8 && y < 190);
        page.pan(-8);
        assert_eq!(page.offset(1.3), y - 8);
        assert!(!page.moving());
        page.pan(i32::MAX);
        assert_eq!(page.offset(1.31), 680);
        page.pan(i32::MIN);
        assert_eq!(page.offset(1.32), 0);
    }

    #[test]
    fn desktop_wheel_reverses_and_resize_releases_capture() {
        let mut page = PageScroll::default();
        let client = Rect::new(0, 0, 400, 200);
        page.layout(client, 800, 96);
        page.wheel(44, 1.0);
        page.wheel(44, 1.0);
        let y = page.offset(1.05);
        assert!(y > 44 && y < 88);
        page.wheel(-44, 1.05);
        assert_eq!(page.offset(1.20), y - 44);
        let bar = page.layout(client, 800, 96);
        page.pointer(client, 96, Some((bar.thumb.left + 1, bar.thumb.top + 1)), true, true);
        assert!(page.captured());
        page.pointer(client, 96, Some((390, 195)), false, true);
        assert_eq!(page.offset(1.21), 600);
        page.layout(client, 110, 96);
        assert!(!page.captured() && !page.moving());
        assert_eq!(page.offset(1.22), 0);
    }

    use super::*;

    fn viewport() -> Viewport {
        Viewport {
            client: Rect::new(0, 0, 500, 300),
            content_height: 1500,
            offset: 0,
            dpi: 96,
        }
    }

    fn event(event: u32, x: i32, y: i32, wheel_delta: i32) -> Input {
        Input {
            event,
            x,
            y,
            wheel_delta,
            wheel_step: 44,
        }
    }

    #[test]
    fn wheel_animation_uses_elapsed_time_and_reverses_from_visible_position() {
        let mut motion = WheelMotion {
            started_at: 4.0,
            start: 0,
            target: 0,
        };
        let queue = halljoy_page_scroll_wheel_retarget_v1;
        let sample = halljoy_page_scroll_wheel_sample_v1;
        queue(&mut motion, 0, 500, 54, 4.0);
        assert_eq!(sample(&motion, 500, 4.0), 0);
        let shown = sample(&motion, 500, 4.030);
        assert!((1..54).contains(&shown));
        queue(&mut motion, shown, 500, 54, 4.030);
        assert_eq!(motion.target, 108);
        assert_eq!(sample(&motion, 500, 4.030), shown);
        assert_eq!(sample(&motion, 500, 4.160), 108);
        let shown = sample(&motion, 500, 4.080);
        queue(&mut motion, shown, 500, -54, 4.080);
        assert_eq!(sample(&motion, 500, 4.080), shown);
        assert!(sample(&motion, 500, 4.100) < shown);
        assert_eq!(sample(&motion, 500, 4.300), shown - 54);
        queue(&mut motion, 40, 100, i64::MAX, 4.300);
        assert_eq!(sample(&motion, 60, 4.500), 60);
        let mut outcomes = Vec::new();
        for interval in [0.004, 0.007, 0.017, 0.034] {
            let mut now = 4.300;
            let mut last = 40;
            while now < 4.440 {
                let position = sample(&motion, 100, now);
                assert!(position >= last);
                last = position;
                now += interval;
            }
            outcomes.push(sample(&motion, 100, now));
        }
        assert_eq!(outcomes, [100; 4]);
    }

    #[test]
    fn keeps_sub_detent_input_and_clamps_both_ends() {
        let mut view = viewport();
        let mut state = State::default();
        for _ in 0..7 {
            assert_eq!(
                view.input(&mut state, &event(SCROLL_WHEEL, 0, 0, -15)),
                Effect::Handled
            );
        }
        assert_eq!(view.offset, 0);
        assert_eq!(
            view.input(&mut state, &event(SCROLL_WHEEL, 0, 0, -15)),
            Effect::Offset
        );
        assert_eq!(view.offset, 44);
        assert_eq!(
            view.input(&mut state, &event(SCROLL_WHEEL, 0, 0, -32760)),
            Effect::Offset
        );
        assert_eq!(view.offset, 1200);
        assert_eq!(
            view.input(&mut state, &event(SCROLL_WHEEL, 0, 0, 32760)),
            Effect::Offset
        );
        assert_eq!(view.offset, 0);
    }

    #[test]
    fn moves_the_page_and_cancels_the_captured_thumb() {
        let mut view = viewport();
        let mut state = State::default();
        let track = view.geometry().track;
        let x = track.left + 1;
        assert_eq!(
            view.input(&mut state, &event(SCROLL_PRESS, x, track.bottom - 1, 0)),
            Effect::Offset
        );
        assert_eq!(view.offset, 252);
        let grab = view.geometry().thumb.top + 2;
        assert_eq!(
            view.input(&mut state, &event(SCROLL_PRESS, x, grab, 0)),
            Effect::Capture
        );
        assert_eq!(
            view.input(&mut state, &event(SCROLL_MOVE, x, 500, 0)),
            Effect::Offset
        );
        assert_eq!(view.offset, 1200);
        assert_eq!(
            view.input(&mut state, &event(SCROLL_CAPTURE_LOST, 0, 0, 0)),
            Effect::Repaint
        );
        assert_eq!(
            view.input(&mut state, &event(SCROLL_MOVE, x, 0, 0)),
            Effect::Ignore
        );
        assert_eq!(view.offset, 1200);
    }

    #[test]
    fn short_tracks_fit_the_thumb_and_keep_the_offset() {
        let mut view = viewport();
        let mut state = State::default();
        let initial = view.geometry().thumb;
        assert_eq!(
            view.input(
                &mut state,
                &event(SCROLL_PRESS, initial.left, initial.top, 0)
            ),
            Effect::Capture
        );
        view.client.bottom = 35;
        view.dpi = 144;
        let geometry = view.geometry();
        assert_eq!(geometry.thumb, geometry.track);
        assert_eq!(
            view.input(&mut state, &event(SCROLL_MOVE, 0, 100, 0)),
            Effect::Handled
        );
        assert_eq!(view.offset, 0);
        assert_eq!(
            view.input(&mut state, &event(SCROLL_RELEASE, 0, 0, 0)),
            Effect::ReleaseCapture
        );
    }
}
