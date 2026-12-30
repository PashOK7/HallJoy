//! Local Browser Source transport for the shared HallJoy Input Overlay.

use std::{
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
    gamepad_profile::ProfileDocument,
    overlay_http::{self, MAX_REQUEST, ParseError, Request},
    overlay_state::{LayoutKey, Settings, halljoy_overlay_refresh_interval_v1, write_label, write_layout_state},
};

use super::PreviewCurve;
use crate::{layouts::Layout, platform::{OverlayUpdates, OVERLAY_WINDOW, diagnostics::overlay as perf}};

#[path = "overlay_stream.rs"]
mod stream;
#[cfg_attr(windows, path = "../../HallJoyWindows/src/overlay_accept.rs")]
#[cfg_attr(unix, path = "overlay_accept_unix.rs")]
mod accept;

const HTML: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../HallJoyApp/catalog/input_overlay.html"));
/// The keyboard with pressed keys and their travel. Served only if the user asks for it.
const DATA_HTML: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../HallJoyApp/catalog/input_data.html"));
/// The pages run their own inline script, talk only to this server and stay out of frames.
/// Styles are not limited, because OBS adds the user's CSS to the page.
const PAGE_POLICY: &str = "script-src 'unsafe-inline'; connect-src 'self'; object-src 'none'; \
    base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
/// Travel below 1% is noise of an analog key at rest.
const PRESSED_MILLI: u16 = 10;
/// A client without a valid session keeps its slot at least this long. After that
/// it makes room if all slots are taken, so that strangers cannot lock out OBS.
const STRANGER_TIME: Duration = Duration::from_secs(1);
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
    /// HID codes sent to the browser. Empty means every key of the layout.
    pub shown: Vec<u16>,
    /// Serve the pressed keys and their travel at /data. Off unless turned on.
    pub data_page: bool,
    pub visual: Settings,
}

/// Decimal HID codes separated by commas. An unreadable list hides the keys
/// instead of silently publishing all of them.
fn parse_shown(list: &str) -> Vec<u16> {
    if list.trim().is_empty() { return Vec::new(); }
    let codes: Vec<_> = list.split(',').filter_map(|code| code.trim().parse().ok()).collect();
    if codes.is_empty() { vec![0] } else { codes }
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
            data_page: number("DataPage", 0) == 1,
            shown: parse_shown(field("ShownKeys").unwrap_or_default()),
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

    /// Drop hidden keys before a scene exists, so that no label, code or depth
    /// of a hidden key can reach any response. Distances are preserved.
    pub fn visible<'a>(&self, layout: &'a Layout) -> std::borrow::Cow<'a, Layout> {
        if self.shown.is_empty() { return std::borrow::Cow::Borrowed(layout); }
        let mut layout = layout.clone();
        layout.keys.retain(|key| key.hid != 0 && self.shown.contains(&key.hid));
        for axis in 0..2 {
            let start = layout.keys.iter().map(|key| key.rect[axis]).min().unwrap_or(0);
            for key in &mut layout.keys { key.rect[axis] -= start; }
        }
        std::borrow::Cow::Owned(layout)
    }

    pub fn write(&self, doc: &mut ProfileDocument) {
        doc.set("InputOverlay", "LayoutPresetName", &self.layout);
        let shown: Vec<_> = self.shown.iter().map(u16::to_string).collect();
        doc.set("InputOverlay", "ShownKeys", shown.join(","));
        for (key, value) in [
            ("StrengthScaleVersion", 5),
            ("AutoStart", u32::from(self.auto_start)),
            ("DataPage", u32::from(self.data_page)),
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
    curve: PreviewCurve,
}

/// Names and labels of the /data page, in the language of HallJoy.
#[derive(Default)]
pub(crate) struct DataPage {
    pub title: String,
    pub note: String,
    /// Names of the raw and the mapped depth.
    pub depths: [String; 2],
    pub clear: String,
    pub chatter: String,
    pub reset: String,
    pub turn: String,
    pub how: String,
    pub help: [String; 3],
}

pub(crate) struct Scene {
    settings: Settings,
    keys: Vec<Key>,
    data_page: Option<DataPage>,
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
                let curve = PreviewCurve::new(profile, default, key.hid)?;
                Ok(Key {
                    label: key.label.clone(),
                    hid: key.hid,
                    rect: key.rect.map(|value| value.max(0) as u32),
                    notch: key.notch.map(|value| value.max(0) as u32),
                    curve,
                })
            })
            .collect::<io::Result<_>>()?;
        Ok(Self { settings, keys, data_page: None })
    }

    pub fn with_data_page(self, data_page: Option<DataPage>) -> Self { Self { data_page, ..self } }

    /// What the /data page draws: the keyboard without any key values.
    fn data_scene(&self, out: &mut Vec<u8>, page: &DataPage) -> io::Result<()> {
        let text = |out: &mut Vec<u8>, name: &str, value: &str| {
            write!(out, r#""{name}":""#)?;
            write_label(out, value)?;
            out.write_all(b"\",")
        };
        out.push(b'{');
        for (name, value) in [("title", &page.title), ("note", &page.note), ("clear", &page.clear), ("chatter", &page.chatter),
            ("reset", &page.reset), ("turn", &page.turn), ("how", &page.how)] {
            text(out, name, value)?;
        }
        out.extend_from_slice(br#""help":["#);
        for (index, line) in page.help.iter().enumerate() {
            out.extend_from_slice(if index == 0 { b"\"" } else { b",\"" });
            write_label(out, line)?;
            out.push(b'"');
        }
        out.extend_from_slice(br#"],"depths":[""#);
        write_label(out, &page.depths[0])?;
        out.extend_from_slice(br#"",""#);
        write_label(out, &page.depths[1])?;
        let [_, r, g, b] = self.settings.accent.to_be_bytes();
        let depth = if self.settings.raw_depth != 0 { "raw" } else { "out" };
        write!(out, r#""],"depth":"{depth}","topDown":{},"accent":[{r},{g},{b}],"keys":["#, self.settings.top_down != 0)?;
        for (index, key) in self.keys.iter().enumerate() {
            if index != 0 { out.push(b','); }
            out.push(b'{');
            text(out, "label", &key.label)?;
            let ([x, y, w, h], [notch_w, notch_y]) = (key.rect, key.notch);
            write!(out, r#""hid":{},"x":{x},"y":{y},"w":{w},"h":{h},"notchW":{notch_w},"notchY":{notch_y}}}"#, key.hid)?;
        }
        out.extend_from_slice(b"]}");
        Ok(())
    }

    /// The pressed keys, and complete taps since the last answer.
    fn data(&self, out: &mut Vec<u8>, now: Option<&Depths>, missed: &[Depths]) -> io::Result<()> {
        let depth = if self.settings.raw_depth != 0 { "raw" } else { "out" };
        write!(out, r#"{{"depth":"{depth}","keys":["#)?;
        let entry = |out: &mut Vec<u8>, first: &mut bool, key: &Key, [raw, output]: [u16; 2]| {
            if !std::mem::take(first) { out.push(b','); }
            out.extend_from_slice(br#"{"label":""#);
            write_label(out, &key.label)?;
            write!(out, r#"","hid":{},"raw":{raw},"out":{output}}}"#, key.hid)
        };
        let mut first = true;
        for key in &self.keys {
            let values = Self::values(key, now);
            if values[0] >= PRESSED_MILLI { entry(out, &mut first, key, values)?; }
        }
        out.extend_from_slice(br#"],"taps":["#);
        first = true;
        if let Some(now) = now {
            for (_, key, values) in self.taps(now, missed) {
                if values[0] >= PRESSED_MILLI { entry(out, &mut first, key, values)?; }
            }
        }
        out.extend_from_slice(b"]}");
        Ok(())
    }

    // Camera geometry and style only change on scene replacement. Keep the
    // regular JSON endpoint and the compact browser path numerically identical.
    fn values(key: &Key, depths: Option<&Depths>) -> [u16; 2] {
        let milli = |value: f32| (value.clamp(0.0, 1.0) * 1000.0).round() as u16;
        let sample = depths.and_then(|values| values.get(key.hid as usize)).copied();
        let output = key.curve.output(sample);
        [milli(sample.unwrap_or(0.0)), milli(output)]
    }

    fn compact(&self, out: &mut Vec<u8>, depths: Option<&Depths>) {
        out.reserve(self.keys.len() * 4);
        for key in &self.keys {
            for value in Self::values(key, depths) {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
    }

    // Optional sparse trailer (index, raw peak, mapped peak). It contains
    // only complete, physically measured taps between two neutral samples.
    // The main payload is always current, including a real release.
    fn append_taps(&self, out: &mut Vec<u8>, now: &Depths, missed: &[Depths]) {
        for (index, _, [raw, mapped]) in self.taps(now, missed) {
            if let Ok(index) = u16::try_from(index) {
                for value in [index, raw, mapped] { out.extend_from_slice(&value.to_le_bytes()); }
            }
        }
    }

    fn taps<'a>(&'a self, now: &'a Depths, missed: &'a [Depths]) -> impl Iterator<Item = (usize, &'a Key, [u16; 2])> {
        let (base, rest) = missed.split_first().unwrap_or((now, &[]));
        self.keys.iter().enumerate().filter_map(move |(index, key)| {
            let id = key.hid as usize;
            if id == 0 || id >= now.len() || base[id] != 0. || now[id] != 0. { return None; }
            let peak = rest.iter().max_by(|a,b| a[id].total_cmp(&b[id]))?;
            (peak[id] > 0.).then(|| (index, key, Self::values(key, Some(peak))))
        })
    }

    fn json(&self, out: &mut Vec<u8>, tick: u64, depths: Option<&Depths>) -> io::Result<()> {
        let settings = Settings {
            tick,
            ..self.settings
        };
        write_layout_state(
            out,
            &settings,
            self.keys.iter().map(|key| {
                let [raw, output] = Self::values(key, depths);
                LayoutKey {
                    label: &key.label,
                    hid: key.hid,
                    rect: key.rect,
                    notch: key.notch,
                    raw: u32::from(raw),
                    output: u32::from(output),
                }
            }),
        )
    }
}

struct Shared {
    stop: AtomicBool,
    gate: accept::Gate,
    scene: Mutex<(u64, Arc<Scene>)>,
    updates: Arc<OverlayUpdates>,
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
        updates: Arc<OverlayUpdates>,
    ) -> io::Result<Self> {
        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))?;
        listener.set_nonblocking(true)?;
        let mut token = [0u8; 32];
        accept::random(&mut token)?;
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            gate: accept::Gate::new(&listener)?,
            // The public scene nonce is independent of the private session
            // token. It also invalidates old layouts across server restarts.
            scene: Mutex::new((u64::from_le_bytes(token[24..].try_into().unwrap()), Arc::new(scene))),
            updates,
            token: token[..24]
                .iter()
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
        let mut slot = self
            .shared
            .scene
            .lock()
            .map_err(|_| io::Error::other("Overlay scene unavailable."))?;
        *slot = (slot.0.wrapping_add(1), Arc::new(scene));
        drop(slot);
        self.shared.updates.advance();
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
            self.shared.gate.interrupt()?;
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

// A client that vanished from the backlog must not tear down other streams.
fn transient_accept(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::Interrupted | io::ErrorKind::ConnectionAborted
        | io::ErrorKind::ConnectionReset)
}

struct Client {
    socket: TcpStream,
    job: JoinHandle<()>,
    /// Sent a request with the session cookie, like every page of this server.
    known: Arc<AtomicBool>,
    since: Instant,
}

/// Close the oldest client that never showed a session, and return its slot.
fn evict(clients: &mut [Option<Client>]) -> Option<usize> {
    let index = clients.iter().enumerate()
        .filter_map(|(i, slot)| slot.as_ref().map(|client| (i, client)))
        .filter(|(_, client)| !client.known.load(Relaxed) && client.since.elapsed() >= STRANGER_TIME)
        .min_by_key(|(_, client)| client.since)?.0;
    let client = clients[index].take()?;
    // This ends its read at once. A write ends within IO_TIMEOUT.
    let _ = client.socket.shutdown(std::net::Shutdown::Both);
    let _ = client.job.join();
    Some(index)
}

fn serve(listener: TcpListener, shared: &Arc<Shared>) -> io::Result<()> {
    let mut clients: [Option<Client>; MAX_CLIENTS] = std::array::from_fn(|_| None);
    let result = loop {
        if shared.stop.load(Relaxed) {
            break Ok(());
        }
        match listener.accept() {
            Ok((socket, _)) => {
                let mut occupied = 0;
                for (i, slot) in clients.iter_mut().enumerate() {
                    if slot.as_ref().is_some_and(|client| client.job.is_finished()) {
                        if let Some(client) = slot.take() { let _ = client.job.join(); }
                    }
                    if slot.is_some() { occupied |= 1 << i; }
                }
                let stopping = shared.stop.load(Relaxed);
                let mut index = overlay_http::halljoy_overlay_slot_v1(occupied, stopping.into()) as usize;
                if index >= MAX_CLIENTS && !stopping { index = evict(&mut clients).unwrap_or(index); }
                if accept::detach(&socket).is_err() { continue; }
                let Some(slot) = clients.get_mut(index) else {
                    // Never wait on a saturated client in the accept loop.
                    // Make one best-effort write, then close without reading.
                    if !shared.stop.load(Relaxed) && socket.set_nonblocking(true).is_ok() {
                        let _ = (&socket).write(
                            b"HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\nContent-Length: 0\r\nCache-Control: no-store\r\n\r\n"
                        );
                    }
                    continue;
                };
                let Ok(control) = socket.try_clone() else { continue };
                let state = Arc::clone(shared);
                let known = Arc::new(AtomicBool::new(false));
                let session = Arc::clone(&known);
                if let Ok(job) = thread::Builder::new()
                    .name("halljoy-overlay-client".into())
                    .spawn(move || {
                        let mut socket = socket;
                        let _ = serve_client(&mut socket, &state, &session);
                        let _ = socket.shutdown(std::net::Shutdown::Both);
                    })
                {
                    *slot = Some(Client { socket: control, job, known, since: Instant::now() });
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                // Drain bursts without sleeping between clients. When the
                // backlog is empty, wait for a connection or explicit stop.
                match shared.gate.wait(&listener) {
                    Ok(true) => {}
                    Ok(false) => break Ok(()),
                    Err(error) if transient_accept(&error) => {}
                    Err(error) => break Err(error),
                }
            }
            Err(error) if transient_accept(&error) => {}
            Err(error) => break Err(error),
        }
    };
    shared.stop.store(true, Relaxed);
    shared.updates.advance();
    drop(listener);
    for client in clients.iter().flatten() {
        client.job.thread().unpark();
        let _ = client.socket.shutdown(std::net::Shutdown::Both);
    }
    for client in clients.into_iter().flatten() {
        let _ = client.job.join();
    }
    result
}

fn serve_client(mut socket: &mut TcpStream, shared: &Shared, known: &AtomicBool) -> io::Result<()> {
    // Winsock can inherit FIONBIO from the listening socket. The dedicated
    // worker must sleep in read with a timeout, even on an idle keep-alive.
    socket.set_nonblocking(false)?;
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(IO_TIMEOUT))?;
    socket.set_write_timeout(Some(IO_TIMEOUT))?;
    let mut buffered = Vec::with_capacity(MAX_REQUEST);
    let mut incoming = [0u8; 2048];
    let mut json = Vec::new();
    let mut missed = Vec::new();
    let mut header = Vec::with_capacity(256);
    let mut last_input = Instant::now();

    while !shared.stop.load(Relaxed) {
        match overlay_http::parse(&buffered) {
            Ok(request) => {
                let used = request.frame_bytes;
                if has_session(shared, &request) { known.store(true, Relaxed); }
                if !respond(&mut socket, shared, &request, &mut header, &mut json, &mut missed)? {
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
                    .send(&mut socket, &mut header, None)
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
    version: Option<(u64, u64, bool)>,
}

impl<'a> Reply<'a> {
    fn new(mime: &'static str, body: &'a [u8], keep_alive: bool) -> Self {
        Self {
            status: "200 OK",
            mime,
            body,
            keep_alive,
            cookie: None,
            version: None,
        }
    }

    fn error(status: &'static str, body: &'static [u8]) -> Self {
        Self {
            status,
            ..Self::new("text/plain; charset=utf-8", body, false)
        }
    }

    fn send(self, socket: &mut TcpStream, header: &mut Vec<u8>, origin: Option<u16>) -> io::Result<bool> {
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
                "X-Content-Type-Options: nosniff\r\n",
                "Referrer-Policy: no-referrer\r\n",
                "Cross-Origin-Resource-Policy: same-origin\r\n",
                "Connection: {}\r\n",
            ),
            self.status,
            self.mime,
            self.body.len(),
            connection,
        )?;
        if let Some((revision, scene, active)) = self.version {
            write!(header, "X-HallJoy-Stream: 1\r\nX-HallJoy-Delta: 1\r\nX-HallJoy-Taps: 1\r\nX-HallJoy-Active: {}\r\n", active as u8)?;
            write!(header, "X-HallJoy-Revision: {revision}\r\nX-HallJoy-Scene: {scene}\r\n")?;
        }
        if let Some(port) = origin {
            // The request passed origin_allowed. Generate the single accepted
            // origin from our bound port, never from untrusted header bytes.
            write!(header,"Access-Control-Allow-Origin: http://127.0.0.1:{port}\r\nVary: Origin\r\n")?;
        }
        if let Some(token) = self.cookie {
            write!(
                header,
                "Set-Cookie: HallJoySession={token}; Path=/; HttpOnly; SameSite=Strict\r\n\
                Content-Security-Policy: {PAGE_POLICY}\r\n"
            )?;
        }
        header.extend_from_slice(b"\r\n");
        socket.write_all(header)?;
        socket.write_all(self.body)?;
        Ok(self.keep_alive)
    }
}

fn cursor(query: &[u8]) -> Option<(u64, u64)> {
    let (revision, scene) = std::str::from_utf8(query).ok()?.strip_prefix("after=")?.split_once("&scene=")?;
    let number = |s: &str| {
        if s.len() > 20 || !s.bytes().all(|b| b.is_ascii_digit()) { return None; }
        s.parse::<u64>().ok()
    };
    Some((number(revision)?, number(scene)?))
}

fn has_session(shared: &Shared, request: &Request<'_>) -> bool {
    request.cookie.is_some_and(|cookie| overlay_http::session_cookie(cookie, shared.token.as_bytes()))
}

fn current_scene(shared: &Shared) -> io::Result<(u64, Arc<Scene>)> {
    Ok(shared.scene.lock().map_err(|_| io::Error::other("Overlay scene unavailable."))?.clone())
}

fn respond(
    socket: &mut TcpStream,
    shared: &Shared,
    request: &Request<'_>,
    header: &mut Vec<u8>,
    json: &mut Vec<u8>,
    missed: &mut Vec<Depths>,
) -> io::Result<bool> {
    if !overlay_http::origin_allowed(request.host, request.origin, shared.port) {
        return Reply::error("403 Forbidden", b"loopback origin required").send(socket, header, None);
    }
    let origin = request.origin.map(|_| shared.port);
    let cut = request
        .target
        .iter()
        .position(|&byte| byte == b'?')
        .unwrap_or(request.target.len());
    let path = &request.target[..cut];
    let data = path == b"/data" || path == b"/data/state" || path == b"/data/scene";
    let data_off = || Reply::error("404 Not Found", b"Key data is off. Turn it on in HallJoy under Input overlay.");
    if data && current_scene(shared)?.1.data_page.is_none() {
        return data_off().send(socket, header, origin);
    }
    if path == b"/" || path == b"/index.html" || path == b"/data" {
        let page = if data { DATA_HTML } else { HTML };
        return Reply {
            cookie: Some(&shared.token),
            ..Reply::new("text/html; charset=utf-8", page, request.keep_alive)
        }
        .send(socket, header, origin);
    }
    if !data && path != b"/state" && path != b"/live" && path != b"/stream" && path != b"/client_perf" {
        return Reply::error("404 Not Found", b"not found").send(socket, header, origin);
    }
    if !has_session(shared, request) {
        return Reply::error("401 Unauthorized", b"session required").send(socket, header, origin);
    }
    if path == b"/stream" {
        let query = request.target.get(cut + 1..).unwrap_or_default();
        let delta = query.strip_suffix(b"&delta=1");
        let Some(position) = cursor(delta.unwrap_or(query)) else {
            return Reply::error("400 Bad Request", b"invalid cursor").send(socket, header, origin);
        };
        return stream::run(socket, shared, origin, position, delta.is_some(), json, missed);
    }
    if path == b"/client_perf" {
        let query = request.target.get(cut + 1..).unwrap_or_default();
        let reply = if let Some(values) = overlay_http::client_metrics(query) {
            perf::client(values);
            Reply::error("204 No Content", b"")
        } else {
            Reply::error("400 Bad Request", b"invalid telemetry")
        };
        return reply.send(socket, header, origin);
    }
    if path == b"/data/scene" {
        let (_, scene) = current_scene(shared)?;
        let Some(page) = &scene.data_page else { return data_off().send(socket, header, origin) };
        json.clear();
        scene.data_scene(json, page)?;
        return Reply::new("application/json; charset=utf-8", json, request.keep_alive).send(socket, header, origin);
    }
    if data {
        // Without a position this answers at once, later calls wait for a change.
        let query = request.target.get(cut + 1..).unwrap_or_default();
        let position = cursor(query);
        if !query.is_empty() && position.is_none() {
            return Reply::error("400 Bad Request", b"invalid cursor").send(socket, header, origin);
        }
        if missed.capacity() == 0 { missed.reserve_exact(OVERLAY_WINDOW); }
        let (revision, depths, _) = shared.updates.receive(position.map(|(after, _)| after), &shared.stop, Some(&mut *missed));
        if shared.stop.load(Relaxed) { return Ok(false); }
        let (generation, scene) = current_scene(shared)?;
        // It may have been turned off while this request waited.
        if scene.data_page.is_none() { return data_off().send(socket, header, origin); }
        json.clear();
        scene.data(json, depths.as_ref(), missed)?;
        let mut reply = Reply::new("application/json; charset=utf-8", json, request.keep_alive);
        reply.version = Some((revision, generation, depths.is_some()));
        return reply.send(socket, header, origin);
    }
    let mut previous = None;
    let mut taps = false;
    let after = if path == b"/live" {
        let query = request.target.get(cut + 1..).unwrap_or_default();
        let cursor_query = if let Some(base) = query.strip_suffix(b"&taps=1") {
            taps = true;
            if missed.capacity() == 0 { missed.reserve_exact(OVERLAY_WINDOW); }
            base
        } else { query };
        let Some((after, scene)) = cursor(cursor_query) else {
            return Reply::error("400 Bad Request", b"invalid cursor").send(socket, header, origin);
        };
        previous = Some(scene);
        Some(after)
    } else { None };
    let (revision, depths, sampled) = shared.updates.receive(after, &shared.stop, taps.then_some(&mut *missed));
    let build = Instant::now();
    if shared.stop.load(Relaxed) { return Ok(false); }
    let (generation, scene) = current_scene(shared)?;
    json.clear();
    let mime = if previous == Some(generation) {
        scene.compact(json, depths.as_ref());
        if taps && let Some(now) = &depths && missed.len() >= 2 {
            scene.append_taps(json, now, missed);
        }
        "application/octet-stream"
    } else {
        scene.json(json, shared.origin.elapsed().as_millis() as u64, depths.as_ref())?;
        "application/json; charset=utf-8"
    };
    let mut reply = Reply::new(mime, json, request.keep_alive);
    reply.version = Some((revision, generation, depths.is_some()));
    let sent = Instant::now();
    let result = reply.send(socket, header, origin);
    perf::server(sampled, build, sent, result.is_ok(), json.len());
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
    };

    fn request(
        stream: &mut BufReader<TcpStream>,
        port: u16,
        path: &str,
        cookie: Option<&str>,
    ) -> (String, Vec<u8>) {
        // Send a complete header in one write. Splitting it across TCP writes
        // can cost a delayed ACK and age a fresh tap past the 40 ms window.
        let cookie = cookie.map(|c| format!("Cookie: {c}\r\n")).unwrap_or_default();
        let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{cookie}\r\n");
        stream.get_mut().write_all(request.as_bytes()).unwrap();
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
    fn listener_tolerates_peer_loss_and_wakes_for_connections_and_shutdown() {
        for kind in [io::ErrorKind::ConnectionAborted, io::ErrorKind::ConnectionReset,
            io::ErrorKind::Interrupted] {
            assert!(transient_accept(&kind.into()));
        }
        assert!(!transient_accept(&io::ErrorKind::PermissionDenied.into()));

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let gate = Arc::new(accept::Gate::new(&listener).unwrap());
        let address = listener.local_addr().unwrap();
        let waiter = gate.clone();
        let (ready, done) = std::sync::mpsc::channel();
        let worker = thread::spawn(move || {
            for _ in 0..3 {
                while waiter.wait(&listener).unwrap() {
                    let stream = match listener.accept() {
                        Ok((stream, _)) => stream,
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                        Err(e) => panic!("accept failed: {e}"),
                    };
                    accept::detach(&stream).unwrap();
                    stream.set_nonblocking(false).unwrap();
                    ready.send(true).unwrap();
                    break;
                }
            }
            // FD_ACCEPT can be signaled after a burst was already drained.
            // Stop must still take precedence over a stale notification.
            while waiter.wait(&listener).unwrap() {
                assert_eq!(listener.accept().unwrap_err().kind(), io::ErrorKind::WouldBlock);
            }
            ready.send(false).unwrap();
        });
        for _ in 0..3 {
            let _peer = TcpStream::connect_timeout(&address, Duration::from_secs(2)).unwrap();
            assert!(done.recv_timeout(Duration::from_secs(2)).unwrap());
        }
        gate.interrupt().unwrap();
        assert!(!done.recv_timeout(Duration::from_secs(2)).unwrap());
        worker.join().unwrap();

        // Stop may also arrive before the first wait.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let gate = accept::Gate::new(&listener).unwrap();
        gate.interrupt().unwrap();
        assert!(!gate.wait(&listener).unwrap());
    }

    #[test]
    fn overlay_serves_shared_canvas_and_updates_held_depths_over_keep_alive() {
        let mut profile = ProfileDocument::default();
        profile.set("Input", "OutputCap", 500);
        let config = Config::from_document(&profile);
        let mut layout = Layout {
            disk: None,
            options: Default::default(),
            name: "Fixture".into(),
            label: "Fixture".into(),
            brand: String::new(),
            keys: vec![crate::layouts::Key {
                row: 1,
                packed_x: None,
                label: "A\"演奏".into(),
                hid: 4,
                rect: [14, 51, 60, 82],
                notch: [15, 41],
            }],
        };
        let scene = Scene::new(config.visual, &layout, &profile).unwrap();
        let changes = Arc::new(OverlayUpdates::default());
        let mut held = [0.; halljoy_mapping::KEY_COUNT];
        held[4] = 1.;
        let idle = [0.; halljoy_mapping::KEY_COUNT];
        changes.attach(Some(held));
        let server = Server::start(0, scene, Arc::clone(&changes)).unwrap();
        let port = server.shared.port;
        let connect = || {
            let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            stream.set_nodelay(true).unwrap();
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

        let live_path = |header: &str| {
            let field = |name| header.lines().find_map(|s| s.strip_prefix(name)).unwrap();
            format!("/live?after={}&scene={}", field("X-HallJoy-Revision: "), field("X-HallJoy-Scene: "))
        };
        let path = live_path(&headers);
        let (denied, _) = request(&mut connect(), port, &path, None);
        assert!(denied.starts_with("HTTP/1.1 401"));
        assert!(headers.contains("X-HallJoy-Stream: 1"));
        assert!(headers.contains("X-HallJoy-Delta: 1"));
        let stream_path = path.replace("/live?", "/stream?");
        let delta = format!("{stream_path}&delta=1");
        let (denied, _) = request(&mut connect(), port, &delta, None);
        assert!(denied.starts_with("HTTP/1.1 401"));
        for suffix in ["&delta=2", "&delta=1&delta=1", "&delta=1&extra"] {
            let (bad, _) = request(&mut connect(), port, &format!("{stream_path}{suffix}"), Some(cookie));
            assert!(bad.starts_with("HTTP/1.1 400"));
        }
        let (denied, _) = request(&mut connect(), port, &stream_path, None);
        assert!(denied.starts_with("HTTP/1.1 401"));
        let (bad, _) = request(&mut connect(), port, "/stream?after=-1&scene=0", Some(cookie));
        assert!(bad.starts_with("HTTP/1.1 400"));
        let (bad, _) = request(&mut connect(), port, "/live?after=0&scene=-1", Some(cookie));
        assert!(bad.starts_with("HTTP/1.1 400"));

        // An already outstanding request returns immediately on release.
        let (released, bytes) = thread::scope(|scope| {
            let waiting = scope.spawn(|| request(&mut client, port, &path, Some(cookie)));
            thread::sleep(Duration::from_millis(25));
            assert!(!waiting.is_finished());
            let start = Instant::now();
            changes.publish(Some(idle));
            let reply = waiting.join().unwrap();
            assert!(start.elapsed() < Duration::from_millis(500));
            reply
        });
        assert!(released.contains("Content-Type: application/octet-stream"));
        assert_eq!(bytes, [0; 4]);

        // Several events during one round trip collapse to the current
        // raw/output pair, never a delayed replay of intermediate states.
        for value in [true, false, true] {
            changes.publish(Some(if value { held } else { idle }));
        }
        let (pressed, bytes) = request(&mut client, port, &live_path(&released), Some(cookie));
        assert_eq!(bytes, [0xe8, 3, 0xf4, 1]); // 1000 raw, 500 after curve
        assert!(pressed.contains("X-HallJoy-Revision: 4"));
        changes.publish(Some(idle));
        let (neutral, bytes) = request(&mut client, port, &live_path(&pressed), Some(cookie));
        assert_eq!(bytes, [0; 4]);
        let mut tap = idle;
        tap[4] = 0.6;
        changes.publish(Some(tap));
        changes.publish(Some(idle));
        let (header, bytes) = request(&mut client, port, &format!("{}&taps=1", live_path(&neutral)), Some(cookie));
        assert!(header.contains("X-HallJoy-Taps: 1"));
        // OutputCap is an endpoint, not a multiplier. Use the same
        // four-point curve as a normal held sample (including dead zones).
        let mut expected = vec![0; 6];
        Scene::new(config.visual, &layout, &profile).unwrap().compact(&mut expected, Some(&tap));
        assert_eq!(&expected[6..8], &600_u16.to_le_bytes());
        assert_eq!(bytes, expected);
        let (_, legacy) = request(&mut client, port, &live_path(&neutral), Some(cookie));
        assert_eq!(legacy, [0;4]);
        let mut feed = connect();
        let url = live_path(&header).replace("/live?", "/stream?");
        write!(feed.get_mut(), "GET {url} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nCookie: {cookie}\r\n\r\n").unwrap();
        let mut response = String::new();
        while !response.ends_with("\r\n\r\n") { assert_ne!(feed.read_line(&mut response).unwrap(), 0); }
        assert!(response.starts_with("HTTP/1.1 200"));
        assert!(response.contains("X-Content-Type-Options: nosniff"));
        assert!(response.contains("Connection: close"));
        let mut expect_packet = |expected: &[u8]| {
            let mut size = [0; 4];
            feed.read_exact(&mut size).unwrap();
            assert_eq!(u32::from_le_bytes(size) as usize, expected.len());
            let mut body = vec![0; expected.len()];
            feed.read_exact(&mut body).unwrap();
            assert_eq!(body, expected);
        };
        expect_packet(&[3]);
        changes.publish(Some(held));
        expect_packet(&[1, 0xe8, 3, 0xf4, 1]);
        changes.publish(Some(idle));
        expect_packet(&[1, 0, 0, 0, 0]);
        changes.publish(None);
        expect_packet(&[0, 0, 0, 0, 0]);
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
        expect_packet(&[2]);
        assert_eq!(feed.read(&mut [0]).unwrap(), 0);
        let (changed, json) = request(&mut client, port, &live_path(&pressed), Some(cookie));
        assert!(changed.contains("Content-Type: application/json"));
        let json = String::from_utf8(json).unwrap();
        assert!(json.contains(r#""label":"Next""#));
        assert!(json.contains(r#""depthSource":"output""#));
        assert!(json.contains(r#""raw":0,"out":0"#));
        server.stop().unwrap();
        drop(slow);
        assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err());
    }

    fn two_keys() -> Layout {
        let key = |label: &str, hid, x| crate::layouts::Key {
            row: 1, packed_x: None, label: label.into(), hid, rect: [x, 46, 42, 40], notch: [0; 2],
        };
        Layout { disk: None, options: Default::default(), name: String::new(), label: String::new(),
            brand: String::new(), keys: vec![key("W\"", 26, 0), key("D", 7, 50)] }
    }

    fn open(port: u16) -> BufReader<TcpStream> {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        BufReader::new(stream)
    }

    fn session(port: u16) -> String {
        let (headers, _) = request(&mut open(port), port, "/", None);
        let cookie = headers.lines().find_map(|line| line.strip_prefix("Set-Cookie: ")).unwrap();
        cookie.split(';').next().unwrap().to_owned()
    }

    #[test]
    fn key_data_is_served_only_while_it_is_turned_on() {
        let mut profile = ProfileDocument::default();
        assert!(!Config::from_document(&profile).data_page);
        profile.set("InputOverlay", "DataPage", 1);
        let config = Config::from_document(&profile);
        assert!(config.data_page);
        config.write(&mut profile);
        assert_eq!(profile.get("InputOverlay", "DataPage"), Some("1"));

        let scene = |on: bool| Scene::new(config.visual, &two_keys(), &ProfileDocument::default()).unwrap().with_data_page(on.then(|| DataPage { title: "Test \"60\"".into(), ..Default::default() }));
        let idle = [0.; halljoy_mapping::KEY_COUNT];
        let changes = Arc::new(OverlayUpdates::default());
        changes.attach(Some(idle));
        let server = Server::start(0, scene(false), Arc::clone(&changes)).unwrap();
        let port = server.shared.port;
        let cookie = session(port);
        let get = |path: &str, cookie: Option<&str>| {
            let (headers, body) = request(&mut open(port), port, path, cookie);
            (headers, String::from_utf8(body).unwrap())
        };
        for path in ["/data", "/data/state", "/data/scene"] {
            assert!(get(path, Some(&cookie)).0.starts_with("HTTP/1.1 404"), "{path}");
        }

        server.replace_scene(scene(true)).unwrap();
        let (headers, page) = get("/data", None);
        assert!(headers.starts_with("HTTP/1.1 200") && page.contains("/data/state"));
        assert!(headers.contains("Content-Security-Policy: script-src 'unsafe-inline'; connect-src 'self'"));
        assert!(headers.contains("frame-ancestors 'none'\r\n"));
        for path in ["/data/state", "/data/scene"] {
            assert!(get(path, None).0.starts_with("HTTP/1.1 401"), "{path}");
        }
        let (_, drawn) = get("/data/scene", Some(&cookie));
        assert!(drawn.starts_with(r#"{"title":"Test \"60\"","#), "{drawn}");
        assert!(drawn.contains(r#""depth":"raw","topDown":true,"accent":[0,255,114],"keys":[{"label":"W\"","hid":26,"x":0,"y":46,"#), "{drawn}");
        assert!(get("/data/state?after=x", Some(&cookie)).0.starts_with("HTTP/1.1 400"));
        let (headers, body) = get("/data/state", Some(&cookie));
        assert_eq!(body, r#"{"depth":"raw","keys":[],"taps":[]}"#);

        // Half pressed, noise on the other key, then a short tap between two answers.
        let field = |headers: &str, name| headers.lines().find_map(|s| s.strip_prefix(name)).unwrap().to_owned();
        let next = |headers: &str| format!("/data/state?after={}&scene=0", field(headers, "X-HallJoy-Revision: "));
        let mut held = idle;
        (held[26], held[7]) = (0.5, 0.004);
        changes.publish(Some(held));
        let (headers, body) = get(&next(&headers), Some(&cookie));
        assert!(body.starts_with(r#"{"depth":"raw","keys":[{"label":"W\"","hid":26,"raw":500,"out":"#), "{body}");
        assert!(body.ends_with(r#"}],"taps":[]}"#) && !body.contains(r#""D""#), "{body}");
        changes.publish(Some(idle));
        let (headers, _) = get(&next(&headers), Some(&cookie));
        let mut tap = idle;
        tap[7] = 0.8;
        changes.publish(Some(tap));
        changes.publish(Some(idle));
        let (headers, body) = get(&next(&headers), Some(&cookie));
        assert!(body.contains(r#""keys":[],"taps":[{"label":"D","hid":7,"raw":800,"#), "{body}");

        // Turning it off also ends a request that is already waiting.
        let path = next(&headers);
        thread::scope(|scope| {
            let waiting = scope.spawn(|| get(&path, Some(&cookie)).0);
            thread::sleep(Duration::from_millis(50));
            server.replace_scene(scene(false)).unwrap();
            assert!(waiting.join().unwrap().starts_with("HTTP/1.1 404"));
        });
        server.stop().unwrap();
    }

    #[test]
    fn strangers_make_room_and_known_clients_stay() {
        let scene = Scene::new(Config::from_document(&ProfileDocument::default()).visual, &two_keys(),
            &ProfileDocument::default()).unwrap();
        let changes = Arc::new(OverlayUpdates::default());
        changes.attach(Some([0.; halljoy_mapping::KEY_COUNT]));
        let server = Server::start(0, scene, changes).unwrap();
        let port = server.shared.port;
        let cookie = session(port);
        // One page of this server and enough silent connections to fill every slot.
        let mut page = open(port);
        assert!(request(&mut page, port, "/state", Some(&cookie)).0.starts_with("HTTP/1.1 200"));
        let start = Instant::now();
        let strangers: Vec<_> = (0..MAX_CLIENTS).map(|_| open(port)).collect();
        thread::sleep(STRANGER_TIME + Duration::from_millis(200));
        for _ in 0..3 {
            assert!(request(&mut open(port), port, "/state", Some(&cookie)).0.starts_with("HTTP/1.1 200"));
        }
        assert!(request(&mut page, port, "/state", Some(&cookie)).0.starts_with("HTTP/1.1 200"));
        assert!(start.elapsed() < IDLE_TIMEOUT, "the slots must not become free by themselves");
        drop(strangers);
        server.stop().unwrap();
    }

    #[test]
    fn hidden_keys_never_reach_json_depths_or_taps() {
        let key = |label: &str, hid, x, notch| crate::layouts::Key {
            row: 1, packed_x: None, label: label.into(), hid, rect: [x, 46, 42, 40], notch,
        };
        let layout = Layout {
            disk: None, options: Default::default(), name: String::new(), label: String::new(),
            brand: String::new(),
            keys: vec![key("Secret", 20, 0, [0; 2]), key("W", 26, 90, [5, 7]),
                key("Fn", 0, 136, [0; 2]), key("D", 7, 190, [0; 2])],
        };
        let mut profile = ProfileDocument::default();
        profile.set("InputOverlay", "ShownKeys", " 26, 7,x");
        let config = Config::from_document(&profile);
        config.write(&mut profile);
        assert_eq!(profile.get("InputOverlay", "ShownKeys"), Some("26,7"));
        let scene = |config: &Config| {
            Scene::new(config.visual, &config.visible(&layout), &ProfileDocument::default()).unwrap()
        };

        let idle = [0.; halljoy_mapping::KEY_COUNT];
        let mut tap = idle;
        tap[20] = 0.77;
        let json = |scene: &Scene| {
            let mut out = Vec::new();
            scene.json(&mut out, 1, Some(&tap)).unwrap();
            String::from_utf8(out).unwrap()
        };
        let shown = scene(&config);
        let text = json(&shown);
        assert!(!text.contains("Secret") && !text.contains("\"hid\":20") && !text.contains("770"));
        assert!(text.contains(r#""y":0,"x":0,"w":42,"h":40,"notchW":5,"notchY":7"#));
        assert!(text.contains(r#""x":100,"#), "the distance between W and D is preserved");
        let mut packet = Vec::new();
        shown.compact(&mut packet, Some(&tap));
        shown.append_taps(&mut packet, &idle, &[idle, tap]);
        assert_eq!(packet, [0; 8]);

        // A damaged list and a layout without these keys publish nothing.
        for list in ["x", "99"] {
            profile.set("InputOverlay", "ShownKeys", list);
            assert!(scene(&Config::from_document(&profile)).keys.is_empty());
        }
        profile.set("InputOverlay", "ShownKeys", "");
        let full = json(&scene(&Config::from_document(&profile)));
        assert!(full.contains("Secret") && full.contains("770"));
        assert_eq!(layout.keys.len(), 4);
    }
}
