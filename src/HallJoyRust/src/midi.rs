// MIDI 1.0 touch engine. The Windows host owns acquisition and the output device.
#[path = "midi_observations.rs"]
mod observations;
const SPARSE: u32 = 3;
const UNRESOLVED: u32 = 4;
const MOTION_GAP_US: u64 = 50_000;
const POINTS: usize = 16;
const HEAD: usize = 4;

#[repr(C)]
struct TouchConfig {
    version: u32,
    attack: i32,
    release: i32,
    noise: i32,
    full_speed: u32,
    speed: [u32; 5],
    level: [i32; 5],
    limited_sample_velocity: u32,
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
#[derive(Default)]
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
    previous: i32,
    anchor: i32,
    onset_depth: i32,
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
            previous: 0,
            anchor: 0,
            onset_depth: 0,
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
}

fn velocity_for_speed(speed: u32, config: &TouchConfig) -> u8 {
    if config.version == 1 {
        let reference = u64::from(config.full_speed.max(1));
        let normalized = ((u64::from(speed) * 1000 + reference / 2) / reference).min(1000);
        let segment = (normalized / 250).min(3) as usize;
        let offset = normalized as i32 - segment as i32 * 250;
        let low = config.level[segment];
        let high = config.level[segment + 1];
        let level = low + ((high - low) * offset + 125) / 250;
        return (1 + (level * 126 + 500) / 1000) as u8;
    }
    if speed < config.speed[0] {
        return 0;
    }
    let level = match config.speed.iter().position(|&point| point > speed) {
        Some(high) => {
            let low = high - 1;
            let width = u64::from(config.speed[high] - config.speed[low]);
            let offset = u64::from(speed - config.speed[low]);
            let rise = i64::from(config.level[high]) - i64::from(config.level[low]);
            i64::from(config.level[low])
                + (rise * offset as i64 + (width / 2) as i64) / width as i64
        }
        None => i64::from(config.level[4]),
    };
    ((level * 127 + 500) / 1000) as u8
}

fn observe(
    key: &mut AttackState,
    config: &TouchConfig,
    now: u64,
    input: &Input,
    sparse: &mut u64,
    mut trace: Option<&mut MotionTrace>,
) -> bool {
    if !input.available || (key.timed && input.timestamp_known && now < key.observed_us) {
        *key = AttackState::default();
        if let Some(trace) = trace {
            *trace = MotionTrace::default();
        }
        if input.available && input.milli.clamp(0, 1000) <= config.release {
            key.blocked = false;
            key.previous = input.milli.clamp(0, 1000);
            key.anchor = key.previous;
        }
        return false;
    }

    let depth = input.milli.clamp(0, 1000);
    if key.blocked {
        if let Some(trace) = trace.as_deref_mut() {
            *trace = MotionTrace::default();
        }
        if depth > config.release {
            return false;
        }
        key.blocked = false;
        key.previous = depth;
        key.anchor = depth;
    }

    if key.down {
        if depth <= config.release {
            if let Some(trace) = trace {
                *trace = MotionTrace::default();
                trace.add(depth, now, input);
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
        trace.add(depth, now, input);
    }
    let rising = depth > key.previous;
    let significant = depth - key.previous >= config.noise.max(1);
    let reversed = key.previous - depth > config.noise;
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

    if rising && depth >= config.attack {
        let measured = key.observations >= 2 && now > key.anchor_us && input.timestamp_known;
        // A clipped first observation may hide a faster part of the stroke.
        let onset_selected = measured && key.onset_known && {
            let onset = (key.anchor - key.onset_depth) as u64;
            let tail = (depth - key.anchor) as u64;
            onset > tail
                && onset * 1_000_000 / (key.anchor_us - key.onset_us)
                    > tail * 1_000_000 / (now - key.anchor_us)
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
        let distance = (end - start).max(0) as u32;
        let speed = (u64::from(distance) * 1_000_000 + elapsed / 2) / elapsed;
        if let Some(trace) = trace {
            trace.prior_depth = prior_depth;
            trace.prior_us = prior_us;
            trace.prior_timed = prior_timed;
            trace.anchor_depth = key.anchor;
            trace.anchor_us = key.anchor_us;
            trace.start_depth = start;
            trace.start_us = if interval_known { start_us } else { 0 };
            trace.trigger_depth = depth;
            trace.trigger_us = now;
            trace.observations = key.observations;
            trace.measured = measured;
            trace.gap = gap;
            trace.reversed = reversed;
            trace.onset_depth = key.onset_depth;
            trace.onset_us = key.onset_us;
            trace.onset_known = key.onset_known;
            trace.onset_selected = onset_selected;
            trace.end_depth = end;
            trace.end_us = end_us;
        }
        let speed = speed.min(1_000_000_000) as u32;
        let quality = if !interval_known {
            UNRESOLVED
        } else if !measured || gap {
            SPARSE
        } else if input.snapshot {
            2
        } else {
            1
        };
        let limited = quality >= SPARSE;
        if limited {
            *sparse += 1;
        }
        key.velocity = if limited && config.limited_sample_velocity != 0 {
            config.limited_sample_velocity as u8
        } else {
            velocity_for_speed(speed, config)
        };
        key.last = Report {
            speed,
            travel: distance,
            interval_us: if interval_known { elapsed } else { 0 },
            quality,
            velocity: u32::from(key.velocity),
            ..Report::default()
        };
        key.down = true;
    }
    // Consumer wakes without motion cannot create a new anchor.
    if significant || reversed || !key.timed || depth <= config.release {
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
    unsafe { config.as_ref() }.map_or(0, |config| velocity_for_speed(speed, config))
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

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<TouchConfig>() == 64);
    assert!(std::mem::size_of::<Input>() == 8);
    assert!(std::mem::size_of::<AttackState>() == 96);
    assert!(std::mem::offset_of!(AttackState, last) == 56);
    assert!(std::mem::size_of::<MotionTrace>() == 352);
    assert!(std::mem::offset_of!(MotionTrace, onset_us) == 328);
};
