//! Desktop focus sources. No input events, captures or blocking display I/O on the UI thread.
#[path = "focus_wayland.rs"]
mod wayland;
fn use_wayland() -> bool {
    crate::native_wayland() || std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland")
}

use std::{
    io,
    os::{
        fd::{AsRawFd, RawFd},
        unix::net::UnixStream,
    },
    sync::mpsc,
};
use x11rb::{
    connection::Connection,
    protocol::xproto::{AtomEnum, ChangeWindowAttributesAux, ConnectionExt, EventMask},
};

use super::focus_events;
pub(super) use super::focus_events::Window;

pub(super) struct Watch {
    pub events: focus_events::Events,
    _lifetime: UnixStream,
    windows: Option<wayland::Live>,
}

impl Watch {
    pub(super) fn gone(&self, id: u32) -> bool {
        if let Some(windows) = &self.windows
            && wayland::is_window_id(id)
        {
            !windows
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains(&id)
        } else {
            !std::path::Path::new(&format!("/proc/{id}")).exists()
        }
    }

    pub fn start(ctx: eframe::egui::Context, titles: bool) -> io::Result<Self> {
        let windows = use_wayland().then(wayland::Live::default);
        let live = windows.clone();
        let (sender, events) = focus_events::channel(ctx);
        let (end, stop) = UnixStream::pair()?;
        std::thread::Builder::new()
            .name("halljoy-focus".into())
            .spawn(move || {
                if let Some(live) = live {
                    let _ = wayland::observe(sender, stop, live, titles);
                } else {
                    let _ = observe(sender, stop, titles);
                }
            })?;
        Ok(Self {
            events,
            _lifetime: end,
            windows,
        })
    }
}

/// Query top-level applications on explicit request, without blocking a frame.
pub(super) fn running(ctx: eframe::egui::Context) -> mpsc::Receiver<Vec<Window>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let apps = if use_wayland() {
            wayland::running()
        } else {
            list_apps()
        };
        let _ = tx.send(apps.unwrap_or_default().into_iter()
            .map(|path| Window { path, ..Default::default() }).collect());
        ctx.request_repaint();
    });
    rx
}
fn list_apps() -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let key = conn.intern_atom(false, b"_NET_CLIENT_LIST")?.reply()?.atom;
    let pid_key = conn.intern_atom(false, b"_NET_WM_PID")?.reply()?.atom;
    let list = conn
        .get_property(false, root, key, AtomEnum::WINDOW, 0, 4096)?
        .reply()?;
    let mut apps = std::collections::BTreeSet::new();
    for window in list.value32().into_iter().flatten() {
        if let Ok(value) = conn
            .get_property(false, window, pid_key, AtomEnum::CARDINAL, 0, 1)?
            .reply()
            && let Some(pid) = value.value32().and_then(|mut it| it.next())
            && pid != std::process::id()
            && let Ok(path) = std::fs::read_link(format!("/proc/{pid}/exe"))
            && let Some(name) = path.to_str()
        {
            apps.insert(name.to_owned());
        }
    }
    Ok(apps.into_iter().collect())
}

fn observe(
    mut sender: focus_events::Sender,
    stop: UnixStream,
    titles: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let active = conn
        .intern_atom(false, b"_NET_ACTIVE_WINDOW")?
        .reply()?
        .atom;
    let pid_key = conn.intern_atom(false, b"_NET_WM_PID")?.reply()?.atom;
    let title_key = conn.intern_atom(false, b"_NET_WM_NAME")?.reply()?.atom;
    let supported = conn.intern_atom(false, b"_NET_SUPPORTED")?.reply()?.atom;
    let properties = conn
        .get_property(false, root, supported, AtomEnum::ATOM, 0, 4096)?
        .reply()?;
    if !properties
        .value32()
        .is_some_and(|mut atoms| atoms.any(|atom| atom == active))
    {
        return Ok(());
    }
    let mask = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
    conn.change_window_attributes(root, &mask)?.check()?;
    let mut current = 0;
    let mut dirty = true;
    loop {
        while let Some(event) = conn.poll_for_event()? {
            if let x11rb::protocol::Event::PropertyNotify(change) = event {
                dirty |= (change.window == root && change.atom == active)
                    || (change.window == current
                        && (change.atom == pid_key
                            || (titles
                                && (change.atom == title_key
                                    || change.atom == u32::from(AtomEnum::WM_NAME)))));
            }
        }
        if dirty {
            dirty = false;
            let id = conn
                .get_property(false, root, active, AtomEnum::WINDOW, 0, 1)?
                .reply()?
                .value32()
                .and_then(|mut items| items.next())
                .unwrap_or_default();
            if id != current {
                if current != 0 {
                    conn.change_window_attributes(
                        current,
                        &ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT),
                    )?
                    .ignore_error();
                }
                current = id;
                if id != 0 {
                    conn.change_window_attributes(id, &mask)?.ignore_error();
                }
            }
            let mut view = Window::default();
            if id != 0 {
                let pid = conn
                    .get_property(false, id, pid_key, AtomEnum::CARDINAL, 0, 1)?
                    .reply()
                    .ok()
                    .and_then(|p| p.value32()?.next())
                    .unwrap_or_default();
                if pid != 0
                    && let Ok(path) = std::fs::read_link(format!("/proc/{pid}/exe"))
                {
                    view.pid = pid;
                    view.path = path.to_string_lossy().into_owned();
                    if titles {
                        let title = conn
                            .get_property(false, id, title_key, AtomEnum::ANY, 0, 1024)?
                            .reply()
                            .ok()
                            .filter(|v| v.format == 8);
                        if let Some(title) = title {
                            // An explicitly empty EWMH title also overrides WM_NAME.
                            view.title = String::from_utf8_lossy(&title.value).into_owned();
                        } else if let Ok(legacy) = conn
                            .get_property(false, id, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 1024)?
                            .reply()
                            && legacy.format == 8
                        {
                            // ICCCM STRING is Latin-1. Do not interpret COMPOUND_TEXT
                            // or a list of NUL-delimited strings as a game title.
                            view.title = legacy
                                .value
                                .into_iter()
                                .take_while(|&b| b != 0)
                                .map(char::from)
                                .collect();
                        }
                    }
                }
            }
            sender.observe(&view)?;
            // Replies can already have queued new events in x11rb.
            continue;
        }
        if !wait_for_event(conn.stream().as_raw_fd(), &stop)? {
            return Ok(());
        }
    }
}

fn wait_for_event(display: RawFd, stop: &UnixStream) -> io::Result<bool> {
    let input = |fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let mut fds = [input(display), input(stop.as_raw_fd())];
    loop {
        // SAFETY: the two descriptors remain open for the duration of this call.
        let result = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, -1) };
        if result >= 0 {
            return Ok(fds[1].revents == 0 && fds[0].revents & libc::POLLIN != 0);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn idle_watch_wakes_on_display_activity_and_shutdown() {
        let (display, mut writer) = UnixStream::pair().unwrap();
        let (stop, lifetime) = UnixStream::pair().unwrap();
        writer.write_all(b"x").unwrap();
        assert!(wait_for_event(display.as_raw_fd(), &stop).unwrap());
        drop(lifetime);
        assert!(!wait_for_event(display.as_raw_fd(), &stop).unwrap());
    }
}
