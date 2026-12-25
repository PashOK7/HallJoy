//! Passive X11 grabs for user-selected chords. X server round trips run
//! on one worker. Changing settings retires the previous generation before
//! the UI accepts an event, even if the worker has not caught up yet.
use super::{Bindings, parse};
use eframe::egui;
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    os::{fd::AsRawFd, unix::net::UnixStream},
    sync::{Arc, Mutex, mpsc},
};
use x11rb::{
    connection::Connection,
    protocol::{
        Event, xkb,
        xproto::{ConnectionExt, GrabMode, Mapping, ModMask},
    },
    rust_connection::RustConnection,
};

type Request = (u64, Vec<(String, u16, u32)>);

#[derive(Default)]
struct State {
    request: Option<Request>,
    confirmed: Option<(u64, Vec<String>)>,
}

pub(super) struct Registered {
    control: UnixStream,
    state: Arc<Mutex<State>>,
    events: mpsc::Receiver<(u64, String)>,
    generation: u64,
}

impl Registered {
    pub(super) fn new(ctx: &egui::Context) -> Option<Self> {
        let (control, stop) = UnixStream::pair().ok()?;
        control.set_nonblocking(true).ok()?;
        let (send, events) = mpsc::sync_channel(32);
        let state = Arc::<Mutex<State>>::default();
        let data = state.clone();
        let repaint = ctx.clone();
        std::thread::Builder::new()
            .name("halljoy-x11-shortcuts".into())
            .spawn(move || {
                let _ = run(stop, &data, send, &repaint);
                if let Ok(mut state) = data.lock() {
                    state.confirmed = None;
                }
                repaint.request_repaint();
            })
            .ok()?;
        Some(Self {
            control,
            state,
            events,
            generation: 0,
        })
    }

    pub(super) fn apply(&mut self, bindings: &Bindings) {
        let keys = bindings
            .keys
            .iter()
            .filter(|(action, _)| bindings.active(action))
            .filter_map(|(action, text)| {
                let (mods, symbol) = parse(text)?;
                Some((action.clone(), mods, symbol))
            })
            .collect();
        self.generation = self.generation.wrapping_add(1);
        if let Ok(mut state) = self.state.lock() {
            state.request = Some((self.generation, keys));
        }
        // One unread byte is sufficient. A full socket already wakes poll.
        loop {
            match self.control.write(&[1]) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                _ => break,
            }
        }
    }

    pub(super) fn active(&self, action: &str) -> bool {
        self.state.lock().is_ok_and(|s| {
            s.confirmed.as_ref().is_some_and(|(stamp, active)| {
                *stamp == self.generation && active.iter().any(|a| a == action)
            })
        })
    }

    pub(super) fn poll(&self) -> Option<String> {
        while let Ok((generation, action)) = self.events.try_recv() {
            if generation == self.generation {
                return Some(action);
            }
        }
        None
    }
}

fn run(
    mut control: UnixStream,
    state: &Mutex<State>,
    events: mpsc::SyncSender<(u64, String)>,
    ctx: &egui::Context,
) -> io::Result<()> {
    let mut handler: Option<Grabs> = None;
    let mut config = (0, Vec::new());
    let mut remap = false;
    loop {
        // Drain the user's configuration before reading queued key events.
        // The socket closes when the desktop goes away.
        let fd = handler.as_ref().map_or(-1, |h| h.conn.stream().as_raw_fd());
        let input = |fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let mut fds = [input(control.as_raw_fd()), input(fd)];
        let timeout = if remap || handler.as_ref().is_some_and(|h| h.queued) {
            0
        } else {
            -1
        };
        // SAFETY: both entries are initialized and live for the duration of poll.
        if unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout) } < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        if fds[0].revents != 0 {
            if control.read(&mut [0u8; 128])? == 0 {
                return Ok(());
            }
            if let Some(next) = state.lock().ok().and_then(|mut s| s.request.take()) {
                config = next;
                remap = true;
            }
        }
        if remap {
            remap = false;
            if let Some(old) = handler.take() {
                // Release our own grabs before attempting them on the new
                // connection. A different client can keep a conflicting key.
                old.release();
            }
            if !config.1.is_empty() {
                handler = Grabs::open(&config.1);
            }
            let active = handler
                .as_ref()
                .map(|h| h.actions.values().cloned().collect())
                .unwrap_or_default();
            if let Ok(mut s) = state.lock() {
                s.confirmed = Some((config.0, active));
            }
            ctx.request_repaint();
        }
        let Some(h) = handler.as_mut() else {
            continue;
        };
        if !h.queued && fds[1].revents & libc::POLLIN == 0 {
            if fds[1].revents != 0 {
                return Ok(());
            }
            continue;
        }
        h.queued = true;
        for _ in 0..64 {
            let event = match h.conn.poll_for_event() {
                Ok(Some(e)) => e,
                Ok(None) => {
                    h.queued = false;
                    break;
                }
                Err(_) => return Ok(()),
            };
            match event {
                Event::MappingNotify(e)
                    if e.request == Mapping::KEYBOARD || e.request == Mapping::MODIFIER =>
                {
                    remap = true;
                    break;
                }
                Event::KeyPress(e) => {
                    let mods = u16::from(e.state) & 0xff & !h.locks;
                    if let Some(action) = h.actions.get(&(mods, e.detail))
                        && h.edge.press(e.detail, e.time)
                        && events.try_send((config.0, action.clone())).is_ok()
                    {
                        ctx.request_repaint();
                    }
                }
                Event::KeyRelease(e) => h.edge.release(e.detail, e.time),
                _ => {}
            }
        }
    }
}

struct Grabs {
    conn: RustConnection,
    root: u32,
    actions: BTreeMap<(u16, u8), String>,
    locks: u16,
    edge: Edge,
    queued: bool,
}
impl Grabs {
    fn open(keys: &[(String, u16, u32)]) -> Option<Self> {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let setup = conn.setup();
        let root = setup.roots[screen].root;
        let first = setup.min_keycode;
        let count = setup.max_keycode.checked_sub(first)?.checked_add(1)?;
        let map = conn.get_keyboard_mapping(first, count).ok()?.reply().ok()?;
        let n = usize::from(map.keysyms_per_keycode).max(1);
        let modifiers = conn.get_modifier_mapping().ok()?.reply().ok()?;
        let locks = lock_mask(first, n, &map.keysyms, &modifiers.keycodes);
        let masks: Vec<_> = (0u16..=255).filter(|mask| mask & !locks == 0).collect();
        let mut actions = BTreeMap::new();
        let edge = Edge::new(detect_repeats(&conn).unwrap_or(false));
        for (action, mods, sym) in keys {
            let code = lookup(first, n, &map.keysyms, *sym);
            let Some(code) = code else {
                continue;
            };
            if actions.contains_key(&(*mods, code)) {
                continue;
            }
            let mut ok = true;
            for (i, &lock) in masks.iter().enumerate() {
                let request = conn
                    .grab_key(
                        false,
                        root,
                        ModMask::from(*mods | lock),
                        code,
                        GrabMode::ASYNC,
                        GrabMode::ASYNC,
                    )
                    .ok()?;
                if request.check().is_err() {
                    // A partial registration would silently depend on the
                    // lock state. Undo only this chord, then try the next.
                    for &held in &masks[..i] {
                        conn.ungrab_key(code, root, ModMask::from(*mods | held))
                            .ok()?
                            .ignore_error();
                    }
                    ok = false;
                    break;
                }
            }
            if ok {
                actions.insert((*mods, code), action.clone());
            }
        }
        conn.flush().ok()?;
        Some(Self {
            conn,
            root,
            actions,
            locks,
            edge,
            queued: true,
        })
    }

    fn release(self) {
        if let Ok(request) = self.conn.ungrab_key(0u8, self.root, ModMask::ANY) {
            let _ = request.check();
        }
    }
}

fn lookup(first: u8, width: usize, symbols: &[u32], sym: u32) -> Option<u8> {
    let groups = symbols.chunks(width.max(1));
    let index = groups
        .clone()
        .position(|row| row.first() == Some(&sym))
        .or_else(|| {
            // A second layout group can contain the Latin key. Never
            // promote a shifted symbol such as Shift+F1 to a bare key.
            if !(0x61..=0x7a).contains(&sym) {
                return None;
            }
            symbols
                .chunks(width.max(1))
                .position(|row| row.iter().step_by(2).any(|&s| s == sym))
        })?;
    first.checked_add(u8::try_from(index).ok()?)
}

fn lock_mask(first: u8, n: usize, symbols: &[u32], keycodes: &[u8]) -> u16 {
    // X Lock is defined by the core protocol. Num Lock and Scroll Lock
    // are not required to be Mod2 and Mod3 on a user's keyboard.
    let mut locks = 2;
    for (index, group) in keycodes
        .chunks((keycodes.len() / 8).max(1))
        .take(8)
        .enumerate()
    {
        let bit = 1u16 << index;
        if bit & (1 | 4 | 8 | 64) != 0 {
            continue;
        }
        if group.iter().any(|&key| {
            key.checked_sub(first)
                .and_then(|i| symbols.chunks(n.max(1)).nth(usize::from(i)))
                .is_some_and(|row| row.iter().any(|&s| matches!(s, 0xff7f | 0xff14)))
        }) {
            locks |= bit;
        }
    }
    locks
}

fn detect_repeats(conn: &RustConnection) -> Option<bool> {
    if !xkb::use_extension(conn, 1, 0).ok()?.reply().ok()?.supported {
        return None;
    }
    let flag = xkb::PerClientFlag::DETECTABLE_AUTO_REPEAT;
    let none = xkb::BoolCtrl::default();
    let reply = xkb::per_client_flags(
        conn,
        xkb::ID::USE_CORE_KBD.into(),
        flag,
        flag,
        none,
        none,
        none,
    )
    .ok()?
    .reply()
    .ok()?;
    Some(u32::from(reply.value) & u32::from(flag) != 0)
}

// Passive grabs receive repeats for the held key. Older X servers
// synthesize a release/press pair with identical timestamps instead.
struct Edge {
    held: [bool; 256],
    detectable: bool,
    last_release: Option<(u8, u32)>,
}
impl Edge {
    fn new(detectable: bool) -> Self {
        Self {
            held: [false; 256],
            detectable,
            last_release: None,
        }
    }
    fn press(&mut self, code: u8, time: u32) -> bool {
        let held = std::mem::replace(&mut self.held[usize::from(code)], true);
        let repeated = !self.detectable && self.last_release.take() == Some((code, time));
        !held && !repeated
    }
    fn release(&mut self, code: u8, time: u32) {
        self.held[usize::from(code)] = false;
        self.last_release = Some((code, time));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeat_detection_keeps_rapid_distinct_commands() {
        for detectable in [true, false] {
            let mut edge = Edge::new(detectable);
            assert!(edge.press(32, 99));
            assert!(!edge.press(32, 100));
            if !detectable {
                edge.release(32, 601);
            }
            assert!(!edge.press(32, 601));
            edge.release(32, 602);
            assert!(edge.press(34, 602));
            assert!(edge.press(32, 603));
        }
    }

    #[test]
    fn secondary_group_and_nonstandard_lock_assignment() {
        let symbols = [
            0x6da, 0x6fa, 0x71, 0x51, 0xff7f, 0, 0, 0, 0xffbe, 0xffca, 0, 0,
        ];
        assert_eq!(lookup(8, 4, &symbols, 0x71), Some(8));
        assert_eq!(lookup(8, 4, &symbols, 0xffca), None);
        assert_eq!(lock_mask(8, 4, &symbols, &[0, 0, 0, 0, 0, 9, 0, 0]), 34);
    }
}

#[cfg(test)]
#[path = "desktop_x11_tests.rs"]
mod server_tests;
