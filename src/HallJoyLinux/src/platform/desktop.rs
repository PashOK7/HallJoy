use super::*;

type Assignments = Arc<[(u16, u16)]>;

// Read only from the original frame. Swaps must not cascade, and two
// switches assigned to one output hold it until both have released.
pub(super) fn remap_depths(raw: &Depths, assignments: &[(u16, u16)]) -> Depths {
    let mut result = [0.0f32; halljoy_mapping::KEY_COUNT];
    for &(factory, assigned) in assignments {
        if assigned != 0 && let Some(src) = raw.get(factory as usize)
            && let Some(dst) = result.get_mut(assigned as usize)
        {
            *dst = dst.max(*src);
        }
    }
    result
}

pub(super) struct DesktopState {
    pub(super) automatic: bool,
    pub(super) assignments: BTreeMap<PathBuf, Assignments>,
    pub(super) midi: Option<super::midi::Session>,
    pub(super) pending: Option<(GamepadProfile, bool)>,
    pub(super) mouse_motion: MouseMotion,
    pub(super) mouse_generation: u64,
    pub(super) mouse_motion_visible: bool,
    pub(super) mouse: Option<halljoy_mapping::gamepad_profile::MouseValues>,
    pub(super) mouse_settings: MouseSettings,
    pub(super) mouse_denied: bool,
    pub(super) mouse_repaint: Option<eframe::egui::Context>,
    pub(super) depths: Option<Depths>,
    pub(super) layouts: BTreeMap<PathBuf, &'static str>,
    pub(super) frames: [Frame; 4],
    pub(super) input_notice: Option<String>,
    pub(super) failure: Option<String>,
    pub(super) filter: filter::Policy,
    pub(super) filter_focus: bool,
    pub(super) filter_error: bool,
    pub(super) mouse_filter_error: bool,
    retry_output: Instant,
}

pub struct Snapshot {
    pub assignments: Option<Assignments>,
    pub onboard_available: bool,
    pub onboard_requested: bool,
    pub midi: (halljoy_mapping::midi_desktop::Meter, u8),
    pub depths: Option<Depths>,
    pub layout: Option<&'static str>,
    pub mouse_depths: [f32; 7],
    pub mouse_denied: bool,
    pub mouse_motion: MouseMotion,
    pub frames: [Frame; 4],
    pub paused: bool,
    pub notice: Option<String>,
    pub stopping: bool,
}

impl Mixer {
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
            if activated || previous != next {
                state.mouse_motion = MouseMotion::default();
                state.mouse_generation = state.mouse_generation.wrapping_add(1);
            }
            self.profile = profile;
            self.onboard.dirty = true;
        }
        let wanted = if self.onboard.reserved { 0 } else { self.profile.pad_count() };
        let resize = self.pads.len() != wanted && (changed || Instant::now() >= state.retry_output);
        if resize {
            let new_pads = (self.pads.len()..wanted)
                .map(|index| {
                    Ok(PadOutput {
                        device: uinput::Pad::new(index)?,
                        last: Frame::default(),
                    })
                })
                .collect::<io::Result<Vec<_>>>();
            match new_pads {
                Ok(new_pads) => {
                    self.pads.truncate(wanted);
                    self.pads.extend(new_pads);
                    self.output_error = None;
                }
                Err(error) => {
                    self.output_error = Some(io::Error::new(
                        error.kind(),
                        format!("Gamepad output unavailable (/dev/uinput): {error}"),
                    ));
                    state.retry_output = Instant::now() + Duration::from_secs(2);
                }
            }
        }
        // While paused, always send neutral reports, including newly created pads.
        if PAUSE.load(Relaxed) {
            return self.clear();
        }
        if changed || resize {
            self.refresh()?;
        }
        Ok(())
    }
}

pub struct Engine {
    output: Output,
    worker: Option<JoinHandle<()>>,
    mouse_worker: Option<JoinHandle<()>>,
    filter_worker: Option<JoinHandle<()>>,
}

impl Engine {
    pub fn start(source: Source, profile: GamepadProfile) -> io::Result<Self> {
        register_control_signals()?;
        let output = Arc::new(Mutex::new(Mixer {
            onboard: onboard::Mode { requested: matches!(source, Source::K4Onboard), keep_alt_tab: true, ..Default::default() },
            inputs: BTreeMap::new(),
            pads: Vec::new(),
            profile,
            output_error: None,
            desktop: Some(DesktopState {
                midi: None,
                pending: None,
                mouse: None,
                mouse_motion: MouseMotion::default(),
                mouse_generation: 0,
                mouse_motion_visible: false,
                mouse_settings: MouseSettings::default(),
                mouse_denied: false,
                filter: Default::default(),
                filter_focus: true,
                filter_error: false,
                mouse_filter_error: false,
                mouse_repaint: None,
                depths: None,
                automatic: true,
                assignments: BTreeMap::new(),
                layouts: BTreeMap::new(),
                frames: std::array::from_fn(|_| Frame::default()),
                input_notice: None,
                failure: None,
                retry_output: Instant::now(),
            }),
        }));
        let shared = Arc::clone(&output);
        let worker = thread::Builder::new()
            .name("halljoy-engine".into())
            .spawn(move || {
                if let Err(error) = run_service(source, Arc::clone(&shared)) {
                    let _ = with_mixer(&shared, |mixer| {
                        mixer.desktop.as_mut().unwrap().failure = Some(error.to_string());
                        Ok(())
                    });
                }
            })?;
        let mut engine = Self {
            output,
            worker: Some(worker),
            mouse_worker: None,
            filter_worker: None,
        };
        let shared = Arc::clone(&engine.output);
        engine.mouse_worker = Some(
            thread::Builder::new()
                .name("halljoy-mouse".into())
                .spawn(move || mouse::run(shared))?,
        );
        Ok(engine)
    }

    pub fn set_filter(&mut self, policy: filter::Policy, focus: bool) -> io::Result<()> {
        if self.filter_worker.is_none() && policy.keyboard_enabled() {
            let shared = Arc::clone(&self.output);
            self.filter_worker = Some(thread::Builder::new()
                .name("halljoy-bindings".into())
                .spawn(move || filter::run(shared))?);
        }
        with_mixer(&self.output, |mixer| {
            let state = mixer.desktop.as_mut().unwrap();
            state.filter = policy;
            state.filter_focus = focus;
            Ok(())
        })?;
        if let Some(worker) = &self.filter_worker { worker.thread().unpark(); }
        self.mouse_worker.as_ref().unwrap().thread().unpark();
        Ok(())
    }

    pub fn replace_profile(&self, profile: GamepadProfile, activated: bool) -> io::Result<()> {
        with_mixer(&self.output, |mixer| {
            let state = mixer.desktop.as_mut().unwrap();
            let activated = activated || state.pending.as_ref().is_some_and(|(_, reset)| *reset);
            state.pending = Some((profile, activated));
            Ok(())
        })?;
        self.worker.as_ref().unwrap().thread().unpark();
        self.mouse_worker.as_ref().unwrap().thread().unpark();
        Ok(())
    }

    pub fn set_midi(&self, settings: Option<halljoy_mapping::midi_desktop::Settings>, reconnect: bool) -> io::Result<()> {
        // Never wait for ALSA while the mixer is locked.
        if !reconnect && let Some(config) = &settings {
            let player = halljoy_mapping::midi_desktop::Player::new(config.clone());
            if with_mixer(&self.output, |mixer| {
                let state = mixer.desktop.as_mut().unwrap();
                if let Some(midi) = &mut state.midi {
                    midi.replace(player);
                    midi.sample(state.depths.as_ref().filter(|_| !PAUSE.load(Relaxed)));
                    return Ok(true);
                }
                Ok(false)
            })? { return Ok(()); }
        }
        let mut next = settings.map(super::midi::Session::open).transpose()?;
        with_mixer(&self.output, |mixer| {
            let state = mixer.desktop.as_mut().unwrap();
            if let Some(midi) = &mut next {
                midi.sample(state.depths.as_ref().filter(|_| !PAUSE.load(Relaxed)));
            }
            std::mem::swap(&mut state.midi, &mut next);
            Ok(())
        })
    }

    pub fn set_mouse_settings(&self, settings: MouseSettings) -> io::Result<()> {
        with_mixer(&self.output, |mixer| {
            mixer.desktop.as_mut().unwrap().mouse_settings = settings;
            Ok(())
        })?;
        self.mouse_worker.as_ref().unwrap().thread().unpark();
        Ok(())
    }

    pub fn set_mouse_repaint(&self, context: eframe::egui::Context) -> io::Result<()> {
        with_mixer(&self.output, |mixer| {
            mixer.desktop.as_mut().unwrap().mouse_repaint = Some(context);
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
        with_mixer(&self.output, |mixer| {
            if !enabled && mixer.onboard.requested {
                EPOCH.fetch_add(1, Relaxed);
            }
            mixer.onboard.select(enabled, keep_alt_tab);
            Ok(())
        })?;
        self.worker.as_ref().unwrap().thread().unpark();
        Ok(())
    }

    pub fn set_automatic_layout(&self, automatic: bool) -> io::Result<()> {
        with_mixer(&self.output, |mixer| {
            let state = mixer.desktop.as_mut().unwrap();
            if state.automatic == automatic { return Ok(()); }
            state.automatic = automatic;
            mixer.refresh()
        })
    }

    pub fn set_paused(&self, paused: bool) {
        PAUSE.store(paused, Relaxed);
        if paused {
            EPOCH.fetch_add(1, Relaxed);
        }
        self.worker.as_ref().unwrap().thread().unpark();
        self.mouse_worker.as_ref().unwrap().thread().unpark();
    }

    pub fn overlay_source(&self) -> impl Fn() -> Option<Depths> + Send + Sync + 'static {
        let output = Arc::clone(&self.output);
        move || {
            with_mixer(&output, |mixer| {
                let active = !PAUSE.load(Relaxed) && !STOP.load(Relaxed);
                Ok(mixer
                    .desktop
                    .as_ref()
                    .and_then(|state| state.depths)
                    .filter(|_| active))
            })
            .ok()
            .flatten()
        }
    }

    pub fn snapshot(&self) -> io::Result<Snapshot> {
        with_mixer(&self.output, |mixer| {
            let state = mixer.desktop.as_ref().unwrap();
            Ok(Snapshot {
                onboard_available: mixer.onboard.capable.is_some() || mixer.onboard.reserved || mixer.onboard.failed.is_some(),
                onboard_requested: mixer.onboard.requested,
                midi: state.midi.as_ref().map(|m| m.snapshot()).unwrap_or_default(),
                depths: state.depths,
                assignments: mixer.active_assignments().cloned(),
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
                paused: PAUSE.load(Relaxed),
                notice: state
                    .failure
                    .clone()
                    .or_else(|| mixer.onboard.failed.clone())
                    .or_else(|| mixer.output_error.as_ref().map(ToString::to_string))
                    .or_else(|| state.input_notice.clone())
                    .or_else(|| (state.filter_error || state.mouse_filter_error).then(||
                        "Block Bound Keys unavailable for a device. Check evdev and uinput access.".into())),
                stopping: STOP.load(Relaxed),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use halljoy_mapping::{KEY_COUNT, gamepad_profile::ProfileDocument};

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
        drop(device);
        wait("unplug clears displacement", &neutral, &mut || {});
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
            desktop: Some(DesktopState {
                midi: None,
                pending: None,
                mouse: None,
                mouse_motion: MouseMotion::default(),
                mouse_generation: 0,
                mouse_motion_visible: false,
                mouse_settings: MouseSettings::default(),
                mouse_denied: false,
                filter: Default::default(),
                filter_focus: true,
                filter_error: false,
                mouse_filter_error: false,
                mouse_repaint: None,
                depths: None,
                automatic: true,
                assignments: BTreeMap::new(),
                layouts: BTreeMap::new(),
                frames: std::array::from_fn(|_| Frame::default()),
                input_notice: None,
                failure: None,
                retry_output: Instant::now() + Duration::from_secs(60),
            }),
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
        STOP.store(true, Relaxed);
        if let Some(worker) = self.filter_worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
        if let Some(worker) = self.mouse_worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}
