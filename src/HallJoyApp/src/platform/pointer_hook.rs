// Native hook lifetime and event pumps. This adapter does no mapping,
// scrolling, motion integration, profile selection or output publication.
struct HookSource<'a> {
    #[cfg(windows)]
    wake: &'a input_wake::Wake,
    #[cfg(target_os = "macos")]
    signal: input_wake::Installed<'a>,
    pointer: Option<Pointer>,
    tap: Option<Tap<Buttons>>,
    mask: u8,
    retry: Instant,
    tap_retry: Instant,
}

pub(super) fn run(output: Output, wake: input_wake::Wake) {
    let now = Instant::now();
    run_source(output, HookSource {
        #[cfg(windows)]
        wake: &wake,
        #[cfg(target_os = "macos")]
        signal: wake.install(),
        pointer: None, tap: None, mask: 0, retry: now, tap_retry: now,
    });
}

impl PointerSource for HookSource<'_> {
    fn synchronize(&mut self, mixer: &Mixer) {
        let state = mixer.desktop.as_ref().unwrap();
        // Windows resolves ownership at the instant of the native event.
        self.mask = if state.pending.is_some() || (!cfg!(windows) && state.filter_focus) {
            0
        } else {
            filter::Policy::active(mixer).mouse
        };
    }

    fn read(&mut self, request: PollRequest, reports: &mut Vec<(u8, i32)>) -> Reading {
        if request.reset || !request.active {
            #[cfg(windows)]
            if let Some(t) = &self.tap {
                t.state().mask = 0;
                t.state().discard();
            }
            self.pointer = None;
            self.retry = Instant::now();
        }
        if request.active && self.pointer.is_none() && Instant::now() >= self.retry {
            self.pointer = Pointer::open().ok();
            self.retry = Instant::now() + Duration::from_secs(2);
        }
        let mut reading = Reading::default();
        if let Some(raw) = &mut self.pointer {
            match raw.drain(reports) {
                Ok((counts, removed)) => {
                    reading.counts = counts;
                    reading.reset = removed;
                    reading.connected = true;
                }
                Err(_) => {
                    self.pointer = None;
                    reports.clear();
                }
            }
        }
        #[cfg(windows)]
        if self.pointer.is_none() && let Some(t) = &self.tap {
            // Complete any swallowed presses after the raw sink has gone.
            t.state().mask = 0;
            raw::drain(|_| {});
            t.state().discard();
        }
        let receiving = self.pointer.as_mut().is_some_and(Pointer::receiving);
        let mask = if receiving { self.mask } else { 0 };
        if self.tap.as_ref().is_some_and(|t| !t.enabled()) {
            self.tap = None;
            self.tap_retry = Instant::now() + Duration::from_secs(2);
        }
        if mask != 0 && self.tap.is_none() && Instant::now() >= self.tap_retry {
            let down = reports.last().map_or(request.held, |&(buttons, _)| buttons);
            let initial = Buttons::new(mask, down);
            #[cfg(windows)]
            let initial = {
                let mut initial = initial;
                initial.arm(self.wake.clone());
                initial
            };
            self.tap = Tap::install(initial).ok();
            self.tap_retry = Instant::now() + Duration::from_secs(2);
        }
        if let Some(t) = &self.tap { t.state().mask = mask; }
        if mask == 0 && self.tap.as_ref().is_some_and(|t|
            t.state().held == 0 || (!cfg!(windows) && !receiving)) {
            self.tap = None;
        }
        reading.failed = mask != 0 && self.tap.is_none();
        reading.denied = request.active && self.pointer.is_none();
        reading
    }

    fn wait(&mut self, timer: Option<Duration>) {
        let timeout = timer.unwrap_or(Duration::from_millis(if self.pointer.is_none() { 500 } else { 250 }));
        #[cfg(windows)]
        self.wake.wait(timeout);
        #[cfg(target_os = "macos")]
        self.signal.wait(timeout);
    }
}
