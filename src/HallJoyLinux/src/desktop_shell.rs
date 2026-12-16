//! Desktop integration. Profile ownership stays with Store. The abstract
//! socket carries no data: a same-user connection just requests activation.
use super::{App, tr};
use eframe::egui::{self, ViewportCommand as Cmd};
use halljoy_mapping::tray::{Action, State};
use ksni::{blocking::TrayMethods, menu::StandardItem};
use std::{
    io,
    os::{
        fd::AsRawFd,
        linux::net::SocketAddrExt,
        unix::{
            fs::MetadataExt,
            net::{SocketAddr, UnixListener, UnixStream},
        },
    },
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc,
    },
    time::Duration,
};

fn address(root: &Path) -> io::Result<SocketAddr> {
    let stat = root.metadata()?;
    SocketAddr::from_abstract_name(
        format!(
            "halljoy-{}-{}-{}",
            unsafe { libc::geteuid() },
            stat.dev(),
            stat.ino()
        )
        .as_bytes(),
    )
}
fn local(peer: &UnixStream) -> bool {
    let mut credentials = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut size = size_of::<libc::ucred>() as libc::socklen_t;
    // The fd is borrowed during getsockopt and the buffer has exactly size bytes.
    unsafe {
        libc::getsockopt(
            peer.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut credentials as *mut libc::ucred).cast(),
            &mut size,
        ) == 0
            && size as usize == size_of::<libc::ucred>()
            && credentials.uid == libc::geteuid()
    }
}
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
pub(super) fn listen(root: &Path) -> io::Result<UnixListener> {
    let listener = UnixListener::bind_addr(&address(root)?)?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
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

struct Tray {
    dispatch: Dispatch,
    online: Arc<AtomicBool>,
    labels: [String; 4],
    icon: ksni::Icon,
}
impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "halljoy".into()
    }
    fn title(&self) -> String {
        "HallJoy".into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![self.icon.clone()]
    }
    fn activate(&mut self, _: i32, _: i32) {
        self.dispatch.send(Event::Open);
    }
    fn secondary_activate(&mut self, _: i32, _: i32) {
        self.dispatch.send(Event::Pause);
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let item = |i: usize, action| {
            StandardItem {
                label: self.labels[i].clone(),
                activate: Box::new(move |t: &mut Self| t.dispatch.send(action)),
                ..Default::default()
            }
            .into()
        };
        vec![
            item(0, Event::Open),
            ksni::MenuItem::Separator,
            item(1, Event::Pause),
            item(2, Event::Overlay),
            ksni::MenuItem::Separator,
            item(3, Event::Exit),
        ]
    }
    fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
        self.online.store(false, Relaxed);
        self.dispatch.send(Event::Online(false));
        true
    }
    fn watcher_online(&self) {
        self.online.store(true, Relaxed);
        self.dispatch.send(Event::Online(true));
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
    .map(|s| tr(s).to_owned())
}

// The wakeup listener sleeps in poll until a local peer connects or the
// owner closes the stop socket. Neither an idle tray nor shutdown needs a timer.
struct Activation {
    stop: UnixStream,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Activation {
    fn start(listener: UnixListener, dispatch: Dispatch) -> io::Result<Self> {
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
            stop,
            worker: Some(worker),
        })
    }
}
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
    menu: mpsc::Sender<[String; 4]>,
    last: (usize, bool, bool),
}
#[derive(Default)]
pub(super) struct Shell {
    service: Option<Service>,
    state: State,
    pub(super) minimize: bool,
    pub(super) close: bool,
    pub(super) exiting: bool,
    startup: bool,
    minimized: bool,
    x11: bool,
}
impl Shell {
    pub(super) fn available(&self) -> bool {
        self.x11 && self.state.installed()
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
        cc: &eframe::CreationContext<'_>,
        listener: UnixListener,
        icon: egui::IconData,
        startup: bool,
    ) -> io::Result<()> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let (sender, events) = mpsc::channel();
        let dispatch = Dispatch {
            sender,
            ctx: cc.egui_ctx.clone(),
        };
        let (menu, changes) = mpsc::channel();
        let last = (self.language, self.live.paused, self.overlay.running());
        let initial = labels(last.1, last.2);
        // Keep D-Bus registration, wakeups and menu updates out of the paint path.
        let activation = Activation::start(listener, dispatch.clone())?;
        std::thread::Builder::new()
            .name("halljoy-tray".into())
            .spawn(move || {
                let mut data = icon.rgba;
                for pixel in data.chunks_exact_mut(4) {
                    pixel.rotate_right(1);
                }
                let online = Arc::new(AtomicBool::new(true));
                let item = Tray {
                    dispatch: dispatch.clone(),
                    online: online.clone(),
                    labels: initial,
                    icon: ksni::Icon {
                        width: icon.width as i32,
                        height: icon.height as i32,
                        data,
                    },
                };
                let mut handle = item.assume_sni_available(true).spawn().ok();
                dispatch.send(Event::Online(handle.is_some() && online.load(Relaxed)));
                loop {
                    match changes.recv_timeout(Duration::from_secs(1)) {
                        Ok(text) => {
                            if let Some(h) = &handle {
                                h.update(|item| item.labels = text);
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    if handle.as_ref().is_some_and(|h| h.is_closed()) {
                        handle = None;
                        dispatch.send(Event::Online(false));
                    }
                }
                if let Some(h) = handle {
                    h.shutdown().wait();
                }
            })?;
        self.shell.x11 = cc.window_handle().is_ok_and(|h| {
            matches!(
                h.as_raw(),
                RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)
            )
        });
        self.shell.startup = startup && self.shell.minimize && self.shell.x11;
        self.shell.service = Some(Service {
            events,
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
        let just_minimized = minimized && !self.shell.minimized;
        self.shell.minimized = minimized;
        while let Some(event) = self
            .shell
            .service
            .as_ref()
            .and_then(|s| s.events.try_recv().ok())
        {
            match event {
                Event::Open => self.shell.restore(ctx),
                Event::Pause => self.engine.set_paused(!self.live.paused),
                Event::Overlay => {
                    let result = self.tray_overlay();
                    if result.is_err() {
                        self.shell.restore(ctx);
                    }
                    self.result(result);
                }
                Event::Exit => {
                    self.shell.exiting = true;
                    ctx.send_viewport_cmd(Cmd::Close);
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
        if self.shell.available() && !self.shell.exiting && !self.live.stopping {
            if closing && self.shell.close {
                ctx.send_viewport_cmd(Cmd::CancelClose);
                self.shell.hide(ctx, maximized);
            } else if just_minimized && self.shell.minimize {
                self.shell.hide(ctx, maximized);
            }
        }
        let now = (self.language, self.live.paused, self.overlay.running());
        self.shell.state.pause(now.1);
        if let Some(service) = &mut self.shell.service
            && service.last != now
        {
            service.last = now;
            let _ = service.menu.send(labels(now.1, now.2));
        }
    }
}

#[cfg(test)]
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
        shell.x11 = true;
        let ctx = egui::Context::default();
        shell.hide(&ctx, true);
        assert!(!shell.state.hidden());
        shell.state.icon_added(true);
        shell.hide(&ctx, true);
        assert!(shell.state.hidden());
        shell.state.icon_added(false);
        shell.restore(&ctx);
        assert!(!shell.state.hidden());
        shell.x11 = false;
        shell.state.icon_added(true);
        assert!(!shell.available());
    }
}

#[cfg(test)]
mod bus_test {
    use super::*;
    use futures_lite::future;
    struct Watcher(mpsc::Sender<String>);

    #[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
    impl Watcher {
        fn register_status_notifier_item(&self, name: String) {
            self.0.send(name).unwrap();
        }
        #[zbus(property)]
        fn is_status_notifier_host_registered(&self) -> bool {
            true
        }
    }
    #[test]
    #[ignore = "requires an isolated session bus in QEMU"]
    fn private_bus_tray() {
        assert_eq!(
            std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap(),
            "unix:path=/tmp/halljoy-qa-bus"
        );
        const NAME: &str = "org.kde.StatusNotifierWatcher";
        let (notify, registered) = mpsc::channel();
        let host = future::block_on(
            zbus::connection::Builder::session()
                .unwrap()
                .serve_at("/StatusNotifierWatcher", Watcher(notify))
                .unwrap()
                .name(NAME)
                .unwrap()
                .build(),
        )
        .unwrap();
        let (sender, events) = mpsc::channel();
        let tray = Tray {
            dispatch: Dispatch {
                sender,
                ctx: egui::Context::default(),
            },
            online: Arc::new(AtomicBool::new(true)),
            labels: labels(false, false),
            icon: ksni::Icon {
                width: 1,
                height: 1,
                data: vec![255; 4],
            },
        };
        let handle = tray.assume_sni_available(true).spawn().unwrap();
        let timeout = Duration::from_secs(8);
        let id = registered.recv_timeout(timeout).unwrap();
        future::block_on(async {
            let item = zbus::Proxy::new(
                &host,
                id.as_str(),
                "/StatusNotifierItem",
                "org.kde.StatusNotifierItem",
            )
            .await
            .unwrap();
            assert_eq!(
                item.get_property::<String>("Title").await.unwrap(),
                "HallJoy"
            );
            for method in ["Activate", "SecondaryActivate"] {
                let _: () = item.call(method, &(0_i32, 0_i32)).await.unwrap();
            }
        });
        assert_eq!(events.recv_timeout(timeout), Ok(Event::Open));
        assert_eq!(events.recv_timeout(timeout), Ok(Event::Pause));
        future::block_on(host.release_name(NAME)).unwrap();
        assert_eq!(events.recv_timeout(timeout), Ok(Event::Online(false)));
        future::block_on(host.request_name(NAME)).unwrap();
        assert_eq!(registered.recv_timeout(timeout).unwrap(), id);
        assert_eq!(events.recv_timeout(timeout), Ok(Event::Online(true)));
        handle.shutdown().wait();
    }
}
