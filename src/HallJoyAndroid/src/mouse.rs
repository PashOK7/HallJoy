//! Android feeds NativeActivity motion events into the desktop mouse engine.
//! Poll only the wake fd when motion has settled and the wheel is at rest.
use super::*;
use crate::events::{Batch, Pointers};
include!("../../HallJoyApp/src/platform/mouse_pipeline.rs");

pub(super) fn run(output: Output, wake: input_wake::Wake, pointer: Arc<Mutex<Pointers>>) {
    let origin = Instant::now();
    let time = || origin.elapsed().as_micros() as u64;
    let mut epoch = EPOCH.load(Relaxed);
    let mut generation = Generation::default();
    let mut motion = Motion::default();
    let mut wheel = Wheel::default();
    let mut held = 0;
    let mut last = Sample::default();
    let mut batch = Batch::default();
    let mut descriptors = Vec::with_capacity(1);
    let mut send = |sample| {
        if last != sample {
            publish(&output, sample);
            last = sample;
        }
    };
    while !STOP.load(Relaxed) {
        let Ok((settings, bound, stick, next)) = with_mixer(&output, |m| {
            let state = m.desktop.as_ref().unwrap();
            let wanted = |p: &GamepadProfile| p.has_mouse_bindings() || p.mouse_stick().is_some();
            let bound =
                wanted(&m.profile) || state.pending.as_ref().is_some_and(|(p, _)| wanted(p));
            Ok((
                state.mouse_settings,
                bound,
                m.profile.mouse_stick(),
                state.mouse_generation,
            ))
        }) else {
            break;
        };
        let current = EPOCH.load(Relaxed);
        let active = !PAUSE.load(Relaxed) && (bound || settings.visible || stick.is_some());
        pointer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(&mut batch);
        if !active || current != epoch || batch.reset {
            epoch = current;
            motion = Motion::default();
            wheel = Wheel::default();
            held = 0;
        }
        generation.synchronize(next, &mut motion, &mut wheel);
        let mut timeout = -1;
        if active {
            if stick.is_some() {
                for i in 0..2 {
                    motion.counts[i] = motion.counts[i].saturating_add(batch.counts[i]);
                }
            }
            let values = |mask: u8, wheel: &mut Wheel| MouseValues {
                buttons: std::array::from_fn(|i| mask & (1 << i) != 0),
                wheel: wheel.sample(time(), settings.decay),
            };
            for &(mask, scroll) in &batch.transitions {
                held = mask;
                wheel.scroll(
                    scroll,
                    time(),
                    settings.press_ms,
                    settings.step,
                    settings.decay,
                );
                send(Sample {
                    bindings: Some(values(held, &mut wheel)),
                    motion: motion.motion,
                    epoch,
                    generation,
                    denied: false,
                });
            }
            let moving = motion.sample(stick, time);
            let value = values(held, &mut wheel);
            let settling = value.wheel.digital.iter().any(|&v| v > 0.)
                || (settings.decay != 0 && value.wheel.analog.iter().any(|&v| v > 0.));
            send(Sample {
                bindings: Some(value),
                motion: motion.motion,
                epoch,
                generation,
                denied: false,
            });
            if moving {
                timeout = 1;
            } else if settling {
                timeout = 5;
            }
        } else {
            send(Sample {
                epoch,
                generation,
                ..Sample::default()
            });
        }
        descriptors.clear();
        wake.wait(&mut descriptors, timeout);
    }
}
