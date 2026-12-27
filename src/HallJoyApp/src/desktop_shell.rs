//! Desktop integration. Profile ownership stays with Store. The abstract
//! socket carries no data: a same-user connection just requests activation.
use super::{App, locale, tr};
use super::egui::{self, ViewportCommand as Cmd};
use halljoy_mapping::tray::{Action, State};
#[cfg(any(target_os = "macos", windows))]
#[cfg_attr(target_os = "macos", path = "../../HallJoyMac/src/tray.rs")]
#[cfg_attr(windows, path = "../../HallJoyWindows/src/tray.rs")]
mod native_tray;
#[cfg(windows)]
pub(super) use native_tray::{activate_existing, listen, Listener};
#[cfg(windows)]
use native_tray::Activation;
#[cfg(unix)]
pub(super) use std::os::unix::net::UnixListener as Listener;
#[cfg(target_os = "macos")]
#[path = "../../HallJoyMac/src/ipc.rs"]
mod ipc;
#[cfg(target_os = "macos")]
use ipc::{address,local};
#[cfg(target_os = "linux")]
use std::{os::{linux::net::SocketAddrExt,unix::{fs::MetadataExt,net::SocketAddr}},sync::{
    Arc,atomic::{AtomicBool, Ordering::Relaxed},
}};
#[cfg(target_os = "linux")]
use ksni::{blocking::TrayMethods, menu::StandardItem};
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

#[cfg(target_os = "linux")]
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
#[cfg(target_os = "linux")]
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
#[cfg(target_os = "macos")]
pub(super) fn listen(root: &Path) -> io::Result<UnixListener> { ipc::bind(root) }
#[cfg(target_os = "linux")]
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

#[cfg(target_os = "linux")]
struct Tray {
    dispatch: Dispatch,
    online: Arc<AtomicBool>,
    labels: [String; 4],
    icon: ksni::Icon,
}
#[cfg(target_os = "linux")]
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
    .map(|s| locale::plain(tr(s)).into_owned())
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
    #[cfg(target_os = "linux")]
    menu: mpsc::Sender<[String; 4]>,
    #[cfg(any(target_os = "macos", windows))]
    menu: Option<native_tray::Tray>,
    last: (usize, bool, bool, bool),
}
#[derive(Default)]
pub(super) struct Shell {
    #[cfg(windows)]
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

    #[cfg(windows)]
    pub(super) fn profile_notice(&self, text: &str) -> bool {
        self.service.as_ref().and_then(|s| s.menu.as_ref()).is_some_and(|tray| tray.notice(&locale::plain(text)))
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
        #[cfg(target_os = "linux")]
        let (menu, changes) = mpsc::channel();
        let last = (self.language, self.live.paused, self.overlay.running(), self.live.phase.actionable());
        let initial = labels(last.1, last.2);
        // Keep D-Bus registration, wakeups and menu updates out of the paint path.
        let activation = Activation::start(listener, dispatch.clone())?;
        #[cfg(any(target_os = "macos", windows))]
        let menu = {
            let _ = icon;
            let tray = native_tray::Tray::new(dispatch.clone(), initial);
            #[cfg(target_os = "macos")]
            dispatch.send(Event::Online(tray.is_some()));
            // The Windows worker announces Online only after NIM_ADD. Dropping
            // it on the first frame races Explorer and breaks tray recovery.
            #[cfg(windows)]
            if let Some(menu) = &tray {
                menu.status(last.1, last.3, &*if last.1 { locale::plain(tr("HallJoy - Paused")) } else { "HallJoy".into() });
            } else {
                dispatch.send(Event::Online(false));
            }
            tray
        };
        #[cfg(target_os = "linux")]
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
        #[cfg(windows)]
        if let Ok(handle) = window.window_handle()
            && let RawWindowHandle::Win32(win) = handle.as_raw()
        {
            self.shell.owner = win.hwnd.get();
            super::links::set_owner(context, self.shell.owner);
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
            #[cfg(target_os = "linux")]
            let _ = service.menu.send(labels(now.1, now.2));
            #[cfg(any(target_os = "macos", windows))]
            if let Some(menu) = &service.menu {
                menu.update(labels(now.1, now.2));
                #[cfg(windows)]
                menu.status(now.1, now.3, &*if now.1 { locale::plain(tr("HallJoy - Paused")) } else { "HallJoy".into() });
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

#[cfg(all(test, target_os = "linux"))]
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
