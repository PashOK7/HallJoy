//! Desktop-only forwarding of unbound actions. Never capture the desktop
//! session, only a physical evdev interface paired with a live HallJoy input.
use super::*;
#[path = "feedback.rs"]
mod feedback;
use evdev::{
    Device, EventSummary, EventType, InputEvent, KeyCode as Key, MiscCode, RelativeAxisCode as Rel,
    SynchronizationCode, uinput::VirtualDevice,
};
use std::os::fd::AsRawFd;

pub(super) const MOUSE: &str = "HallJoy unbound pointer";
const KEYBOARD: &str = "HallJoy unbound keyboard";

include!("../../../HallJoyApp/src/platform/filter_policy.rs");

#[cfg(test)]
pub(super) fn first_slot_mouse(plan: &Plan) -> u8 {
    plan.for_slots(1).mouse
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
                    let blocked = if pointer && (Key::BTN_LEFT.0..=Key::BTN_EXTRA.0).contains(&code.0) {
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
            EventSummary::RelativeAxis(..) => true, // e.g. a keyboard volume dial
            EventSummary::Synchronization(..) => {
                self.scan = None;
                false
            }
            _ => false,
        }
    }
}

pub(super) fn pointer_node(device: &Device) -> bool {
    device.supported_keys().is_some_and(|keys| keys.contains(Key::BTN_LEFT))
        && device.supported_relative_axes().is_some_and(|axes|
            axes.contains(Rel::REL_X) && axes.contains(Rel::REL_Y))
}

pub(super) struct Relay {
    held: Option<Box<Held>>,
    sink: VirtualDevice,
    gate: Gate,
    pending: Vec<InputEvent>,
    forwarded: [u64; 12],
    pointer: bool,
    ready: Instant,
    grabbed: bool,
}
impl Relay {
    pub(super) fn grabbed(&self) -> bool { self.grabbed }

    pub(super) fn create(device: &Device, pointer: bool) -> io::Result<Self> {
        let name = if pointer { MOUSE } else { KEYBOARD };
        let keys = device.supported_keys().ok_or(io::ErrorKind::Unsupported)?;
        let keyboard = keys.contains(Key::KEY_A);
        // Absolute coordinates, touch slots and switches need their own
        // stateful pass-through. Never grab a node we cannot reproduce.
        if device.supported_absolute_axes().is_some()
            || device.supported_events().contains(EventType::SWITCH)
            || pointer_node(device) != pointer
            || (!pointer && !keyboard)
            || (keyboard && !device.supported_events().contains(EventType::MISC))
        {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let held = keyboard.then(|| Held::open(device)).transpose()?;
        let mut builder = VirtualDevice::builder()?.name(name).with_keys(keys)?;
        if let Some(axes) = device.supported_relative_axes() {
            builder = builder.with_relative_axes(axes)?;
        }
        let sink = builder.build()?;
        Ok(Self {
            sink,
            pointer,
            held,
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
            if let Some(held) = &self.held { held.physical.publish(Some(held.bits)); }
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
        if let Some(held) = &mut self.held { held.reset(); }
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
        let mut policy = policy;
        if let Some(held) = &mut self.held {
            held.observe(event, self.gate.scan);
        } else {
            policy.keys = [0; 4];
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
    contact: Mutex<std::sync::Weak<feedback::Contact>>,
    held: Mutex<Option<[u64; 4]>>,
}
impl Physical {
    pub(super) fn for_device(device: &Device) -> io::Result<Arc<Self>> {
        use std::{os::unix::fs::MetadataExt, sync::Weak};
        // An event number may already belong to a replacement device while
        // the old fd is being closed. Keep their pressed states independent.
        type Node = (u64, u64, u64);
        static SLOTS: Mutex<BTreeMap<Node, Weak<Physical>>> = Mutex::new(BTreeMap::new());
        let meta = std::fs::metadata(format!("/proc/self/fd/{}", device.as_raw_fd()))?;
        let id = (meta.dev(), meta.ino(), meta.rdev());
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
    pub(super) fn snapshot(&self) -> Option<[u64; 4]> {
        *self.held.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(super) fn merge(&self, down: &mut [bool]) -> bool {
        let Some(bits) = self.snapshot() else {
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
// A blocked device still has to publish physical state to the stock
// Keychron and HID++ readers, including when a pointer owns the grab.
struct Held {
    physical: Arc<Physical>,
    bits: [u64; 4],
    usage: [u8; 768],
}

impl Held {
    fn open(device: &Device) -> io::Result<Box<Self>> {
        Ok(Box::new(Self {
            physical: Physical::for_device(device)?,
            bits: [0; 4],
            usage: [0; 768],
        }))
    }
    fn reset(&mut self) {
        self.physical.publish(None);
        self.bits.fill(0);
        self.usage.fill(0);
    }
    fn observe(&mut self, event: InputEvent, scan: Option<usize>) {
        let EventSummary::Key(_, code, value) = event.destructure() else { return };
        let contact = self.physical.contact.lock().unwrap_or_else(|e| e.into_inner()).upgrade();
        if let Some(contact) = contact { contact.edge(code, value, scan); }
        let Some(slot) = self.usage.get_mut(code.0 as usize) else { return };
        if value == 1 {
            *slot = scan.filter(|&s| s < 232).unwrap_or(0) as u8;
        }
        if *slot == 0 || value == 2 { return; }
        let bit = 1u64 << (*slot % 64);
        let mask = &mut self.bits[*slot as usize / 64];
        if value == 0 {
            *mask &= !bit;
            *slot = 0;
        } else {
            *mask |= bit;
        }
        self.physical.publish(Some(self.bits));
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        if self.grabbed && let Some(held) = &self.held {
            held.physical.publish(None);
        }
    }
}

struct Keyboard {
    device: Device,
    relay: Relay,
}
impl Keyboard {
    fn new(device: Device) -> io::Result<Self> {
        device.set_nonblocking(true)?;
        let relay = Relay::create(&device, false)?;
        Ok(Self { device, relay })
    }
    fn standby(&mut self) -> io::Result<()> {
        self.relay.standby(&mut self.device)
    }
    fn process(&mut self, policy: Policy) -> io::Result<()> {
        self.relay.arm(&mut self.device)?;
        match self.device.fetch_events() {
            Ok(events) => {
                for event in events {
                    self.relay.feed(event, policy)?;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
        Ok(())
    }
}

pub(super) fn run(output: Output, wake: input_wake::Wake) {
    let mut devices = BTreeMap::<PathBuf, (bool, Vec<Keyboard>)>::new();
    let mut descriptors = Vec::new();
    let mut relay_active = false;
    let mut retry: Option<Instant> = None;
    let mut monitor = feedback::Monitor::new(&wake);
    while !STOP.load(Relaxed) {
        let reopen = !relay_active || retry.is_some_and(|at| Instant::now() >= at);
        let Ok((policy, roots, focused)) = monitor.sync(&output, reopen) else { break };
        if !policy.keyboard_enabled() {
            if relay_active {
                relay_active = false;
                retry = None;
                devices.clear();
                let _ = with_mixer(&output, |m| {
                    m.desktop.as_mut().unwrap().relay_state(false, false);
                    Ok(())
                });
            }
            descriptors.clear();
            monitor.wait(&wake, &mut descriptors, 500);
            continue;
        }
        relay_active = true;
        if let Some(roots) = roots {
            devices.retain(|root, _| roots.contains(root));
            let mut failed = false;
            for root in roots {
                if devices.contains_key(&root) { continue; }
                let inputs = evdev_input::event_devices(&root).and_then(|list| {
                    if list.is_empty() { return Err(io::ErrorKind::NotFound.into()); }
                    let combined = list.iter().any(pointer_node);
                    let keyboards = list.into_iter()
                        // The pointer reader handles these while also forwarding
                        // motion to mouse-to-stick. Two grabs would lose input.
                        .filter(|device| !pointer_node(device))
                        .map(Keyboard::new)
                        .collect::<io::Result<Vec<_>>>()?;
                    Ok((combined, keyboards))
                });
                match inputs {
                    Ok(list) => {
                        devices.insert(root, list);
                    }
                    _ => failed = true,
                }
            }
            let combined = devices.values().any(|(mixed, _)| *mixed);
            let _ = with_mixer(&output, |m| {
                m.desktop.as_mut().unwrap().relay_state(failed, combined);
                Ok(())
            });
            retry = failed.then(|| Instant::now() + Duration::from_millis(500));
        }
        let mut failed = false;
        devices.retain(|_, (_, list)| {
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
            retry = Some(Instant::now() + Duration::from_millis(500));
            let _ = with_mixer(&output, |m| {
                m.desktop.as_mut().unwrap().relay_state(true, devices.values().any(|(mixed, _)| *mixed));
                Ok(())
            });
        }
        if focused {
            descriptors.clear();
            monitor.wait(&wake, &mut descriptors, 250);
            continue;
        }
        descriptors.clear();
        descriptors.extend(devices.values().flat_map(|(_, list)| list).map(|d| libc::pollfd {
            fd: d.device.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        }));
        // An eventfd wakes on focus, settings and topology changes. Only
        // a relay still waiting for neutral keys needs a short arming timer.
        let arming = devices.values().any(|(_, list)| list.iter().any(|d| !d.relay.grabbed));
        let timeout = if arming { 25 } else { 500 };
        monitor.wait(&wake, &mut descriptors, timeout);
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
            ..Default::default()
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
        let p = Plan::from_profile(&doc, &pads, midi.as_ref(), [true; 3]).for_slots(1);
        assert!(p.blocked(4) && !p.blocked(43) && !p.blocked(226));
        assert_eq!(p.mouse, 64);
        assert_eq!(p.midi[0], 1 << 5);
        let p = Plan::from_profile(&doc, &pads, midi.as_ref(), [false; 3]).for_slots(1);
        assert!(p.blocked(43) && p.blocked(226));
        assert_eq!(p.mouse, 65);
        assert_eq!(p.midi[0], (1 << 5) | (1 << 43));
        doc.set("Main", "VirtualGamepadsEnabled", 0);
        assert!(Plan::from_profile(&doc, &pads, None, [false; 3]).for_slots(1) == Policy::default());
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
        let mut feedback = feedback::Fixture::new(reader(&mut src)?)?;
        let mut k = Keyboard::new(reader(&mut src)?)?;
        let shared = Physical::for_device(&reader(&mut src)?)?;
        let sink = reader(&mut k.relay.sink)?;
        let policy = Policy {
            keys: [16, 0, 0, 0],
            ..Policy::default()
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
            feedback.check(value == 1)?;
        }
        // The same virtual keyboard must release B on focus, ignore held A
        // and be usable again without waiting for a replacement device.
        src.emit(&[scan(4), key(Key::KEY_A, 1), scan(5), key(Key::KEY_B, 1)])?;
        let start = Instant::now();
        while !sink.get_key_state()?.contains(Key::KEY_B) {
            k.process(policy)?;
            assert!(start.elapsed() < Duration::from_secs(2));
        }
        feedback.check(true)?;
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
        // The release was delivered after standby through the ordinary
        // read-only descriptor, not the grab. Both channels must agree.
        feedback.check(false)?;
        drop(k);
        assert!(!shared.merge(&mut [false; 256]));
        reader(&mut src)?.grab()?;
        pointer_relay_in_vm(false)?;
        pointer_relay_in_vm(true)?;
        keyboard_dial_in_vm()?;
        Ok(())
    }

    fn keyboard_dial_in_vm() -> io::Result<()> {
        let keys: evdev::AttributeSet<_> = [Key::KEY_A].into_iter().collect();
        let axes: evdev::AttributeSet<_> = [Rel::REL_DIAL].into_iter().collect();
        let misc: evdev::AttributeSet<_> = [MiscCode::MSC_SCAN].into_iter().collect();
        let mut source = VirtualDevice::builder()?
            .name("HallJoy synthetic keyboard with volume dial")
            .with_keys(&keys)?
            .with_relative_axes(&axes)?
            .with_msc(&misc)?
            .build()?;
        let mut keyboard = Keyboard::new(reader(&mut source)?)?;
        let mut output = reader(&mut keyboard.relay.sink)?;
        keyboard.relay.ready = Instant::now();
        let policy = Policy { keys: [16, 0, 0, 0], mouse: 127, ..Default::default() };
        keyboard.process(policy)?;
        let dial = InputEvent::new(EventType::RELATIVE.0, Rel::REL_DIAL.0, 7);
        source.emit(&[scan(4), key(Key::KEY_A, 1), dial, scan(4), key(Key::KEY_A, 0)])?;
        let start = Instant::now();
        loop {
            keyboard.process(policy)?;
            if let Ok(events) = output.fetch_events() {
                let mut forwarded = false;
                for event in events {
                    assert_ne!(event.event_type(), EventType::KEY);
                    forwarded |= event.event_type() == EventType::RELATIVE
                        && event.code() == Rel::REL_DIAL.0 && event.value() == 7;
                }
                if forwarded { break; }
            }
            assert!(start.elapsed() < Duration::from_secs(2));
            thread::sleep(Duration::from_millis(2));
        }
        keyboard.standby()?;
        Ok(())
    }

    fn pointer_relay_in_vm(combined: bool) -> io::Result<()> {
        use evdev::AttributeSet;
        let mut keys = AttributeSet::<Key>::new();
        keys.insert(Key::BTN_LEFT);
        keys.insert(Key::BTN_RIGHT);
        if combined {
            keys.insert(Key::KEY_A);
            keys.insert(Key::KEY_B);
        }
        let mut axes = AttributeSet::<Rel>::new();
        for axis in [
            Rel::REL_X,
            Rel::REL_Y,
            Rel::REL_WHEEL,
            Rel::REL_WHEEL_HI_RES,
        ] {
            axes.insert(axis);
        }
        let misc: AttributeSet<_> = [MiscCode::MSC_SCAN].into_iter().collect();
        let mut builder = VirtualDevice::builder()?
            .name("HallJoy synthetic pointer")
            .with_keys(&keys)?
            .with_relative_axes(&axes)?;
        if combined { builder = builder.with_msc(&misc)?; }
        let mut source = builder.build()?;
        let mut input = reader(&mut source)?;
        let shared = Physical::for_device(&input)?;
        assert!(pointer_node(&input));
        assert!(Relay::create(&input, false).is_err());
        let mut relay = Relay::create(&input, true)?;
        let mut output = reader(&mut relay.sink)?;
        assert!(own_pointer(&output));
        relay.ready = Instant::now();
        relay.arm(&mut input)?;
        assert!(relay.grabbed);
        let policy = Policy {
            keys: [16, 0, 0, 0],
            mouse: 2 | 32,
            ..Default::default()
        };
        let rel = |axis: Rel, n| InputEvent::new(EventType::RELATIVE.0, axis.0, n);
        for n in [1, -1] {
            let press = i32::from(n > 0);
            let mut packet = vec![
                key(Key::BTN_LEFT, press),
                key(Key::BTN_RIGHT, press),
                rel(Rel::REL_X, 7),
                rel(Rel::REL_WHEEL, n),
                rel(Rel::REL_WHEEL_HI_RES, 120 * n),
            ];
            if combined {
                packet.extend([scan(4), key(Key::KEY_A, press), scan(5), key(Key::KEY_B, press)]);
            }
            source.emit(&packet)?;
            // Change the bindings before release. Held controls retain the
            // original forwarding decision, including opposite wheel signs.
            let policy = if press == 1 { policy } else {
                Policy { keys: [32, 0, 0, 0], mouse: 1 | 32, ..Default::default() }
            };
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
            if combined {
                assert!(observed.contains(&(EventType::KEY.0, Key::KEY_B.0, press)));
                assert!(!observed.iter().any(|e| e.0 == EventType::KEY.0 && e.1 == Key::KEY_A.0));
                assert_eq!(shared.snapshot().unwrap()[0], if press == 1 { 48 } else { 0 });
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
        assert_eq!(shared.snapshot(), None);
        reader(&mut source)?.grab()?;
        Ok(())
    }
}
