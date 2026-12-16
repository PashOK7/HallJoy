use std::sync::Mutex;

const UNITS_PER_NOTCH: f64 = 120.0;

#[derive(Clone, Copy, Default)]
struct Direction {
    digital_until_us: u64,
    analog: f64,
}

#[derive(Default)]
pub struct Wheel {
    directions: [Direction; 2],
    paired_analog: f64,
    updated_at_us: u64,
    decay: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct WheelSample {
    pub digital: [f32; 2],
    pub analog: [f32; 2],
    pub paired_analog: [f32; 2],
}

impl Wheel {
    fn advance(&mut self, now_us: u64, decay: u32) -> u64 {
        let now_us = now_us.max(self.updated_at_us);
        // Percentage points per second, expressed as normalized travel here.
        let loss = (now_us - self.updated_at_us) as f64 * f64::from(self.decay) / 100_000_000.0;
        for direction in &mut self.directions {
            direction.analog = (direction.analog - loss).max(0.0);
        }
        self.paired_analog = self.paired_analog.signum() * (self.paired_analog.abs() - loss).max(0.0);
        self.updated_at_us = now_us;
        self.decay = decay.min(1000);
        now_us
    }

    pub fn scroll(&mut self, delta: i32, now_us: u64, press_ms: u32, step: u32, decay: u32) {
        if delta == 0 {
            return;
        }
        let now_us = self.advance(now_us, decay);
        let direction = &mut self.directions[usize::from(delta < 0)];
        direction.digital_until_us =
            now_us.saturating_add(u64::from(press_ms.clamp(1, 500)) * 1000);
        let notches = f64::from(delta.unsigned_abs()) / UNITS_PER_NOTCH;
        let increment = f64::from(step.clamp(1, 100)) * 0.01 * notches;
        direction.analog = (direction.analog + increment).min(1.0);
        let signed_increment = increment.copysign(f64::from(delta));
        self.paired_analog = (self.paired_analog + signed_increment).clamp(-1.0, 1.0);
    }

    pub fn sample(&mut self, now_us: u64, decay: u32) -> WheelSample {
        let now_us = self.advance(now_us, decay);
        WheelSample {
            digital: self
                .directions
                .map(|direction| f32::from(u8::from(direction.digital_until_us > now_us))),
            analog: self.directions.map(|direction| direction.analog as f32),
            paired_analog: [
                self.paired_analog.max(0.0) as f32,
                (-self.paired_analog).max(0.0) as f32,
            ],
        }
    }
}

static WHEEL: Mutex<Wheel> = Mutex::new(Wheel {
    directions: [Direction {
        digital_until_us: 0,
        analog: 0.0,
    }; 2],
    paired_analog: 0.0,
    updated_at_us: 0,
    decay: 0,
});

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mouse_wheel_scroll_v1(
    delta: i32,
    now_us: u64,
    press_ms: u32,
    step: u32,
    decay: u32,
) {
    WHEEL
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .scroll(delta, now_us, press_ms, step, decay);
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mouse_wheel_sample_v2(now_us: u64, decay: u32) -> WheelSample {
    WHEEL
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .sample(now_us, decay)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mouse_wheel_reset_v1() {
    *WHEEL.lock().unwrap_or_else(|error| error.into_inner()) = Wheel::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_duration_is_independent_of_analog_decay() {
        let mut wheel = Wheel::default();
        wheel.scroll(120, 10_000, 42, 25, 100);
        assert_eq!(wheel.sample(51_999, 100).digital, [1.0, 0.0]);
        let sample = wheel.sample(52_000, 100);
        assert_eq!(sample.digital, [0.0, 0.0]);
        assert_eq!(sample.analog, [0.208, 0.0]);
        assert_eq!(wheel.sample(261_000, 100).analog, [0.0, 0.0]);
    }

    #[test]
    fn raw_wheel_units_accumulate_and_saturate_independently_per_direction() {
        let mut wheel = Wheel::default();
        wheel.scroll(60, 1000, 80, 25, 0);
        wheel.scroll(60, 2000, 80, 25, 0);
        wheel.scroll(-360, 3000, 80, 25, 0);
        assert_eq!(wheel.sample(5000, 0).analog, [0.25, 0.75]);
        wheel.scroll(960, 6000, 80, 25, 0);
        let held = wheel.sample(1_000_000, 0);
        assert_eq!(held.digital, [0.0, 0.0]);
        assert_eq!(held.analog, [1.0, 0.75]);
        assert_eq!(Wheel::default().sample(1_000_000, 0).analog, [0.0, 0.0]);
    }

    #[test]
    fn opposite_notches_cross_center_and_decay_without_resurrecting_old_input() {
        let mut wheel = Wheel::default();
        wheel.scroll(120, 1000, 40, 80, 0);
        assert_eq!(wheel.sample(1000, 0).paired_analog, [0.8, 0.0]);
        wheel.scroll(-120, 2000, 40, 90, 100);
        let sample = wheel.sample(2000, 100);
        assert_eq!(sample.paired_analog, [0.0, 0.1]);
        assert_eq!(sample.analog, [0.8, 0.9]);
        assert_eq!(wheel.sample(52_000, 100).paired_analog, [0.0, 0.05]);
        assert_eq!(wheel.sample(120_000, 100).paired_analog, [0.0, 0.0]);
        wheel.scroll(-360, 121_000, 40, 90, 0);
        assert_eq!(wheel.sample(121_000, 0).paired_analog, [0.0, 1.0]);
        wheel.scroll(120, 122_000, 40, 25, 0);
        assert_eq!(wheel.sample(122_000, 0).paired_analog, [0.0, 0.75]);
    }

    #[test]
    fn changing_decay_affects_future_elapsed_time() {
        let mut wheel = Wheel::default();
        wheel.scroll(120, 1000, 20, 100, 0);
        assert_eq!(wheel.sample(100_000, 1000).analog, [1.0, 0.0]);
        assert_eq!(wheel.sample(150_000, 1000).analog, [0.5, 0.0]);
        assert_eq!(wheel.sample(250_000, 1000).analog, [0.0, 0.0]);
    }
}
