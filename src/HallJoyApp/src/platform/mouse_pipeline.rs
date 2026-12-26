// Shared motion clock and publication path for the native desktop adapters.
use halljoy_mapping::{
    gamepad_profile::MouseValues,
    mouse_speed::MouseSpeed,
    mouse_wheel::Wheel,
};

pub use halljoy_mapping::settings_pages::Wheel as MouseSettings;

#[derive(Clone, Copy, Default, PartialEq)]
pub struct MouseMotion {
    pub axes: [f32; 2],
    pub graph: [f32; 3],
}

// Scroll accumulation is independent of stick displacement. A profile change
// invalidates both. Editing one route must preserve the other.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Generation {
    motion: u32,
    wheel: u32,
}

impl Generation {
    pub(super) fn invalidate(&mut self, motion: bool, wheel: bool) {
        if motion { self.motion = self.motion.wrapping_add(1); }
        if wheel { self.wheel = self.wheel.wrapping_add(1); }
    }

    fn synchronize(&mut self, next: Self, motion: &mut Motion, wheel: &mut Wheel) {
        if self.motion != next.motion { *motion = Motion::default(); }
        if self.wheel != next.wheel { *wheel = Wheel::default(); }
        *self = next;
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Sample {
    bindings: Option<MouseValues>,
    motion: MouseMotion,
    denied: bool,
    epoch: u32,
    generation: Generation,
}

fn publish(output: &Output, sample: Sample) {
    let _ = with_mixer(output, |mixer| {
        let state = mixer.desktop.as_mut().unwrap();
        if STOP.load(Relaxed) || sample.epoch != EPOCH.load(Relaxed)
            || sample.generation != state.mouse_generation
        {
            return Ok(());
        }
        let (bindings, motion) = if PAUSE.load(Relaxed) {
            (None, MouseMotion::default())
        } else {
            (sample.bindings, sample.motion)
        };
        let visual_change = state.mouse_denied != sample.denied
            || (state.mouse_motion_visible && state.mouse_motion != motion)
            || (state.mouse != bindings && state.mouse_settings.visible
                && state.mouse.map(|value| mixer.profile.mouse_preview(&value))
                    != bindings.map(|value| mixer.profile.mouse_preview(&value)));
        if visual_change { state.invalidate(); }
        state.mouse_denied = sample.denied;
        let output_changed = state.mouse != bindings || state.mouse_motion.axes != motion.axes;
        state.mouse = bindings;
        state.mouse_motion = motion;
        if output_changed {
            mixer.refresh()?;
        }
        Ok(())
    });
}


#[derive(Default)]
struct Motion {
    counts: [i32; 2],
    last: u64,
    speed: Option<MouseSpeed>,
    motion: MouseMotion,
}

impl Motion {
    fn sample(&mut self, stick: Option<halljoy_mapping::mouse_speed::MouseStickSettings>, time: impl FnOnce() -> u64) -> bool {
        let mut motion_active = false;
        if let Some(settings) = stick {
            let now = time();
            if self.counts != [0; 2] || self.speed.as_ref().is_some_and(MouseSpeed::is_settling) {
                let speed = self.speed.get_or_insert_with(MouseSpeed::default);
                if !speed.is_settling() && now.saturating_sub(self.last) > 1000 {
                    // Establish the idle baseline before applying the first report of a burst.
                    speed.sample(now.saturating_sub(1000), [0; 2], settings.speed);
                }
                if now.saturating_sub(self.last) >= 1000 {
                    let stick = speed.sample(now, std::mem::take(&mut self.counts), settings.speed);
                    self.motion = MouseMotion {
                        axes: [stick.x, stick.y],
                        graph: speed.motion(),
                    };
                    self.last = now;
                }
                motion_active = self.counts != [0; 2] || speed.is_settling();
            }
        }
        motion_active
    }
}

include!("pointer_worker.rs");
