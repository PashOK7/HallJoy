//! ALSA sequencer, opened on the MIDI output thread only. No link-time dependency.
//! The client and scratch buffers stay on this thread. Closed ports remove
//! their subscriptions in the kernel, even when a client number is later reused.
use super::{Destination, Endpoint, Status};
use std::ffi::{CStr, c_char, c_void};
use std::{ptr, thread};

pub(crate) const PREFERENCE: &str = "AlsaOutput";
pub(crate) const VIRTUAL: &str = "HallJoy (ALSA)";

#[repr(C)]
#[derive(Default)]
pub(super) struct Event {
    pub(super) kind: u8,
    flags: u8,
    tag: u8,
    pub(super) queue: u8,
    time: [u32; 2],
    pub(super) source: [u8; 2],
    pub(super) destination: [u8; 2],
    pub(super) data: [u8; 12],
}
const _: () = assert!(size_of::<Event>() == 28);
impl Event {
    pub(super) fn from_message(port: u8, word: u32) -> Self {
        let [status, key, value, _] = word.to_le_bytes();
        let mut ev = Self {
            kind: match status & 0xf0 {
                0x90 => 6,
                0x80 => 7,
                0xa0 => 8,
                0xb0 => 10,
                _ => unreachable!(),
            },
            queue: 253,
            source: [0, port],
            destination: [254, 0],
            ..Default::default()
        };
        ev.data[0] = status & 15;
        if ev.kind == 10 {
            ev.data[4..8].copy_from_slice(&u32::from(key).to_ne_bytes());
            ev.data[8..].copy_from_slice(&i32::from(value).to_ne_bytes());
        } else {
            ev.data[1] = key;
            ev.data[2] = value;
        }
        ev
    }
}

type Handle = *mut c_void;
type Setter = unsafe extern "C" fn(Handle, i32);
type Getter = unsafe extern "C" fn(Handle) -> i32;
type Name = unsafe extern "C" fn(Handle) -> *const c_char;
type Allocate = unsafe extern "C" fn(*mut Handle) -> i32;
type Free = unsafe extern "C" fn(Handle);
type Query = unsafe extern "C" fn(Handle, Handle) -> i32;
type Connect = unsafe extern "C" fn(Handle, i32, i32, i32) -> i32;

struct Library(Handle);
impl Drop for Library {
    fn drop(&mut self) {
        unsafe { libc::dlclose(self.0); }
    }
}

// Read the public opaque ALSA types using their accessors, so no client or
// port-info layout is baked into the executable.
macro_rules! api {
    ($($(#[$attr:meta])* $name:ident : $ty:ty),+ $(,)?) => {
        struct Api {
            $($(#[$attr])* $name: $ty,)+
            _library: Library,
        }

        impl Api {
            fn load() -> Option<Self> {
                // SAFETY: signatures are from seq.h and seqmid.h. The handle
                // outlives every symbol and is released on every error path.
                unsafe {
                    let raw = libc::dlopen(c"libasound.so.2".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
                    if raw.is_null() { return None; }
                    let lib = Library(raw);
                    Some(Self {
                        $($(#[$attr])* $name: {
                            let name = concat!("snd_seq_", stringify!($name), "\0");
                            let sym = libc::dlsym(lib.0, name.as_ptr().cast());
                            if sym.is_null() { return None; }
                            std::mem::transmute::<Handle, $ty>(sym)
                        },)+
                        _library: lib,
                    })
                }
            }
        }
    };
}

api! {
    open: unsafe extern "C" fn(*mut Handle, *const c_char, i32, i32) -> i32,
    close: Getter,
    set_client_name: unsafe extern "C" fn(Handle, *const c_char) -> i32,
    create_simple_port: unsafe extern "C" fn(Handle, *const c_char, u32, u32) -> i32,
    event_output_direct: unsafe extern "C" fn(Handle, *mut Event) -> i32,
    client_id: Getter,
    client_info_malloc: Allocate,
    client_info_free: Free,
    client_info_get_client: Getter,
    client_info_get_name: Name,
    client_info_set_client: Setter,
    query_next_client: Query,
    port_info_malloc: Allocate,
    port_info_free: Free,
    port_info_get_name: Name,
    port_info_get_port: Getter,
    port_info_get_capability: unsafe extern "C" fn(Handle) -> u32,
    port_info_get_read_use: Getter,
    port_info_set_client: Setter,
    port_info_set_port: Setter,
    query_next_port: Query,
    get_port_info: unsafe extern "C" fn(Handle, i32, Handle) -> i32,
    connect_to: Connect,
    #[cfg(test)]
    event_input: unsafe extern "C" fn(Handle, *mut *mut Event) -> i32,
    #[cfg(test)]
    connect_from: Connect,
}

pub(super) struct Port {
    api: Api,
    seq: Handle,
    client: Handle,
    info: Handle,
    source: u8,
}

impl Drop for Port {
    fn drop(&mut self) {
        // SAFETY: only non-null allocations returned by this ABI are freed.
        unsafe {
            if !self.info.is_null() { (self.api.port_info_free)(self.info); }
            if !self.client.is_null() { (self.api.client_info_free)(self.client); }
            (self.api.close)(self.seq);
        }
    }
}

fn endpoint(client: &[u8], port: &[u8]) -> Endpoint {
    use std::fmt::Write;
    // Neither non-UTF-8 names nor separators can collide in the INI key.
    let mut id = String::new();
    for byte in client.iter().chain([0].iter()).chain(port) {
        write!(id, "{byte:02x}").unwrap();
    }
    let display = |s: &[u8]| String::from_utf8_lossy(s)
        .chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>();
    let label = if client == port {
        display(port)
    } else {
        format!("{} · {}", display(client), display(port))
    };
    Endpoint { id, label, ambiguous: false }
}

fn writable(caps: u32) -> bool {
    const REQUIRED: u32 = 2 | 64; // WRITE | SUBS_WRITE
    caps & REQUIRED == REQUIRED && caps & (128 | 256) == 0 // NO_EXPORT, INACTIVE
}

impl Port {
    fn open_client(name: &CStr, streams: i32) -> Option<Self> {
        let api = Api::load()?;
        let mut seq = ptr::null_mut();
        // SAFETY: all pointers are valid until close. NONBLOCK prevents a
        // stalled recipient from ever blocking the input mixer or shutdown.
        unsafe {
            if (api.open)(&mut seq, c"default".as_ptr(), streams, 1) < 0 { return None; }
            let mut s = Self { api, seq, source: 0, client: ptr::null_mut(), info: ptr::null_mut() };
            if (s.api.set_client_name)(seq, name.as_ptr()) < 0
                || (s.api.client_info_malloc)(&mut s.client) < 0
                || (s.api.port_info_malloc)(&mut s.info) < 0
            {
                return None;
            }
            Some(s)
        }
    }

    pub(super) fn open(target: &Destination) -> Option<Self> {
        let mut s = Self::open_client(c"HallJoy", 1)?;
        if *target != Destination::Monitor {
            // Only the shared virtual source accepts external subscriptions.
            let caps = if *target == Destination::Virtual { 1 | 32 } else { 1 };
            s.source = u8::try_from(unsafe {
                (s.api.create_simple_port)(s.seq, c"HallJoy".as_ptr(), caps, 2 | (1 << 20))
            }).ok()?;
        }
        Some(s)
    }

    fn enumerate(&mut self) -> Option<Vec<(Endpoint, i32, i32)>> {
        let mut endpoints = Vec::new();
        let a = &self.api;
        // SAFETY: copy ALSA-owned names before advancing either iterator.
        // Discard incomplete enumeration rather than picking a false unique match.
        unsafe {
            let mine = (a.client_id)(self.seq);
            (a.client_info_set_client)(self.client, -1);
            loop {
                match (a.query_next_client)(self.seq, self.client) {
                    n if n == -libc::ENOENT => break,
                    n if n < 0 => return None,
                    _ => {}
                }
                let client = (a.client_info_get_client)(self.client);
                if client <= 0 || client == mine { continue; }
                let name = (a.client_info_get_name)(self.client);
                if name.is_null() { continue; }
                let name = CStr::from_ptr(name).to_bytes();
                if name.is_empty() { continue; }
                (a.port_info_set_client)(self.info, client);
                (a.port_info_set_port)(self.info, -1);
                loop {
                    match (a.query_next_port)(self.seq, self.info) {
                        n if n == -libc::ENOENT => break,
                        n if n < 0 => return None,
                        _ => {}
                    }
                    if !writable((a.port_info_get_capability)(self.info)) { continue; }
                    let port = (a.port_info_get_port)(self.info);
                    let label = (a.port_info_get_name)(self.info);
                    if label.is_null() || port < 0 { continue; }
                    let label = CStr::from_ptr(label).to_bytes();
                    if label.is_empty() { continue; }
                    if endpoints.len() >= 4096 { return None; }
                    endpoints.push((endpoint(name, label), client, port));
                }
            }
        }
        Some(endpoints)
    }

    fn subscribed(&mut self) -> Option<bool> {
        unsafe {
            if (self.api.get_port_info)(self.seq, i32::from(self.source), self.info) < 0 { return None; }
            Some((self.api.port_info_get_read_use)(self.info) > 0)
        }
    }

    pub(super) fn refresh(&mut self, target: &Destination) -> Option<Vec<Endpoint>> {
        let ports = self.enumerate()?;
        if let Destination::Named(id) = target && !self.subscribed()? {
            let mut matches = ports.iter().filter(|(ep, _, _)| ep.id == *id);
            if let Some((_, client, port)) = matches.next() && matches.next().is_none() {
                // Use a kernel subscription. Sending to a bare numeric address
                // would redirect future notes to a different device after unplug.
                unsafe { (self.api.connect_to)(self.seq, self.source.into(), *client, *port); }
            }
        }
        Some(ports.into_iter().map(|p| p.0).collect())
    }

    pub(super) fn status(&mut self, target: &Destination) -> Status {
        if *target == Destination::Monitor { return Status::Monitor; }
        match self.subscribed() {
            Some(true) => Status::Connected,
            Some(false) if *target == Destination::Virtual => Status::Listening,
            Some(false) => Status::Missing,
            None => Status::Unavailable,
        }
    }

    pub(super) fn send(&mut self, msg: u32) -> bool {
        let mut ev = Event::from_message(self.source, msg);
        for _ in 0..4 {
            let rc = unsafe { (self.api.event_output_direct)(self.seq, &mut ev) };
            if rc >= 0 { return true; }
            if rc != -libc::EAGAIN && rc != -libc::EINTR { return false; }
            thread::sleep(std::time::Duration::from_millis(1));
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{Session, choices};
    use halljoy_mapping::{KEY_COUNT, gamepad_profile::ProfileDocument, midi_desktop::Settings};
    use std::time::{Duration, Instant};

    #[test]
    fn output_is_selected_by_exact_names_and_keeps_windows_preferences() {
        let a = endpoint(b"client", b"port");
        let b = endpoint(b"clientp", b"ort");
        assert_ne!(a.id, b.id);
        assert_ne!(endpoint(&[0x80], b"p").id, endpoint(&[0x81], b"p").id);
        assert!(writable(2 | 64));
        for caps in [2, 1 | 32, 2 | 64 | 128, 2 | 64 | 256] { assert!(!writable(caps)); }
        let ports = choices(vec![b.clone(), a.clone(), a.clone()]);
        assert_eq!(ports.len(), 2);
        assert!(ports.iter().find(|p| p.id == a.id).unwrap().ambiguous);
        assert!(!ports.iter().find(|p| p.id == b.id).unwrap().ambiguous);

        let mut doc = ProfileDocument::default();
        doc.set("Midi", "PortUtf16", "00410042");
        assert_eq!(Destination::load(&doc), Destination::Virtual);
        for dst in [Destination::Named(a.id), Destination::Monitor, Destination::Virtual] {
            dst.save(&mut doc);
            assert_eq!(Destination::load(&doc), dst);
            assert_eq!(doc.get("Midi", "PortUtf16"), Some("00410042"));
        }
        doc.set("Midi", PREFERENCE, "untrusted:0");
        assert_eq!(Destination::load(&doc), Destination::Monitor);
    }

    fn receiver() -> Port {
        let mut r = Port::open_client(c"HallJoy test receiver", 3).unwrap();
        r.source = u8::try_from(unsafe {
            (r.api.create_simple_port)(r.seq, c"Synth".as_ptr(), 2 | 64, 2 | (1 << 20))
        }).unwrap();
        r
    }

    fn wait_for(mut condition: impl FnMut() -> bool) {
        let limit = Instant::now() + Duration::from_secs(5);
        while !condition() {
            assert!(Instant::now() < limit, "ALSA test timed out");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn read(receiver: &mut Port) -> Option<u32> {
        loop {
            let mut raw = ptr::null_mut();
            // The input buffer is owned by ALSA until the next input call.
            unsafe {
                let rc = (receiver.api.event_input)(receiver.seq, &mut raw);
                if rc == -libc::EAGAIN { return None; }
                assert!(rc >= 0 && !raw.is_null(), "ALSA input failed {rc}");
                let e = &*raw;
                let channel = e.data[0];
                match e.kind {
                    6..=8 => return Some(u32::from_le_bytes([
                        [0x90, 0x80, 0xa0][usize::from(e.kind - 6)] | channel, e.data[1], e.data[2], 0,
                    ])),
                    10 => return Some(u32::from_le_bytes([
                        0xb0 | channel, e.data[4], e.data[8], 0,
                    ])),
                    _ => {}
                }
            }
        }
    }

    fn expect(receiver: &mut Port, wanted: u32) {
        wait_for(|| match read(receiver) {
            Some(m) => { assert_eq!(m, wanted, "MIDI {m:06x}, expected {wanted:06x}"); true }
            None => false,
        });
    }

    #[test]
    #[ignore = "isolated Linux guest with snd-seq and libasound"]
    fn alsa_fixture_two_clients_reconnect_and_release() {
        assert_eq!(std::env::var("HALLJOY_VIRTUAL_ALSA_TEST").as_deref(), Ok("1"));
        let mut r = receiver();
        let mut source = Port::open(&Destination::Virtual).unwrap();
        assert_eq!(source.status(&Destination::Virtual), Status::Listening);
        let id = unsafe { (source.api.client_id)(source.seq) };
        let rc = unsafe { (r.api.connect_from)(r.seq, r.source.into(), id, source.source.into()) };
        assert_eq!(rc, 0);
        assert_eq!(source.status(&Destination::Virtual), Status::Connected);
        for msg in [0x643c94, 0x403ca4, 0x7f40b4, 0x3c84, 0x40b4] {
            assert!(source.send(msg));
            expect(&mut r, msg);
        }
        source.refresh(&Destination::Virtual).unwrap();
        assert_eq!(source.status(&Destination::Virtual), Status::Connected);
        drop(source);
        let endpoint = endpoint(b"HallJoy test receiver", b"Synth");
        let target = Destination::Named(endpoint.id.clone());
        let duplicate = receiver();
        let mut doc = ProfileDocument::default();
        for (k,v) in [("Enabled", 1), ("K4", 61), ("DepthPressure", 0),
                      ("ControlBindings", 1), ("ControlK44", 2051)] {
            doc.set("Midi", k, v);
        }
        use crate::platform::diagnostics::{Evidence, Log};
        let root = std::env::temp_dir().join(format!("halljoy-midi-alsa-{}",std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let recorder = std::sync::Arc::new(Evidence::default());
        let log = Log::new(&root, false, recorder.clone()).unwrap();
        let mut runner = super::super::Runner::default();
        let wake = crate::platform::input_wake::Workers::new().unwrap();
        let mut s = Session::open(
            Settings::from_profile(&doc).unwrap(), target.clone(), &recorder, &mut runner, wake,
        ).unwrap();
        wait_for(|| s.snapshot().1 == Status::Missing as u8);
        let ports = |session: &Session| {
            let (mut meter, readout) = session.readout();
            readout.finish(&mut meter).1
        };
        assert!(ports(&s).iter().any(|e| e.id == endpoint.id && e.ambiguous));
        drop(duplicate);
        s.refresh();
        wait_for(|| s.connected());
        assert!(ports(&s).contains(&endpoint));
        let mut keys = [0.; KEY_COUNT];
        s.sample(Some(&keys));
        keys[44] = 1.;
        keys[4] = 1.;
        s.sample(Some(&keys));
        expect(&mut r, 0x7f40b0);
        expect(&mut r, 0x7f3c90);
        s.refresh();
        doc.set("Midi", "VelocityY4", 850);
        assert!(s.retain(&mut Settings::from_profile(&doc).unwrap()));
        s.sample(Some(&keys));
        thread::sleep(Duration::from_millis(80));
        assert_eq!(read(&mut r), None);
        assert_eq!(s.snapshot().0.output.active, 1);
        assert!(s.reusable(&target));
        s.sample(None);
        expect(&mut r, 0x3c80);
        expect(&mut r, 0x40b0);
        drop(r);
        wait_for(|| !s.connected());
        let mut r = receiver();
        s.refresh();
        wait_for(|| s.connected());
        keys.fill(0.);
        s.sample(Some(&keys));
        keys[4] = 1.;
        s.sample(Some(&keys));
        expect(&mut r, 0x6c3c90);
        drop(s);
        runner.join();
        expect(&mut r, 0x3c80);
        expect(&mut r, 0x40b0);
        drop(log);
        let path = root.join("HallJoy.log");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("midi_velocity_trace=1"));
        assert!(text.contains("evidence.midi.attack ") && text.contains("hid=4 note=60 channel=1"));
        assert!(text.contains("stage=driver note=60 channel=1"));
        assert!(!text.contains("HallJoy test receiver") && !text.contains("Synth"));
        assert!(!text.contains("hid=44 ") && !text.contains("status=176 "));
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
        println!("\nALSA_LOG_CHECK=PASS");
    }
}
