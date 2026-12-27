// One event loop for all pointer adapters. Native readers report ordered
// button/wheel edges and relative counts. They never integrate a stick,
// publish values to the mixer or own the lifetime of a profile.
#[derive(Clone, Copy)]
struct PollRequest {
    active: bool,
    reset: bool,
    held: u8,
}

#[derive(Default)]
struct Reading {
    counts: [i32; 2],
    connected: bool,
    reset: bool,
    denied: bool,
    failed: bool,
}

trait PointerSource {
    // Copy only the OS registration/filter inputs. No I/O under this lock.
    fn synchronize(&mut self, _mixer: &Mixer) {}
    fn read(&mut self, request: PollRequest, reports: &mut Vec<(u8, i32)>) -> Reading;
    fn wait(&mut self, timer: Option<Duration>);
}

#[derive(Default)]
struct PointerState {
    motion: Motion,
    wheel: Wheel,
    held: u8,
    generation: Generation,
    epoch: u32,
}

#[derive(Clone, Copy)]
struct PointerPlan {
    settings: MouseSettings,
    stick: Option<halljoy_mapping::mouse_speed::MouseStickSettings>,
    generation: Generation,
    epoch: u32,
    active: bool,
}

impl PointerState {
    fn begin(&mut self, plan: PointerPlan) -> PollRequest {
        let reset = plan.epoch != self.epoch;
        if reset || !plan.active {
            *self = Self { epoch: plan.epoch, ..Self::default() };
        }
        self.generation.synchronize(plan.generation, &mut self.motion, &mut self.wheel);
        PollRequest { active: plan.active, reset, held: self.held }
    }

    fn process(
        &mut self, plan: PointerPlan, reading: Reading, reports: &[(u8, i32)],
        time: impl Fn() -> u64, mut send: impl FnMut(Sample),
    ) -> Option<Duration> {
        let PointerPlan { settings, stick, generation, epoch, active } = plan;
        if reading.reset || !reading.connected {
            self.wheel = Wheel::default();
            self.motion = Motion::default();
            self.held = 0;
        }
        let sample = Sample { epoch, generation, denied: active && reading.denied, ..Default::default() };
        if !active || !reading.connected {
            send(sample);
            return None;
        }
        if stick.is_some() {
            for (counter, delta) in self.motion.counts.iter_mut().zip(reading.counts) {
                *counter = counter.saturating_add(delta);
            }
        }
        let values = |mask: u8, wheel: &mut Wheel| MouseValues {
            buttons: std::array::from_fn(|i| mask & (1 << i) != 0),
            wheel: wheel.sample(time(), settings.decay),
        };
        for &(buttons, scroll) in reports {
            self.held = buttons;
            self.wheel.scroll(scroll, time(), settings.press_ms, settings.step, settings.decay);
            send(Sample {
                bindings: Some(values(buttons, &mut self.wheel)),
                motion: self.motion.motion,
                ..sample
            });
        }
        let moving = self.motion.sample(stick, &time);
        let value = values(self.held, &mut self.wheel);
        let settling = value.wheel.digital.iter().any(|&v| v > 0.0)
            || (settings.decay != 0 && value.wheel.analog.iter().any(|&v| v > 0.0));
        send(Sample { bindings: Some(value), motion: self.motion.motion, ..sample });
        if moving { Some(Duration::from_millis(1)) }
        else if settling { Some(Duration::from_millis(5)) }
        else { None }
    }
}

fn run_source(output: Output, mut source: impl PointerSource) {
    let origin = Instant::now();
    let time = || origin.elapsed().as_micros() as u64;
    let mut state = PointerState { epoch: EPOCH.load(Relaxed), ..Default::default() };
    let mut reports = Vec::with_capacity(256);
    let mut previous = Sample::default();
    while !STOP.load(Relaxed) {
        let Ok((plan, last_error)) = with_mixer(&output, |m| {
            let state = m.desktop.as_ref().unwrap();
            let wanted = |p: &GamepadProfile| p.has_mouse_bindings() || p.mouse_stick().is_some();
            let active = !PAUSE.load(Relaxed) && (state.mouse_settings.visible || wanted(&m.profile)
                || state.pending.as_ref().is_some_and(|(p, _)| wanted(p)));
            source.synchronize(m);
            Ok((PointerPlan {
                settings: state.mouse_settings,
                stick: m.profile.mouse_stick(),
                generation: state.mouse_generation,
                epoch: EPOCH.load(Relaxed),
                active,
            }, state.mouse_filter_error))
        }) else { break };
        reports.clear();
        let reading = source.read(state.begin(plan), &mut reports);
        if reading.failed != last_error {
            let _ = with_mixer(&output, |m| {
                let state = m.desktop.as_mut().unwrap();
                state.mouse_filter_error = reading.failed;
                state.invalidate();
                Ok(())
            });
        }
        let timer = state.process(plan, reading, &reports, time, |sample| {
            if previous != sample {
                publish(&output, sample);
                previous = sample;
            }
        });
        source.wait(timer);
    }
}

#[cfg(test)]
mod pointer_stream_tests {
    use super::*;
    #[test]
    fn short_taps_survive_one_batch_and_old_input_cannot_survive_pause_or_unplug() {
        let mut state = PointerState::default();
        let mut plan = PointerPlan {
            active: true, settings: MouseSettings { decay: 0, ..Default::default() },
            generation: Generation::default(), epoch: 0, stick: None,
        };
        let attached = || Reading { connected: true, ..Default::default() };
        state.begin(plan);
        let mut edges = Vec::new();
        state.process(plan, attached(), &[(1, 120), (0, 0), (2, 0)], || 100, |event| {
            let values = event.bindings.unwrap();
            edges.push((values.buttons[0], values.buttons[1]));
        });
        assert_eq!(&edges[..3], &[(true, false), (false, false), (false, true)]);
        plan.generation.invalidate(false, true);
        assert_eq!(state.begin(plan).held, 2);
        state.process(plan, attached(), &[], || 200, |e| {
            let v = e.bindings.unwrap();
            assert!(v.buttons[1]);
            assert_eq!(v.wheel.analog, [0.; 2]);
        });
        state.process(plan, Reading::default(), &[(1, 120)], || 220, |e| assert!(e.bindings.is_none()));
        assert_eq!(state.begin(plan).held, 0);
        state.process(plan, attached(), &[(4, -120)], || 250, |_| {});
        plan.epoch += 1;
        plan.active = false;
        let request = state.begin(plan);
        assert!(request.reset && !request.active && request.held == 0);
        assert!(state.process(plan, attached(), &[(1, 120)], || 300, |e| assert!(e.bindings.is_none())).is_none());
    }
}
