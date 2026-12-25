//! Shared read-only Vanguard admission, live snapshots and cleanup.
//! A session only owns a token after the exact echo has been validated.
use crate::corsair;
use std::io;
pub const USB: (u16, u16) = (0x1b1c, 0x2b0e);
pub const PAYLOAD: usize = 1024;
const FIRMWARE: u32 = 0x00ab_0802;
const BRAGI: u16 = 0x0501;

struct Layout {
    id: u8,
    count: usize,
    keys: [u16; 100],
    sensors: [u8; 139],
    factory: [u8; 100],
    overrides: [[u8; 135]; 6],
}

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/vanguard_catalog.rs"));

pub(crate) fn sensor_depth(rest: u16, raw: u16, scale: u16, curve: u8) -> f32 {
    corsair::halljoy_corsair_depth(rest.saturating_sub(raw), scale, 10, &CURVES[usize::from(curve)])
}

pub(crate) type Packet = [u8; PAYLOAD];
type Samples = [u16; 100];

fn word(bytes: &[u8]) -> u16 {
    u16::from_le_bytes(bytes[..2].try_into().unwrap())
}

fn dword(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[..4].try_into().unwrap())
}

// Values match the public diagnostic enums in corsair_vanguard_protocol.h.
#[derive(Clone, Copy)]
#[repr(u32)]
enum Stage {
    Session = 2,
    Identity,
    Firmware,
    Layout,
    Directory,
    Calibration,
    SwitchSettings,
    Sampling,
    Cleanup,
}
#[derive(Clone, Copy)]
#[repr(u32)]
enum Reject {
    Transport = 1,
    SessionEcho = 3,
    Vendor,
    Product,
    Firmware,
    Bragi,
    Layout,
    FileSize,
    DirectoryFormat,
    DirectoryChanged,
    CalibrationTail,
    CalibrationRange,
    CalibrationChanged,
    CalibrationEndpoints,
    CalibrationSpan,
    Curve,
    SwitchFormat,
    SwitchRecord,
    SnapshotTail,
    SnapshotZero,
    SnapshotSentinel,
}

fn invalid(reason: Reject, message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, Failure(reason, message))
}
struct Failure(Reject, &'static str);
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}
impl std::fmt::Debug for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}
impl std::error::Error for Failure {}
#[repr(C)]
#[derive(Default, Copy, Clone)]
pub(crate) struct Evidence {
    stage: u32,
    reject: u32,
    vid: u32,
    pid: u32,
    firmware: u32,
    bragi: u32,
    layout: u32,
    file: u32,
    bytes: u32,
    saved: u32,
    switches: u32,
    mapped: u32,
}
pub(crate) trait Wire {
    fn exchange(&mut self, packet: Packet, calibration: bool, cleanup: bool) -> io::Result<Packet>;
    fn observe(&mut self, _stage: u32) {}
}
pub(crate) struct Session<T> {
    pub(crate) io: T,
    id: u8,
    token: u32,
    info: Evidence,
}
impl<T: Wire> Session<T> {
    pub(crate) fn new(io: T) -> Self {
        Self {
            io,
            id: 0,
            token: 0,
            info: Evidence::default(),
        }
    }
    fn stage(&mut self, stage: Stage) {
        self.info.stage = stage as u32;
        self.io.observe(self.info.stage);
    }
    fn request(&self, opcode: u8) -> Packet {
        let mut packet = [0; PAYLOAD];
        packet[1..4].copy_from_slice(&[1, self.id, opcode]);
        packet
    }

    fn open(&mut self, token: u32) -> io::Result<()> {
        self.stage(Stage::Session);
        let mut packet = self.request(27);
        packet[4] = 1;
        packet[5..9].copy_from_slice(&token.to_le_bytes());
        let reply = self.io.exchange(packet, false, false)?;
        if dword(&reply[5..]) != token || !matches!(reply[9], 1..=254) {
            return Err(invalid(
                Reject::SessionEcho,
                "Vanguard open did not echo the session token",
            ));
        }
        self.id = reply[9];
        self.token = token;
        Ok(())
    }

    pub(crate) fn close(&mut self) -> io::Result<()> {
        if self.id == 0 {
            return Ok(());
        }
        self.stage(Stage::Cleanup);
        let mut packet = self.request(27);
        packet[4] = 2;
        packet[5..9].copy_from_slice(&self.token.to_le_bytes());
        let id = std::mem::take(&mut self.id);
        packet[9] = id;
        let reply = self.io.exchange(packet, false, true)?;
        if dword(&reply[5..]) != self.token || reply[9] != id {
            return Err(invalid(
                Reject::SessionEcho,
                "Vanguard close did not echo the session token",
            ));
        }
        Ok(())
    }

    fn property(&mut self, property: u16, sub: Option<u8>) -> io::Result<Packet> {
        let mut packet = self.request(2);
        packet[4..6].copy_from_slice(&property.to_le_bytes());
        if let Some(sub) = sub {
            packet[6] = sub;
        }
        self.io.exchange(packet, sub.is_some(), false)
    }

    fn file(&mut self, file: File) -> io::Result<Vec<u8>> {
        let (id, handle, maximum) = match file {
            File::Directory => (0x11u16, 0, 8004),
            File::Switches => (0x4bu16, 1, 3 + 139 * 4),
        };
        self.info.file = id.into();
        self.info.bytes = 0;
        let mut packet = self.request(13);
        packet[4] = handle;
        packet[5..7].copy_from_slice(&id.to_le_bytes());
        self.io.exchange(packet, false, false)?;
        let mut packet = self.request(9);
        packet[4] = handle;
        let size = dword(&self.io.exchange(packet, false, false)?[7..]) as usize;
        self.info.bytes = size as u32;
        if !(1..=maximum).contains(&size) {
            return Err(invalid(
                Reject::FileSize,
                "Vanguard file size out of bounds",
            ));
        }
        let mut bytes = Vec::with_capacity(size);
        while bytes.len() < size {
            let mut packet = self.request(8);
            packet[4] = handle;
            let response = self.io.exchange(packet, false, false)?;
            let count = (size - bytes.len()).min(PAYLOAD - 5);
            bytes.extend_from_slice(&response[5..5 + count]);
        }
        // Opcode 5 on 004B reloads keyboard settings. The session close is
        // the only reviewed way to release that open file.
        if file == File::Directory {
            let mut packet = self.request(5);
            packet[4..6].copy_from_slice(&[1, handle]);
            self.io.exchange(packet, false, false)?;
        }
        Ok(bytes)
    }

    fn calibration(&mut self, layout: &Layout, sub: u8) -> io::Result<Samples> {
        let answer = self.property(0xc6, Some(sub))?;
        let end = 3 + layout.count * 2;
        if answer[end..].iter().any(|&b| b != 0) {
            return Err(invalid(
                Reject::CalibrationTail,
                "Vanguard calibration report has nonzero tail",
            ));
        }
        let mut samples = [0; 100];
        for (bytes, sample) in answer[3..end].chunks_exact(2).zip(&mut samples) {
            *sample = word(bytes);
            if *sample > 0x3fff {
                return Err(invalid(
                    Reject::CalibrationRange,
                    "Vanguard calibration ADC out of range",
                ));
            }
        }
        Ok(samples)
    }

    pub(crate) fn prepare(&mut self, first: u32) -> io::Result<Profile> {
        self.open(first)?;
        self.stage(Stage::Identity);
        self.info.vid = word(&self.property(0x11, None)?[5..]).into();
        if self.info.vid != u32::from(USB.0) {
            return Err(invalid(Reject::Vendor, "unexpected Vanguard vendor"));
        }
        self.info.pid = word(&self.property(0x12, None)?[5..]).into();
        if self.info.pid != u32::from(USB.1) {
            return Err(invalid(Reject::Product, "unexpected Vanguard product"));
        }
        self.stage(Stage::Firmware);
        self.info.firmware = dword(&self.property(0x13, None)?[5..]);
        if self.info.firmware != FIRMWARE {
            return Err(invalid(Reject::Firmware, "unreviewed Vanguard firmware"));
        }
        self.info.bragi = word(&self.property(0x105, None)?[5..]).into();
        if self.info.bragi != u32::from(BRAGI) {
            return Err(invalid(Reject::Bragi, "unreviewed Bragi version"));
        }
        self.stage(Stage::Layout);
        let id = self.property(0x41, None)?[5];
        self.info.layout = id.into();
        let layout = LAYOUTS
            .iter()
            .find(|layout| layout.id == id)
            .ok_or_else(|| invalid(Reject::Layout, "unreviewed Vanguard keyboard layout"))?;
        self.stage(Stage::Directory);
        let directory = self.file(File::Directory)?;
        let (saved, switches) = parse_directory(&directory)?;
        self.info.saved = saved.into();
        self.info.switches = switches.into();
        self.info.file = 0;
        self.stage(Stage::Calibration);
        let (rest_sub, bottom_sub) = if saved { (6, 5) } else { (3, 2) };
        let rest = self.calibration(layout, rest_sub)?;
        let bottom = self.calibration(layout, bottom_sub)?;
        if self.calibration(layout, rest_sub)? != rest {
            return Err(invalid(
                Reject::CalibrationChanged,
                "Vanguard calibration changed during admission",
            ));
        }
        let mut profile = Profile::new(layout, saved, rest, bottom)?;
        self.stage(Stage::SwitchSettings);
        if switches {
            profile.switches(&self.file(File::Switches)?)?;
        }
        if profile
            .curves
            .iter()
            .zip(&layout.keys)
            .any(|(&curve, &hid)| hid != 0 && usize::from(curve) >= CURVES.len())
        {
            return Err(invalid(Reject::Curve, "invalid Vanguard transfer curve"));
        }
        self.stage(Stage::Directory);
        if self.file(File::Directory)? != directory {
            return Err(invalid(
                Reject::DirectoryChanged,
                "Vanguard file directory changed",
            ));
        }
        self.info.file = 0;
        self.info.bytes = 0;
        self.close()?;
        self.open(first ^ 0x79b9_f531)?;
        self.info.mapped = layout.keys.iter().filter(|&&key| key != 0).count() as u32;
        self.stage(Stage::Sampling);
        Ok(profile)
    }
    pub(crate) fn sample(&mut self, profile: &Profile) -> io::Result<([f32; 100], Samples)> {
        profile.depths(&self.property(0xc7, None)?)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum File {
    Directory,
    Switches,
}

fn parse_directory(directory: &[u8]) -> io::Result<(bool, bool)> {
    if directory.len() < 4
        || word(directory) != 0xab5b
        || 4 + usize::from(word(&directory[2..])) * 2 != directory.len()
    {
        return Err(invalid(
            Reject::DirectoryFormat,
            "invalid Vanguard file directory",
        ));
    }
    let mut ids = std::collections::BTreeSet::new();
    for id in directory[4..].chunks_exact(2).map(word) {
        if id == 0 || id == 0xffff || !ids.insert(id) {
            return Err(invalid(
                Reject::DirectoryFormat,
                "invalid Vanguard directory entry",
            ));
        }
    }
    Ok((ids.contains(&0xca), ids.contains(&0x4b)))
}

pub(crate) struct Profile {
    layout: &'static Layout,
    rest: Samples,
    scale: Samples,
    curves: [u8; 100],
}

impl Profile {
    fn new(
        layout: &'static Layout,
        saved: bool,
        rest: Samples,
        mut bottom: Samples,
    ) -> io::Result<Self> {
        if !saved {
            bottom[6] = bottom[6].checked_sub(200).ok_or_else(|| {
                invalid(
                    Reject::CalibrationEndpoints,
                    "invalid Vanguard factory offset",
                )
            })?;
        }
        let mut scale = [0; 100];
        for (i, &key) in layout.keys.iter().enumerate() {
            if key == 0 {
                continue;
            }
            let span = rest[i].saturating_sub(bottom[i]);
            if span == 0 || rest[i] >= 0x3fff || bottom[i] == 0 {
                return Err(invalid(
                    Reject::CalibrationEndpoints,
                    "invalid Vanguard calibration endpoints",
                ));
            }
            if span < 100 {
                return Err(invalid(
                    Reject::CalibrationSpan,
                    "invalid Vanguard calibration span",
                ));
            }
            scale[i] = span / 100;
        }
        Ok(Self {
            layout,
            rest,
            scale,
            curves: layout.factory,
        })
    }

    fn switches(&mut self, bytes: &[u8]) -> io::Result<()> {
        if bytes.len() < 3
            || word(bytes) != 0x67
            || bytes[2] > 139
            || 3 + usize::from(bytes[2]) * 4 != bytes.len()
        {
            return Err(invalid(
                Reject::SwitchFormat,
                "invalid Vanguard switch file",
            ));
        }
        for item in bytes[3..].chunks_exact(4) {
            let usage = usize::from(item[0]);
            let ty = usize::from(item[1]);
            if !(4..139).contains(&usage) || ty >= 6 || item[2] > 40 {
                return Err(invalid(
                    Reject::SwitchRecord,
                    "invalid Vanguard switch record",
                ));
            }
            let sensor = usize::from(self.layout.sensors[usage]);
            if sensor < self.layout.count {
                self.curves[sensor] = self.layout.overrides[ty][usage - 4];
            }
        }
        Ok(())
    }

    #[cfg(feature = "portable-hid-catalog")]
    pub(crate) fn region(&self) -> u8 {
        self.layout.id
    }

    #[cfg(feature = "portable-hid-catalog")]
    pub(crate) fn keys(&self) -> &[u16] {
        &self.layout.keys[..self.layout.count]
    }

    fn depths(&self, reply: &Packet) -> io::Result<([f32; 100], Samples)> {
        let mut raw = [0; 100];
        let code = corsair::halljoy_corsair_vanguard_words(
            reply,
            self.layout.count,
            &self.layout.keys,
            &mut raw,
        );
        if code != 0 {
            let why = match code {
                2 => Reject::SnapshotZero,
                3 => Reject::SnapshotSentinel,
                _ => Reject::SnapshotTail,
            };
            return Err(invalid(why, "invalid Vanguard sensor snapshot"));
        }
        let mut values = [0.; 100];
        for (i, key) in self.layout.keys.iter().enumerate().take(self.layout.count) {
            if *key == 0 {
                continue;
            }
            values[i] = sensor_depth(self.rest[i], raw[i], self.scale[i], self.curves[i]);
        }
        Ok((values, raw))
    }
}

// The C++ worker owns one opaque client. Its transport outlives the client
// and is called synchronously, including the final bounded cleanup exchange.
type Context = *mut std::ffi::c_void;
struct Host {
    ctx: Context,
    exchange: extern "C" fn(Context, *const u8, *mut u8, bool, bool) -> bool,
    stage: extern "C" fn(Context, u32),
}
impl Wire for Host {
    fn observe(&mut self, stage: u32) {
        (self.stage)(self.ctx, stage);
    }
    fn exchange(&mut self, packet: Packet, calibration: bool, cleanup: bool) -> io::Result<Packet> {
        let mut reply = [0; PAYLOAD];
        if !(self.exchange)(
            self.ctx,
            packet.as_ptr(),
            reply.as_mut_ptr(),
            calibration,
            cleanup,
        ) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        Ok(reply)
    }
}
pub(crate) struct Client {
    session: Session<Host>,
    profile: Option<Profile>,
}
impl Client {
    fn report<T>(&self, result: &io::Result<T>, out: &mut Evidence) -> bool {
        *out = self.session.info;
        if let Err(e) = result {
            out.reject = e
                .get_ref()
                .and_then(|e| e.downcast_ref::<Failure>())
                .map_or(Reject::Transport, |f| f.0) as u32;
        }
        result.is_ok()
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_vanguard_open_v1(
    ctx: Context,
    exchange: extern "C" fn(Context, *const u8, *mut u8, bool, bool) -> bool,
    stage: extern "C" fn(Context, u32),
    token: u32,
    info: &mut Evidence,
) -> *mut Client {
    let mut client = Box::new(Client {
        session: Session::new(Host {
            ctx,
            exchange,
            stage,
        }),
        profile: None,
    });
    let result = client.session.prepare(token);
    client.report(&result, info);
    client.profile = result.ok();
    // Even a failed proof may hold an open session. Always return ownership.
    Box::into_raw(client)
}
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_vanguard_sample_v1(
    client: &mut Client,
    values: &mut [f32; 100],
    raw: &mut Samples,
    info: &mut Evidence,
) -> bool {
    let Some(profile) = &client.profile else {
        return false;
    };
    let frame = client.session.sample(profile);
    client.report(&frame, info);
    if let Ok((depths, words)) = frame {
        *values = depths;
        *raw = words;
        return true;
    }
    false
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_vanguard_close_v1(
    client: *mut Client,
    info: &mut Evidence,
) -> bool {
    if client.is_null() {
        return true;
    }
    // SAFETY: the owner passes the pointer from open exactly once, with no outstanding samples.
    let mut client = unsafe { Box::from_raw(client) };
    let result = client.session.close();
    client.report(&result, info)
}
