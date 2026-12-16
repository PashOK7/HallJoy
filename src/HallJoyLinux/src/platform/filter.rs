//! Desktop-only forwarding of unbound actions. Never capture the desktop
//! session, only a physical evdev interface paired with a live HallJoy input.
use super::*;
use evdev::{
    Device, EventSummary, EventType, InputEvent, KeyCode as Key, MiscCode, RelativeAxisCode as Rel,
    SynchronizationCode, uinput::VirtualDevice,
};
use halljoy_mapping::{
    gamepad_profile::ProfileDocument, midi_desktop::Settings, remap_index::ActionIndex,
};
use std::os::fd::AsRawFd;

const MOUSE: &str = "HallJoy unbound pointer";
const KEYBOARD: &str = "HallJoy unbound keyboard";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Policy {
    keys: [u64; 4],
    midi: [u64; 4],
    pub(super) mouse: u8,
}
impl Policy {
    pub fn from_profile(
        doc: &ProfileDocument,
        configs: &[ActionIndex],
        midi: Option<&Settings>,
        keep: [bool; 3],
    ) -> Self {
        let mut policy = Self::default();
        let pads = doc.get("Main", "VirtualGamepadsEnabled") != Some("0");
        let gamepad = pads && doc.get("Input", "BlockBoundKeys") == Some("1");
        let music = doc.get("Midi", "BlockBoundKeys") == Some("1");
        let pointer = pads && doc.get("Input", "BlockBoundMouseButtons") == Some("1");
        if !(gamepad || music || pointer) {
            return policy;
        }
        let bound = |hid| configs.iter().any(|pad| pad.mask(hid) != 0);
        for hid in 4u16..=231 {
            let i = hid as usize / 64;
            let mask = 1u64 << (hid % 64);
            let alt_tab = matches!(hid, 43 | 226 | 230);
            if gamepad && !(alt_tab && keep[0]) && bound(hid) {
                policy.keys[i] |= mask;
            }
            if music && !(alt_tab && keep[1]) && midi.is_some_and(|s| s.binding(hid) != 0) {
                policy.midi[i] |= mask;
            }
        }
        if pointer {
            for i in u16::from(keep[2])..7 {
                if bound(halljoy_mapping::mouse_preview::FIRST_HID + i) {
                    policy.mouse |= 1 << i;
                }
            }
        }
        policy
    }
    pub(super) fn keyboard_enabled(&self) -> bool {
        self.keys != [0; 4] || self.midi != [0; 4]
    }
    fn blocked(self, hid: usize) -> bool {
        hid < 232 && self.keys[hid / 64] & (1u64 << (hid % 64)) != 0
    }
}

// One down/up pair follows the decision at press time, even across a
// profile switch. No input text or event data is written to diagnostics.
#[derive(Default)]
struct Gate {
    scan: Option<usize>,
    muted: [u64; 12],
}
impl Gate {
    fn forward(&mut self, event: InputEvent, policy: Policy, pointer: bool) -> bool {
        match event.destructure() {
            EventSummary::Misc(_, MiscCode::MSC_SCAN, n) => {
                self.scan = ((n >> 16) == 7).then_some((n & 0xffff) as usize);
                false
            }
            EventSummary::Key(_, code, value) => {
                let hid = self.scan.take();
                let index = code.0 as usize;
                if index >= 768 {
                    return true;
                }
                let cell = &mut self.muted[index / 64];
                let bit = 1u64 << (index % 64);
                if value == 1 {
                    let blocked = if pointer {
                        let slot = match code {
                            Key::BTN_LEFT => 0,
                            Key::BTN_RIGHT => 1,
                            Key::BTN_MIDDLE => 2,
                            Key::BTN_SIDE => 3,
                            Key::BTN_EXTRA => 4,
                            _ => return true,
                        };
                        policy.mouse & (1 << slot) != 0
                    } else {
                        hid.is_some_and(|h| policy.blocked(h))
                    };
                    if blocked {
                        *cell |= bit;
                    } else {
                        *cell &= !bit;
                    }
                }
                let pass = *cell & bit == 0;
                if value == 0 {
                    *cell &= !bit;
                }
                pass
            }
            EventSummary::RelativeAxis(_, Rel::REL_WHEEL | Rel::REL_WHEEL_HI_RES, n) if pointer => {
                policy.mouse & if n > 0 { 32 } else { 64 } == 0
            }
            EventSummary::RelativeAxis(..) => pointer,
            EventSummary::Synchronization(..) => {
                self.scan = None;
                false
            }
            _ => false,
        }
    }
}

pub(super) struct Relay {
    sink: VirtualDevice,
    gate: Gate,
    pending: Vec<InputEvent>,
    forwarded: [u64; 12],
    pointer: bool,
    ready: Instant,
    grabbed: bool,
}
impl Relay {
    pub(super) fn create(device: &Device, pointer: bool) -> io::Result<Self> {
        let name = if pointer { MOUSE } else { KEYBOARD };
        let keys = device.supported_keys().ok_or(io::ErrorKind::Unsupported)?;
        if device.supported_absolute_axes().is_some() || keys.contains(Key::KEY_A) == pointer {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let mut builder = VirtualDevice::builder()?.name(name).with_keys(keys)?;
        if pointer {
            builder = builder.with_relative_axes(
                device
                    .supported_relative_axes()
                    .ok_or(io::ErrorKind::Unsupported)?,
            )?;
        } else if device.supported_relative_axes().is_some()
            || !device.supported_events().contains(EventType::MISC)
        {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let sink = builder.build()?;
        Ok(Self {
            sink,
            pointer,
            gate: Default::default(),
            pending: Vec::with_capacity(16),
            forwarded: [0; 12],
            ready: Instant::now() + Duration::from_millis(250),
            grabbed: false,
        })
    }
    // Never consume the release of a key pressed before we took ownership.
    pub(super) fn arm(&mut self, device: &mut Device) -> io::Result<()> {
        if !self.grabbed && Instant::now() >= self.ready {
            self.ready = Instant::now() + Duration::from_millis(25);
            let mut fd = libc::pollfd {
                fd: device.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: fd borrows the live evdev descriptor only for this check.
            if device.get_key_state()?.iter().next().is_some()
                || unsafe { libc::poll(&mut fd, 1, 0) } != 0
            {
                return Ok(());
            }

            device.grab()?;
            self.grabbed = true;
        }
        Ok(())
    }
    // Keep the uinput node registered across focus changes. No exclusive
    // access while configuring HallJoy. Balance only presses we forwarded.
    pub(super) fn standby(&mut self, device: &mut Device) -> io::Result<()> {
        if !self.grabbed {
            return Ok(());
        }
        device.ungrab()?;
        self.grabbed = false;
        self.gate = Gate::default();
        self.pending.clear();
        for (i, bits) in self.forwarded.iter_mut().enumerate() {
            while *bits != 0 {
                let code = (i * 64 + bits.trailing_zeros() as usize) as u16;
                self.pending
                    .push(InputEvent::new(EventType::KEY.0, code, 0));
                *bits &= *bits - 1;
            }
        }
        if !self.pending.is_empty() {
            self.sink.emit(&self.pending)?;
            self.pending.clear();
        }
        self.ready = Instant::now();
        Ok(())
    }
    pub(super) fn remove(mut self, device: &mut Device) -> io::Result<()> {
        self.standby(device)
    }
    pub(super) fn feed(&mut self, event: InputEvent, policy: Policy) -> io::Result<()> {
        if !self.grabbed {
            return Ok(());
        }
        if self.gate.forward(event, policy, self.pointer) {
            self.pending.push(event);
        }
        if matches!(
            event.destructure(),
            EventSummary::Synchronization(_, SynchronizationCode::SYN_REPORT, _)
        ) {
            if !self.pending.is_empty() {
                self.sink.emit(&self.pending)?;
                for event in &self.pending {
                    if let EventSummary::Key(_, code, value) = event.destructure()
                        && let Some(bits) = self.forwarded.get_mut(code.0 as usize / 64)
                    {
                        let bit = 1u64 << (code.0 % 64);
                        if value == 0 {
                            *bits &= !bit;
                        } else {
                            *bits |= bit;
                        }
                    }
                }
                self.pending.clear();
            }
        }
        if self.pending.len() > 1024 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }
}

pub(super) fn own_pointer(d: &Device) -> bool {
    d.name() == Some(MOUSE)
}

// Keychron's stock fallback uses physical scan codes. During an exclusive
// grab the second evdev fd receives nothing. Share only the current held
// bits, keyed by the actual kernel event device, never its virtual copy.
#[derive(Default)]
pub(super) struct Physical {
    held: Mutex<Option<[u64; 4]>>,
}
impl Physical {
    pub(super) fn for_device(device: &Device) -> io::Result<Arc<Self>> {
        use std::{os::unix::fs::MetadataExt, sync::Weak};
        static SLOTS: Mutex<BTreeMap<u64, Weak<Physical>>> = Mutex::new(BTreeMap::new());
        let id = std::fs::metadata(format!("/proc/self/fd/{}", device.as_raw_fd()))?.rdev();
        let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
        slots.retain(|_, slot| slot.strong_count() > 0);
        if let Some(slot) = slots.get(&id).and_then(Weak::upgrade) {
            return Ok(slot);
        }
        let slot = Arc::new(Self::default());
        slots.insert(id, Arc::downgrade(&slot));
        Ok(slot)
    }
    fn publish(&self, held: Option<[u64; 4]>) {
        *self.held.lock().unwrap_or_else(|e| e.into_inner()) = held;
    }
    pub(super) fn merge(&self, down: &mut [bool]) -> bool {
        let Some(bits) = *self.held.lock().unwrap_or_else(|e| e.into_inner()) else {
            return false;
        };
        for (i, &word) in bits.iter().enumerate() {
            let mut word = word;
            while word != 0 {
                if let Some(key) = down.get_mut(i * 64 + word.trailing_zeros() as usize) {
                    *key = true;
                }
                word &= word - 1;
            }
        }
        true
    }
}
struct Keyboard {
    device: Device,
    relay: Relay,
    physical: Arc<Physical>,
    held: [u64; 4],
    usage: [u8; 768],
}
impl Drop for Keyboard {
    fn drop(&mut self) {
        self.physical.publish(None);
    }
}
impl Keyboard {
    fn new(device: Device) -> io::Result<Self> {
        device.set_nonblocking(true)?;
        let relay = Relay::create(&device, false)?;
        let physical = Physical::for_device(&device)?;
        Ok(Self {
            device,
            relay,
            physical,
            held: [0; 4],
            usage: [0; 768],
        })
    }
    fn standby(&mut self) -> io::Result<()> {
        if self.relay.grabbed {
            self.physical.publish(None);
            self.held.fill(0);
            self.usage.fill(0);
            self.relay.standby(&mut self.device)?;
        }
        Ok(())
    }
    fn process(&mut self, policy: Policy) -> io::Result<()> {
        let before = self.relay.grabbed;
        self.relay.arm(&mut self.device)?;
        if !before && self.relay.grabbed {
            self.physical.publish(Some(self.held));
        }
        match self.device.fetch_events() {
            Ok(events) => {
                for event in events {
                    if self.relay.grabbed
                        && let EventSummary::Key(_, code, value) = event.destructure()
                        && let Some(slot) = self.usage.get_mut(code.0 as usize)
                    {
                        if value == 1 {
                            *slot = self.relay.gate.scan.filter(|&s| s < 232).unwrap_or(0) as u8;
                        }
                        if *slot != 0 && value != 2 {
                            let bit = 1u64 << (*slot % 64);
                            let mask = &mut self.held[*slot as usize / 64];
                            if value == 0 {
                                *mask &= !bit;
                                *slot = 0;
                            } else {
                                *mask |= bit;
                            }
                            self.physical.publish(Some(self.held));
                        }
                    }
                    self.relay.feed(event, policy)?;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
        Ok(())
    }
}

pub(super) fn run(output: Output) {
    let mut devices = BTreeMap::<PathBuf, Vec<Keyboard>>::new();
    let mut descriptors = Vec::new();
    let mut next = Instant::now();
    while !STOP.load(Relaxed) {
        let paused = PAUSE.load(Relaxed);
        let scan = Instant::now() >= next;
        let Ok((policy, roots, focused)) = with_mixer(&output, |mixer| {
            let state = mixer.desktop.as_ref().unwrap();
            let mut policy = if paused || state.failure.is_some() || state.pending.is_some() {
                Policy::default()
            } else {
                state.filter
            };
            if mixer.output_error.is_some() || mixer.pads.is_empty() {
                policy.keys = [0; 4];
            }
            if state.midi.as_ref().is_some_and(|m| m.connected()) {
                for i in 0..4 {
                    policy.keys[i] |= policy.midi[i];
                }
            }
            let roots = if policy.keys == [0; 4] {
                None
            } else if scan {
                Some(
                    mixer
                        .inputs
                        .iter()
                        .filter(|(_, frame)| frame.is_some())
                        .map(|(key, _)| key.clone())
                        .collect::<BTreeSet<_>>(),
                )
            } else {
                Some(BTreeSet::new())
            };
            Ok((policy, roots, state.filter_focus))
        }) else {
            break;
        };
        let Some(roots) = roots else {
            devices.clear();
            next = Instant::now();
            let _ = with_mixer(&output, |m| {
                m.desktop.as_mut().unwrap().filter_error = false;
                Ok(())
            });
            thread::park_timeout(Duration::from_millis(250));
            continue;
        };
        if scan {
            devices.retain(|root, _| roots.contains(root));
            let mut failed = false;
            for root in roots {
                if devices.contains_key(&root) {
                    continue;
                }
                let inputs = vendor::digital_keyboards(&root).and_then(|list| {
                    list.into_iter()
                        .map(Keyboard::new)
                        .collect::<io::Result<Vec<_>>>()
                });
                match inputs {
                    Ok(list) if !list.is_empty() => {
                        devices.insert(root, list);
                    }
                    _ => failed = true,
                }
            }
            let _ = with_mixer(&output, |m| {
                m.desktop.as_mut().unwrap().filter_error = failed;
                Ok(())
            });
            next = Instant::now() + Duration::from_millis(250);
        }
        let mut failed = false;
        devices.retain(|root, list| {
            if !with_mixer(&output, |m| {
                Ok(m.inputs.get(root).is_some_and(|frame| frame.is_some()))
            })
            .unwrap_or(false)
            {
                return false;
            }
            let ok = list.iter_mut().all(|d| {
                if focused {
                    d.standby()
                } else {
                    d.process(policy)
                }
                .is_ok()
            });
            failed |= !ok;
            ok
        });
        if failed {
            let _ = with_mixer(&output, |m| {
                m.desktop.as_mut().unwrap().filter_error = true;
                Ok(())
            });
        }
        if focused {
            // set_filter unparks immediately when the user returns to a game.
            thread::park_timeout(Duration::from_millis(250));
            continue;
        }
        descriptors.clear();
        descriptors.extend(devices.values().flatten().map(|d| libc::pollfd {
            fd: d.device.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        }));
        if descriptors.is_empty() {
            thread::park_timeout(Duration::from_millis(80));
        }
        // SAFETY: all descriptors are live for this bounded call.
        else {
            unsafe {
                libc::poll(
                    descriptors.as_mut_ptr(),
                    descriptors.len() as libc::nfds_t,
                    25,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scan(code: i32) -> InputEvent {
        InputEvent::new(EventType::MISC.0, MiscCode::MSC_SCAN.0, 0x70000 + code)
    }
    fn key(k: Key, v: i32) -> InputEvent {
        InputEvent::new(EventType::KEY.0, k.0, v)
    }
    #[test]
    fn release_decisions_and_both_scroll_resolutions() {
        let mut gate = Gate::default();
        let off = Policy::default();
        let on = Policy {
            keys: [16, 0, 0, 0],
            midi: [0; 4],
            mouse: 2 | 32,
        };
        assert!(!gate.forward(scan(4), on, false));
        assert!(!gate.forward(key(Key::KEY_A, 1), on, false));
        assert!(!gate.forward(key(Key::KEY_A, 2), off, false));
        assert!(!gate.forward(key(Key::KEY_A, 0), off, false));
        assert!(gate.forward(key(Key::KEY_A, 1), on, false)); // no MSC_SCAN, pass through
        assert!(gate.forward(key(Key::KEY_A, 0), on, false));
        assert!(gate.forward(key(Key::BTN_LEFT, 1), on, true));
        assert!(!gate.forward(key(Key::BTN_RIGHT, 1), on, true));
        assert!(!gate.forward(key(Key::BTN_RIGHT, 0), off, true));
        for axis in [Rel::REL_WHEEL, Rel::REL_WHEEL_HI_RES] {
            for n in [-1, 1] {
                assert_eq!(
                    gate.forward(InputEvent::new(EventType::RELATIVE.0, axis.0, n), on, true),
                    n < 0
                );
            }
        }
        assert!(gate.forward(
            InputEvent::new(EventType::RELATIVE.0, Rel::REL_X.0, 9),
            on,
            true
        ));
    }
    #[test]
    fn disabled_pads_midi_and_exceptions_are_independent() {
        let mut doc=ProfileDocument::parse(b"[Main]\nVirtualGamepadsEnabled=1\n[Input]\nBlockBoundKeys=1\nBlockBoundMouseButtons=1\n[Midi]\nEnabled=1\nBlockBoundKeys=1\nK5=60\nK43=61\n").unwrap();
        let configs = doc.configurations().unwrap();
        let mut config = configs.into_iter().next().unwrap();
        config.sides[0][..5].copy_from_slice(&[4, 43, 226, 240, 246]);
        let pads = [ActionIndex::new(&config)];
        let midi = Settings::from_profile(&doc);
        let p = Policy::from_profile(&doc, &pads, midi.as_ref(), [true; 3]);
        assert!(p.blocked(4) && !p.blocked(43) && !p.blocked(226));
        assert_eq!(p.mouse, 64);
        assert_eq!(p.midi[0], 1 << 5);
        let p = Policy::from_profile(&doc, &pads, midi.as_ref(), [false; 3]);
        assert!(p.blocked(43) && p.blocked(226));
        assert_eq!(p.mouse, 65);
        assert_eq!(p.midi[0], (1 << 5) | (1 << 43));
        doc.set("Main", "VirtualGamepadsEnabled", 0);
        assert!(Policy::from_profile(&doc, &pads, None, [false; 3]) == Policy::default());
    }
    fn reader(device: &mut VirtualDevice) -> io::Result<Device> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            for node in device.enumerate_dev_nodes_blocking()? {
                if let Ok(d) = Device::open(node?) {
                    d.set_nonblocking(true)?;
                    return Ok(d);
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
        Err(io::ErrorKind::TimedOut.into())
    }
    #[test]
    #[ignore = "synthetic evdev in isolated guest only"]
    fn filter_forwarding_in_vm() -> io::Result<()> {
        use evdev::AttributeSet;
        let mut keys = AttributeSet::<Key>::new();
        keys.insert(Key::KEY_A);
        keys.insert(Key::KEY_B);
        let mut misc = AttributeSet::<MiscCode>::new();
        misc.insert(MiscCode::MSC_SCAN);
        let mut src = VirtualDevice::builder()?
            .name("HallJoy relay test")
            .with_keys(&keys)?
            .with_msc(&misc)?
            .build()?;
        let mut k = Keyboard::new(reader(&mut src)?)?;
        let shared = Physical::for_device(&reader(&mut src)?)?;
        let sink = reader(&mut k.relay.sink)?;
        let policy = Policy {
            keys: [16, 0, 0, 0],
            midi: [0; 4],
            mouse: 0,
        };
        k.relay.ready = Instant::now();
        k.process(policy)?;
        assert!(k.relay.grabbed);
        for value in [1, 0] {
            src.emit(&[
                scan(4),
                key(Key::KEY_A, value),
                scan(5),
                key(Key::KEY_B, value),
            ])?;
            let start = Instant::now();
            loop {
                k.process(policy)?;
                let mut held = [false; 256];
                assert!(shared.merge(&mut held));
                let keys = sink.get_key_state()?;
                assert!(!keys.contains(Key::KEY_A));
                if keys.contains(Key::KEY_B) == (value != 0)
                    && held[4] == (value != 0)
                    && held[5] == held[4]
                {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(1));
                thread::sleep(Duration::from_millis(2));
            }
        }
        // The same virtual keyboard must release B on focus, ignore held A
        // and be usable again without waiting for a replacement device.
        src.emit(&[scan(4), key(Key::KEY_A, 1), scan(5), key(Key::KEY_B, 1)])?;
        let start = Instant::now();
        while !sink.get_key_state()?.contains(Key::KEY_B) {
            k.process(policy)?;
            assert!(start.elapsed() < Duration::from_secs(2));
        }
        k.standby()?;
        assert!(!k.relay.grabbed);
        assert!(!shared.merge(&mut [false; 256]));
        assert!(!sink.get_key_state()?.contains(Key::KEY_B));
        k.process(policy)?;
        assert!(!k.relay.grabbed);
        src.emit(&[scan(4), key(Key::KEY_A, 0), scan(5), key(Key::KEY_B, 0)])?;
        let start = Instant::now();
        while !k.relay.grabbed {
            k.process(policy)?;
            assert!(start.elapsed() < Duration::from_millis(200));
            thread::sleep(Duration::from_millis(2));
        }
        drop(k);
        assert!(!shared.merge(&mut [false; 256]));
        reader(&mut src)?.grab()?;
        pointer_relay_in_vm()?;
        Ok(())
    }

    fn pointer_relay_in_vm() -> io::Result<()> {
        use evdev::AttributeSet;
        let mut keys = AttributeSet::<Key>::new();
        keys.insert(Key::BTN_LEFT);
        keys.insert(Key::BTN_RIGHT);
        let mut axes = AttributeSet::<Rel>::new();
        for axis in [
            Rel::REL_X,
            Rel::REL_Y,
            Rel::REL_WHEEL,
            Rel::REL_WHEEL_HI_RES,
        ] {
            axes.insert(axis);
        }
        let mut source = VirtualDevice::builder()?
            .name("HallJoy synthetic pointer")
            .with_keys(&keys)?
            .with_relative_axes(&axes)?
            .build()?;
        let mut input = reader(&mut source)?;
        let mut relay = Relay::create(&input, true)?;
        let mut output = reader(&mut relay.sink)?;
        assert!(own_pointer(&output));
        relay.ready = Instant::now();
        relay.arm(&mut input)?;
        assert!(relay.grabbed);
        let policy = Policy {
            mouse: 2 | 32,
            ..Default::default()
        };
        let rel = |axis: Rel, n| InputEvent::new(EventType::RELATIVE.0, axis.0, n);
        for n in [1, -1] {
            let press = i32::from(n > 0);
            source.emit(&[
                key(Key::BTN_LEFT, press),
                key(Key::BTN_RIGHT, press),
                rel(Rel::REL_X, 7),
                rel(Rel::REL_WHEEL, n),
                rel(Rel::REL_WHEEL_HI_RES, 120 * n),
            ])?;
            let start = Instant::now();
            let mut observed = Vec::new();
            while observed.last() != Some(&(EventType::SYNCHRONIZATION.0, 0, 0)) {
                if let Ok(events) = input.fetch_events() {
                    for event in events {
                        relay.feed(event, policy)?;
                    }
                }
                if let Ok(events) = output.fetch_events() {
                    observed.extend(events.map(|e| (e.event_type().0, e.code(), e.value())));
                }
                assert!(start.elapsed() < Duration::from_secs(2), "{observed:?}");
                thread::sleep(Duration::from_millis(2));
            }
            assert!(observed.contains(&(EventType::KEY.0, Key::BTN_LEFT.0, press)));
            assert!(
                !observed
                    .iter()
                    .any(|e| e.0 == EventType::KEY.0 && e.1 == Key::BTN_RIGHT.0)
            );
            assert!(observed.contains(&(EventType::RELATIVE.0, Rel::REL_X.0, 7)));
            for axis in [Rel::REL_WHEEL, Rel::REL_WHEEL_HI_RES] {
                assert_eq!(
                    observed
                        .iter()
                        .any(|e| e.0 == EventType::RELATIVE.0 && e.1 == axis.0),
                    n < 0
                );
            }
        }
        relay.remove(&mut input)?;
        reader(&mut source)?.grab()?;
        Ok(())
    }
}
