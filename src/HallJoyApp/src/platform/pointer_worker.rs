pub(super) fn run(output: Output, wake: input_wake::Wake) {
    let source = wake.install();
    let origin = Instant::now();
    let time = || origin.elapsed().as_micros() as u64;
    let mut pointer: Option<Pointer> = None;
    let mut tap: Option<Tap<Buttons>> = None;
    let mut retry = origin;
    let mut tap_retry = origin;
    let mut epoch = EPOCH.load(Relaxed);
    let mut generation = Generation::default();
    let mut motion = Motion::default();
    let mut wheel = Wheel::default();
    let mut reports = Vec::with_capacity(256);
    let mut held = 0u8;
    let mut previous = Sample::default();
    let mut send = |sample| {
        if previous != sample {
            publish(&output, sample);
            previous = sample;
        }
    };
    while !STOP.load(Relaxed) {
        let Ok((settings, bound, stick, next, mask, last_error)) = with_mixer(&output, |m| {
            let state = m.desktop.as_ref().unwrap();
            let wanted = |p: &GamepadProfile| p.has_mouse_bindings() || p.mouse_stick().is_some();
            let bound =
                wanted(&m.profile) || state.pending.as_ref().is_some_and(|(p, _)| wanted(p));
            // Windows resolves ownership at the instant of the native event.
            let mask = if (!cfg!(windows) && state.filter_focus) || state.pending.is_some() {
                0
            } else {
                filter::Policy::active(m).mouse
            };
            Ok((
                state.mouse_settings,
                bound,
                m.profile.mouse_stick(),
                state.mouse_generation,
                mask,
                state.mouse_filter_error,
            ))
        }) else {
            break;
        };
        let current = EPOCH.load(Relaxed);
        let active = !PAUSE.load(Relaxed) && (bound || settings.visible || stick.is_some());
        if !active || current != epoch {
            #[cfg(windows)]
            if let Some(t) = &tap {
                t.state().mask = 0;
                t.state().discard();
            }
            pointer = None;
            held = 0;
            epoch = current;
            retry = Instant::now();
            wheel = Wheel::default();
            motion = Motion::default();
        }
        generation.synchronize(next, &mut motion, &mut wheel);
        if active && pointer.is_none() && Instant::now() >= retry {
            pointer = Pointer::open().ok();
            retry = Instant::now() + Duration::from_secs(2);
        }
        reports.clear();
        if let Some(raw) = &mut pointer {
            match raw.drain(&mut reports) {
                Ok((counts, removed)) => {
                    if removed {
                        motion = Motion::default();
                        wheel = Wheel::default();
                    }
                    if stick.is_some() {
                        for i in 0..2 {
                            motion.counts[i] = motion.counts[i].saturating_add(counts[i]);
                        }
                    }
                }
                Err(_) => {
                    pointer = None;
                    motion = Motion::default();
                    wheel = Wheel::default();
                    held = 0;
                }
            }
        }
        #[cfg(windows)]
        if pointer.is_none() && let Some(t) = &tap {
            // The raw sink goes away on pause. Keep pumping just the existing
            // hook to finish any swallowed presses, without publishing input.
            t.state().mask = 0;
            raw::drain(|_| {});
            t.state().discard();
        }
        // Opening an empty manager is successful too. Only filter once
        // a real mouse report is reaching this worker.
        let receiving = pointer.as_mut().is_some_and(Pointer::receiving);
        let mask = if receiving { mask } else { 0 };
        if tap.as_ref().is_some_and(|t| !t.enabled()) {
            tap = None;
            tap_retry = Instant::now() + Duration::from_secs(2);
        }
        if mask != 0 && tap.is_none() && Instant::now() >= tap_retry {
            let down = reports.last().map_or(held, |&(buttons, _)| buttons);
            let initial = Buttons::new(mask, down);
            #[cfg(windows)]
            let initial = {
                let mut initial = initial;
                initial.arm(wake.clone());
                initial
            };
            tap = Tap::install(initial).ok();
            tap_retry = Instant::now() + Duration::from_secs(2);
        }
        if let Some(t) = &tap {
            t.state().mask = mask;
        }
        if mask == 0
            && tap
                .as_ref()
                .is_some_and(|t| t.state().held == 0 || (!cfg!(windows) && !receiving))
        {
            tap = None;
        }
        let failed = mask != 0 && tap.is_none();
        if failed != last_error {
            let _ = with_mixer(&output, |m| {
                let state = m.desktop.as_mut().unwrap();
                state.mouse_filter_error = failed;
                state.invalidate();
                Ok(())
            });
        }
        if pointer.is_none() {
            send(Sample {
                denied: active,
                epoch,
                generation,
                ..Sample::default()
            });
            source.wait(Duration::from_millis(if active { 250 } else { 500 }));
            continue;
        }
        let sample = |mask: u8, wheel: &mut Wheel| MouseValues {
            buttons: std::array::from_fn(|i| mask & (1 << i) != 0),
            wheel: wheel.sample(time(), settings.decay),
        };
        for &(buttons, scroll) in &reports {
            held = buttons;
            wheel.scroll(
                scroll,
                time(),
                settings.press_ms,
                settings.step,
                settings.decay,
            );
            send(Sample {
                bindings: Some(sample(held, &mut wheel)),
                motion: motion.motion,
                denied: false,
                epoch,
                generation,
            });
        }
        let moving = motion.sample(stick, time);
        let values = sample(held, &mut wheel);
        let settling = values.wheel.digital.iter().any(|&v| v > 0.0)
            || (settings.decay != 0 && values.wheel.analog.iter().any(|&v| v > 0.0));
        send(Sample {
            bindings: Some(values),
            motion: motion.motion,
            denied: false,
            epoch,
            generation,
        });
        source.wait(Duration::from_millis(if moving {
            1
        } else if settling {
            5
        } else {
            250
        }));
    }
}
