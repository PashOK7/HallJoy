use super::*;
use super::input_host::egui;
use halljoy_mapping::physical_binding::{Capture, winner};

type Assignments = Arc<[(u16, u16)]>;

// A weak ticket prevents an edit that has been closed, undone or superseded
// from receiving the next key. The HID worker latches the first qualifying
// frame and never waits for the UI to sample it. Zero means link lost.
struct Binding {
    visible: Vec<u16>,
    ticket: std::sync::Weak<Capture>,
}

pub(super) struct DesktopState {
    pub(super) commands: Arc<commands::Commands>,
    pub(super) preview: Option<Arc<digital_preview::Preview>>,
    overlay: std::sync::Weak<OverlayUpdates>,
    trace: Option<diagnostics::PadTrace>,
    pub(super) tester_changes: Option<diagnostics::PadChanges>,
    pending_table: Option<Arc<str>>,
    pub(super) automatic: bool,
    pub(super) assignments: BTreeMap<PathBuf, Assignments>,
    pub(super) midi: Option<super::midi::Session>,
    pub(super) pending: Option<(GamepadProfile, bool)>,
    pub(super) mouse_motion: MouseMotion,
    pub(super) mouse_generation: mouse::Generation,
    pub(super) mouse_motion_visible: bool,
    pub(super) mouse: Option<halljoy_mapping::gamepad_profile::MouseValues>,
    pub(super) mouse_settings: MouseSettings,
    pub(super) mouse_denied: bool,
    wake: Option<std::sync::mpsc::SyncSender<()>>,
    input_wake: Option<input_wake::Workers>,
    pub(super) input_revision: u64,
    wake_pending: bool,
    pub(super) depths: Option<Depths>,
    binding: Option<Binding>,
    pub(super) inventory_advisory: u64,
    pub(super) advisories: BTreeMap<PathBuf, u64>,
    pub(super) spark: BTreeMap<PathBuf, Arc<AtomicU16>>,
    pub(super) layouts: BTreeMap<PathBuf, &'static str>,
    pub(super) frames: [Frame; 4],
    pub(super) input_notice: Option<InputNotice>,
    pub(super) link_warning: bool,
    pub(super) lifecycle: lifecycle::Lifecycle,
    pub(super) failure: Option<String>,
    #[cfg(not(target_os = "android"))]
    pub(super) filter: filter::Plan,
    #[cfg(not(target_os = "android"))]
    pub(super) filter_focus: bool,
    pub(super) filter_error: bool,
    #[cfg(not(target_os = "android"))]
    pub(super) combined_input: bool,
    pub(super) mouse_filter_error: bool,
    #[cfg(not(target_os = "android"))]
    retry_output: Instant,
    pub(super) retired: Vec<PadOutput>,
}

impl DesktopState {
    pub(super) fn service_settled(&mut self, epoch: u32, paused: bool, retiring: bool) {
        // Discovery can finish after a pause or superseding generation.
        if PAUSE.load(Relaxed) != paused || EPOCH.load(Relaxed) != epoch { return; }
        if self.lifecycle.settled(paused, retiring) {
            if paused && !retiring { self.commands.released(); }
            // A host signal can resume the service without a UI call. Wake
            // inactive pointer and relay readers even when no HID is present.
            self.refresh_filters();
            self.failure = None;
            self.invalidate();
        }
    }

    pub(super) fn wake_overlay(&self) {
        self.wake_overlay_at(None);
    }

    pub(super) fn wake_overlay_at(&self, acquired: Option<Instant>) {
        if let Some(active) = self.overlay.upgrade() {
            let depths = if PAUSE.load(Relaxed) || STOP.load(Relaxed) { None } else { self.depths.as_ref() };
            active.publish_at(depths, acquired);
        }
    }

    pub(super) fn evidence(&self) -> Option<Arc<diagnostics::Evidence>> {
        self.trace.as_ref().map(diagnostics::PadTrace::evidence)
    }

    pub(super) fn observe_pad(&mut self, profile: &GamepadProfile, onboard: bool, changed: bool, force: bool) {
        if let Some(trace) = &mut self.trace {
            if changed { trace.mark(); }
            let mouse = if PAUSE.load(Relaxed) { None } else { self.mouse.as_ref() };
            trace.publish(profile, &self.frames, self.depths.as_ref(), mouse, onboard, force);
        }
    }

    fn arm_binding(&mut self, visible: Vec<u16>) -> Arc<Capture> {
        let ticket = Arc::new(Capture::default());
        let held = self.depths.as_ref().is_some_and(|d| winner(d, &visible) != 0);
        ticket.reset(true, held);
        self.binding = Some(Binding { visible, ticket: Arc::downgrade(&ticket) });
        ticket
    }

    pub(super) fn observe_binding(&mut self, snapshot: Option<&Depths>) {
        let Some(binding) = &self.binding else { return; };
        let Some(ticket) = binding.ticket.upgrade() else {
            self.binding = None;
            return;
        };
        let token = ticket.token();
        let sample = snapshot.map(|depths| {
            let code = winner(depths, &binding.visible);
            (code, depths[usize::from(code)])
        });
        if !ticket.observe(token, sample) { return; }
        self.binding = None;
        self.invalidate();
    }

    #[cfg(not(target_os = "android"))]
    pub(super) fn relay_state(&mut self, failed: bool, combined: bool) {
        if self.filter_error != failed {
            self.filter_error = failed;
            self.invalidate();
        }
        if self.combined_input != combined {
            self.combined_input = combined;
            if let Some(wake) = &self.input_wake { wake.mouse.notify(); }
        }
    }

    // Called with the first sample that uses these labels. Keep the same
    // Arc when a device confirms its factory map or repeats a settings page.
    // The UI uses Arc identity to decide when to discard an in-progress edit.
    pub(super) fn commit_layout(
        &mut self,
        device: &PathBuf,
        preset: Option<&'static str>,
        update: Option<Option<Assignments>>,
    ) -> bool {
        let mut changed = false;
        if let Some(name) = preset && self.layouts.get(device) != Some(&name) {
            self.layouts.insert(device.clone(), name);
            changed = true;
        }
        match update {
            Some(Some(map)) if self.assignments.get(device) != Some(&map) => {
                self.assignments.insert(device.clone(), map);
                changed = true;
            }
            Some(None) => changed |= self.assignments.remove(device).is_some(),
            _ => {}
        }
        changed
    }

    pub(super) fn topology_changed(&mut self) {
        self.input_revision = self.input_revision.wrapping_add(1);
        self.refresh_filters();
    }

    pub(super) fn refresh_filters(&self) {
        if let Some(wake) = &self.input_wake { wake.notify(); }
    }

    // At most one wake per UI snapshot. Producers never acquire egui's lock.
    pub(super) fn invalidate(&mut self) {
        if !self.wake_pending && let Some(wake) = &self.wake {
            self.wake_pending = true;
            let _ = wake.try_send(());
        }
    }

    fn new() -> Self {
        Self {
            commands: Arc::default(),
            preview: None,
            trace: None,
            tester_changes: None,
            pending_table: None,
            midi: None,
            pending: None,
            mouse: None,
            mouse_motion: MouseMotion::default(),
            mouse_generation: mouse::Generation::default(),
            mouse_motion_visible: false,
            mouse_settings: MouseSettings::default(),
            mouse_denied: false,
            #[cfg(not(target_os = "android"))]
            filter: Default::default(),
            #[cfg(not(target_os = "android"))]
            filter_focus: true,
            filter_error: false,
            #[cfg(not(target_os = "android"))]
            combined_input: false,
            mouse_filter_error: false,
            wake: None,
            input_wake: None,
            input_revision: 0,
            wake_pending: false,
            overlay: Default::default(),
            depths: None,
            binding: None,
            automatic: true,
            assignments: BTreeMap::new(),
            advisories: BTreeMap::new(),
            inventory_advisory:0,
            spark: BTreeMap::new(),
            layouts: BTreeMap::new(),
            frames: std::array::from_fn(|_| Frame::default()),
            input_notice: None,
            link_warning: false,
            lifecycle: lifecycle::Lifecycle::default(),
            failure: None,
            #[cfg(not(target_os = "android"))]
            retry_output: Instant::now(),
            retired: Vec::new(),
        }
    }
}

pub(super) const INPUT_FAILED: &str =
    "HallJoy could not read input from the keyboard. Check the connection and try again.";

/// No native strings cross this boundary. Only reviewed message keys and
/// numerical arguments travel to the banner and Gamepad Tester.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum RuntimeNotice {
    Engine,
    Onboard(onboard::Failure),
    Hint(&'static str),
    Output { slot: Option<u8>, code: Option<i32> },
}
impl RuntimeNotice {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Engine => "Engine state unavailable",
            Self::Onboard(onboard::Failure::Protocol) =>
                "HallJoy could not confirm K4 HE onboard mode. Check the USB connection and try again.",
            Self::Onboard(onboard::Failure::Controller) =>
                "HallJoy could not access the K4 HE gamepad. Check the gamepad driver and device permissions.",
            Self::Hint(key) => key,
            Self::Output { slot: Some(_), .. } => "Gamepad {0} is unavailable. Check the driver and device permissions.",
            Self::Output { slot: None, .. } => "The virtual gamepad is unavailable. Check the driver and device permissions.",
        }
    }

    fn output(error: &io::Error) -> Self {
        if let Some(key) = input_host::output_hint(error) { return Self::Hint(key); }
        if let Some(open) = error.get_ref().and_then(|inner| inner.downcast_ref::<PadOpen>()) {
            return Self::Output { slot: Some(open.slot), code: open.source.raw_os_error() };
        }
        Self::Output { slot: None, code: error.raw_os_error() }
    }
}

#[derive(Debug)]
struct PadOpen {
    slot: u8,
    backend: &'static str,
    source: io::Error,
}
impl std::fmt::Display for PadOpen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Gamepad {} unavailable ({}): {}", self.slot, self.backend, self.source)
    }
}
impl std::error::Error for PadOpen {}

impl Snapshot {
    pub(crate) fn digital_down(&self, hid: u16) -> bool {
        let word = usize::from(hid / 64);
        word < self.digital_preview.len()
            && (self.digital_preview[word] & !self.blocked_preview[word]) & (1u64 << (hid % 64)) != 0
    }

    pub(crate) fn mouse_access_hint(&self) -> Option<&'static str> {
        self.mouse_denied.then(host::mouse_access_hint)
    }
}

pub struct Snapshot {
    pub(crate) digital_preview: [u64; 4],
    pub(crate) blocked_preview: [u64; 4],
    pub(crate) native_preview: bool,
    #[cfg(any(windows, target_os = "linux"))]
    pub setup_needed: bool,
    pub assignments: Option<Assignments>,
    pub onboard: Option<onboard::Indicator>,
    pub spark_active: bool,
    pub onboard_requested: bool,
    pub midi: (halljoy_mapping::midi_desktop::Meter, u8),
    pub midi_ports: Arc<[super::midi::Endpoint]>,
    pub depths: Option<Depths>,
    pub advisory: u64,
    pub layout: Option<&'static str>,
    pub mouse_depths: [f32; 7],
    pub mouse_denied: bool,
    pub mouse_motion: MouseMotion,
    pub frames: [Frame; 4],
    pub paused: bool,
    pub(crate) phase: Phase,
    pub(crate) notice: Option<RuntimeNotice>,
    pub link_warning: bool,
    pub stopping: bool,
}

impl Mixer {
    fn input_hint(&self, notice: Option<&InputNotice>) -> Option<&'static str> {
        // A registered input owns its port before the first depth report.
        // On a K4 handoff the previous proof is invalid and the new one can
        // still be in flight. Only the optional, unproved receiver yields
        // to that owner. A required device error always has priority.
        notice?.active(self.onboard.reserved || self.onboard.firmware.is_some() || !self.inputs.is_empty())
    }

    pub(super) fn active_assignments(&self) -> Option<&Assignments> {
        let state = self.desktop.as_ref()?;
        if !state.automatic || state.assignments.is_empty() { return None; }
        let mut active = self.inputs.iter().filter(|(_, depth)| depth.is_some());
        let (device, _) = active.next()?;
        if active.next().is_some() || !state.layouts.contains_key(device) { return None; }
        state.assignments.get(device)
    }

    fn active_layout(&self) -> Option<&'static str> {
        let mut active = self.inputs.iter().filter(|(_, depth)| depth.is_some());
        let (device, _) = active.next()?;
        if active.next().is_some() {
            return None;
        }
        self.desktop.as_ref()?.layouts.get(device).copied()
    }

    pub(super) fn apply_desktop_profile(&mut self) -> io::Result<()> {
        let state = self.desktop.as_mut().expect("desktop state");
        let pending = state.pending.take();
        let changed = pending.is_some();
        if let Some((profile, activated)) = pending {
            let previous = self.profile.mouse_stick().map(|settings| settings.route());
            let next = profile.mouse_stick().map(|settings| settings.route());
            let reset_motion = activated || previous != next;
            let reset_wheel = activated || !self.profile.same_wheel_routes(&profile);
            if reset_motion || reset_wheel {
                state.mouse_generation.invalidate(reset_motion, reset_wheel);
                if reset_motion { state.mouse_motion = MouseMotion::default(); }
                // Clear the cached value before applying the new mappings. The
                // worker will also discard its accumulator on the next wake.
                if reset_wheel && let Some(mouse) = &mut state.mouse {
                    mouse.wheel = Default::default();
                }
                state.invalidate();
            }
            for handle in state.spark.values() {
                handle.store(profile.spark_polling.packed(), Relaxed);
            }
            if let Some(bindings) = state.pending_table.take() && let Some(trace) = &mut state.trace {
                trace.replace(bindings);
            }
            self.profile = profile;
            self.onboard.dirty = true;
            state.refresh_filters();
        }
        if changed {
            self.refresh()?;
        }
        Ok(())
    }
}

// Only the supervisor changes pad count. uinput creation/destruction can block
// on kernel listeners, so neither operation belongs under the HID/UI lock.
#[cfg(not(target_os = "android"))]
pub(super) fn service_profiles(
    output: &Output,
    mut create: impl FnMut(usize) -> io::Result<uinput::Pad>,
) -> io::Result<bool> {
    let (requested, missing, retired) = with_mixer(output, |m| {
        if m.desktop.is_none() {
            if let Some(error) = m.output_error.take() { return Err(error); }
            return Ok((m.onboard.requested, 0, Vec::new()));
        }
        m.apply_desktop_profile()?;
        let state = m.desktop.as_mut().unwrap();
        let wanted = if m.onboard.reserved { 0 } else { m.profile.pad_count() };
        if wanted != m.pads.len() {
            state.retry_output = Instant::now();
            while m.pads.len() > wanted {
                if let Some(Some(pad)) = m.pads.pop() { state.retired.push(pad); }
            }
            m.pads.resize_with(wanted, || None);
            state.refresh_filters();
        }
        for slot in &mut m.pads {
            if let Some(error) = slot.as_ref().and_then(|pad| host::disconnected(&pad.device)) {
                state.retired.push(slot.take().unwrap());
                m.output_error = Some(error);
                state.refresh_filters();
            }
        }
        let missing = m.pads.iter().enumerate().fold(0u8, |mask, (i, slot)| {
            if slot.is_none() { mask | (1 << i) } else { mask }
        });
        if missing == 0 { m.output_error = None; }
        let due = !PAUSE.load(Relaxed) && Instant::now() >= state.retry_output;
        Ok((m.onboard.requested, if due { missing } else { 0 }, std::mem::take(&mut state.retired)))
    })?;
    drop(retired);
    for index in 0..4 {
        if missing & (1 << index) == 0 { continue; }
        let mut opened = Some(create(index));
        let proceed = with_mixer(output, |m| {
            if STOP.load(Relaxed) || PAUSE.load(Relaxed) || m.onboard.reserved {
                return Ok(false);
            }
            // Creation can wait on the OS while the user edits or switches
            // profiles. Never send the old mapping as the first live frame.
            m.apply_desktop_profile()?;
            if index >= m.profile.pad_count() { return Ok(false); }
            let state = m.desktop.as_mut().unwrap();
            let device = match opened.take().unwrap() {
                Ok(device) => device,
                Err(error) => {
                    m.output_error = Some(io::Error::new(error.kind(), PadOpen {
                        slot: (index + 1) as u8, backend: super::PAD_BACKEND, source: error,
                    }));
                    state.retry_output = Instant::now() + Duration::from_secs(2);
                    state.refresh_filters();
                    return Ok(false);
                }
            };
            m.pads[index] = Some(PadOutput { device, last: Frame::default() });
            if m.pads.iter().all(Option::is_some) {
                m.output_error = None;
            }
            // This slot is ready even if a different player is still offline.
            state.refresh_filters();
            // Pick up the latest state including releases during creation.
            m.refresh()?;
            Ok(true)
        })?;
        if !proceed { break; }
    }
    Ok(requested)
}

// run_service owns the reader set, cancellation and neutral output. A failed
// run must finish all three before this thread may start a fresh generation.
fn supervise_desktop(output: Output, mut run: impl FnMut(Output) -> io::Result<()>) {
    while !STOP.load(Relaxed) {
        let Err(error) = run(Arc::clone(&output)) else { return };
        if STOP.load(Relaxed) { return; }
        let failure = with_mixer(&output, |m| {
            let state = m.desktop.as_mut().unwrap();
            let manual_pause = PAUSE.swap(true, Relaxed);
            EPOCH.fetch_add(1, Relaxed);
            state.commands.transition();
            state.commands.released();
            state.failure = Some(error.to_string());
            let delay = if manual_pause {
                state.lifecycle.settled(true, false);
                None
            } else {
                state.lifecycle.failed(Instant::now())
            };
            state.refresh_filters();
            state.invalidate();
            Ok((delay, manual_pause))
        });
        let Ok((delay, manual_pause)) = failure else { return };
        diagnostics::resume_failed(error.kind(), delay);
        if manual_pause { continue; }
        loop {
            if STOP.load(Relaxed) { return; }
            let wait = with_mixer(&output, |m| {
                let state = m.desktop.as_mut().unwrap();
                let now = Instant::now();
                if state.lifecycle.poll(now, PAUSE.load(Relaxed)) {
                    // A UI request may have preempted the delay. Respect the
                    // latest requested direction, even on the deadline.
                    if state.lifecycle.phase == Phase::Resuming {
                        PAUSE.store(false, Relaxed);
                        state.failure = None;
                        state.invalidate();
                        state.refresh_filters();
                    }
                    Ok(None)
                } else {
                    Ok(Some(state.lifecycle.wait(now)))
                }
            });
            match wait {
                Err(_) => return,
                Ok(None) => break,
                Ok(Some(wait)) => thread::park_timeout(wait),
            }
        }
    }
}

pub struct Engine {
    commands: Arc<commands::Commands>,
    pub(crate) evidence: Arc<super::diagnostics::Evidence>,
    output: Output,
    inputs: input_wake::Workers,
    midi_output: super::midi::Runner,
    #[cfg(target_os = "android")]
    pointer: Arc<Mutex<crate::events::Pointers>>,
    worker: Option<JoinHandle<()>>,
    mouse_worker: Option<JoinHandle<()>>,
    #[cfg(not(target_os = "android"))]
    filter_worker: Option<JoinHandle<()>>,
    // Declared last to outlive the native handles and the worker joins.
    owner: Option<ServiceOwner>,
}

impl Engine {
    fn prepare(source: Source, profile: GamepadProfile) -> io::Result<Self> {
        let inputs = input_wake::Workers::new()?;
        let mut state = DesktopState::new();
        let commands = state.commands.clone();
        state.input_wake = Some(inputs.clone());
        let evidence = Arc::new(diagnostics::Evidence::default());
        state.trace = Some(diagnostics::PadTrace::new(evidence.clone(), profile.trace_bindings().into()));
        let output = Arc::new(Mutex::new(Mixer {
            onboard: onboard::Mode::new(source.onboard()),
            inputs: BTreeMap::new(),
            pads: Vec::new(),
            profile,
            output_error: None,
            desktop: Some(state),
        }));
        Ok(Self {
            commands,
            evidence,
            inputs,
            midi_output: super::midi::Runner::default(),
            #[cfg(target_os = "android")]
            pointer: Arc::default(),
            output,
            worker: None,
            mouse_worker: None,
            #[cfg(not(target_os = "android"))]
            filter_worker: None,
            owner: None,
        })
    }

    #[cfg(not(target_os = "android"))]
    pub(crate) fn isolated(source:Source, profile: GamepadProfile)->io::Result<Self>{
        // Nobody can open a real source, grab, MIDI port or output target
        // without the service worker. Profile changes still reach the mixer.
        Self::prepare(source, profile)
    }

    pub fn start(source: Source, profile: GamepadProfile) -> io::Result<Self> {
        let owner = ServiceOwner::acquire()?;
        let mut engine = Self::prepare(source, profile)?;
        engine.owner = Some(owner);
        let shared = Arc::clone(&engine.output);
        with_mixer(&shared, |m| {
            m.desktop.as_mut().unwrap().lifecycle.phase =
                if PAUSE.load(Relaxed) { Phase::Pausing } else { Phase::Starting };
            Ok(())
        })?;
        let worker = thread::Builder::new()
            .name("halljoy-engine".into())
            .spawn(move || {
                supervise_desktop(shared.clone(), |output| run_service(source, output));
                // A signal can arrive while a minimized window is asleep.
                // Wake desktop and input workers outside the signal handler.
                let _ = with_mixer(&shared, |m| {
                    let state = m.desktop.as_mut().unwrap();
                    state.refresh_filters();
                    state.invalidate();
                    Ok(())
                });
            })?;
        engine.worker=Some(worker);
        let shared = Arc::clone(&engine.output);
        let wake = engine.inputs.mouse.clone();
        #[cfg(target_os = "android")]
        let pointer = Arc::clone(&engine.pointer);
        engine.mouse_worker = Some(
            thread::Builder::new()
                .name("halljoy-mouse".into())
                .spawn(move || mouse::run(shared, wake,
                    #[cfg(target_os = "android")]
                    pointer,
                ))?,
        );
        #[cfg(not(target_os = "android"))]
        if input_host::WATCH_INPUT { engine.start_keyboard_filter()?; }
        Ok(engine)
    }

    #[cfg(not(target_os = "android"))]
    fn start_keyboard_filter(&mut self) -> io::Result<()> {
        if self.worker.is_some() && self.filter_worker.is_none() {
            let shared = Arc::clone(&self.output);
            let wake = self.inputs.keyboard.clone();
            self.filter_worker = Some(thread::Builder::new()
                .name("halljoy-bindings".into())
                .spawn(move || filter::run(shared, wake))?);
        }
        Ok(())
    }

    pub(crate) fn set_commands(&mut self, plan: halljoy_mapping::input_shortcuts::Plan) -> io::Result<()> {
        with_mixer(&self.output, |m| {
            let state = m.desktop.as_ref().unwrap();
            self.commands.configure(plan, state.depths.as_ref().filter(|_| !PAUSE.load(Relaxed)));
            Ok(())
        })?;
        #[cfg(not(target_os = "android"))]
        if input_host::COMMAND_HOOK {
            if plan.enabled() { self.start_keyboard_filter()?; }
            self.inputs.keyboard.notify();
        }
        Ok(())
    }

    pub(crate) fn pop_command(&self) -> Option<halljoy_mapping::input_shortcuts::Command> {
        self.commands.pop()
    }

    pub(crate) fn global_commands(&self) -> bool {
        self.commands.installed.load(std::sync::atomic::Ordering::Acquire)
    }

    #[cfg(not(target_os = "android"))]
    pub fn set_filter(&mut self, policy: filter::Plan, focus: bool) -> io::Result<()> {
        if policy.keyboard_enabled() { self.start_keyboard_filter()?; }
        with_mixer(&self.output, |mixer| {
            let state = mixer.desktop.as_mut().unwrap();
            state.filter = policy;
            state.filter_focus = focus;
            Ok(())
        })?;
        self.inputs.notify();
        Ok(())
    }

    pub fn replace_profile(&self, profile: GamepadProfile, activated: bool) -> io::Result<()> {
        let bindings = profile.trace_bindings().into();
        with_mixer(&self.output, |mixer| {
            let state = mixer.desktop.as_mut().unwrap();
            let activated = activated || state.pending.as_ref().is_some_and(|(_, reset)| *reset);
            if activated && let Some(midi) = &mut state.midi {
                midi.reset_profile(state.depths.as_ref().filter(|_| !PAUSE.load(Relaxed)), &mixer.inputs);
            }
            state.pending_table = Some(bindings);
            state.pending = Some((profile, activated));
            // The Windows report path only enqueues bounded IPC. Publish
            // edits to existing slots even while discovery/PnP is blocked.
            // Keep native device writes off the UI on other desktops.
            if input_host::QUEUED_OUTPUT || self.worker.is_none() {
                mixer.apply_desktop_profile()?;
            }
            Ok(())
        })?;
        if let Some(worker) = &self.worker { worker.thread().unpark(); }
        self.inputs.notify();
        Ok(())
    }

    pub fn set_midi(&mut self, settings: Option<halljoy_mapping::midi_desktop::Settings>,
        target: super::midi::Destination, refresh: bool) -> io::Result<()> {
        if self.worker.is_none() {
            return with_mixer(&self.output, |mixer|{
                mixer.desktop.as_mut().unwrap().midi=settings.map(super::midi::Session::monitor_fixture);
                Ok(())
            });
        }
        #[cfg(not(target_os = "android"))]
        if settings.as_ref().is_some_and(|s| s.digital_controls().next().is_some()) {
            self.start_keyboard_filter()?;
        }
        // Port enumeration, opening and cleanup run outside the mixer lock.
        let mut settings = settings;
        if let Some(config) = &mut settings {
            let reuse = with_mixer(&self.output, |mixer| {
                let state = mixer.desktop.as_mut().unwrap();
                if let Some(midi) = &mut state.midi && midi.reusable(&target) {
                    if refresh { midi.refresh(); }
                    return Ok(Some(refresh || midi.retain(config)));
                }
                Ok(None)
            })?;
            if reuse == Some(true) { return Ok(()); }
            if reuse == Some(false) {
                // Both allocating and retiring the voice table happen outside
                // the critical section. Velocity edits never rebuild this table.
                let mut digital = super::midi::controls::Digital::new(config);
                let mut player = halljoy_mapping::midi_desktop::Player::new(config.clone());
                player.enable_diagnostics();
                if with_mixer(&self.output, |mixer| {
                    let state = mixer.desktop.as_mut().unwrap();
                    if let Some(midi) = &mut state.midi && midi.reusable(&target) {
                        midi.replace(&mut player, &mut digital);
                        self.inputs.notify();
                        midi.inputs(state.depths.as_ref().filter(|_| !PAUSE.load(Relaxed)), &mixer.inputs, None);
                        return Ok(true);
                    }
                    Ok(false)
                })? { return Ok(()); }
            }
        }
        let mut next = settings.map(|config| super::midi::Session::open(config, target, &self.evidence, &mut self.midi_output, self.inputs.clone())).transpose()?;
        with_mixer(&self.output, |mixer| {
            let state = mixer.desktop.as_mut().unwrap();
            if let Some(midi) = &mut next {
                midi.inputs(state.depths.as_ref().filter(|_| !PAUSE.load(Relaxed)), &mixer.inputs, None);
            }
            std::mem::swap(&mut state.midi, &mut next);
            self.inputs.notify();
            Ok(())
        })
    }

    pub fn bind_physical(&self, visible: Vec<u16>) -> io::Result<Arc<Capture>> {
        with_mixer(&self.output, |mixer| Ok(mixer.desktop.as_mut().unwrap().arm_binding(visible)))
    }

    pub fn set_mouse_settings(&self, settings: MouseSettings) -> io::Result<()> {
        with_mixer(&self.output, |mixer| {
            mixer.desktop.as_mut().unwrap().mouse_settings = settings;
            Ok(())
        })?;
        self.inputs.mouse.notify();
        Ok(())
    }

    #[cfg(target_os = "android")]
    pub fn pointer(&self, update: impl FnOnce(&mut crate::events::Pointers) -> bool) {
        let changed = update(&mut self.pointer.lock().unwrap_or_else(|e| e.into_inner()));
        if changed { self.inputs.mouse.notify(); }
    }

    pub fn set_repaint(&self, context: egui::Context) -> io::Result<()> {
        let (wake, updates) = std::sync::mpsc::sync_channel(1);
        // Closing the only sender stops this thread. Never join it in an egui
        // callback, since the renderer may hold the lock needed to wake it.
        let preview = self.worker.is_some().then(|| (Arc::downgrade(&self.output), Arc::downgrade(&self.commands)));
        thread::Builder::new().name("halljoy-repaint".into())
            .stack_size(256 * 1024)
            .spawn(move || input_host::repaint(context, updates, preview))?;
        with_mixer(&self.output, |mixer| {
            let state = mixer.desktop.as_mut().unwrap();
            let _ = self.commands.wake.set(wake.clone());
            state.wake = Some(wake);
            state.wake_pending = false;
            state.invalidate();
            Ok(())
        })
    }

    pub fn show_mouse_motion(&self, visible: bool) -> io::Result<()> {
        with_mixer(&self.output, |mixer| {
            mixer.desktop.as_mut().unwrap().mouse_motion_visible = visible;
            Ok(())
        })
    }

    pub fn set_onboard(&self, enabled: bool, keep_alt_tab: bool) -> io::Result<()> {
        self.apply_onboard(Some(enabled), Some(keep_alt_tab), false)
    }

    pub(crate) fn change_onboard(&self, enabled: bool) -> io::Result<()> {
        self.apply_onboard(Some(enabled), None, true)
    }

    pub(crate) fn keep_alt_tab(&self, keep: bool) -> io::Result<()> {
        // Updating the block exception must not restore a stale mode from a UI snapshot.
        self.apply_onboard(None, Some(keep), false)
    }

    fn apply_onboard(&self, requested: Option<bool>, keep: Option<bool>, from_toggle: bool) -> io::Result<()> {
        with_mixer(&self.output, |mixer| {
            let state = mixer.desktop.as_mut().unwrap();
            let mode = &mut mixer.onboard;
            if from_toggle && (STOP.load(Relaxed)
                || self.worker.as_ref().is_some_and(|t| t.is_finished())
                || !matches!(state.lifecycle.phase, Phase::Active | Phase::Paused)
                || mode.indicator().is_none())
            {
                return Err(io::Error::other("K4 status unavailable"));
            }
            let enabled = requested.unwrap_or(mode.requested);
            // Do not tear down working software readers merely because an
            // incompatible profile had the onboard preference selected.
            if !enabled && mode.requested && mode.reserved {
                EPOCH.fetch_add(1, Relaxed);
            }
            mode.select(enabled, keep.unwrap_or(mode.keep_alt_tab));
            state.invalidate();
            Ok(())
        })?;
        if let Some(worker) = &self.worker { worker.thread().unpark(); }
        Ok(())
    }

    pub fn set_automatic_layout(&self, automatic: bool) -> io::Result<()> {
        with_mixer(&self.output, |mixer| {
            let state = mixer.desktop.as_mut().unwrap();
            if state.automatic == automatic { return Ok(()); }
            state.automatic = automatic;
            state.refresh_filters();
            mixer.refresh()
        })
    }

    #[cfg(target_os = "android")]
    pub fn is_paused(&self) -> bool { PAUSE.load(Relaxed) }

    pub fn set_paused(&self, paused: bool) {
        let Some(worker) = &self.worker else { return };
        if worker.is_finished() || STOP.load(Relaxed) { return; }
        let changed = with_mixer(&self.output, |m| {
            let state = m.desktop.as_mut().unwrap();
            if PAUSE.swap(paused, Relaxed) == paused
                && !(paused && matches!(state.lifecycle.phase, Phase::Retrying | Phase::Manual))
            { return Ok(false); }
            state.lifecycle.request(paused);
            state.failure = None;
            if paused { EPOCH.fetch_add(1, Relaxed); }
            state.commands.transition();
            state.wake_overlay();
            state.invalidate();
            // The supervisor can be in discovery or attaching another pad.
            // Retire the inputs and enqueue neutral now. Only the supervisor
            // may acknowledge Paused after all readers have actually exited.
            if paused { m.clear()?; }
            Ok(true)
        });
        if matches!(changed, Ok(true)) {
            worker.thread().unpark();
            self.inputs.notify();
        }
    }

    pub(crate) fn overlay_source(&self) -> io::Result<Arc<OverlayUpdates>> {
        if let Some(active) = with_mixer(&self.output, |m| {
            Ok(m.desktop.as_ref().unwrap().overlay.upgrade())
        })? { return Ok(active); }
        // Heap allocation and the sixteen waiter channels are prepared
        // before taking the input lock, even on a busy first activation.
        let updates = Arc::new(OverlayUpdates::default());
        with_mixer(&self.output, |m| {
            let state = m.desktop.as_mut().unwrap();
            if let Some(active) = state.overlay.upgrade() { return Ok(active); }
            updates.attach(if PAUSE.load(Relaxed) || STOP.load(Relaxed) { None } else { state.depths });
            state.overlay = Arc::downgrade(&updates);
            Ok(updates)
        })
    }

    pub fn snapshot(&self) -> io::Result<Snapshot> {
        self.snapshot_for_ui(true, None)
    }

    pub(crate) fn flush_pad_trace(&self) {
        let _ = with_mixer(&self.output, |mixer| {
            mixer.desktop.as_mut().unwrap().observe_pad(&mixer.profile, mixer.onboard.reserved, false, true);
            Ok(())
        });
    }

    pub(crate) fn snapshot_for_ui(&self, visible: bool, tester: Option<&mut diagnostics::Tester>) -> io::Result<Snapshot> {
        self.read_snapshot(visible, tester, true)?.ok_or_else(|| io::ErrorKind::WouldBlock.into())
    }

    pub(crate) fn read_snapshot(&self, visible: bool, mut tester: Option<&mut diagnostics::Tester>,
        wait: bool) -> io::Result<Option<Snapshot>> {
        if let Some(tester) = &mut tester { tester.prepare(); }
        let mut guard = if wait {
            self.output.lock()
        } else {
            match self.output.try_lock() {
                Ok(guard) => Ok(guard),
                Err(std::sync::TryLockError::WouldBlock) => return Ok(None),
                Err(std::sync::TryLockError::Poisoned(err)) => Err(err),
            }
        }.map_err(|_| io::Error::other("keyboard mixer worker failed"))?;
        let (mut snapshot, readout) = {
            let mixer = &mut *guard;
            if let Some(tester) = tester.filter(|_| visible) {
                tester.capture(mixer);
            } else {
                mixer.desktop.as_mut().unwrap().tester_changes = None;
            }
            let state = mixer.desktop.as_mut().unwrap();
            state.wake_pending = !visible;
            // Publish a final change from a device that goes quiet after release.
            state.observe_pad(&mixer.profile, mixer.onboard.reserved, false, false);
            let state = mixer.desktop.as_ref().unwrap();
            let phase = if !STOP.load(Relaxed) && self.worker.as_ref().is_some_and(|t| t.is_finished()) {
                Phase::Restart
            } else { state.lifecycle.phase };
            let (meter, readout) = state.midi.as_ref().map(|session| {
                let (meter, readout) = session.readout();
                (meter, Some(readout))
            }).unwrap_or_default();
            // Use one decision for both the banner and the access-setup action.
            let input_notice = mixer.input_hint(state.input_notice.as_ref());
            (Snapshot {
                digital_preview: state.preview.as_ref().map_or([0; 4], |p| p.snapshot(visible)),
                #[cfg(not(target_os = "android"))]
                blocked_preview: if visible && state.depths.is_some() && state.pending.is_none()
                    && !state.filter_error && !STOP.load(Relaxed)
                {
                    filter::Policy::active(mixer).preview_mask(state.filter_focus)
                } else { [0; 4] },
                #[cfg(target_os = "android")]
                blocked_preview: [0; 4],
                native_preview: state.preview.is_some(),
                #[cfg(any(windows, target_os = "linux"))]
                setup_needed: host::setup_needed(mixer.output_error.as_ref(), input_notice),
                onboard: mixer.onboard.indicator(),
                onboard_requested: mixer.onboard.requested,
                midi: (meter, 0),
                midi_ports: Default::default(),
                depths: state.depths,
                assignments: mixer.active_assignments().cloned(),
                spark_active: !state.spark.is_empty(),
                advisory: if state.depths.is_none() && state.advisories.is_empty() { state.inventory_advisory }
                    else { state.advisories.values().fold(0, |all, &item| all | item) },
                layout: mixer.active_layout(),
                mouse_depths: state
                    .mouse
                    .filter(|_| !PAUSE.load(Relaxed))
                    .map_or([0.0; 7], |mouse| mixer.profile.mouse_preview(&mouse)),
                mouse_denied: state.mouse_denied,
                mouse_motion: if PAUSE.load(Relaxed) {
                    MouseMotion::default()
                } else {
                    state.mouse_motion
                },
                frames: state.frames.clone(),
                paused: PAUSE.load(Relaxed) || phase == Phase::Restart,
                phase,
                link_warning: state.link_warning && state.failure.is_none()
                    && mixer.onboard.failed.is_none() && mixer.output_error.is_none()
                    && !matches!(input_notice, Some(super::waiting::GAMEPAD | super::waiting::DRIVER)),
                notice: state.failure.as_ref().map(|_| RuntimeNotice::Engine)
                    .or_else(|| mixer.onboard.failed.map(RuntimeNotice::Onboard))
                    .or_else(|| mixer.output_error.as_ref().map(RuntimeNotice::output))
                    .or_else(|| input_notice.map(RuntimeNotice::Hint))
                    .or_else(|| (state.filter_error || state.mouse_filter_error)
                        .then(|| RuntimeNotice::Hint(input_host::filter_error()))),
                stopping: STOP.load(Relaxed),
            }, readout)
        };
        drop(guard);
        if let Some(output) = readout {
            (snapshot.midi.1, snapshot.midi_ports) = output.finish(&mut snapshot.midi.0);
        }
        Ok(Some(snapshot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use halljoy_mapping::{KEY_COUNT, gamepad_profile::ProfileDocument};

    #[test]
    fn notices_pass_only_catalog_keys_and_numeric_arguments_to_the_ui() {
        use halljoy_mapping::language::{catalog_text, LANGUAGES};
        let native = io::Error::other("unknown OS text and /private/path");
        let opaque = RuntimeNotice::output(&native);
        assert!(matches!(opaque, RuntimeNotice::Output { slot: None, code: None }));
        let open = io::Error::other(PadOpen {
            slot: 2, backend: "fixture", source: io::Error::from_raw_os_error(87),
        });
        let pad = RuntimeNotice::output(&open);
        assert_eq!(pad, RuntimeNotice::Output { slot: Some(2), code: Some(87) });
        let denied = RuntimeNotice::output(&io::ErrorKind::PermissionDenied.into());
        let missing = RuntimeNotice::output(&io::ErrorKind::NotFound.into());
        for notice in [opaque, pad, denied, missing, RuntimeNotice::Engine,
            RuntimeNotice::Onboard(onboard::Failure::Protocol),
            RuntimeNotice::Onboard(onboard::Failure::Controller),
            RuntimeNotice::Hint(input_host::filter_error()), RuntimeNotice::Hint(INPUT_FAILED)] {
            for index in 0..LANGUAGES.len() {
                let key = notice.key();
                assert!(catalog_text(index, key).is_some(), "{index} {key}");
            }
        }
    }

    // Run in a child because the engine lifecycle flags belong to the
    // process. The Windows test pad is the isolated IPC fixture, never HID.
    #[cfg(windows)]
    #[test]
    fn pause_while_supervisor_is_busy_neutralizes_before_ack() {
        const CASE: &str = "HALLJOY_TEST_PAUSE_SUPERVISOR";
        if std::env::var_os(CASE).is_none() {
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", std::thread::current().name().unwrap(), "--test-threads=1"])
                .env(CASE,"1").output().unwrap();
            let log = String::from_utf8_lossy(&child.stdout);
            assert!(child.status.success() && log.contains("1 passed"), "{log}");
            return;
        }
        let profile = GamepadProfile::from_ini(b"[Main]\nVirtualGamepads=1\n[Pad1_Buttons]\nStart=4", None).unwrap();
        let mut engine = Engine::isolated(Source::Auto,profile).unwrap();
        service_profiles(&engine.output,uinput::Pad::new).unwrap();
        let key = PathBuf::from("fixture");
        let mut held = [0.0; KEY_COUNT];
        held[4] = 1.0;
        {
            let mut mixer = engine.output.lock().unwrap();
            mixer.inputs.insert(key.clone(), None);
            mixer.update(&key,&held).unwrap();
            assert_eq!(mixer.pads[0].as_ref().unwrap().last.buttons,1<<7);
        }
        // The supervisor cannot reach its discovery, retry or join code.
        let (done, blocked) = std::sync::mpsc::channel::<()>();
        engine.worker = Some(thread::spawn(move || {
            let _ = blocked.recv_timeout(Duration::from_secs(3));
        }));
        let rebind = |hid| {
            let profile = GamepadProfile::from_ini(
                format!("[Main]
VirtualGamepads=1
[Pad1_Buttons]
Start={hid}").as_bytes(), None
            ).unwrap();
            engine.replace_profile(profile, false).unwrap();
            engine.output.lock().unwrap().pads[0].as_ref().unwrap().last.buttons
        };
        // Changing the binding while held must reach the *existing* pad
        // without waiting for discovery or another input sample.
        assert_eq!(rebind(5), 0);
        assert_eq!(rebind(4), 1<<7);
        engine.set_paused(true);
        {
            let mut mixer = engine.output.lock().unwrap();
            let state = mixer.desktop.as_ref().unwrap();
            assert_eq!(state.lifecycle.phase, Phase::Pausing);
            assert_eq!(mixer.pads[0].as_ref().unwrap().last, Frame::default());
            assert!(state.depths.is_none());
            assert_eq!(state.frames[0],Frame::default());
            assert!(mixer.acquired(&key,&held,Instant::now(),false).unwrap().is_none());
        }
        engine.set_paused(false);
        {
            let mut mixer = engine.output.lock().unwrap();
            mixer.refresh().unwrap();
            assert_eq!(mixer.pads[0].as_ref().unwrap().last, Frame::default());
        }
        drop(done);
    }

    #[cfg(windows)]
    #[test]
    fn attaching_pad_uses_profile_that_arrived_during_open() {
        let start = |hid| GamepadProfile::from_ini(
            format!("[Main]\nVirtualGamepads=1\n[Pad1_Buttons]\nStart={hid}").as_bytes(), None
        ).unwrap();
        let engine = Engine::isolated(Source::Auto,start(4)).unwrap();
        service_profiles(&engine.output, |i| {
            let device = uinput::Pad::new(i)?;
            let mut mixer = engine.output.try_lock().unwrap();
            let mut held = [0.; KEY_COUNT];
            held[4] = 1.;
            mixer.inputs.insert("fixture".into(),Some(InputFrame::new(held)));
            mixer.desktop.as_mut().unwrap().pending = Some((start(5),true));
            Ok(device)
        }).unwrap();
        let mixer = engine.output.lock().unwrap();
        assert_eq!(mixer.pads[0].as_ref().unwrap().last,Frame::default());
        assert!(mixer.desktop.as_ref().unwrap().pending.is_none());
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn redraw_defers_when_a_sensor_owns_the_mixer() {
        let engine = Engine::isolated(Source::Auto,
            GamepadProfile::from_ini(b"[Main]\nVirtualGamepads=1", None).unwrap()).unwrap();
        let held = engine.output.lock().unwrap();
        let mut tester = diagnostics::Tester::default();
        assert!(engine.read_snapshot(true, Some(&mut tester), false).unwrap().is_none());
        drop(held);
        assert!(engine.read_snapshot(true, Some(&mut tester), false).unwrap().is_some());
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn onboard_request_rechecks_proof_and_lifecycle_when_committing() {
        let engine = Engine::isolated(Source::Auto,
            GamepadProfile::from_ini(b"[Main]\nVirtualGamepads=1", None).unwrap()).unwrap();
        let port = PathBuf::from("isolated");
        let fw = onboard::Firmware { flags: 2, capacity: 5100 };
        assert!(engine.change_onboard(true).is_err());
        assert!(!engine.snapshot().unwrap().onboard_requested);
        {
            let mut mixer = engine.output.lock().unwrap();
            mixer.onboard.proof(&port, Some(fw));
        }
        let phase = |p| engine.output.lock().unwrap().desktop.as_mut().unwrap().lifecycle.phase = p;
        for busy in [Phase::Starting, Phase::Resuming, Phase::Pausing, Phase::Retrying, Phase::Manual, Phase::Restart] {
            phase(busy);
            assert!(engine.change_onboard(true).is_err());
            assert!(!engine.snapshot().unwrap().onboard_requested);
        }
        phase(Phase::Paused);
        engine.change_onboard(true).unwrap();
        engine.keep_alt_tab(false).unwrap();
        assert!(engine.snapshot().unwrap().onboard_requested);
        assert!(!engine.output.lock().unwrap().onboard.keep_alt_tab);
        phase(Phase::Active);
        engine.change_onboard(false).unwrap();
        engine.output.lock().unwrap().onboard.proof(&port, None);
        assert!(engine.change_onboard(true).is_err());
        assert!(!engine.snapshot().unwrap().onboard_requested);
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires read access to mouse event nodes and write access to /dev/uinput"]
    fn mouse_input_survives_preview_toggle_and_releases_when_unplugged() {
        use evdev::{
            AttributeSet, EventType, InputEvent, KeyCode, RelativeAxisCode as Rel,
            uinput::VirtualDevice,
        };
        use halljoy_mapping::mouse_preview::{FIRST_HID, WHEEL_DOWN, WHEEL_UP};

        let mut document = ProfileDocument::default();
        for (action, hid) in [(0, WHEEL_DOWN), (1, WHEEL_UP), (10, FIRST_HID)] {
            document
                .drop_binding(0, action, 0, hid, false, false)
                .unwrap();
        }
        let profile = GamepadProfile::from_ini(&document.bundle().unwrap(), None).unwrap();
        let engine = Engine::start(Source::Auto, profile).unwrap();
        let mut settings = MouseSettings {
            visible: true,
            decay: 0,
            step: 90,
            ..Default::default()
        };
        engine.set_mouse_settings(settings).unwrap();
        let keys: AttributeSet<_> = [KeyCode::BTN_LEFT].into_iter().collect();
        let axes: AttributeSet<_> = [
            Rel::REL_X,
            Rel::REL_Y,
            Rel::REL_WHEEL,
            Rel::REL_WHEEL_HI_RES,
        ]
        .into_iter()
        .collect();
        let mut device = VirtualDevice::builder()
            .unwrap()
            .name("HallJoy mouse fixture")
            .with_keys(&keys)
            .unwrap()
            .with_relative_axes(&axes)
            .unwrap()
            .build()
            .unwrap();

        let wait = |check: &dyn Fn(&Snapshot) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let snapshot = engine.snapshot().unwrap();
                if check(&snapshot) {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "mouse {:?}, frames {:?}, notice {:?}",
                    snapshot.mouse_depths,
                    snapshot.frames,
                    snapshot.notice
                );
                thread::sleep(Duration::from_millis(5));
            }
        };
        // Held state is read even if the click precedes evdev discovery.
        device
            .emit(&[InputEvent::new(EventType::KEY.0, KeyCode::BTN_LEFT.0, 1)])
            .unwrap();
        wait(&|snapshot| snapshot.frames[0].buttons & 1 != 0 && snapshot.mouse_depths[0] == 1.0);
        let turn = |direction| {
            [
                InputEvent::new(EventType::RELATIVE.0, Rel::REL_WHEEL.0, direction),
                InputEvent::new(
                    EventType::RELATIVE.0,
                    Rel::REL_WHEEL_HI_RES.0,
                    direction * 120,
                ),
            ]
        };
        device.emit(&turn(1)).unwrap();
        wait(&|snapshot| {
            snapshot.frames[0].axes[0] > 28_000 && (snapshot.mouse_depths[5] - 0.9).abs() < 0.001
        });
        device
            .emit(&[InputEvent::new(
                EventType::RELATIVE.0,
                Rel::REL_WHEEL_HI_RES.0,
                -40,
            )])
            .unwrap();
        wait(&|snapshot| {
            snapshot.frames[0].axes[0] > 19_000 && (snapshot.mouse_depths[5] - 0.6).abs() < 0.001
        });
        settings.visible = false;
        engine.set_mouse_settings(settings).unwrap();
        device.emit(&turn(-1)).unwrap();
        wait(&|snapshot| {
            snapshot.frames[0].axes[0] < -9_000 && (snapshot.mouse_depths[6] - 0.3).abs() < 0.001
        });

        // A live remap must clear both the published wheel and the worker's
        // accumulated 30%. Otherwise one more detent saturates the new trigger.
        let compile = |doc: &ProfileDocument| {
            GamepadProfile::from_ini(&doc.bundle().unwrap(), None).unwrap()
        };
        document.unbind(0, WHEEL_DOWN).unwrap();
        document.drop_binding(0, 8, 0, WHEEL_DOWN, false, false).unwrap();
        engine.replace_profile(compile(&document), false).unwrap();
        let cleared = |snapshot: &Snapshot| {
            snapshot.frames[0].axes[0] == 0 && snapshot.frames[0].triggers[0] == 0
                && snapshot.mouse_depths[5..] == [0.0; 2] && snapshot.frames[0].buttons & 1 != 0
        };
        wait(&cleared);
        device.emit(&turn(-1)).unwrap();
        wait(&|snapshot| {
            (229..=230).contains(&snapshot.frames[0].triggers[0])
                && (snapshot.mouse_depths[6] - 0.9).abs() < 0.001
        });
        engine.replace_profile(compile(&document), true).unwrap();
        wait(&cleared);
        engine.set_paused(true);
        wait(&|snapshot| {
            snapshot.frames[0] == Frame::default() && snapshot.mouse_depths == [0.0; 7]
        });
        engine.set_paused(false);
        wait(&|snapshot| snapshot.frames[0].buttons & 1 != 0);
        drop(device);
        wait(&|snapshot| {
            snapshot.frames[0] == Frame::default() && snapshot.mouse_depths == [0.0; 7]
        });
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires read access to mouse event nodes and write access to /dev/uinput"]
    fn mouse_stick_routes_evdev_motion_and_clears_held_output() {
        use evdev::{
            AttributeSet, EventType, InputEvent, KeyCode, RelativeAxisCode as Rel,
            uinput::VirtualDevice,
        };

        let mut document = ProfileDocument::default();
        document.set("Main", "VirtualGamepads", 2);
        // Keep the preview hidden and start with no mouse bindings.
        let compile =
            |doc: &ProfileDocument| GamepadProfile::from_ini(&doc.bundle().unwrap(), None).unwrap();
        let engine = Engine::start(Source::Auto, compile(&document)).unwrap();
        let keys: AttributeSet<_> = [KeyCode::BTN_LEFT].into_iter().collect();
        let axes: AttributeSet<_> = [Rel::REL_X, Rel::REL_Y].into_iter().collect();
        let mut device = VirtualDevice::builder()
            .unwrap()
            .name("HallJoy relative mouse fixture")
            .with_keys(&keys)
            .unwrap()
            .with_relative_axes(&axes)
            .unwrap()
            .build()
            .unwrap();

        let send = |device: &mut VirtualDevice| {
            device
                .emit(&[
                    InputEvent::new(EventType::RELATIVE.0, Rel::REL_X.0, 100),
                    InputEvent::new(EventType::RELATIVE.0, Rel::REL_Y.0, -50),
                ])
                .unwrap();
        };
        let wait = |phase: &str, check: &dyn Fn(&Snapshot) -> bool, drive: &mut dyn FnMut()| {
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                drive();
                let snapshot = engine.snapshot().unwrap();
                if check(&snapshot) {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "{phase}: {:?}, {:?}",
                    snapshot.frames,
                    snapshot.mouse_motion.axes
                );
                thread::sleep(Duration::from_millis(5));
            }
        };
        let neutral =
            |snapshot: &Snapshot| snapshot.frames.iter().all(|pad| *pad == Frame::default());
        send(&mut device);
        thread::sleep(Duration::from_millis(30));
        assert!(neutral(&engine.snapshot().unwrap()));

        document.set("Main", "MouseToStickEnabled", 1);
        engine.replace_profile(compile(&document), false).unwrap();
        wait(
            "right stick while moving",
            &|snapshot| {
                let [lx, ly, rx, ry] = snapshot.frames[0].axes;
                lx == 0
                    && ly == 0
                    && rx > 0
                    && ry > 0
                    && snapshot.frames[1] == Frame::default()
                    && snapshot.mouse_motion.graph[0] > 0.0
            },
            &mut || send(&mut device),
        );
        wait("idle speed mode returns to center", &neutral, &mut || {});

        document.set("Main", "MouseStickHold", 1);
        document.set("Main", "MouseToStickTarget", 0);
        engine.replace_profile(compile(&document), false).unwrap();
        wait(
            "left stick while moving",
            &|snapshot| {
                let [lx, ly, rx, ry] = snapshot.frames[0].axes;
                lx > 0 && ly > 0 && rx == 0 && ry == 0
            },
            &mut || send(&mut device),
        );
        thread::sleep(Duration::from_millis(120));
        let held = engine.snapshot().unwrap().frames[0].axes;
        assert!(held[0] > 0 && held[1] > 0);
        assert_eq!(engine.snapshot().unwrap().mouse_motion.graph, [0.0; 3]);
        engine.replace_profile(compile(&document), true).unwrap();
        wait(
            "profile selection clears displacement",
            &neutral,
            &mut || {},
        );
        wait(
            "movement after profile switch",
            &|snapshot| snapshot.frames[0].axes[0] > 0,
            &mut || send(&mut device),
        );

        engine.set_paused(true);
        wait("pause clears displacement", &neutral, &mut || {});
        engine.set_paused(false);
        wait(
            "movement after resume",
            &|snapshot| snapshot.frames[0].axes[0] > 0,
            &mut || send(&mut device),
        );
        let (_, reader) = evdev::enumerate()
            .find(|(_, d)| d.name() == Some("HallJoy Virtual Gamepad"))
            .expect("virtual pad");
        assert!(reader.get_abs_state().unwrap()[0].value > 0);
        // Inspect the kernel device between the final clear and destruction.
        // Neither the UI nor the pointer worker can submit a corrective frame here.
        with_mixer(&engine.output, |m| {
            m.clear()?;
            assert_eq!(reader.get_abs_state()?[0].value, 0);
            Ok(())
        }).unwrap();
        wait(
            "movement after mixer reset",
            &|snapshot| snapshot.frames[0].axes[0] > 0,
            &mut || send(&mut device),
        );
        engine.set_paused(true);
        engine.set_paused(false);
        wait("quick pause clears displacement", &neutral, &mut || {});
        wait(
            "movement after quick pause",
            &|snapshot| snapshot.frames[0].axes[0] > 0,
            &mut || send(&mut device),
        );
        // The process-level control path has no GUI event to wake the
        // readers. Invoke the installed handlers only in this isolated test.
        // SAFETY: the process owns both handlers until the test exits.
        assert_eq!(unsafe { libc::raise(libc::SIGUSR1) }, 0);
        wait("signal pause", &|s| s.phase == Phase::Paused && neutral(s), &mut || {});
        assert_eq!(unsafe { libc::raise(libc::SIGUSR2) }, 0);
        wait("signal resume", &|s| s.phase == Phase::Active && s.frames[0].axes[0] > 0,
            &mut || send(&mut device));
        drop(device);
        wait("unplug clears displacement", &neutral, &mut || {});
        // No second live owner is allowed to reset the process signals.
        assert_eq!(ServiceOwner::acquire().err().unwrap().kind(), io::ErrorKind::WouldBlock);
        engine.set_paused(true);
        wait("stop while paused", &|s| s.phase == Phase::Paused, &mut || {});
        drop(engine);
        let fresh = Engine::start(Source::Auto, compile(&document)).unwrap();
        let state = fresh.snapshot().unwrap();
        assert!(!state.paused && !state.stopping);
        assert!(neutral(&state));
    }

    fn service_fixture() -> Output {
        let profile = GamepadProfile::from_ini(
            b"[Main]\nVirtualGamepads=2\n[Pad1_Buttons]\nA=4\n[Pad2_Buttons]\nB=4", None,
        ).unwrap();
        assert_eq!(profile.pad_count(), 2);
        Arc::new(Mutex::new(Mixer {
            onboard: Default::default(),
            inputs: BTreeMap::new(),
            pads: Vec::new(),
            profile,
            output_error: None,
            desktop: Some(DesktopState::new()),
        }))
    }

    #[test]
    fn returning_keyboard_preempts_optional_receiver_before_the_first_sample() {
        let output = service_fixture();
        let mut m = output.lock().unwrap();
        let optional = InputNotice { message: INPUT_FAILED, optional_denied: true };
        let required = InputNotice { optional_denied: false, ..optional };
        assert_eq!(m.input_hint(Some(&optional)), Some(INPUT_FAILED));
        m.onboard.reserved = true;
        assert_eq!(m.input_hint(Some(&optional)), None);
        m.onboard.reserved = false;
        m.inputs.insert(PathBuf::from("wired"), None);
        assert!(m.onboard.firmware.is_none());
        assert_eq!(m.input_hint(Some(&optional)), None);
        assert_eq!(m.input_hint(Some(&required)), Some(INPUT_FAILED));
        m.inputs.clear();
        assert_eq!(m.input_hint(Some(&optional)), Some(INPUT_FAILED));
    }

    // Optional short CPU sample. Use --release --ignored --nocapture. No HID,
    // rendering, driver, worker or user files. Keep timings out of pass/fail.
    #[test]
    #[ignore = "local mixer timing, no devices"]
    fn measure_mixer_reports() {
        use std::hint::black_box;

        const REPORTS: usize = 8192;
        for (case, pads, changing, remapped, second) in [
            ("idle", 1, false, false, false),
            ("held-remap", 1, false, true, false),
            ("axis", 1, true, false, false),
            ("axis-remap", 1, true, true, false),
            ("4-pads", 4, true, false, false),
            ("2-boards", 1, true, false, true),
        ] {
            let mut ini = format!("[Main]\nVirtualGamepads={pads}\n");
            for i in 1..=pads {
                ini.push_str(&format!("[Pad{i}_Axes]\nLX_Minus=4\nLX_Plus=7\nLY_Minus=22\nLY_Plus=26\n\
                    [Pad{i}_Buttons]\nA=44\nB=5\n[Pad{i}_Triggers]\nLT=225\nRT=224\n"));
            }
            let keyboard = PathBuf::from("first");
            let profile = GamepadProfile::from_ini(ini.as_bytes(), None).unwrap();
            let trace = diagnostics::PadTrace::new(Arc::new(diagnostics::Evidence::default()), profile.trace_bindings().into());
            let mut state = DesktopState::new();
            state.trace = Some(trace);
            if remapped {
                let map: Vec<_> = (4..108).map(|key| (key, if key == 4 { 7 } else if key == 7 { 4 } else { key })).collect();
                state.layouts.insert(keyboard.clone(), "fixture");
                state.assignments.insert(keyboard.clone(), map.into());
            }
            let mut mixer = Mixer {
                onboard: Default::default(), inputs: BTreeMap::new(), pads: Vec::new(), profile,
                output_error: None, desktop: Some(state),
            };
            mixer.inputs.insert(keyboard.clone(), None);
            if second {
                let other = PathBuf::from("second");
                mixer.inputs.insert(other.clone(), None);
                mixer.update(&other, &[0.; KEY_COUNT]).unwrap();
            }
            let mut levels = [0.; KEY_COUNT];
            if remapped { levels[4] = 0.6; }
            let mut times = [0u128; 7];
            for time in &mut times {
                let start = Instant::now();
                for i in 0..REPORTS {
                    if changing { levels[4] = ((i & 255) as f32 + 1.) / 256.; }
                    mixer.update(&keyboard, black_box(&levels)).unwrap();
                    black_box(&mixer.desktop.as_ref().unwrap().frames);
                }
                *time = start.elapsed().as_nanos() / REPORTS as u128;
            }
            let frames = &mixer.desktop.as_ref().unwrap().frames;
            assert_eq!(frames[..pads].iter().all(|f| f.axes[0] != 0), changing || remapped);
            times.sort_unstable();
            eprintln!("{case} median_ns={} runs={times:?}", times[3]);
        }
    }

    #[test]
    fn confirming_assignments_does_not_replace_a_live_edit() {
        let mut state = DesktopState::new();
        let key = PathBuf::from("first");
        let labels = || Some(Some(Arc::<[(u16, u16)]>::from([(4, 4), (7, 7)])));
        assert!(state.commit_layout(&key, Some("A"), labels()));
        let original = state.assignments[&key].clone();
        assert!(!state.commit_layout(&key, Some("A"), labels()));
        assert!(!state.commit_layout(&key, None, labels()));
        assert!(!state.commit_layout(&key, Some("A"), None));
        assert!(Arc::ptr_eq(&original, &state.assignments[&key]));
        assert!(state.commit_layout(&key, Some("B"), labels()));
        assert_eq!(state.layouts[&key], "B");
        assert!(state.commit_layout(&key, None, Some(Some(Arc::from([(4, 7), (7, 4)])))));
        assert!(!Arc::ptr_eq(&original, &state.assignments[&key]));
        assert!(state.commit_layout(&key, None, Some(None)));
        assert!(state.assignments.is_empty());
        assert!(!state.commit_layout(&key, None, Some(None)));
    }

    #[test]
    fn repeated_depths_keep_identity_but_never_hide_layout_onboard_or_release() {
        let output = service_fixture();
        let mut mixer = output.lock().unwrap();
        let keyboard = PathBuf::from("first");
        mixer.inputs.insert(keyboard.clone(), None);
        let mut depths = [0.; KEY_COUNT];
        depths[4] = 1.;
        let id = mixer.acquired(&keyboard, &depths, Instant::now(), false).unwrap().unwrap();
        let live = |m: &Mixer| m.desktop.as_ref().unwrap().frames[0].buttons;
        assert_eq!(live(&mixer), 1);
        assert_eq!(mixer.acquired(&keyboard, &depths, Instant::now(), false).unwrap(), Some(id));
        let state = mixer.desktop.as_mut().unwrap();
        state.layouts.insert(keyboard.clone(), "fixture");
        state.assignments.insert(keyboard.clone(), Arc::from([(4, 7), (7, 4)]));
        mixer.acquired(&keyboard, &depths, Instant::now(), true).unwrap();
        assert_eq!(live(&mixer), 0);
        mixer.desktop.as_mut().unwrap().assignments.clear();
        mixer.acquired(&keyboard, &depths, Instant::now(), true).unwrap();
        assert_eq!(live(&mixer), 1);
        for slot in [0, 63, 64, 224, 255, 256, KEY_COUNT - 1] {
            depths[slot] = 0.00001;
            mixer.update(&keyboard, &depths).unwrap();
            assert_eq!(mixer.desktop.as_ref().unwrap().depths.as_ref().unwrap()[slot], 0.00001);
        }
        mixer.onboard.reserved = true;
        for buttons in [4, 8, 0] {
            mixer.onboard.pad.buttons = buttons;
            mixer.update(&keyboard, &depths).unwrap();
            assert_eq!(live(&mixer), buttons);
        }
        mixer.onboard.reserved = false;
        mixer.remove(&keyboard).unwrap();
        mixer.inputs.insert(keyboard.clone(), None);
        assert_ne!(mixer.acquired(&keyboard, &depths, Instant::now(), false).unwrap(), Some(id));
        assert_eq!(live(&mixer), 1);
        mixer.update(&keyboard, &[0.; KEY_COUNT]).unwrap();
        assert_eq!(live(&mixer), 0);
    }

    #[test]
    fn overlay_wakes_on_unbound_space_and_release_without_a_ui_frame() {
        let output = service_fixture();
        let mut mixer = output.lock().unwrap();
        let changes = Arc::new(OverlayUpdates::default());
        changes.attach(None);
        mixer.desktop.as_mut().unwrap().overlay = Arc::downgrade(&changes);
        let keyboard = PathBuf::from("overlay-input");
        mixer.inputs.insert(keyboard.clone(), None);
        let mut depths = [0.; KEY_COUNT];
        mixer.update(&keyboard, &depths).unwrap();
        let first = changes.current();
        depths[44] = 0.41;
        mixer.update(&keyboard, &depths).unwrap();
        assert_eq!(changes.current(), first + 1);
        mixer.update(&keyboard, &depths).unwrap();
        assert_eq!(changes.current(), first + 1);
        depths[44] = 0.;
        mixer.update(&keyboard, &depths).unwrap();
        assert_eq!(changes.current(), first + 2);
        // The mixer lock is still held here. An HTTP client must be able
        // to get the release and the missed measured sample independently.
        let mut missed = Vec::with_capacity(OVERLAY_WINDOW);
        let (seq, raw, _) = changes.receive(Some(first), &STOP, Some(&mut missed));
        assert_eq!(seq, first + 2);
        assert_eq!(raw.unwrap()[44], 0.);
        assert_eq!(missed.len(), 2);
        assert_eq!(missed[1][44], 0.41);
        depths[44] = 1.;
        mixer.update(&keyboard, &depths).unwrap();
        mixer.remove(&keyboard).unwrap();
        assert_eq!(changes.current(), first + 4);
    }

    #[test]
    fn full_reset_neutralizes_held_stick_wheel_and_mouse_button_together() {
        use halljoy_mapping::mouse_preview::{FIRST_HID, WHEEL_UP};
        let output = service_fixture();
        let mut m = output.lock().unwrap();
        let mut document = ProfileDocument::default();
        document.set("Main", "MouseToStickEnabled", 1);
        document.set("Main", "MouseStickHold", 1);
        document.drop_binding(0, 10, 0, FIRST_HID, false, false).unwrap();
        document.drop_binding(0, 8, 0, WHEEL_UP, false, false).unwrap();
        m.profile = GamepadProfile::from_ini(&document.bundle().unwrap(), None).unwrap();

        let mut held = halljoy_mapping::gamepad_profile::MouseValues::default();
        held.buttons[0] = true;
        held.wheel.analog[0] = 0.75;
        let state = m.desktop.as_mut().unwrap();
        let generation = state.mouse_generation;
        state.mouse = Some(held);
        state.mouse_motion.axes = [0.75, -0.5];
        state.mouse_motion.graph = [0.7, 0.8, 1.0];
        let keyboard = PathBuf::from("other-input");
        m.inputs.insert(keyboard.clone(), None);
        m.update(&keyboard, &[0.0; KEY_COUNT]).unwrap();

        // Unplugging one keyboard must not release a live independent pointer.
        m.remove(&keyboard).unwrap();
        let frame = &m.desktop.as_ref().unwrap().frames[0];
        assert!(frame.axes[2] > 0 && frame.axes[3] < 0);
        assert!(frame.triggers[0] > 0 && frame.buttons & 1 != 0);

        m.clear().unwrap();
        let state = m.desktop.as_ref().unwrap();
        assert_eq!(state.frames[0], Frame::default());
        assert_eq!(state.mouse_motion.axes, [0.0; 2]);
        assert_eq!(state.mouse_motion.graph, [0.0; 3]);
        assert!(state.mouse.is_none());
        assert_ne!(state.mouse_generation, generation);
    }

    #[test]
    fn profile_change_discards_scroll_only_on_rebind_or_activation() {
        use halljoy_mapping::mouse_preview::{FIRST_HID, WHEEL_UP};
        let output = service_fixture();
        let mut m = output.lock().unwrap();
        let mut document = ProfileDocument::default();
        document.set("Main", "MouseToStickEnabled", 1);
        document.set("Main", "MouseStickHold", 1);
        document.drop_binding(0, 10, 0, FIRST_HID, false, false).unwrap();
        document.drop_binding(0, 8, 0, WHEEL_UP, false, false).unwrap();
        let compile = |doc: &ProfileDocument| {
            GamepadProfile::from_ini(&doc.bundle().unwrap(), None).unwrap()
        };
        m.profile = compile(&document);
        let mut held = halljoy_mapping::gamepad_profile::MouseValues::default();
        held.buttons[0] = true;
        held.wheel.analog[0] = 0.75;
        let state = m.desktop.as_mut().unwrap();
        let generation = state.mouse_generation;
        state.mouse = Some(held);
        state.mouse_motion.axes = [0.75, -0.5];

        document.drop_binding(0, 11, 0, 7, false, false).unwrap();
        m.desktop.as_mut().unwrap().pending = Some((compile(&document), false));
        m.apply_desktop_profile().unwrap();
        let state = m.desktop.as_ref().unwrap();
        assert_eq!(state.mouse_generation, generation);
        assert_eq!(state.frames[0].triggers, [191, 0]);
        assert_eq!(state.frames[0].buttons & 1, 1);

        document.unbind(0, WHEEL_UP).unwrap();
        document.drop_binding(0, 9, 0, WHEEL_UP, false, false).unwrap();
        m.desktop.as_mut().unwrap().pending = Some((compile(&document), false));
        m.apply_desktop_profile().unwrap();
        let state = m.desktop.as_mut().unwrap();
        assert_ne!(state.mouse_generation, generation);
        assert_eq!(state.frames[0].triggers, [0; 2]);
        assert_eq!(state.mouse_motion.axes, [0.75, -0.5]);
        assert_eq!(state.frames[0].buttons & 1, 1);

        state.mouse = Some(held);
        state.pending = Some((compile(&document), true));
        m.apply_desktop_profile().unwrap();
        let state = m.desktop.as_ref().unwrap();
        assert_eq!(state.frames[0].triggers, [0; 2]);
        assert_eq!(state.frames[0].axes, [0; 4]);
        assert_eq!(state.frames[0].buttons & 1, 1);
    }

    #[test]
    fn physical_binding_latches_even_if_the_key_returns_to_zero_before_redraw() {
        let output = service_fixture();
        let mut m = output.lock().unwrap();
        let path = PathBuf::from("editor-fixture");
        let mut depths = [0.; KEY_COUNT];
        m.inputs.insert(path.clone(), None);
        m.update(&path, &depths).unwrap();
        let ticket = m.desktop.as_mut().unwrap().arm_binding(vec![0x409]);
        assert!(ticket.get().is_none());
        depths[4] = 0.1;
        m.update(&path, &depths).unwrap();
        assert!(ticket.get().is_none());
        depths[4] = 0.16;
        depths[0x409] = 0.16;
        m.update(&path, &depths).unwrap();
        depths.fill(0.);
        m.update(&path, &depths).unwrap();
        assert_eq!(ticket.get(), Some(0x409));
        let closed = m.desktop.as_mut().unwrap().arm_binding(vec![]);
        drop(closed);
        depths[4] = 0.2;
        m.update(&path, &depths).unwrap();
        assert!(m.desktop.as_ref().unwrap().binding.is_none());
        let held = m.desktop.as_mut().unwrap().arm_binding(vec![]);
        assert!(held.get().is_none());
        depths[6] = 0.9;
        m.update(&path, &depths).unwrap();
        assert!(held.get().is_none());
        depths.fill(0.);
        m.update(&path, &depths).unwrap();
        depths[7] = 0.12;
        m.update(&path, &depths).unwrap();
        depths[9] = 1.;
        m.update(&path, &depths).unwrap();
        assert_eq!(held.get(), Some(7));
        let waiting = m.desktop.as_mut().unwrap().arm_binding(vec![]);
        m.remove(&path).unwrap();
        assert_eq!(waiting.get(), Some(0));
    }

    #[test]
    fn midi_polling_preserves_bound_slots_and_only_rs6_uses_even_sweeps() {
        use super::vendor::PollPolicy::{BoundKeys, Rs6};
        let output = service_fixture();
        let mut m = output.lock().unwrap();
        m.profile = GamepadProfile::from_ini(
            b"[Main]\nVirtualGamepads=1\n[Pad1_Axes]\nLX_Minus=4\n[Pad1_Buttons]\nB=6", None,
        ).unwrap();
        let mut doc = ProfileDocument::default();
        for (k, v) in [("Enabled", 1), ("K4", 61), ("K5", 63),
            ("ControlBindings", 1), ("ControlK225", 2049)] {
            doc.set("Midi", k, v);
        }
        let settings = halljoy_mapping::midi_desktop::Settings::from_profile(&doc).unwrap();
        let plan = |m: &Mixer, policy| {
            let mut classes = [9; 8];
            m.polling_priorities(policy, &[0, 4, 5, 6, 225, 7, 5, u16::MAX], &mut classes);
            classes
        };
        let pads = [0, 2, 0, 1, 0, 0, 0, 0];
        assert_eq!(plan(&m, Rs6), pads);
        assert_eq!(plan(&m, BoundKeys), pads);
        m.desktop.as_mut().unwrap().midi = Some(midi::Session::monitor_fixture(settings));
        assert_eq!(plan(&m, BoundKeys), [0, 2, 1, 1, 1, 0, 1, 0]);
        assert_eq!(plan(&m, Rs6), [0; 8]);
        m.desktop.as_mut().unwrap().midi = None;
        assert_eq!(plan(&m, BoundKeys), pads);
        assert_eq!(plan(&m, Rs6), pads);
    }

    #[test]
    fn midi_preserves_distinct_owners_under_identical_merged_depths() {
        let output = service_fixture();
        let mut m = output.lock().unwrap();
        let mut doc = ProfileDocument::default();
        for (k,v) in [
            ("Enabled", 1), ("K4", 61), ("QwertyLayers", 1), ("ShiftK4", 62),
            ("ControlBindings", 1), ("ControlK225", 2049), ("DepthPressure", 0),
        ] { doc.set("Midi", k, v); }
        let settings = halljoy_mapping::midi_desktop::Settings::from_profile(&doc).unwrap();
        m.desktop.as_mut().unwrap().midi = Some(midi::Session::monitor_fixture(settings));
        let meter = |m: &Mixer| m.desktop.as_ref().unwrap().midi.as_ref().unwrap().snapshot().0;
        let a = PathBuf::from("first");
        let b = PathBuf::from("other");
        let mut first = [0.; KEY_COUNT];
        let mut other = first;
        m.inputs.insert(a.clone(), None);
        m.inputs.insert(b.clone(), None);
        m.update(&a, &first).unwrap();
        m.update(&b, &other).unwrap();
        first[4] = 1.;
        m.update(&a, &first).unwrap();
        other[225] = 1.;
        m.update(&b, &other).unwrap();
        let merged = m.desktop.as_ref().unwrap().depths;
        other[4] = 1.;
        m.update(&b, &other).unwrap();
        assert_eq!(m.desktop.as_ref().unwrap().depths, merged);
        assert_eq!(meter(&m).active, 2);
        m.remove(&a).unwrap();
        assert_eq!(m.desktop.as_ref().unwrap().depths, merged);
        assert_eq!(meter(&m).active, 1);
        assert_eq!(meter(&m).notes.rows[0].address, 61);
        m.remove(&b).unwrap();
        assert_eq!(meter(&m).active, 0);
        assert_eq!(meter(&m).samples, 5);
    }

    #[test]
    fn repaint_is_coalesced_until_the_visible_window_consumes_a_snapshot() {
        let output = service_fixture();
        let mut mixer = output.lock().unwrap();
        let (wake, updates) = std::sync::mpsc::sync_channel(1);
        mixer.desktop.as_mut().unwrap().wake = Some(wake);
        let source = PathBuf::from("fixture");
        mixer.inputs.insert(source.clone(), None);
        let mut depths = [0.0; KEY_COUNT];
        mixer.update(&source, &depths).unwrap();
        updates.try_recv().unwrap();
        for n in 1..=1000 {
            depths[4] = n as f32 / 1000.0;
            mixer.update(&source, &depths).unwrap();
        }
        assert!(updates.try_recv().is_err());
        assert_eq!(mixer.desktop.as_ref().unwrap().frames[0].buttons, 1);
        mixer.desktop.as_mut().unwrap().wake_pending = false;
        mixer.update(&source, &depths).unwrap();
        assert!(updates.try_recv().is_err());
        mixer.remove(&source).unwrap();
        updates.try_recv().unwrap();
        assert_eq!(mixer.desktop.as_ref().unwrap().frames[0], Frame::default());
    }

    #[cfg(windows)]
    #[test]
    fn block_only_active_slots_during_attach_failure_and_retry() {
        use halljoy_mapping::{mouse_preview::FIRST_HID, remap_index::ActionIndex};
        let output = service_fixture();
        let doc = ProfileDocument::parse(
            b"[Main]\nVirtualGamepads=2\nVirtualGamepadsEnabled=1\n[Input]\nBlockBoundKeys=1\nBlockBoundMouseButtons=1"
        ).unwrap();
        let mut configs = doc.configurations().unwrap();
        configs[0].sides[0][..2].copy_from_slice(&[4, FIRST_HID]);
        configs[1].sides[0][..2].copy_from_slice(&[5, FIRST_HID + 1]);
        let indexes = [ActionIndex::new(&configs[0]), ActionIndex::new(&configs[1])];
        let plan = filter::Plan::from_profile(&doc, &indexes, None, [false; 3]);
        output.lock().unwrap().desktop.as_mut().unwrap().filter = plan;
        let active = || filter::Policy::active(&output.lock().unwrap());
        assert_eq!(active().mouse, 0);
        service_profiles(&output, |i| {
            if i == 0 { return uinput::Pad::new(i); }
            assert_eq!(active().mouse, 1, "slot 2 is still being opened");
            Err(io::ErrorKind::PermissionDenied.into())
        }).unwrap();
        assert_eq!(active().mouse, 1, "slot 1 continues to work");
        assert!(active().keyboard_enabled());
        output.lock().unwrap().desktop.as_mut().unwrap().retry_output = Instant::now();
        service_profiles(&output, |i| {
            assert_eq!(i, 1);
            uinput::Pad::new(i)
        }).unwrap();
        assert_eq!(active().mouse, 3);
    }

    #[test]
    fn kernel_creation_does_not_lock_inputs_and_edits_do_not_bypass_backoff() {
        let output = service_fixture();
        service_profiles(&output, |i| {
            assert_eq!(i, 0);
            let mut mixer = output.try_lock().expect("HID and UI should be free");
            let profile = GamepadProfile::from_ini(b"[Main]\nVirtualGamepads=2", None).unwrap();
            mixer.desktop.as_mut().unwrap().pending = Some((profile, false));
            Err(io::ErrorKind::PermissionDenied.into())
        }).unwrap();
        service_profiles(&output, |_| panic!("unexpected uinput retry")).unwrap();
        {
            let mut mixer = output.lock().unwrap();
            assert!(mixer.desktop.as_ref().unwrap().pending.is_none());
            assert_eq!(mixer.output_error.as_ref().unwrap().kind(), io::ErrorKind::PermissionDenied);
            mixer.onboard.reserved = true;
        }
        service_profiles(&output, |_| panic!("uinput during onboard")).unwrap();
        let mixer = output.lock().unwrap();
        assert!(mixer.pads.is_empty());
        assert!(mixer.output_error.is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires write access to /dev/uinput"]
    fn kernel_retry_preserves_other_slot_and_applies_latest_held_input() {
        let output = service_fixture();
        let source = PathBuf::from("fixture");
        let mut held = [0.0; KEY_COUNT];
        held[4] = 1.0;
        service_profiles(&output, |index| {
            if index == 1 { return Err(io::ErrorKind::PermissionDenied.into()); }
            let mut mixer = output.try_lock().unwrap();
            mixer.inputs.insert(source.clone(), Some(InputFrame::new(held)));
            drop(mixer);
            uinput::Pad::new(index)
        }).unwrap();
        {
            let mut mixer = output.lock().unwrap();
            assert_eq!(mixer.pads[0].as_ref().unwrap().last.buttons, 1);
            assert!(mixer.pads[1].is_none());
            mixer.desktop.as_mut().unwrap().retry_output = Instant::now();
        }
        service_profiles(&output, |index| {
            assert_eq!(index, 1);
            let mut mixer = output.try_lock().unwrap();
            mixer.remove(&source).unwrap();
            drop(mixer);
            uinput::Pad::new(index)
        }).unwrap();
        let mut mixer = output.lock().unwrap();
        assert!(mixer.output_error.is_none());
        assert!(mixer.pads.iter().all(|slot| slot.as_ref().unwrap().last == Frame::default()));
        mixer.inputs.insert(source.clone(), None);
        mixer.update(&source, &held).unwrap();
        assert_eq!(mixer.pads[0].as_ref().unwrap().last.buttons, 1);
        assert_eq!(mixer.pads[1].as_ref().unwrap().last.buttons, 2);
    }

    #[test]
    fn editing_changes_the_output_while_the_same_source_is_held() {
        let mut document = ProfileDocument::default();
        document.set("Main", "VirtualGamepadsEnabled", 1);
        document.drop_binding(0, 0, 0, 4, false, false).unwrap();
        let profile = |document: &ProfileDocument| {
            GamepadProfile::from_ini(&document.bundle().unwrap(), None).unwrap()
        };
        let mut mixer = Mixer {
            onboard: Default::default(),
            inputs: BTreeMap::new(),
            pads: Vec::new(),
            profile: profile(&document),
            output_error: None,
            desktop: Some(DesktopState::new()),
        };
        let mut raw = [0.0; KEY_COUNT];
        raw[4] = 1.0;
        let device = PathBuf::from("synthetic-keyboard");
        mixer.inputs.insert(device.clone(), None);
        mixer.desktop.as_mut().unwrap().layouts.insert(device.clone(), "Keychron K4 HE ANSI - Imported");
        assert_eq!(mixer.active_layout(), None);
        mixer.update(&device, &raw).unwrap();
        assert_eq!(mixer.active_layout(), Some("Keychron K4 HE ANSI - Imported"));
        assert_eq!(mixer.desktop.as_ref().unwrap().frames[0].axes[0], i16::MIN);

        let state = mixer.desktop.as_mut().unwrap();
        state.assignments.insert(device.clone(), Arc::from([(4, 7), (7, 4), (8, 7), (9, 0)]));
        raw[7] = 0.125;
        raw[8] = 0.25;
        raw[9] = 0.75;
        mixer.update(&device, &raw).unwrap();
        let mapped = mixer.desktop.as_ref().unwrap().depths.unwrap();
        assert_eq!((mapped[4], mapped[7], mapped[8], mapped[9]), (0.125, 1.0, 0.0, 0.0));
        mixer.desktop.as_mut().unwrap().automatic = false;
        mixer.refresh().unwrap();
        assert_eq!(mixer.desktop.as_ref().unwrap().depths.unwrap(), raw);
        mixer.desktop.as_mut().unwrap().automatic = true;
        let other = PathBuf::from("unknown-layout-keyboard");
        mixer.inputs.insert(other.clone(), None);
        assert!(mixer.active_layout().is_some());
        mixer.update(&other, &[0.0; KEY_COUNT]).unwrap();
        assert_eq!(mixer.active_layout(), None);
        assert_eq!(mixer.desktop.as_ref().unwrap().depths.unwrap(), raw);
        mixer.remove(&other).unwrap();
        assert_eq!(mixer.desktop.as_ref().unwrap().depths.unwrap(), mapped);
        mixer.desktop.as_mut().unwrap().automatic = false;
        raw[7..10].fill(0.0);
        mixer.update(&device, &raw).unwrap();
        assert!(mixer.active_layout().is_some());

        document.drop_binding(0, 1, 0, 4, false, false).unwrap();
        mixer.desktop.as_mut().unwrap().pending = Some((profile(&document), false));
        mixer.apply_desktop_profile().unwrap();
        let state = mixer.desktop.as_ref().unwrap();
        assert_eq!(state.frames[0].axes[0], i16::MAX);
        assert_eq!(state.depths.unwrap()[4], 1.0);
        mixer.remove(&device).unwrap();
        assert_eq!(mixer.active_layout(), None);
        assert!(mixer.desktop.as_ref().unwrap().assignments.is_empty());
        assert!(mixer.desktop.as_ref().unwrap().layouts.is_empty());
        assert_eq!(mixer.desktop.as_ref().unwrap().frames[0], Frame::default());
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if self.worker.is_none(){return;}

        STOP.store(true, Relaxed);
        self.inputs.notify();
        #[cfg(not(target_os = "android"))]
        if let Some(worker) = self.filter_worker.take() { let _ = worker.join(); }
        if let Some(worker) = self.mouse_worker.take() { let _ = worker.join(); }
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
        self.flush_pad_trace();
        // Close the queue before waiting for the last driver's releases.
        // No driver calls or joins run inside the input lock.
        let midi = self.output.lock().unwrap_or_else(|e| e.into_inner())
            .desktop.as_mut().and_then(|state| state.midi.take());
        drop(midi);
        self.midi_output.join();
    }
}
