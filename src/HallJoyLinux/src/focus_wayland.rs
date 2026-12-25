//! Opt-in foreground tracking through read-only compositor announcements.
//! Never pick a window from stacking order, an XWayland subset, or a list
//! that does not carry activation. There are no activate/move/close requests.
use super::Window;
use std::{
    collections::{BTreeSet, HashMap},
    io,
    os::{
        fd::{AsFd, AsRawFd},
        unix::{fs::MetadataExt, net::UnixStream},
    },
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    backend::{ObjectId, WaylandError},
    event_created_child,
    protocol::{wl_callback, wl_registry},
};
use wayland_protocols_plasma::plasma_window_management::client::{
    org_kde_plasma_window as kwindow, org_kde_plasma_window_management as kmanager,
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1 as wwindow, zwlr_foreign_toplevel_manager_v1 as wmanager,
};
type Wlr = wmanager::ZwlrForeignToplevelManagerV1;
type WlrWindow = wwindow::ZwlrForeignToplevelHandleV1;
type Plasma = kmanager::OrgKdePlasmaWindowManagement;
type PlasmaWindow = kwindow::OrgKdePlasmaWindow;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// wlroots exposes a window and its app_id, not a process ID. Tokens
// are stable across focus changes and retire only when the surface closes.
// The high bit keeps this namespace disjoint from all Linux PIDs.
const WINDOW_ID: u32 = 1 << 31;
pub(super) fn is_window_id(id: u32) -> bool {
    id & WINDOW_ID != 0
}
pub(super) type Live = Arc<Mutex<BTreeSet<u32>>>;

fn app_id(raw: String) -> String {
    // Compositors may pass through arbitrary strings supplied by an app.
    // In particular an app ID must never impersonate a full-path rule.
    if raw.len() > 512
        || raw.trim() != raw
        || raw.contains(['/', '\\'])
        || raw.chars().any(char::is_control)
    {
        String::new()
    } else {
        raw
    }
}

fn executable(pid: u32) -> Option<String> {
    if pid == 0 || is_window_id(pid) {
        return None;
    }
    let proc = std::path::PathBuf::from(format!("/proc/{pid}"));
    // SAFETY: geteuid has no arguments or lifetime requirements.
    if proc.metadata().ok()?.uid() != unsafe { libc::geteuid() } {
        return None;
    }
    let path = proc.join("exe").read_link().ok()?;
    if !path.is_absolute() {
        return None;
    }
    Some(path.to_str()?.to_owned())
}

#[derive(Default)]
struct Top {
    token: u32,
    pid: u32,
    exe: Option<String>,
    app: String,
    title: String,
    activated: bool,
    initial: bool,
    current: Window,
}
impl Top {
    fn commit(&mut self) {
        let own = self.pid == std::process::id()
            || (self.exe.is_none() && self.app.eq_ignore_ascii_case("halljoy"));
        self.current.pid = if own {
            std::process::id()
        } else if self.exe.is_some() {
            self.pid
        } else {
            self.token
        };
        self.current
            .path
            .clone_from(self.exe.as_ref().unwrap_or(&self.app));
        self.current.title.clone_from(&self.title);
        self.initial = true;
    }
}

#[derive(Default)]
struct State {
    plasma: Option<(u32, u32)>,
    wlr: Option<(u32, u32)>,
    bound: Option<u32>,
    done: u32,
    finished: bool,
    titles: bool,
    token: u32,
    rows: HashMap<ObjectId, Top>,
    active: Option<ObjectId>,
    live: Live,
}

impl State {
    fn opened(&mut self, id: ObjectId) {
        if self.rows.len() >= 4096 || self.token == WINDOW_ID - 1 {
            self.finished = true;
            return;
        }
        self.token += 1;
        let token = WINDOW_ID | self.token;
        self.live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(token);
        self.rows.insert(
            id,
            Top {
                token,
                ..Default::default()
            },
        );
    }

    fn commit(&mut self, id: ObjectId) {
        let Some(row) = self.rows.get_mut(&id) else {
            return;
        };
        row.commit();
        if row.activated {
            self.active = Some(id);
        } else if self.active.as_ref() == Some(&id) {
            self.active = None;
        }
    }

    fn closed(&mut self, id: ObjectId) {
        if let Some(row) = self.rows.remove(&id) {
            self.live
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&row.token);
        }
        if self.active.as_ref() == Some(&id) {
            self.active = None;
        }
    }

    fn focused(&self) -> Option<&Window> {
        self.active
            .as_ref()
            .and_then(|id| self.rows.get(id))
            .map(|w| &w.current)
    }

    #[cfg(test)]
    fn focus(&self) -> Window {
        self.focused().cloned().unwrap_or_default()
    }

    fn programs(&self) -> Vec<String> {
        self.rows
            .values()
            .filter_map(|row| {
                let w = &row.current;
                (w.pid != std::process::id() && !w.path.is_empty()).then(|| w.path.clone())
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        s: &mut Self,
        _: &wl_registry::WlRegistry,
        e: wl_registry::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => {
                if interface == Plasma::interface().name && version >= 4 {
                    // Modern Plasma requires version 17. Plasma 5 advertises
                    // older revisions, including the pre-UUID window list.
                    s.plasma = Some((name, version.min(17)));
                } else if interface == Wlr::interface().name && version >= 1 {
                    s.wlr = Some((name, 1));
                }
            }
            wl_registry::Event::GlobalRemove { name } => {
                if Some(name) == s.bound {
                    s.finished = true;
                }
                if s.plasma.is_some_and(|(n, _)| n == name) {
                    s.plasma = None;
                }
                if s.wlr.is_some_and(|(n, _)| n == name) {
                    s.wlr = None;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_callback::WlCallback, u32> for State {
    fn event(
        s: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        round: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        s.done = *round;
    }
}

impl Dispatch<Wlr, ()> for State {
    event_created_child!(State, Wlr, [wmanager::EVT_TOPLEVEL_OPCODE => (WlrWindow, ())]);
    fn event(
        s: &mut Self,
        _: &Wlr,
        e: wmanager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            wmanager::Event::Toplevel { toplevel } => s.opened(toplevel.id()),
            wmanager::Event::Finished => s.finished = true,
            _ => {}
        }
    }
}

fn activated(state: &[u8]) -> bool {
    state.len() % 4 == 0
        && state.chunks_exact(4).any(|word| {
            u32::from_ne_bytes(word.try_into().unwrap()) == wwindow::State::Activated as u32
        })
}

impl Dispatch<WlrWindow, ()> for State {
    fn event(
        s: &mut Self,
        window: &WlrWindow,
        e: wwindow::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let id = window.id();
        let Some(row) = s.rows.get_mut(&id) else {
            return;
        };
        match e {
            wwindow::Event::AppId { app_id: id } => row.app = app_id(id),
            wwindow::Event::Title { title } if s.titles => {
                row.title = title.chars().take(4096).collect()
            }
            wwindow::Event::State { state } => row.activated = activated(&state),
            // Only Done publishes a coherent set of new properties.
            wwindow::Event::Done => s.commit(id),
            wwindow::Event::Closed => {
                s.closed(id);
                window.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<Plasma, ()> for State {
    fn event(
        s: &mut Self,
        mgr: &Plasma,
        e: kmanager::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        // Since version 13 KWin sends one UUID instead of the legacy ID.
        let window = match e {
            kmanager::Event::WindowWithUuid { uuid, .. } if mgr.version() >= 13 => {
                mgr.get_window_by_uuid(uuid, qh, ())
            }
            kmanager::Event::Window { id } if mgr.version() < 13 => mgr.get_window(id, qh, ()),
            _ => return,
        };
        s.opened(window.id());
    }
}

impl Dispatch<PlasmaWindow, ()> for State {
    fn event(
        s: &mut Self,
        w: &PlasmaWindow,
        e: kwindow::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let id = w.id();
        let Some(row) = s.rows.get_mut(&id) else {
            return;
        };
        match e {
            kwindow::Event::AppIdChanged { app_id: id } => row.app = app_id(id),
            kwindow::Event::TitleChanged { title } if s.titles => {
                row.title = title.chars().take(4096).collect()
            }
            kwindow::Event::StateChanged { flags } => row.activated = flags & 1 != 0,
            kwindow::Event::PidChanged { pid } => {
                row.pid = pid;
                row.exe = executable(pid);
            }
            kwindow::Event::Unmapped => {
                s.closed(id);
                w.destroy();
                return;
            }
            kwindow::Event::InitialState => row.initial = true,
            _ => return,
        }
        if row.initial {
            s.commit(id);
        }
    }
}

// Separate connection, owned entirely by the worker. Never consume a
// pre-opened WAYLAND_SOCKET that belongs to the application's winit loop.
fn connect() -> Result<Connection> {
    if std::env::var_os("WAYLAND_SOCKET").is_some() {
        return Err(io::Error::from(io::ErrorKind::Unsupported).into());
    }
    Ok(Connection::connect_to_env()?)
}

struct Monitor {
    queue: EventQueue<State>,
    state: State,
    stop: Option<UnixStream>,
}
impl Monitor {
    fn new(conn: Connection, stop: Option<UnixStream>, live: Live, titles: bool) -> Result<Self> {
        let queue = conn.new_event_queue();
        let qh = queue.handle();
        let display = conn.display();
        let registry = display.get_registry(&qh, ());
        let mut this = Self {
            queue,
            state: State {
                live,
                titles,
                ..State::default()
            },
            stop,
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        let sync = |monitor: &mut Self, round: u32| -> Result<()> {
            display.sync(&qh, round);
            while monitor.state.done != round {
                monitor.next(Some(deadline))?;
            }
            Ok(())
        };
        sync(&mut this, 1)?;
        if let Some((id, v)) = this.state.plasma {
            this.state.bound = Some(id);
            let _: Plasma = registry.bind(id, v, &qh, ());
            // Plasma first supplies identifiers, then responds to get_window.
            sync(&mut this, 2)?;
        } else if let Some((id, v)) = this.state.wlr {
            this.state.bound = Some(id);
            let _: Wlr = registry.bind(id, v, &qh, ());
        } else {
            return Err(io::Error::from(io::ErrorKind::Unsupported).into());
        }
        sync(&mut this, 3)?;
        Ok(this)
    }

    fn next(&mut self, deadline: Option<Instant>) -> Result<()> {
        loop {
            let count = self.queue.dispatch_pending(&mut self.state)?;
            if self.state.finished {
                return Err(io::Error::from(io::ErrorKind::NotConnected).into());
            }
            if count > 0 {
                return Ok(());
            }
            let Some(reader) = self.queue.prepare_read() else {
                continue;
            };
            let mut events = libc::POLLIN;
            match self.queue.flush() {
                Ok(()) => {}
                Err(WaylandError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {
                    events |= libc::POLLOUT
                }
                Err(e) => return Err(e.into()),
            }
            let timeout = match deadline {
                Some(limit) => limit.saturating_duration_since(Instant::now()).as_millis() as i32,
                None => -1,
            };
            let mut fds = [
                libc::pollfd {
                    fd: self.queue.as_fd().as_raw_fd(),
                    events,
                    revents: 0,
                },
                libc::pollfd {
                    fd: self.stop.as_ref().map_or(-1, AsRawFd::as_raw_fd),
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            // SAFETY: both descriptors stay borrowed until the poll returns.
            let count = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, timeout) };
            if count < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err.into());
            }
            if count == 0 {
                return Err(io::Error::from(io::ErrorKind::TimedOut).into());
            }
            if fds[1].revents != 0
                || fds[0].revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0
            {
                return Err(io::Error::from(io::ErrorKind::NotConnected).into());
            }
            if fds[0].revents & libc::POLLIN != 0 {
                match reader.read() {
                    Ok(_) => {}
                    Err(WaylandError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {}
                    Err(e) => return Err(e.into()),
                }
            }
        }
    }
}

pub(super) fn observe(
    mut sender: super::focus_events::Sender,
    stop: UnixStream,
    live: Live,
    titles: bool,
) -> Result<()> {
    let mut watch = Monitor::new(connect()?, Some(stop), live, titles)?;
    let empty = Window::default();
    loop {
        sender.observe(watch.state.focused().unwrap_or(&empty))?;
        watch.next(None)?;
    }
}

pub(super) fn running() -> Result<Vec<String>> {
    Ok(Monitor::new(connect()?, None, Live::default(), false)?
        .state
        .programs())
}

#[cfg(test)]
#[path = "focus_wayland_tests.rs"]
mod tests;
