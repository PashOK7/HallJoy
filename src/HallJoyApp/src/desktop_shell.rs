//! Desktop integration. Profile ownership stays with Store. The abstract
//! socket carries no data: a same-user connection just requests activation.
use super::{App, locale};
use super::egui::{self, ViewportCommand as Cmd};
use halljoy_mapping::tray::{Action, State};
#[cfg_attr(target_os = "linux", path = "../../HallJoyLinux/src/tray.rs")]
#[cfg_attr(target_os = "macos", path = "../../HallJoyMac/src/tray.rs")]
#[cfg_attr(windows, path = "../../HallJoyWindows/src/tray.rs")]
mod native_tray;
#[cfg(windows)]
pub(super) use native_tray::{activate_existing, listen, Listener};
#[cfg(windows)]
use native_tray::Activation;
#[cfg(unix)]
pub(super) use std::os::unix::net::UnixListener as Listener;
#[cfg(unix)]
#[cfg_attr(target_os = "linux", path = "../../HallJoyLinux/src/ipc.rs")]
#[cfg_attr(target_os = "macos", path = "../../HallJoyMac/src/ipc.rs")]
mod ipc;
#[cfg(all(test, target_os = "linux"))]
pub(crate) use ipc::assert_private_bus;
#[cfg(unix)]
use ipc::{address, local};
use std::{
    io,
    sync::mpsc,
};
#[cfg(unix)]
use std::{
    os::{fd::AsRawFd, unix::net::{UnixListener, UnixStream}},
    path::Path,
    time::Duration,
};

#[cfg(unix)]
pub(super) fn activate_existing(root: &Path) -> bool {
    let Ok(addr) = address(root) else {
        return false;
    };
    for _ in 0..15 {
        if let Ok(peer) = UnixStream::connect_addr(&addr) {
            return local(&peer);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}
#[cfg(unix)]
pub(super) fn listen(root: &Path) -> io::Result<UnixListener> { ipc::bind(root) }

#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    Toast(String),
    Open,
    Pause,
    Overlay,
    Exit,
    Online(bool),
}

#[derive(Clone)]
struct Dispatch {
    sender: mpsc::Sender<Event>,
    ctx: egui::Context,
}
impl Dispatch {
    fn send(&self, event: Event) {
        if self.sender.send(event).is_ok() {
            self.ctx.request_repaint();
        }
    }
}

fn labels(paused: bool, overlay: bool) -> [String; 4] {
    [
        "Open HallJoy",
        if paused {
            "Resume HallJoy"
        } else {
            "Pause HallJoy"
        },
        if overlay {
            "Stop Input Overlay"
        } else {
            "Start Input Overlay"
        },
        "Exit",
    ]
    .map(|s| locale::native(s).to_owned())
}

// The wakeup listener sleeps in poll until a local peer connects or the
// owner closes the stop socket. Neither an idle tray nor shutdown needs a timer.
#[cfg(unix)]
struct Activation {
    #[cfg(target_os = "macos")]
    _cleanup: ipc::Cleanup,
    stop: UnixStream,
    worker: Option<std::thread::JoinHandle<()>>,
}
#[cfg(unix)]
impl Activation {
    fn start(listener: UnixListener, dispatch: Dispatch) -> io::Result<Self> {
        #[cfg(target_os = "macos")]
        let cleanup = ipc::Cleanup::new(&listener)?;
        let (stop, watch) = UnixStream::pair()?;
        let worker = std::thread::Builder::new()
            .name("halljoy-activate".into())
            .spawn(move || {
                let mut fds = [watch.as_raw_fd(), listener.as_raw_fd()].map(|fd| libc::pollfd {
                    fd,
                    events: libc::POLLIN,
                    revents: 0,
                });
                loop {
                    // Both FDs live until this closure returns. No other thread
                    // accesses the poll array or performs accept on this socket.
                    if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, -1) } < 0 {
                        if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                            continue;
                        }
                        break;
                    }
                    if fds[0].revents != 0 || fds[1].revents & libc::POLLIN == 0 {
                        break;
                    }
                    let mut requested = false;
                    for _ in 0..32 {
                        match listener.accept() {
                            Ok((peer, _)) => requested |= local(&peer),
                            Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                            Err(_) => return,
                        }
                    }
                    if requested {
                        dispatch.send(Event::Open);
                    }
                }
            })?;
        Ok(Self {
            #[cfg(target_os = "macos")]
            _cleanup: cleanup,
            stop,
            worker: Some(worker),
        })
    }
}
#[cfg(unix)]
impl Drop for Activation {
    fn drop(&mut self) {
        let _ = self.stop.shutdown(std::net::Shutdown::Both);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Service {
    _activation: Activation,
    events: mpsc::Receiver<Event>,
    dispatch: Dispatch,
    menu: Option<native_tray::Tray>,
    last: (usize, bool, bool, bool),
}
#[derive(Default)]
pub(super) struct Shell {
    pub(super) owner: isize,
    service: Option<Service>,
    state: State,
    pub(super) minimize: bool,
    pub(super) close: bool,
    pub(super) exiting: bool,
    pub(super) failed_close: bool,
    pub(super) discard_on_exit: bool,
    startup: bool,
    minimized: bool,
    pub(super) covered: bool,
    can_hide: bool,
}
impl Shell {
    pub(super) fn visible(&self) -> bool {
        !self.covered && !self.minimized && !self.state.hidden()
    }

    pub(super) fn profile_notice(&self, text: &str) -> bool {
        let Some(service) = &self.service else { return false; };
        #[cfg(not(target_os = "macos"))]
        if service.menu.as_ref().is_some_and(|tray| tray.notice(&locale::plain(text))) { return true; }
        service.dispatch.send(Event::Toast(text.to_owned()));
        true
    }

    pub(super) fn available(&self) -> bool {
        self.can_hide && self.state.installed()
    }
    pub(super) fn preferences(doc: &super::ProfileDocument) -> Self {
        Self {
            minimize: doc.get("Window", "MinimizeToTray") == Some("1"),
            close: doc.get("Window", "CloseToTray") == Some("1"),
            ..Default::default()
        }
    }
    fn restore(&mut self, ctx: &egui::Context) {
        self.startup = false;
        let action = self.state.restore(self.minimized);
        ctx.send_viewport_cmd(Cmd::Visible(true));
        ctx.send_viewport_cmd(Cmd::Minimized(false));
        if action == Action::ShowMaximized {
            ctx.send_viewport_cmd(Cmd::Maximized(true));
        }
        ctx.send_viewport_cmd(Cmd::Focus);
        ctx.request_repaint();
    }
    fn hide(&mut self, ctx: &egui::Context, maximized: bool) {
        if self.available() && !self.state.hidden() {
            self.state.hide(maximized);
            ctx.send_viewport_cmd(Cmd::Visible(false));
        }
    }
}
impl App {
    pub(super) fn attach_shell(
        &mut self,
        context: &egui::Context,
        window: &impl raw_window_handle::HasWindowHandle,
        listener: Listener,
        icon: egui::IconData,
        startup: bool,
    ) -> io::Result<()> {
        use raw_window_handle::RawWindowHandle;
        let (sender, events) = mpsc::channel();
        let dispatch = Dispatch {
            sender,
            ctx: context.clone(),
        };
        let last = (self.language, self.live.paused, self.overlay.running(), self.live.phase.actionable());
        let initial = labels(last.1, last.2);
        // Keep D-Bus registration, wakeups and menu updates out of the paint path.
        let activation = Activation::start(listener, dispatch.clone())?;
        #[cfg(target_os = "macos")]
        let menu = {
            let _ = icon;
            let tray = native_tray::Tray::new(dispatch.clone(), initial);
            dispatch.send(Event::Online(tray.is_some()));
            tray
        };
        #[cfg(not(target_os = "macos"))]
        let menu = native_tray::Tray::attach(dispatch.clone(), initial, icon);
        #[cfg(not(target_os = "macos"))]
        if let Some(menu) = &menu {
            menu.status(last.1, last.3, if last.1 { locale::native("HallJoy - Paused") } else { "HallJoy" });
        } else {
            dispatch.send(Event::Online(false));
        }
        #[cfg(windows)]
        if let Ok(handle) = window.window_handle()
            && let RawWindowHandle::Win32(win) = handle.as_raw()
        {
            self.shell.owner = win.hwnd.get();
            super::links::set_owner(context, self.shell.owner);
        }
        #[cfg(target_os = "linux")]
        if let Ok(handle) = window.window_handle() {
            // Let the window manager style this window's native decorations
            // to match the canvas. Never change the installed desktop theme.
            context.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Dark));
            self.shell.owner = match handle.as_raw() {
                RawWindowHandle::Xlib(w) => w.window as isize,
                RawWindowHandle::Xcb(w) => w.window.get() as isize,
                _ => 0,
            };
        }
        self.shell.can_hide = window.window_handle().is_ok_and(|h| {
            matches!(
                h.as_raw(),
                RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_) | RawWindowHandle::AppKit(_) | RawWindowHandle::Win32(_)
            )
        });
        self.shell.startup = startup && self.shell.minimize && self.shell.can_hide;
        self.shell.service = Some(Service {
            events,
            dispatch,
            menu,
            last,
            _activation: activation,
        });
        Ok(())
    }
    pub(super) fn shell_frame(&mut self, ctx: &egui::Context) {
        let (closing, minimized, maximized) = ctx.input(|i| {
            let v = i.viewport();
            (
                v.close_requested(),
                v.minimized.unwrap_or(false),
                v.maximized.unwrap_or(false),
            )
        });
        #[cfg(target_os = "macos")]
        if let Some(service) = self.shell.service.as_mut()
            && service.menu.as_ref().is_some_and(|menu| !menu.visible()) {
            service.menu = None;
            self.shell.state.icon_added(false);
            if self.shell.state.hidden() { self.shell.restore(ctx); }
        }
        let just_minimized = minimized && !self.shell.minimized;
        self.shell.minimized = minimized;
        while let Some(event) = self
            .shell
            .service
            .as_ref()
            .and_then(|s| s.events.try_recv().ok())
        {
            match event {
                Event::Toast(text) => self.profile_toast(text),
                Event::Open => self.shell.restore(ctx),
                Event::Pause => {
                    if self.live.phase.actionable() { self.engine.set_paused(!self.live.paused); }
                }
                Event::Overlay => {
                    let result = self.tray_overlay();
                    if result.is_err() {
                        self.shell.restore(ctx);
                    }
                    self.result(result);
                }
                Event::Exit => {
                    if self.confirm_editor_exit(ctx, true) {
                        self.shell.restore(ctx);
                    } else if self.store.flush().is_ok() {
                        self.shell.exiting = true;
                        ctx.send_viewport_cmd(Cmd::Close);
                    } else {
                        self.shell.restore(ctx);
                        self.shell.failed_close = true;
                    }
                }
                Event::Online(ready) => {
                    self.shell.state.icon_added(ready);
                    if !ready && self.shell.state.hidden() {
                        self.shell.restore(ctx);
                    }
                    if ready && self.shell.startup {
                        self.shell.hide(ctx, maximized);
                    }
                    self.shell.startup = false;
                }
            }
        }
        let closing = if closing && !self.live.stopping && self.confirm_editor_exit(ctx, self.shell.exiting) {
            ctx.send_viewport_cmd(Cmd::CancelClose);
            self.shell.exiting = false;
            false
        } else { closing };
        if self.shell.available() && !self.shell.exiting && !self.live.stopping {
            if closing && self.shell.close {
                ctx.send_viewport_cmd(Cmd::CancelClose);
                self.shell.hide(ctx, maximized);
            } else if just_minimized && self.shell.minimize {
                self.shell.hide(ctx, maximized);
            }
        }
        if closing && !self.live.stopping && !self.shell.discard_on_exit
            && (self.shell.exiting || !self.shell.available() || !self.shell.close)
            && self.store.flush().is_err()
        {
            ctx.send_viewport_cmd(Cmd::CancelClose);
            self.shell.exiting = false;
            self.shell.failed_close = true;
        }
        let now = (self.language, self.live.paused, self.overlay.running(), self.live.phase.actionable());
        self.shell.state.pause(now.1);
        if let Some(service) = &mut self.shell.service
            && service.last != now
        {
            service.last = now;
            if let Some(menu) = &service.menu {
                menu.update(labels(now.1, now.2));
                #[cfg(not(target_os = "macos"))]
                menu.status(now.1, now.3, if now.1 { locale::native("HallJoy - Paused") } else { "HallJoy" });
            }
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    #[test]
    fn only_same_owner_can_raise_a_running_window_and_no_socket_is_left_on_disk() {
        let root = std::env::temp_dir().join(format!("halljoy-ipc-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let listener = listen(&root).unwrap();
        assert!(listen(&root).is_err());
        assert!(activate_existing(&root));
        assert!(local(&listener.accept().unwrap().0));
        drop(listener);
        drop(listen(&root).unwrap());
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn activation_wakes_without_polling_timer_and_joins_before_rebind() {
        let root = std::env::temp_dir().join(format!("halljoy-wake-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let (sender, inbox) = mpsc::channel();
        let activation = Activation::start(
            listen(&root).unwrap(),
            Dispatch {
                sender,
                ctx: egui::Context::default(),
            },
        )
        .unwrap();
        assert!(activate_existing(&root));
        assert_eq!(inbox.recv_timeout(Duration::from_secs(3)), Ok(Event::Open));
        drop(activation);
        drop(listen(&root).unwrap());
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn missing_host_cannot_hide_a_window() {
        let mut shell = Shell::default();
        shell.can_hide = true;
        let ctx = egui::Context::default();
        shell.hide(&ctx, true);
        assert!(!shell.state.hidden());
        shell.state.icon_added(true);
        shell.hide(&ctx, true);
        assert!(shell.state.hidden());
        shell.state.icon_added(false);
        shell.restore(&ctx);
        assert!(!shell.state.hidden());
        shell.can_hide = false;
        shell.state.icon_added(true);
        assert!(!shell.available());
    }
}
