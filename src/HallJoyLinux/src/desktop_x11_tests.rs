//! Only run this suite on its own Xvfb. It creates EWMH properties and
//! exercises real grabs and repeat events without using the user's display.
use super::*;
use crate::desktop::focus_host::{self, Watch, Window};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use x11rb::protocol::xproto::{AtomEnum, CreateWindowAux, PropMode, WindowClass};
use x11rb::wrapper::ConnectionExt as _;

const CHILD: &str = "HALLJOY_PRIVATE_XVFB_PID";
const TIMEOUT: Duration = Duration::from_secs(8);

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "Requires Xvfb and xdotool. Creates a private X display."]
fn private_x11_desktop() {
    if let Ok(pid) = std::env::var(CHILD) {
        let pid: u32 = pid.parse().unwrap();
        let display = std::env::var("DISPLAY").unwrap();
        let _: u16 = display.strip_prefix(':').unwrap().parse().unwrap();
        let path = std::fs::read_link(format!("/proc/{pid}/exe")).unwrap();
        assert_eq!(path.file_name().unwrap(), "Xvfb");
        let parent = std::fs::read_to_string("/proc/self/status").unwrap();
        let parent = parent
            .lines()
            .find(|line| line.starts_with("PPid:"))
            .unwrap();
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
        assert!(status.lines().any(|line| line == parent));
        exercise(pid, path.to_str().unwrap());
        return;
    }
    let mut server = Server(
        Command::new("Xvfb")
            .args([
                "-displayfd",
                "1",
                "-nolisten",
                "tcp",
                "-noreset",
                "-screen",
                "0",
                "800x600x24",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .expect("Xvfb"),
    );
    let mut display = String::new();
    BufReader::new(server.0.stdout.take().unwrap())
        .read_line(&mut display)
        .unwrap();
    let number: u16 = display.trim().parse().unwrap();
    // A child process gets the test DISPLAY before any thread exists.
    let result = Command::new(std::env::current_exe().unwrap())
        .env(CHILD, server.0.id().to_string())
        .env("DISPLAY", format!(":{number}"))
        .env_remove("XAUTHORITY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        .env("XDG_SESSION_TYPE", "x11")
        .args([
            "--ignored",
            "private_x11_desktop",
            "--nocapture",
            "--test-threads=1",
        ])
        .status()
        .unwrap();
    assert!(result.success());
}

fn until(check: impl Fn() -> bool) {
    let start = Instant::now();
    while !check() {
        assert!(start.elapsed() < TIMEOUT, "X11 events timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn send(args: &[&str]) {
    assert!(
        Command::new("xdotool")
            .args(args)
            .status()
            .unwrap()
            .success()
    );
}

fn exercise(pid: u32, exe: &str) {
    let ctx = egui::Context::default();
    let (conn, screen) = x11rb::connect(None).unwrap();
    // With -displayfd some Xvfb versions do not create an X lock file.
    // Check the process on our actual Unix socket before changing the root.
    let mut credentials = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut size = size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: this is an open socket and both pointers refer to correctly
    // sized, initialized locals which outlive getsockopt.
    let result = unsafe {
        libc::getsockopt(
            conn.stream().as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut credentials as *mut libc::ucred).cast(),
            &mut size,
        )
    };
    assert_eq!(result, 0);
    assert_eq!(size as usize, size_of::<libc::ucred>());
    assert_eq!(credentials.pid as u32, pid);
    let root = conn.setup().roots[screen].root;
    let id = conn.generate_id().unwrap();
    conn.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        id,
        root,
        0,
        0,
        200,
        200,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::default(),
    )
    .unwrap()
    .check()
    .unwrap();
    conn.map_window(id).unwrap().check().unwrap();
    let atom = |name| conn.intern_atom(false, name).unwrap().reply().unwrap().atom;
    let active = atom(b"_NET_ACTIVE_WINDOW");
    let title = atom(b"_NET_WM_NAME");
    let utf8 = atom(b"UTF8_STRING");
    let property = |window, key, kind: AtomEnum, value| {
        conn.change_property32(PropMode::REPLACE, window, key, kind, &[value])
            .unwrap()
            .check()
            .unwrap();
    };
    property(root, atom(b"_NET_SUPPORTED"), AtomEnum::ATOM, active);
    property(root, atom(b"_NET_CLIENT_LIST"), AtomEnum::WINDOW, id);
    property(root, active, AtomEnum::WINDOW, id);
    let name = |key: u32, kind: u32, value: &[u8]| {
        conn.change_property8(PropMode::REPLACE, id, key, kind, value)
            .unwrap()
            .check()
            .unwrap();
    };
    name(
        AtomEnum::WM_NAME.into(),
        AtomEnum::STRING.into(),
        b"Caf\xe9\0ignored",
    );
    let watch = Watch::start(ctx.clone(), true).unwrap();
    let view = || watch.events.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(view(), Window::default());
    property(id, atom(b"_NET_WM_PID"), AtomEnum::CARDINAL, pid);
    let app = view();
    assert_eq!(
        (app.pid, app.path.as_str(), app.title.as_str()),
        (pid, exe, "Café")
    );
    assert_eq!(
        focus_host::running(ctx.clone())
            .recv_timeout(TIMEOUT)
            .unwrap(),
        [Window { path: exe.to_owned(), ..Window::default() }]
    );
    name(title, utf8, "Заезд 1".as_bytes());
    assert_eq!(view().title, "Заезд 1");
    name(title, utf8, b"");
    assert_eq!(view().title, "");
    conn.delete_property(id, title).unwrap().check().unwrap();
    assert_eq!(view().title, "Café");
    let names = Watch::start(ctx.clone(), false).unwrap();
    let no_title = names.events.recv_timeout(TIMEOUT).unwrap();
    assert_eq!((no_title.pid, no_title.path.as_str()), (pid, exe));
    assert!(no_title.title.is_empty());
    name(title, utf8, b"ignored by name-only rules");
    assert_eq!(view().title, "ignored by name-only rules");
    property(root, active, AtomEnum::WINDOW, 0);
    assert_eq!(view(), Window::default());
    assert_eq!(
        names.events.recv_timeout(TIMEOUT).unwrap(),
        Window::default()
    );
    drop(names);
    drop(watch);

    let mut registered = Registered::new(&ctx).unwrap();
    let mut keys = Bindings::default();
    keys.keys.insert("Next".into(), "F8".into());
    keys.keys.insert("Auto".into(), "F9".into());
    let setup = conn.setup();
    let first = setup.min_keycode;
    let map = conn
        .get_keyboard_mapping(first, setup.max_keycode - first + 1)
        .unwrap()
        .reply()
        .unwrap();
    let code = lookup(
        first,
        usize::from(map.keysyms_per_keycode),
        &map.keysyms,
        parse("F8").unwrap().1,
    )
    .unwrap();
    // A different client owns only the Caps Lock variant of F8.
    let take = |mask| {
        conn.grab_key(false, root, mask, code, GrabMode::ASYNC, GrabMode::ASYNC)
            .unwrap()
            .check()
            .unwrap()
    };
    take(ModMask::LOCK);
    registered.apply(&keys);
    until(|| registered.active("Auto"));
    assert!(!registered.active("Next"));
    take(ModMask::from(0u16));
    conn.ungrab_key(code, root, ModMask::ANY)
        .unwrap()
        .check()
        .unwrap();
    registered.apply(&keys);
    until(|| registered.active("Auto") && registered.active("Next"));
    send(&["key", "F8", "F9"]);
    let get = || registered.events.recv_timeout(TIMEOUT).unwrap().1;
    assert_eq!(get(), "Next");
    assert_eq!(get(), "Auto");
    send(&["keydown", "F8"]);
    assert_eq!(get(), "Next");
    std::thread::sleep(Duration::from_millis(900));
    send(&["keyup", "F8", "key", "F9"]);
    assert_eq!(get(), "Auto", "holding F8 must not repeat Next");
    send(&["key", "Caps_Lock", "F8", "Caps_Lock"]);
    assert_eq!(get(), "Next");
    registered.apply(&Bindings::default());
    until(|| {
        registered
            .state
            .lock()
            .unwrap()
            .confirmed
            .as_ref()
            .is_some_and(|(generation, set)| *generation == registered.generation && set.is_empty())
    });
    assert!(registered.poll().is_none());
    take(ModMask::LOCK);
}
