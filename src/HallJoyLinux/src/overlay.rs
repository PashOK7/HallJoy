//! Local Browser Source transport for the shared HallJoy Input Overlay.

use std::{
    fs::File,
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use halljoy_mapping::{
    Depths,
    curve_graph::RuntimeCurve,
    gamepad_profile::ProfileDocument,
    overlay_http::{self, MAX_REQUEST, ParseError, Request},
    overlay_state::{LayoutKey, Settings, halljoy_overlay_refresh_interval_v1, write_layout_state},
};

use crate::layouts::Layout;

const HTML: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/input_overlay.html"));
const MAX_CLIENTS: usize = overlay_http::CLIENT_LIMIT;
const IDLE_TIMEOUT: Duration = Duration::from_millis(overlay_http::CLIENT_IDLE_MS as u64);
const IO_TIMEOUT: Duration = Duration::from_millis(100);

const STRENGTH_FIELDS: [&str; 7] = [
    "StrengthSmoothing",
    "StrengthGlass",
    "StrengthBloom",
    "StrengthEdgeSweep",
    "StrengthMicroScale",
    "StrengthLabelContrast",
    "StrengthGlassRimLight",
];

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Config {
    pub port: u16,
    pub auto_start: bool,
    pub layout: String,
    pub visual: Settings,
}

impl Config {
    pub fn from_document(doc: &ProfileDocument) -> Self {
        let field = |key| doc.get("InputOverlay", key);
        let number = |key, default| {
            field(key)
                .and_then(|value| value.parse::<i32>().ok())
                .unwrap_or(default)
        };
        let unsigned = |key, default| {
            field(key)
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(default)
        };
        let mut flags = unsigned("EffectFlags", 127);
        let defaults = [15, 50, 33, 50, 50, 0, 50];
        let mut strengths = std::array::from_fn(|i| number(STRENGTH_FIELDS[i], defaults[i]));
        let version = number("StrengthScaleVersion", 0);
        let has_overlay = field("Port").is_some()
            || field("EffectFlags").is_some()
            || STRENGTH_FIELDS.iter().any(|key| field(key).is_some());
        flags = halljoy_mapping::overlay_palette::editor::halljoy_overlay_strengths_v1(
            if has_overlay { version } else { 5 }, flags, defaults[6], &mut strengths,
        );
        Self {
            port: unsigned("Port", 8765).clamp(1, u16::MAX as u32) as u16,
            auto_start: number("AutoStart", 0) != 0,
            layout: field("LayoutPresetName").unwrap_or_default().to_owned(),
            visual: Settings {
                tick: 0,
                accent: unsigned("AccentColor", 0x00ff72) & 0x00ff_ffff,
                label_color: unsigned("LabelColor", 0xffffff) & 0x00ff_ffff,
                flags,
                strengths: strengths.map(|value| value as u32),
                refresh_ms: halljoy_overlay_refresh_interval_v1(number("RefreshMs", 1)) as u32,
                top_down: u32::from(number("FillDirection", 1) == 1),
                raw_depth: u32::from(number("UseRawDepth", 1) != 0),
                font: number("LabelFont", 0).clamp(0, 12) as u32,
                label_size: number("LabelSizePx", 13).clamp(8, 32) as u32,
                shadow: number("LabelShadow", 50).clamp(0, 100) as u32,
            },
        }
    }

    pub fn write(&self, doc: &mut ProfileDocument) {
        doc.set("InputOverlay", "LayoutPresetName", &self.layout);
        for (key, value) in [
            ("StrengthScaleVersion", 5),
            ("AutoStart", u32::from(self.auto_start)),
            ("Port", u32::from(self.port)),
            ("FillDirection", self.visual.top_down),
            ("UseRawDepth", self.visual.raw_depth),
            ("EffectFlags", self.visual.flags),
            ("AccentColor", self.visual.accent),
            ("LabelColor", self.visual.label_color),
            ("RefreshMs", self.visual.refresh_ms),
            ("LabelFont", self.visual.font),
            ("LabelSizePx", self.visual.label_size),
            ("LabelShadow", self.visual.shadow),
        ]
        .into_iter()
        .chain(STRENGTH_FIELDS.into_iter().zip(self.visual.strengths))
        {
            doc.set("InputOverlay", key, value);
        }
    }
}

struct Key {
    label: String,
    hid: u16,
    rect: [u32; 4],
    notch: [u32; 2],
    curve: Option<RuntimeCurve>,
}

pub(crate) struct Scene {
    settings: Settings,
    keys: Vec<Key>,
}

impl Scene {
    pub fn new(settings: Settings, layout: &Layout, profile: &ProfileDocument) -> io::Result<Self> {
        let default = profile
            .keyboard_curve(None)
            .map_err(crate::store::invalid)?;
        let keys = layout
            .keys
            .iter()
            .map(|key| {
                let curve = if key.hid == 0 {
                    None
                } else if profile.keyboard_override(key.hid) {
                    Some(RuntimeCurve::new(
                        profile
                            .keyboard_curve(Some(key.hid))
                            .map_err(crate::store::invalid)?,
                    ))
                } else {
                    Some(RuntimeCurve::new(default))
                };
                Ok(Key {
                    label: key.label.clone(),
                    hid: key.hid,
                    rect: key.rect.map(|value| value.max(0) as u32),
                    notch: key.notch.map(|value| value.max(0) as u32),
                    curve,
                })
            })
            .collect::<io::Result<_>>()?;
        Ok(Self { settings, keys })
    }

    fn json(&self, out: &mut Vec<u8>, tick: u64, depths: Option<&Depths>) -> io::Result<()> {
        let settings = Settings {
            tick,
            ..self.settings
        };
        let milli = |value: f32| (value.clamp(0.0, 1.0) * 1000.0).round() as u32;
        write_layout_state(
            out,
            &settings,
            self.keys.iter().map(|key| {
                let sample = depths
                    .and_then(|values| values.get(key.hid as usize))
                    .copied();
                let output = sample
                    .zip(key.curve.as_ref())
                    .map_or(0.0, |(raw, curve)| curve.apply(raw));
                LayoutKey {
                    label: &key.label,
                    hid: key.hid,
                    rect: key.rect,
                    notch: key.notch,
                    raw: milli(sample.unwrap_or(0.0)),
                    output: milli(output),
                }
            }),
        )
    }
}

type Sample = dyn Fn() -> Option<Depths> + Send + Sync;

struct Shared {
    stop: AtomicBool,
    scene: Mutex<Arc<Scene>>,
    sample: Box<Sample>,
    token: String,
    origin: Instant,
    port: u16,
}

pub(crate) struct Server {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<io::Result<()>>>,
}

impl Server {
    pub fn start(
        port: u16,
        scene: Scene,
        sample: impl Fn() -> Option<Depths> + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))?;
        listener.set_nonblocking(true)?;
        let mut token = [0u8; 24];
        File::open("/dev/urandom")?.read_exact(&mut token)?;
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            scene: Mutex::new(Arc::new(scene)),
            sample: Box::new(sample),
            token: token
                .into_iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            origin: Instant::now(),
            port: listener.local_addr()?.port(),
        });
        let state = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("halljoy-overlay".into())
            .spawn(move || {
                let result = serve(listener, &state);
                state.stop.store(true, Relaxed);
                result
            })?;
        Ok(Self {
            shared,
            worker: Some(worker),
        })
    }

    pub fn replace_scene(&self, scene: Scene) -> io::Result<()> {
        *self
            .shared
            .scene
            .lock()
            .map_err(|_| io::Error::other("Overlay scene unavailable."))? = Arc::new(scene);
        Ok(())
    }

    pub fn exited(&self) -> bool {
        self.worker.as_ref().is_some_and(JoinHandle::is_finished)
    }

    pub fn stop(mut self) -> io::Result<()> {
        self.shutdown()
    }

    fn shutdown(&mut self) -> io::Result<()> {
        self.shared.stop.store(true, Relaxed);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            worker
                .join()
                .map_err(|_| io::Error::other("Overlay worker failed."))??;
        }
        Ok(())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

fn serve(listener: TcpListener, shared: &Arc<Shared>) -> io::Result<()> {
    type Client = (TcpStream, JoinHandle<()>);
    let mut clients: [Option<Client>; MAX_CLIENTS] = std::array::from_fn(|_| None);
    let result = loop {
        if shared.stop.load(Relaxed) {
            break Ok(());
        }
        match listener.accept() {
            Ok((socket, _)) => {
                let mut occupied = 0;
                for (i, slot) in clients.iter_mut().enumerate() {
                    if slot.as_ref().is_some_and(|(_, job)| job.is_finished()) {
                        if let Some((_, job)) = slot.take() { let _ = job.join(); }
                    }
                    if slot.is_some() { occupied |= 1 << i; }
                }
                let index = overlay_http::halljoy_overlay_slot_v1(occupied, shared.stop.load(Relaxed).into());
                let Some(slot) = clients.get_mut(index as usize) else { continue };
                let Ok(control) = socket.try_clone() else { continue };
                let state = Arc::clone(shared);
                if let Ok(job) = thread::Builder::new()
                    .name("halljoy-overlay-client".into())
                    .spawn(move || {
                        let mut socket = socket;
                        let _ = serve_client(&mut socket, &state);
                        let _ = socket.shutdown(std::net::Shutdown::Both);
                    })
                {
                    *slot = Some((control, job));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::park_timeout(Duration::from_millis(16))
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => break Err(error),
        }
    };
    shared.stop.store(true, Relaxed);
    drop(listener);
    for (socket, _) in clients.iter().flatten() {
        let _ = socket.shutdown(std::net::Shutdown::Both);
    }
    for (_, client) in clients.into_iter().flatten() {
        let _ = client.join();
    }
    result
}

fn serve_client(mut socket: &mut TcpStream, shared: &Shared) -> io::Result<()> {
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(IO_TIMEOUT))?;
    socket.set_write_timeout(Some(IO_TIMEOUT))?;
    let mut buffered = Vec::with_capacity(MAX_REQUEST);
    let mut incoming = [0u8; 2048];
    let mut json = Vec::new();
    let mut header = Vec::with_capacity(256);
    let mut last_input = Instant::now();

    while !shared.stop.load(Relaxed) {
        match overlay_http::parse(&buffered) {
            Ok(request) => {
                let used = request.frame_bytes;
                if !respond(&mut socket, shared, &request, &mut header, &mut json)? {
                    return Ok(());
                }
                buffered.drain(..used);
            }
            Err(ParseError::NeedMore) if buffered.len() < MAX_REQUEST => {
                if last_input.elapsed() >= IDLE_TIMEOUT {
                    return Ok(());
                }
                let room = (MAX_REQUEST - buffered.len()).min(incoming.len());
                match socket.read(&mut incoming[..room]) {
                    Ok(0) => return Ok(()),
                    Ok(n) => {
                        buffered.extend_from_slice(&incoming[..n]);
                        last_input = Instant::now();
                    }
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::WouldBlock
                                | io::ErrorKind::TimedOut
                                | io::ErrorKind::Interrupted
                        ) => {}
                    Err(error) => return Err(error),
                }
            }
            Err(error) => {
                let status = match error {
                    ParseError::NeedMore | ParseError::HeaderTooLarge => {
                        "431 Request Header Fields Too Large"
                    }
                    ParseError::BadRequest => "400 Bad Request",
                    ParseError::MethodNotAllowed => "405 Method Not Allowed",
                    ParseError::TargetTooLong => "414 URI Too Long",
                    ParseError::PayloadTooLarge => "413 Payload Too Large",
                };
                return Reply::error(status, b"invalid request")
                    .send(&mut socket, &mut header)
                    .map(|_| ());
            }
        }
    }
    Ok(())
}

struct Reply<'a> {
    status: &'static str,
    mime: &'static str,
    body: &'a [u8],
    keep_alive: bool,
    cookie: Option<&'a str>,
}

impl<'a> Reply<'a> {
    fn new(mime: &'static str, body: &'a [u8], keep_alive: bool) -> Self {
        Self {
            status: "200 OK",
            mime,
            body,
            keep_alive,
            cookie: None,
        }
    }

    fn error(status: &'static str, body: &'static [u8]) -> Self {
        Self {
            status,
            ..Self::new("text/plain; charset=utf-8", body, false)
        }
    }

    fn send(self, socket: &mut TcpStream, header: &mut Vec<u8>) -> io::Result<bool> {
        header.clear();
        let connection = if self.keep_alive {
            "keep-alive"
        } else {
            "close"
        };
        write!(
            header,
            concat!(
                "HTTP/1.1 {}\r\n",
                "Content-Type: {}\r\n",
                "Content-Length: {}\r\n",
                "Cache-Control: no-store\r\n",
                "Connection: {}\r\n",
            ),
            self.status,
            self.mime,
            self.body.len(),
            connection,
        )?;
        if let Some(token) = self.cookie {
            write!(
                header,
                "Set-Cookie: HallJoySession={token}; Path=/; HttpOnly; SameSite=Strict\r\n"
            )?;
        }
        header.extend_from_slice(b"\r\n");
        socket.write_all(header)?;
        socket.write_all(self.body)?;
        Ok(self.keep_alive)
    }
}

fn respond(
    socket: &mut TcpStream,
    shared: &Shared,
    request: &Request<'_>,
    header: &mut Vec<u8>,
    json: &mut Vec<u8>,
) -> io::Result<bool> {
    if !overlay_http::origin_allowed(request.host, request.origin, shared.port) {
        return Reply::error("403 Forbidden", b"loopback origin required").send(socket, header);
    }
    let cut = request
        .target
        .iter()
        .position(|&byte| byte == b'?')
        .unwrap_or(request.target.len());
    let path = &request.target[..cut];
    if path == b"/" || path == b"/index.html" {
        return Reply {
            cookie: Some(&shared.token),
            ..Reply::new("text/html; charset=utf-8", HTML, request.keep_alive)
        }
        .send(socket, header);
    }
    if path != b"/state" && path != b"/client_perf" {
        return Reply::error("404 Not Found", b"not found").send(socket, header);
    }
    if !request
        .cookie
        .is_some_and(|cookie| overlay_http::session_cookie(cookie, shared.token.as_bytes()))
    {
        return Reply::error("401 Unauthorized", b"session required").send(socket, header);
    }
    if path == b"/client_perf" {
        let query = request.target.get(cut + 1..).unwrap_or_default();
        let reply = if overlay_http::metrics(query).is_some() {
            Reply::error("204 No Content", b"")
        } else {
            Reply::error("400 Bad Request", b"invalid telemetry")
        };
        return reply.send(socket, header);
    }
    let scene = shared
        .scene
        .lock()
        .map_err(|_| io::Error::other("Overlay scene unavailable."))?
        .clone();
    let depths = (shared.sample)();
    json.clear();
    scene.json(
        json,
        shared.origin.elapsed().as_millis() as u64,
        depths.as_ref(),
    )?;
    Reply::new("application/json; charset=utf-8", json, request.keep_alive).send(socket, header)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        sync::atomic::AtomicBool,
    };

    fn request(
        stream: &mut BufReader<TcpStream>,
        port: u16,
        path: &str,
        cookie: Option<&str>,
    ) -> (String, Vec<u8>) {
        let request = stream.get_mut();
        write!(request, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n").unwrap();
        if let Some(cookie) = cookie {
            write!(request, "Cookie: {cookie}\r\n").unwrap();
        }
        request.write_all(b"\r\n").unwrap();
        let mut headers = String::new();
        loop {
            let bytes = stream.read_line(&mut headers).unwrap();
            assert!(bytes > 0, "overlay closed the connection for {path}: {headers:?}");
            if headers.ends_with("\r\n\r\n") {
                break;
            }
        }
        let length = headers
            .lines()
            .find_map(|line| line.strip_prefix("Content-Length: "))
            .unwrap()
            .parse::<usize>()
            .unwrap();
        let mut body = vec![0; length];
        stream.read_exact(&mut body).unwrap();
        (headers, body)
    }

    #[test]
    fn overlay_reads_the_windows_ini_and_saves_current_values() {
        let mut doc = ProfileDocument::default();
        for (key, value) in [
            ("StrengthScaleVersion", 3),
            ("StrengthGlass", 0),
            ("StrengthGlassRimLight", 359),
            ("Port", 19720),
            ("LabelFont", 11),
            ("RefreshMs", 30),
        ] {
            doc.set("InputOverlay", key, value);
        }
        doc.set("InputOverlay", "LayoutPresetName", "Generic 100% ANSI");
        let config = Config::from_document(&doc);
        assert_eq!(config.port, 19720);
        assert_eq!(config.visual.strengths[1], 50);
        assert_eq!(config.visual.strengths[6], 50);
        assert_eq!(config.visual.refresh_ms, 30);
        assert_eq!(config.visual.font, 11);
        assert_eq!(config.layout, "Generic 100% ANSI");
        config.write(&mut doc);
        assert!(config == Config::from_document(&doc));
    }

    #[test]
    fn overlay_serves_shared_canvas_and_updates_held_depths_over_keep_alive() {
        let mut profile = ProfileDocument::default();
        profile.set("Input", "OutputCap", 500);
        let config = Config::from_document(&profile);
        let mut layout = Layout {
            name: "Fixture".into(),
            label: "Fixture".into(),
            brand: String::new(),
            keys: vec![crate::layouts::Key {
                label: "A\"演奏".into(),
                hid: 4,
                rect: [14, 51, 60, 82],
                notch: [15, 41],
            }],
        };
        let scene = Scene::new(config.visual, &layout, &profile).unwrap();
        let source_present = Arc::new(AtomicBool::new(true));
        let input = Arc::clone(&source_present);
        let server = Server::start(0, scene, move || {
            input.load(Relaxed).then(|| {
                let mut depths = [0.0; halljoy_mapping::KEY_COUNT];
                depths[4] = 1.0;
                depths
            })
        })
        .unwrap();
        let port = server.shared.port;
        let connect = || {
            let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            BufReader::new(stream)
        };
        let (headers, _) = request(&mut connect(), port, "/state", None);
        assert!(headers.starts_with("HTTP/1.1 401"));
        let mut client = connect();
        let (headers, page) = request(&mut client, port, "/", None);
        assert!(headers.starts_with("HTTP/1.1 200"));
        assert!(headers.contains("HttpOnly; SameSite=Strict"));
        let cookie = headers
            .lines()
            .find_map(|line| line.strip_prefix("Set-Cookie: "))
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        let html = String::from_utf8(page).unwrap();
        assert!(html.contains("<canvas id=\"c\"></canvas>"));
        assert!(html.contains("requestAnimationFrame"));
        let slow: Vec<_> = (0..6).map(|_| connect()).collect();
        std::thread::scope(|scope| {
            let peers: Vec<_> = (0..6).map(|_| scope.spawn(|| {
                let (header, _) = request(&mut connect(), port, "/state", Some(cookie));
                assert!(header.starts_with("HTTP/1.1 200"));
            })).collect();
            for peer in peers { peer.join().unwrap(); }
        });
        let (headers, json) = request(&mut client, port, "/state", Some(cookie));
        assert!(headers.contains("Connection: keep-alive"));
        let json = String::from_utf8(json).unwrap();
        assert!(json.contains(r#""label":"A\"演奏","hid":4"#));
        assert!(json.contains(r#""y":51,"x":14,"w":60,"h":82,"notchW":15,"notchY":41"#));
        assert!(json.contains(r#""raw":1000,"out":500"#));

        source_present.store(false, Relaxed);
        layout.keys[0].label = "Next".into();
        server
            .replace_scene(
                Scene::new(
                    Settings {
                        raw_depth: 0,
                        ..config.visual
                    },
                    &layout,
                    &profile,
                )
                .unwrap(),
            )
            .unwrap();
        let (_, json) = request(&mut client, port, "/state", Some(cookie));
        let json = String::from_utf8(json).unwrap();
        assert!(json.contains(r#""label":"Next""#));
        assert!(json.contains(r#""depthSource":"output""#));
        assert!(json.contains(r#""raw":0,"out":0"#));
        server.stop().unwrap();
        drop(slow);
        assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err());
    }
}
