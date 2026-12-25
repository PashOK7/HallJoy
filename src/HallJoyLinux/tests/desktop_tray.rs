//! Exercise the real event loop, not just the tray state machine. This is
//! opt-in for a machine with no input hardware (disposable guest or CI).
#![cfg(all(target_os = "linux", feature = "desktop"))]
use futures_lite::future::block_on;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use std::{fs, thread};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask, MapState, Window};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WAIT: Duration = Duration::from_secs(60);
struct Host(mpsc::Sender<String>);

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Host {
    fn register_status_notifier_item(&self, name: String) {
        self.0.send(name).unwrap();
    }
    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }
}

struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn start(cmd: &mut Command) -> (Process, String) {
    let mut child = Process(cmd.stdout(Stdio::piped()).spawn().unwrap());
    let mut line = String::new();
    BufReader::new(child.0.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(!line.trim().is_empty());
    (child, line.trim().to_owned())
}
fn wait_for<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(result) = check() {
            eprintln!("ok {what}");
            return result;
        }
        assert!(start.elapsed() < WAIT, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(80))
    }
}
fn atom(x: &impl Connection, name: &str) -> u32 {
    x.intern_atom(false, name.as_bytes())
        .unwrap()
        .reply()
        .unwrap()
        .atom
}
fn visible(x: &impl Connection, window: Window) -> bool {
    x.get_window_attributes(window)
        .unwrap()
        .reply()
        .unwrap()
        .map_state
        == MapState::VIEWABLE
}
fn close(x: &impl Connection, window: Window) {
    let event = ClientMessageEvent::new(
        32,
        window,
        atom(x, "WM_PROTOCOLS"),
        [atom(x, "WM_DELETE_WINDOW"), 0, 0, 0, 0],
    );
    x.send_event(false, window, EventMask::NO_EVENT, event)
        .unwrap()
        .check()
        .unwrap();
}
fn launch(app: &Path, tmp: &Path, screen: &str, bus: &str) -> Command {
    let mut command = Command::new(app);
    command
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("XDG_CONFIG_HOME", tmp)
        .env("XDG_RUNTIME_DIR", tmp)
        .env("HOME", tmp)
        .env("DISPLAY", screen)
        .env("XDG_SESSION_TYPE", "x11")
        .env("DBUS_SESSION_BUS_ADDRESS", bus)
        .env("GALLIUM_DRIVER", "softpipe")
        .env("LIBGL_ALWAYS_SOFTWARE", "1");
    if let Some(libs) = std::env::var_os("LD_LIBRARY_PATH") {
        command.env("LD_LIBRARY_PATH", libs);
    }
    command
}
fn empty(path: &str) -> bool {
    match fs::read_dir(path) {
        Ok(mut entries) => entries.next().is_none(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}
#[test]
#[ignore = "runs the HallJoy binary on a guest with no physical input and its own Xvfb and session bus"]
fn private_tray_window() {
    assert!(
        empty("/sys/class/hidraw") && empty("/dev/input"),
        "Requires an isolated guest without input devices"
    );
    let app = Path::new(env!("CARGO_BIN_EXE_halljoy-linux"));
    let guest = Path::new("/qa/halljoy-linux");
    let app = if app.is_absolute() {
        app
    } else {
        assert_eq!(
            std::env::current_exe().unwrap(),
            Path::new("/qa/tray-suite")
        );
        guest
    };
    let root = PathBuf::from(format!("/tmp/halljoy-tray-window-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    let tmp = Folder(root);
    let home = &tmp.0;
    fs::create_dir(home.join("halljoy")).unwrap();
    fs::write(
        home.join("halljoy/settings.ini"),
        b"[Window]\nMinimizeToTray=1\nCloseToTray=1\n",
    )
    .unwrap();
    let config = home.join("bus.conf");
    fs::write(&config,format!(r#"<busconfig>
      <type>session</type><listen>unix:path={}/bus</listen>
      <policy context="default"><allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/></policy>
    </busconfig>"#,home.display())).unwrap();
    let (_daemon, bus) = start(
        Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--print-address=1"]),
    );
    let (_xserver, screen) = start(Command::new("Xvfb").args([
        "-displayfd",
        "1",
        "-nolisten",
        "tcp",
        "-noreset",
        "-screen",
        "0",
        "1024x768x24",
    ]));
    let screen = format!(":{}", screen.parse::<u16>().unwrap());
    let (x, index) = x11rb::connect(Some(&screen)).unwrap();
    let root = x.setup().roots[index].root;
    let (notify, requests) = mpsc::channel();
    let host = block_on(
        zbus::connection::Builder::address(bus.as_str())
            .unwrap()
            .serve_at("/StatusNotifierWatcher", Host(notify))
            .unwrap()
            .name(WATCHER)
            .unwrap()
            .build(),
    )
    .unwrap();
    let command = || launch(app, home, &screen, &bus);
    let mut client = Process(command().arg("--startup").spawn().unwrap());
    let registered = requests.recv_timeout(WAIT).unwrap();
    let title = atom(&x, "_NET_WM_NAME");
    let window = wait_for("window creation", || {
        x.query_tree(root)
            .unwrap()
            .reply()
            .unwrap()
            .children
            .into_iter()
            .find(|&w| {
                x.get_property(false, w, title, 0u32, 0, 32)
                    .unwrap()
                    .reply()
                    .is_ok_and(|p| p.value == b"HallJoy")
            })
    });
    wait_for("tray startup", || (!visible(&x, window)).then_some(()));
    assert!(command().arg("--startup").status().unwrap().success());
    assert!(
        !visible(&x, window),
        "duplicate autostart should not raise the window"
    );
    assert!(command().status().unwrap().success());
    wait_for("single-instance restore", || {
        visible(&x, window).then_some(())
    });
    close(&x, window);
    wait_for("close to tray", || (!visible(&x, window)).then_some(()));
    block_on(host.release_name(WATCHER)).unwrap();
    wait_for("watcher loss restore", || visible(&x, window).then_some(()));
    block_on(host.request_name(WATCHER)).unwrap();
    assert_eq!(registered, requests.recv_timeout(WAIT).unwrap());
    close(&x, window);
    wait_for("close after tray restart", || {
        (!visible(&x, window)).then_some(())
    });
    block_on(async {
        let proxy = zbus::Proxy::new(
            &host,
            registered.as_str(),
            "/StatusNotifierItem",
            "org.kde.StatusNotifierItem",
        )
        .await
        .unwrap();
        let _: () = proxy.call("Activate", &(0_i32, 0_i32)).await.unwrap();
    });
    wait_for("tray activation", || visible(&x, window).then_some(()));
    block_on(host.release_name(WATCHER)).unwrap();
    close(&x, window);
    assert!(
        wait_for("normal exit without a tray", || client
            .0
            .try_wait()
            .unwrap())
        .success()
    );
}
