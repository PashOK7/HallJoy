//! Drive production dispatch with a small local Wayland peer. Nothing
//! connects to the user's display and no public socket or service is used.
use super::*;
use std::io::{Read, Write};

fn word(bytes: &[u8]) -> u32 {
    u32::from_ne_bytes(bytes[..4].try_into().unwrap())
}
fn string(s: &str) -> Vec<u8> {
    let n = s.len() + 1;
    let mut b = (n as u32).to_ne_bytes().to_vec();
    b.extend_from_slice(s.as_bytes());
    b.resize(4 + n.next_multiple_of(4), 0);
    b
}
fn expect(sock: &mut UnixStream, object: u32, opcode: u16) -> Vec<u8> {
    let mut b = [0; 8];
    sock.read_exact(&mut b).unwrap();
    assert_eq!(word(&b), object);
    assert_eq!(word(&b[4..]) as u16, opcode);
    let len = (word(&b[4..]) >> 16) as usize;
    let mut args = vec![0; len - 8];
    sock.read_exact(&mut args).unwrap();
    args
}
fn event(sock: &mut UnixStream, object: u32, opcode: u16, args: &[u8]) {
    let mut packet = object.to_ne_bytes().to_vec();
    packet.extend_from_slice(&((args.len() as u32 + 8) << 16 | u32::from(opcode)).to_ne_bytes());
    packet.extend_from_slice(args);
    sock.write_all(&packet).unwrap();
}
fn number(sock: &mut UnixStream, object: u32, opcode: u16, n: u32) {
    event(sock, object, opcode, &n.to_ne_bytes());
}
fn sync(sock: &mut UnixStream) {
    let id = word(&expect(sock, 1, 0));
    number(sock, id, 0, 1);
    number(sock, 1, 1, id);
}

fn serve(mut sock: UnixStream, plasma: u32) -> (UnixStream, u32) {
    sock.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    let reg = word(&expect(&mut sock, 1, 1));
    let api = if plasma != 0 {
        Plasma::interface().name
    } else {
        Wlr::interface().name
    };
    let mut meta = 5u32.to_ne_bytes().to_vec();
    meta.extend(string(api));
    meta.extend(plasma.max(1).to_ne_bytes());
    event(&mut sock, reg, 0, &meta);
    sync(&mut sock);
    let bind = expect(&mut sock, reg, 0);
    let v = meta.len() - 4;
    assert_eq!(bind[..v], meta[..v]);
    assert_eq!(word(&bind[v..]), plasma.clamp(1, 17));
    let mgr = word(&bind[bind.len() - 4..]);
    let win = if plasma != 0 {
        if plasma >= 13 {
            let mut handle = 7u32.to_ne_bytes().to_vec();
            handle.extend(string("mock-window"));
            event(&mut sock, mgr, 4, &handle);
        } else {
            number(&mut sock, mgr, 1, 7);
        }
        sync(&mut sock);
        word(&expect(&mut sock, mgr, if plasma >= 13 { 2 } else { 1 }))
    } else {
        let id = 0xff000000;
        number(&mut sock, mgr, 0, id);
        id
    };
    event(&mut sock, win, 0, &string("First"));
    event(&mut sock, win, 1, &string("org.example.Game"));
    if plasma != 0 {
        number(&mut sock, win, 2, 1);
        event(&mut sock, win, 6, &[]);
    } else {
        event(
            &mut sock,
            win,
            4,
            &[4u32.to_ne_bytes(), 2u32.to_ne_bytes()].concat(),
        );
        event(&mut sock, win, 5, &[]);
    }
    sync(&mut sock);
    (sock, win)
}

fn next(monitor: &mut Monitor) {
    monitor
        .next(Some(Instant::now() + Duration::from_secs(4)))
        .unwrap();
}

#[test]
fn wayland_foreground_registry_and_close() {
    for version in [0, 4, 12, 13, 16, 17, 18, 22] {
        let (client, server) = UnixStream::pair().unwrap();
        let conn = Connection::from_socket(client).unwrap();
        let (end, stop) = UnixStream::pair().unwrap();
        let peer = std::thread::spawn(move || serve(server, version));
        let mut monitor = Monitor::new(conn, Some(stop), Live::default(), true).unwrap();
        let (mut socket, id) = peer.join().unwrap();
        let old = monitor.state.focus();
        assert_eq!(old.path, "org.example.Game");
        assert_eq!(old.title, "First");
        assert!(is_window_id(old.pid));
        assert!(monitor.state.live.lock().unwrap().contains(&old.pid));
        assert_eq!(monitor.state.programs(), ["org.example.Game"]);

        event(&mut socket, id, 0, &string("Second"));
        next(&mut monitor);
        if version == 0 {
            assert_eq!(monitor.state.focus(), old, "properties changed before Done");
            event(&mut socket, id, 5, &[]);
            next(&mut monitor);
        }
        assert_eq!(monitor.state.focus().title, "Second");
        assert_eq!(monitor.state.focus().pid, old.pid);
        if version == 0 {
            event(&mut socket, id, 4, &0u32.to_ne_bytes());
            next(&mut monitor);
            assert_eq!(monitor.state.focus().pid, old.pid);
            event(&mut socket, id, 5, &[]);
        } else {
            number(&mut socket, id, 2, 0);
        }
        next(&mut monitor);
        assert_eq!(monitor.state.focus(), Window::default());
        assert!(monitor.state.live.lock().unwrap().contains(&old.pid));
        event(&mut socket, id, if version == 0 { 6 } else { 5 }, &[]);
        next(&mut monitor);
        assert!(monitor.state.programs().is_empty());
        assert!(monitor.state.live.lock().unwrap().is_empty());
        drop(end);
        let err = monitor
            .next(Some(Instant::now() + Duration::from_secs(2)))
            .unwrap_err();
        assert_eq!(
            err.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::NotConnected
        );
    }
}

#[test]
fn wayland_foreground_needs_activation_and_rejects_untrusted_paths() {
    assert!(!activated(&[2, 0, 0]));
    assert!(!activated(&1u32.to_ne_bytes()));
    assert!(activated(
        &[1u32.to_ne_bytes(), 2u32.to_ne_bytes()].concat()
    ));
    for fake in ["/tmp/game", "bad\nname", "c:\\game", " game", "game "] {
        assert!(app_id(fake.into()).is_empty());
    }
    let mut w = Top {
        app: "halljoy".into(),
        token: WINDOW_ID | 1,
        ..Default::default()
    };
    w.commit();
    assert_eq!(w.current.pid, std::process::id());
    w.app = "org.example.Game".into();
    w.exe = Some("/usr/bin/game".into());
    w.pid = 7;
    w.commit();
    assert_eq!(w.current.path, "/usr/bin/game");
    assert_eq!(w.current.pid, 7);
    let (client, mut peer) = UnixStream::pair().unwrap();
    let conn = Connection::from_socket(client).unwrap();
    let server = std::thread::spawn(move || {
        peer.set_read_timeout(Some(Duration::from_secs(6))).unwrap();
        // An open display with no activation extension cannot prove focus.
        expect(&mut peer, 1, 1);
        sync(&mut peer);
        peer
    });
    // Unsupported drops the monitor as soon as the sync callback arrives.
    // Keep the client alive until the peer also sends wl_display.delete_id.
    let outcome = Monitor::new(conn.clone(), None, Live::default(), false);
    assert_eq!(
        outcome
            .err()
            .and_then(|e| e.downcast::<io::Error>().ok())
            .map(|e| e.kind()),
        Some(io::ErrorKind::Unsupported)
    );
    drop(server.join().unwrap());
    drop(conn);
}

#[path = "focus_wayland_client.rs"]
mod fixture;

/// An opt-in integration test under a private headless wlroots session.
/// Each client is owned by this test. Never focus or close other windows.
#[test]
#[ignore = "requires an isolated wlroots compositor"]
fn private_wayland_compositor_tracks_two_windows_and_close() {
    use super::super::Watch;
    use fixture::{APP, spawn};
    assert_eq!(std::env::var("HALLJOY_PRIVATE_WAYLAND").as_deref(), Ok("1"));
    assert_eq!(std::env::var("WLR_BACKENDS").as_deref(), Ok("headless"));
    let ctx = eframe::egui::Context::default();
    let watch = Watch::start(ctx.clone(), true).unwrap();
    let receive = |wanted: &dyn Fn(&Window) -> bool| {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            let ev = watch
                .events
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .unwrap();
            if wanted(&ev) {
                return ev;
            }
        }
    };
    assert_eq!(receive(&|_| true), Window::default());
    let first = spawn();
    let a = receive(&|w| w.path == APP);
    assert!(is_window_id(a.pid));
    assert!(!a.title.is_empty());
    assert!(!watch.gone(a.pid));
    assert_eq!(
        super::super::running(ctx.clone())
            .recv_timeout(Duration::from_secs(12))
            .unwrap(),
        [Window { path: APP.to_owned(), ..Window::default() }]
    );

    let second = spawn();
    let b = receive(&|w| w.path == APP && w.pid != a.pid);
    assert!(is_window_id(b.pid));
    assert!(!watch.gone(a.pid) && !watch.gone(b.pid));
    assert_eq!(running().unwrap(), [APP]);
    let hidden = Watch::start(ctx, false).unwrap();
    let item = hidden.events.recv_timeout(Duration::from_secs(12)).unwrap();
    assert_eq!(item.path, APP);
    assert!(item.title.is_empty());
    drop(hidden);
    drop(second);
    assert_eq!(receive(&|w| w.pid == a.pid), a);
    let removed = |pid| {
        let end = Instant::now() + Duration::from_secs(4);
        while !watch.gone(pid) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(watch.gone(pid));
    };
    removed(b.pid);
    assert!(!watch.gone(a.pid));
    drop(first);
    receive(&|w| w.pid == 0);
    removed(a.pid);
    assert!(running().unwrap().is_empty());
}

/// KWin supplies a process ID. Here each inert client must have its own
/// process so that the normal same-user executable lookup can run.
#[test]
#[ignore = "requires an isolated KWin session and its installed test application entry"]
fn private_kwin_process_focus() {
    use super::super::Watch;
    use std::process::{Child, Command, Stdio};

    assert_eq!(std::env::var("HALLJOY_PRIVATE_KWIN").as_deref(), Ok("1"));
    assert_eq!(
        std::env::var("WAYLAND_DISPLAY").as_deref(),
        Ok("hj-kwin-test")
    );
    if std::env::var_os("HALLJOY_KWIN_CLIENT").is_some() {
        fixture::spawn().until_closed();
        return;
    }
    struct Client(Child);
    impl Drop for Client {
        fn drop(&mut self) {
            drop(self.0.stdin.take());
            for _ in 0..200 {
                if self.0.try_wait().ok().flatten().is_some() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let exe = std::env::current_exe().unwrap();
    let path = exe.to_str().unwrap();
    let spawn = || {
        Client(
            Command::new(&exe)
                .env("HALLJOY_KWIN_CLIENT", "1")
                .args([
                    "--ignored",
                    "--test-threads=1",
                    "private_kwin_process_focus",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        )
    };
    let ctx = eframe::egui::Context::default();
    let watch = Watch::start(ctx.clone(), true).unwrap();
    let receive = |pid| {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            let item = watch
                .events
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .unwrap();
            if item.pid == pid && (pid == 0 || !item.title.is_empty()) {
                return item;
            }
        }
    };
    assert_eq!(receive(0), Window::default());
    let first = spawn();
    let a = receive(first.0.id());
    assert_eq!(a.path, path);
    assert!(a.title.contains("HallJoy focus fixture"));
    assert!(!watch.gone(a.pid));
    let second = spawn();
    let b = receive(second.0.id());
    assert_eq!(b.path, path);
    assert_ne!(a.pid, b.pid);
    assert_eq!(running().unwrap(), [path]);
    let hidden = Watch::start(ctx, false).unwrap();
    let current = hidden.events.recv_timeout(Duration::from_secs(12)).unwrap();
    assert_eq!(current.pid, b.pid);
    assert!(current.title.is_empty());
    drop(hidden);
    drop(second);
    assert_eq!(receive(a.pid), a);
    assert!(watch.gone(b.pid));
    assert!(!watch.gone(a.pid));
    drop(first);
    receive(0);
    assert!(watch.gone(a.pid));
    assert!(running().unwrap().is_empty());
}
