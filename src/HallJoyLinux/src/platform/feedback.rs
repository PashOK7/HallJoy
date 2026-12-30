//! Read-only evdev feedback for USB parents with a live HallJoy session.
//! A grab redirects events to the relay, so it feeds the same contact instead
//! of polling key state, opening a second grab or synthesizing analog data.
use super::*;
use crate::platform::{digital_preview::{Owners, Preview}, midi::controls::Digital};

struct Bus {
    owners: Owners,
    controls: Option<Arc<Digital>>,
    shortcuts: Option<Arc<commands::Commands>>,
    focused: bool,
    start: Instant,
    wake: input_wake::Wake,
}

impl Bus {
    fn controls(&mut self, next: Option<Arc<Digital>>) {
        if let Some(keys) = &next && keys.rearm() {
            for hid in 4..232 {
                if self.owners.held(hid) { keys.seed(hid); }
            }
        }
        self.controls = next;
    }

    fn shortcuts(&mut self, commands: &Arc<commands::Commands>, focused: bool) {
        self.focused = focused;
        if self.shortcuts.as_ref().is_some_and(|s| Arc::ptr_eq(s, commands)) { return; }
        self.shortcuts = Some(commands.clone());
        if commands.enabled() {
            for hid in 4..232 {
                if self.owners.held(hid) { commands.seed(hid); }
            }
        }
    }

    fn key(&mut self, id: usize, hid: u16, pressed: bool) {
        let now = Instant::now();
        if !self.owners.key(id, hid, pressed, now) { return; }
        // Only active USB parents reach this bus. No extra reads or grabs for
        // shortcuts. The compositor owns global activation while paused.
        if let Some(commands) = &self.shortcuts
            && (!pressed || commands.enabled() && !PAUSE.load(Relaxed) && !STOP.load(Relaxed))
            && commands.digital(hid, pressed, self.focused).1
        {
            commands.notify();
        }
        if let Some(keys) = &self.controls
            && keys.push(hid, pressed, now.duration_since(self.start).as_millis() as u32, true)
        {
            self.wake.notify();
        }
        self.owners.flush(now);
    }
}

// One weak subscription per verified evdev node. The same key code on two
// physical keyboards must not release another device's gate. Never keep a
// device handle in the relay after its USB input disappears.
pub(super) struct Contact {
    bus: Arc<Mutex<Bus>>,
    held: Mutex<[u8; 768]>,
}

impl Contact {
    fn id(&self) -> usize { self as *const Self as usize }

    pub(super) fn edge(&self, code: Key, value: i32, scan: Option<usize>) {
        if value != 0 && value != 1 { return; }
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let Some(slot) = held.get_mut(code.0 as usize) else { return };
        let next = if value == 0 { 0 } else {
            let Some(hid @ 4..=231) = scan else { return };
            hid as u8
        };
        let old = std::mem::replace(slot, next);
        if old == next { return; }
        let mut bus = self.bus.lock().unwrap_or_else(|e| e.into_inner());
        if old != 0 && !held.contains(&old) { bus.key(self.id(), u16::from(old), false); }
        if next != 0 { bus.key(self.id(), u16::from(next), true); }
    }
}

impl Drop for Contact {
    fn drop(&mut self) {
        let mut bus = self.bus.lock().unwrap_or_else(|e| e.into_inner());
        for &hid in &*self.held.lock().unwrap_or_else(|e| e.into_inner()) {
            if hid != 0 { bus.key(self.id(), u16::from(hid), false); }
        }
        bus.owners.removed(self.id());
        bus.owners.flush(Instant::now());
    }
}

struct Stream {
    device: Device,
    contact: Arc<Contact>,
    _physical: Arc<Physical>,
    scan: Option<usize>,
}
impl Stream {
    fn open(device: Device, bus: &Arc<Mutex<Bus>>) -> io::Result<Self> {
        device.set_nonblocking(true)?;
        let physical = Physical::for_device(&device)?;
        let contact = Arc::new(Contact { bus: bus.clone(), held: Mutex::new([0; 768]) });
        *physical.contact.lock().unwrap_or_else(|e| e.into_inner()) = Arc::downgrade(&contact);
        Ok(Self { device, contact, _physical: physical, scan: None })
    }

    fn drain(&mut self) -> io::Result<()> {
        match self.device.fetch_events() {
            Ok(events) => for event in events {
                match event.destructure() {
                    EventSummary::Misc(_, MiscCode::MSC_SCAN, scan) => {
                        self.scan = (scan >> 16 == 7).then_some((scan & 0xffff) as usize);
                    }
                    EventSummary::Key(_, code, value) => self.contact.edge(code, value, self.scan.take()),
                    EventSummary::Synchronization(..) => self.scan = None,
                    _ => {}
                }
            },
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
        Ok(())
    }
}

pub(super) struct Monitor {
    streams: BTreeMap<PathBuf, Vec<Stream>>,
    display: Arc<Preview>,
    bus: Arc<Mutex<Bus>>,
    revision: Option<u64>,
    retry: Option<Instant>,
    delay: i32,
}
impl Monitor {
    pub(super) fn new(wake: &input_wake::Wake) -> Self {
        let display = Arc::new(Preview::default());
        let bus = Arc::new(Mutex::new(Bus {
            owners: Owners::new(display.clone()), controls: None, shortcuts: None,
            focused: false, start: Instant::now(), wake: wake.clone(),
        }));
        Self { streams: BTreeMap::new(), display, bus, revision: None, retry: None, delay: 500 }
    }

    // Take the filter policy and feedback registrations in one mixer visit.
    // Clone device paths only on topology/enable changes or a timed retry.
    pub(super) fn sync(&mut self, output: &Output, open_relay: bool)
        -> io::Result<(Policy, Option<BTreeSet<PathBuf>>, bool)>
    {
        let (roots, rescan, digital, commands, focused, pending_edit, policy) = with_mixer(output, |m| {
            let state = m.desktop.as_ref().unwrap();
            let active = state.depths.is_some() && !PAUSE.load(Relaxed);
            let revision = active.then_some(state.input_revision);
            let rescan = revision != self.revision || self.retry.is_some_and(|t| t <= Instant::now());
            let policy = Policy::active(m);
            if rescan {
                self.revision = revision;
                self.retry = None;
                let _ = self.display.target.set(Arc::downgrade(&state.commands));
            }
            let list = if rescan || open_relay && policy.keyboard_enabled() {
                Some(if active {
                    m.inputs.iter().filter(|(_, s)| s.is_some()).map(|(root, _)| root.clone()).collect::<BTreeSet<_>>()
                } else { BTreeSet::new() })
            } else { None };
            let digital = if active { state.midi.as_ref().and_then(|s| s.digital.clone()) } else { None };
            Ok((list, rescan, digital, state.commands.clone(), state.filter_focus, state.pending.is_some(), policy))
        })?;
        {
            let mut bus = self.bus.lock().unwrap_or_else(|e| e.into_inner());
            bus.controls(digital);
            bus.shortcuts(&commands, focused);
        }
        if rescan && let Some(roots) = &roots {
            self.streams.retain(|root, _| roots.contains(root));
            for root in roots {
                if self.streams.contains_key(root) { continue; }
                let list = evdev_input::event_devices(root).and_then(|list|
                    list.into_iter().map(|d| Stream::open(d, &self.bus)).collect::<io::Result<Vec<_>>>());
                match list {
                    Ok(list) if !list.is_empty() => { self.streams.insert(root.clone(), list); }
                    _ => self.retry = Some(Instant::now() + Duration::from_secs(3)),
                }
            }
        }

        let old = self.streams.len();
        self.streams.retain(|_, list| list.iter_mut().all(|stream| stream.drain().is_ok()));
        if old != self.streams.len() { self.retry = Some(Instant::now() + Duration::from_secs(2)); }
        let mut bus = self.bus.lock().unwrap_or_else(|e| e.into_inner());
        if (rescan || old != 0) && self.streams.is_empty() {
            bus.owners.reset();
            if let Some(controls) = &bus.controls
                && controls.removed(bus.start.elapsed().as_millis() as u32) {
                bus.wake.notify();
            }
        }
        self.delay = bus.owners.flush(Instant::now()) as i32;
        let pending = bus.controls.as_ref().is_some_and(|d| d.ready());
        drop(bus);
        if rescan || old != self.streams.len() || pending {
            with_mixer(output, |m| {
                let state = m.desktop.as_mut().unwrap();
                if state.preview.is_some() == self.streams.is_empty() {
                    state.preview = (!self.streams.is_empty()).then(|| self.display.clone());
                    state.invalidate();
                }
                if let Some(session) = &mut state.midi { session.flush_controls(); }
                Ok(())
            })?;
        }
        Ok((policy, roots, policy.passthrough(focused) || pending_edit))
    }

    pub(super) fn wait(&self, wake: &input_wake::Wake, fds: &mut Vec<libc::pollfd>, timeout: i32) {
        fds.extend(self.streams.values().flatten().map(|stream| libc::pollfd {
            fd: stream.device.as_raw_fd(), events: libc::POLLIN, revents: 0,
        }));
        wake.wait(fds, timeout.min(self.delay));
    }
}

#[cfg(test)]
pub(super) struct Fixture {
    stream: Stream,
    display: Arc<Preview>,
    keys: Arc<Digital>,
}

#[cfg(test)]
impl Fixture {
    pub(super) fn new(device: Device) -> io::Result<Self> {
        let monitor = Monitor::new(&input_wake::Workers::new()?.keyboard);
        let mut settings = ProfileDocument::default();
        for (k, v) in [("Enabled", 1), ("ControlBindings", 1), ("K26", 61), ("ControlK4", 2051)] {
            settings.set("Midi", k, v);
        }
        let keys = Digital::new(&Settings::from_profile(&settings).unwrap()).unwrap();
        monitor.bus.lock().unwrap().controls(Some(keys.clone()));
        let stream = Stream::open(device, &monitor.bus)?;
        Ok(Self { stream, display: monitor.display, keys })
    }

    pub(super) fn check(&mut self, down: bool) -> io::Result<()> {
        self.stream.drain()?;
        assert_eq!(self.display.snapshot(true), [if down { 48 } else { 0 }, 0, 0, 0]);
        assert_eq!(self.keys.take().collect::<Vec<_>>(), [midi::controls::Edge::Gate(4, down)]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::midi::controls::Edge;
    #[test]
    fn shortcuts_and_travel_share_an_edge_and_a_second_keyboard_keeps_it_held() {
        use halljoy_mapping::input_shortcuts::{Command, Plan};
        let monitor = Monitor::new(&input_wake::Workers::new().unwrap().keyboard);
        let commands = Arc::new(commands::Commands::default());
        let mut plan = Plan { active: 1, ..Default::default() };
        plan.codes[0] = 4;
        commands.configure(plan, None);
        monitor.bus.lock().unwrap().shortcuts(&commands, false);
        let new = || Box::new(Contact { bus: monitor.bus.clone(), held: Mutex::new([0; 768]) });
        let (a, b) = (new(), new());
        let mut travel = [0.; halljoy_mapping::KEY_COUNT];
        travel[4] = 0.6;
        commands.observe(Some(&travel));
        a.edge(Key::KEY_A, 1, Some(4));
        b.edge(Key::KEY_A, 1, Some(4));
        assert_eq!(commands.pop(), Some(Command::Run(0)));
        assert_eq!(commands.pop(), None);
        commands.observe(None);
        drop(a);
        commands.observe(Some(&travel));
        assert_eq!(commands.pop(), None);
        drop(b);
        commands.observe(None);
        commands.observe(Some(&travel));
        assert_eq!(commands.pop(), Some(Command::Run(0)));
    }

    #[test]
    fn one_pedal_held_by_two_devices_releases_once_on_final_detach() {
        let monitor = Monitor::new(&input_wake::Workers::new().unwrap().keyboard);
        let mut settings = ProfileDocument::default();
        for (k, v) in [("Enabled", 1), ("ControlBindings", 1), ("K26", 61), ("ControlK4", 2051)] {
            settings.set("Midi", k, v);
        }
        let keys = Digital::new(&Settings::from_profile(&settings).unwrap()).unwrap();
        monitor.bus.lock().unwrap().controls(Some(keys.clone()));
        let new = || Contact { bus: monitor.bus.clone(), held: Mutex::new([0; 768]) };
        let a = Box::new(new());
        let b = Box::new(new());
        a.edge(Key::KEY_A, 1, Some(4));
        b.edge(Key::KEY_A, 1, Some(4));
        a.edge(Key::KEY_A, 2, Some(4));
        b.edge(Key::KEY_B, 1, Some(5));
        assert_eq!(keys.take().collect::<Vec<_>>(), [Edge::Gate(4, true)]);
        a.edge(Key::KEY_A, 0, None);
        drop(a);
        assert!(!keys.ready());
        assert_eq!(monitor.display.snapshot(true)[0], 48);
        drop(b);
        assert_eq!(keys.take().collect::<Vec<_>>(), [Edge::Gate(4, false)]);
        assert_eq!(monitor.display.snapshot(true), [0; 4]);
    }
}
