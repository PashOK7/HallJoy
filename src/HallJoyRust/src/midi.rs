// MIDI 1.0 touch engine. The Windows host owns acquisition and the output device.
#[path = "midi_observations.rs"]
mod observations;
#[cfg(feature = "portable-hid-catalog")]
#[path = "midi_desktop.rs"]
pub mod desktop;
const SPARSE: u32 = 3;
const UNRESOLVED: u32 = 4;
const MOTION_GAP_US: u64 = 50_000;
const POINTS: usize = 16;
const HEAD: usize = 4;

#[repr(C)]
#[derive(Clone, PartialEq, Eq)]
struct TouchConfig {
    version: u32,
    attack: i32,
    release: i32,
    noise: i32,
    full_speed: u32,
    speed: [u32; 5],
    level: [i32; 5],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Report {
    attacks: u64,
    sparse: u64,
    speed: u32,
    travel: u32,
    interval_us: u64,
    quality: u32,
    velocity: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MotionPoint {
    time_us: u64,
    depth: u16,
    snapshot: bool,
    timestamp_known: bool,
}

#[repr(C)]
#[derive(Clone, Default)]
struct MotionTrace {
    points: [MotionPoint; POINTS],
    count: u32,
    observations: u32,
    prior_depth: i32,
    anchor_depth: i32,
    start_depth: i32,
    trigger_depth: i32,
    prior_us: u64,
    anchor_us: u64,
    start_us: u64,
    trigger_us: u64,
    measured: bool,
    prior_timed: bool,
    gap: bool,
    reversed: bool,
    onset_depth: i32,
    end_depth: i32,
    onset_us: u64,
    end_us: u64,
    onset_known: bool,
    onset_selected: bool,
}

impl MotionTrace {
    fn add(&mut self, depth: i32, now: u64, input: &Input) {
        let index = |ordinal| {
            if ordinal < POINTS {
                ordinal
            } else {
                HEAD + (ordinal - HEAD) % (POINTS - HEAD)
            }
        };
        let count = self.count as usize;
        if count != 0 {
            let last = self.points[index(count - 1)];
            if i32::from(last.depth) == depth && last.timestamp_known == input.timestamp_known {
                return;
            }
        }
        self.points[index(count)] = MotionPoint {
            time_us: now,
            depth: depth as u16,
            snapshot: input.snapshot,
            timestamp_known: input.timestamp_known,
        };
        self.count += 1;
    }
}

#[repr(C)]
struct AttackState {
    blocked: bool,
    down: bool,
    timed: bool,
    moving: bool,
    previous_observed: bool,
    onset_known: bool,
    previous: f32,
    anchor: f32,
    onset_depth: f32,
    observed_us: u64,
    anchor_us: u64,
    onset_us: u64,
    observations: u32,
    velocity: u8,
    last: Report,
}

impl Default for AttackState {
    fn default() -> Self {
        Self {
            blocked: true,
            down: false,
            timed: false,
            moving: false,
            previous_observed: false,
            onset_known: false,
            previous: 0.0,
            anchor: 0.0,
            onset_depth: 0.0,
            observed_us: 0,
            anchor_us: 0,
            onset_us: 0,
            observations: 0,
            velocity: 0,
            last: Report::default(),
        }
    }
}

#[repr(C)]
struct Input {
    milli: i32,
    available: bool,
    snapshot: bool,
    timestamp_known: bool,
    acquired_unchanged: bool,
    depth: f32,
}

impl Input {
    fn travel_in_milli_units(&self) -> f32 {
        if self.depth >= 0.0 {
            self.depth.min(1.0) * 1000.0
        } else {
            self.milli.clamp(0, 1000) as f32
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_midi_pressure(depth: f32) -> u8 {
    (f64::from(depth.clamp(0.0, 1.0)) * 127.0).round() as u8
}

fn velocity_for_speed(speed: f64, config: &TouchConfig) -> u8 {
    if config.version == 1 {
        let travel = (speed / f64::from(config.full_speed.max(1))).clamp(0.0, 1.0) * 4.0;
        let segment = (travel as usize).min(3);
        let fraction = travel - segment as f64;
        let low = f64::from(config.level[segment]);
        let high = f64::from(config.level[segment + 1]);
        let level = low + (high - low) * fraction;
        return (1.0 + level * (126.0 / 1000.0)).round() as u8;
    }
    if speed < f64::from(config.speed[0]) {
        return 0;
    }
    let level = match config.speed.iter().position(|&point| f64::from(point) > speed) {
        Some(high) => {
            let low = high - 1;
            let fraction = (speed - f64::from(config.speed[low]))
                / f64::from(config.speed[high] - config.speed[low]);
            let level = f64::from(config.level[low]);
            level + f64::from(config.level[high] - config.level[low]) * fraction
        }
        None => f64::from(config.level[4]),
    };
    (level * (127.0 / 1000.0)).round() as u8
}

fn observe(
    key: &mut AttackState,
    config: &TouchConfig,
    now: u64,
    input: &Input,
    sparse: &mut u64,
    mut trace: Option<&mut MotionTrace>,
) -> bool {
    let depth = input.travel_in_milli_units();
    let release = config.release as f32;
    if !input.available || (key.timed && input.timestamp_known && now < key.observed_us) {
        *key = AttackState::default();
        if let Some(trace) = trace {
            *trace = MotionTrace::default();
        }
        if input.available && depth <= release {
            key.blocked = false;
            key.previous = depth;
            key.anchor = key.previous;
        }
        return false;
    }

    if key.blocked {
        if let Some(trace) = trace.as_deref_mut() {
            *trace = MotionTrace::default();
        }
        if depth > release {
            return false;
        }
        key.blocked = false;
        key.previous = depth;
        key.anchor = depth;
    }

    if key.down {
        if depth <= release {
            if let Some(trace) = trace {
                *trace = MotionTrace::default();
                trace.add(depth.round() as i32, now, input);
            }
            key.down = false;
            key.moving = false;
            key.observations = 0;
            key.onset_known = false;
            key.previous_observed = input.acquired_unchanged && input.timestamp_known;
            key.previous = depth;
            key.anchor = depth;
            key.observed_us = now;
            key.anchor_us = now;
            key.timed = input.timestamp_known;
        }
        return true;
    }

    if let Some(trace) = trace.as_deref_mut() {
        trace.add(depth.round() as i32, now, input);
    }
    let rising = depth > key.previous;
    let significant = depth - key.previous >= config.noise.max(1) as f32;
    let reversed = key.previous - depth > config.noise as f32;
    let gap = key.timed && now.saturating_sub(key.observed_us) > MOTION_GAP_US;
    if reversed || gap {
        key.moving = false;
        key.observations = 0;
        key.onset_known = false;
    }
    let (prior_depth, prior_us, prior_timed) = (key.previous, key.observed_us, key.timed);
    if significant {
        if key.moving {
            key.observations += 1;
        } else {
            key.onset_depth = prior_depth;
            key.onset_us = prior_us;
            key.onset_known = key.previous_observed
                && prior_timed
                && !gap
                && input.timestamp_known
                && now > prior_us;
            key.anchor = depth;
            key.anchor_us = now;
            key.moving = true;
            key.observations = 1;
        }
    }

    if rising && depth >= config.attack as f32 {
        let measured = key.observations >= 2 && now > key.anchor_us && input.timestamp_known;
        // A clipped first observation may hide a faster part of the stroke.
        let onset_selected = measured && key.onset_known && {
            let onset = f64::from(key.anchor - key.onset_depth);
            let tail = f64::from(depth - key.anchor);
            onset > tail
                && onset / (key.anchor_us - key.onset_us) as f64
                    > tail / (now - key.anchor_us) as f64
        };
        let (start, start_us, end, end_us) = if onset_selected {
            (key.onset_depth, key.onset_us, key.anchor, key.anchor_us)
        } else if measured {
            (key.anchor, key.anchor_us, depth, now)
        } else {
            (prior_depth, prior_us, depth, now)
        };
        let interval_known =
            input.timestamp_known && (measured || prior_timed) && end_us > start_us;
        let elapsed = if interval_known { end_us - start_us } else { 1 };
        let distance = f64::from((end - start).max(0.0));
        let speed = distance * 1_000_000.0 / elapsed as f64;
        if let Some(trace) = trace {
            trace.prior_depth = prior_depth.round() as i32;
            trace.prior_us = prior_us;
            trace.prior_timed = prior_timed;
            trace.anchor_depth = key.anchor.round() as i32;
            trace.anchor_us = key.anchor_us;
            trace.start_depth = start.round() as i32;
            trace.start_us = if interval_known { start_us } else { 0 };
            trace.trigger_depth = depth.round() as i32;
            trace.trigger_us = now;
            trace.observations = key.observations;
            trace.measured = measured;
            trace.gap = gap;
            trace.reversed = reversed;
            trace.onset_depth = key.onset_depth.round() as i32;
            trace.onset_us = key.onset_us;
            trace.onset_known = key.onset_known;
            trace.onset_selected = onset_selected;
            trace.end_depth = end.round() as i32;
            trace.end_us = end_us;
        }
        let speed = speed.min(1_000_000_000.0);
        let quality = if !interval_known {
            UNRESOLVED
        } else if !measured || gap {
            SPARSE
        } else if input.snapshot {
            2
        } else {
            1
        };
        let curve_speed = if quality >= SPARSE {
            *sparse += 1;
            f64::INFINITY
        } else {
            speed
        };
        key.velocity = velocity_for_speed(curve_speed, config);
        key.last = Report {
            speed: speed.round() as u32,
            travel: distance.round() as u32,
            interval_us: if interval_known { elapsed } else { 0 },
            quality,
            velocity: u32::from(key.velocity),
            ..Report::default()
        };
        key.down = true;
    }
    // Consumer wakes without motion cannot create a new anchor.
    if significant || reversed || !key.timed || depth <= release {
        key.previous = depth;
        key.observed_us = now;
        key.timed = input.timestamp_known;
        key.previous_observed = input.acquired_unchanged && input.timestamp_known;
    }
    true
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_midi_velocity(speed: u32, config: *const TouchConfig) -> u8 {
    // The host passes a live configuration for the duration of this call.
    unsafe { config.as_ref() }.map_or(0, |config| velocity_for_speed(f64::from(speed), config))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_midi_observe(
    key: *mut AttackState,
    config: *const TouchConfig,
    now: u64,
    input: *const Input,
    sparse: *mut u64,
    trace: *mut MotionTrace,
) -> bool {
    // All non-null pointers are live, distinct host objects of the repr(C) types above.
    let (Some(key), Some(config), Some(input), Some(sparse)) = (unsafe {
        (
            key.as_mut(),
            config.as_ref(),
            input.as_ref(),
            sparse.as_mut(),
        )
    }) else {
        return false;
    };
    observe(key, config, now, input, sparse, unsafe { trace.as_mut() })
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Note {
    velocity: u8,
    pressure: u8,
}

#[repr(C)]
#[derive(Default)]
struct NoteUpdate {
    edge: u32,
    pressure: u32,
}

pub(crate) fn message(status: u32, address: u32, value: u8) -> u32 {
    (status | (address / 128)) | ((address % 128) << 8) | (u32::from(value) << 16)
}

fn render_note(address: u32, old: &Note, desired: &mut Note, depth_pressure: bool) -> NoteUpdate {
    let edge = match (old.velocity, desired.velocity) {
        (0, 0) => 0,
        (_, 0) => message(0x80, address, 0),
        (0, velocity) => message(0x90, address, velocity),
        (velocity, _) => {
            desired.velocity = velocity;
            0
        }
    };
    let pressure = if depth_pressure
        && desired.velocity != 0
        && (old.velocity == 0 || old.pressure != desired.pressure)
    {
        message(0xA0, address, desired.pressure)
    } else {
        0
    };
    NoteUpdate { edge, pressure }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_midi_render_note(
    address: u32,
    old: *const Note,
    desired: *mut Note,
    depth_pressure: bool,
    update: *mut NoteUpdate,
) {
    // All non-null pointers are live, distinct host objects.
    if let (Some(old), Some(desired), Some(update)) =
        unsafe { (old.as_ref(), desired.as_mut(), update.as_mut()) }
    {
        *update = render_note(address, old, desired, depth_pressure);
    }
}

#[cfg(test)]
mod precision_tests {
    use super::*;

    #[test]
    fn sparse_and_unresolved_attacks_use_curve_end() {
        let config = TouchConfig {
            version: 2,
            attack: 200,
            release: 50,
            noise: 2,
            full_speed: 70_000,
            speed: [0, 10_000, 30_000, 50_000, 70_000],
            level: [0, 100, 300, 450, 600],
        };
        let input = |depth, timestamp_known| Input {
            milli: 0,
            available: true,
            snapshot: false,
            timestamp_known,
            acquired_unchanged: false,
            depth,
        };
        for timestamp_known in [true, false] {
            let mut key = AttackState::default();
            let mut sparse = 0;
            observe(&mut key, &config, 1000, &input(0.0, true), &mut sparse, None);
            observe(&mut key, &config, 101_000, &input(0.7, timestamp_known), &mut sparse, None);
            assert_eq!(key.last.quality, if timestamp_known { SPARSE } else { UNRESOLVED });
            if timestamp_known {
                assert_eq!(key.last.interval_us, 100_000);
                assert_eq!(key.last.speed, 7000);
            }
            assert_eq!(key.velocity, 76);
            assert_eq!(sparse, 1);
            observe(&mut key, &config, 102_000, &input(0.0, true), &mut sparse, None);
            assert!(!key.down);
        }

        let mut key = AttackState::default();
        let mut sparse = 0;
        for (now, depth) in [(1000, 0.0), (6000, 0.1), (16_000, 0.2)] {
            observe(&mut key, &config, now, &input(depth, true), &mut sparse, None);
        }
        assert_eq!(key.last.speed, 10_000);
        assert_eq!(key.velocity, 13);
        assert_eq!(sparse, 0);
    }

    #[test]
    fn stroke_velocity_can_distinguish_two_depths_inside_one_permille_bucket() {
        let config = TouchConfig {
            version: 2,
            attack: 150,
            release: 40,
            noise: 1,
            full_speed: 70_000,
            speed: [0, 59_500, 60_000, 60_500, 61_000],
            level: [0, 0, 500, 1000, 1000],
        };
        let ends = [0.1598_f32, 0.1602_f32];
        assert_eq!(ends.map(|depth| (depth * 1000.0).round()), [160.0; 2]);
        let velocities = ends.map(|end| {
            let mut key = AttackState::default();
            let mut sparse = 0;
            for (now, depth) in [(1000, 0.0), (2000, 0.1), (3000, end)] {
                let input = Input {
                    milli: 0,
                    available: true,
                    snapshot: false,
                    timestamp_known: true,
                    acquired_unchanged: false,
                    depth,
                };
                observe(&mut key, &config, now, &input, &mut sparse, None);
            }
            assert_eq!(key.last.interval_us, 1000);
            key.velocity
        });
        assert!(velocities[0] < velocities[1]);
    }
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<TouchConfig>() == 60);
    assert!(std::mem::size_of::<Input>() == 12);
    assert!(std::mem::size_of::<AttackState>() == 96);
    assert!(std::mem::offset_of!(AttackState, last) == 56);
    assert!(std::mem::size_of::<MotionTrace>() == 352);
    assert!(std::mem::offset_of!(MotionTrace, onset_us) == 328);
};
