//! Platform-independent HID sessions using report payloads for output and
//! the actual wire bytes for input (a report ID is present only if numbered).

use std::{io, time::Duration};

use crate::{Depths, KEY_COUNT, driveall, hex80, sayo};

#[path = "exact_usb.rs"]
pub mod exact;
#[path = "sonix_evidence.rs"]
pub mod sonix;
#[path = "alumix104_hid.rs"]
pub mod alumix104;
#[path = "boom68_hid.rs"]
pub mod boom68;
#[path = "addressed_hid.rs"]
pub mod addressed;
#[path = "mad68pr_hid.rs"]
pub mod mad68pr;
#[path = "mad68_dual_hid.rs"]
pub mod mad68_dual;
#[path = "drunkdeer_hid.rs"]
pub mod drunkdeer;

#[cfg(feature = "portable-hid-catalog")]
#[path = "fury_m30_hid.rs"]
pub mod fury_m30;
#[path = "hero_hid.rs"]
pub mod hero;
#[path = "jingtai_hid.rs"]
pub mod jingtai;
#[path = "k70_hid.rs"]
pub mod k70;
#[path = "logitech_rapid_hid.rs"]
pub mod logitech_rapid;
#[path = "melgeek_hid.rs"]
pub mod melgeek;
#[cfg(feature = "portable-hid-catalog")]
#[path = "mhub_hid.rs"]
pub mod mhub;
#[path = "mini60_hid.rs"]
pub mod mini60;
#[path = "rm6x21_hid.rs"]
pub mod rm6x21;
#[path = "rongyuan_snapshot_hid.rs"]
pub mod rongyuan_snapshot;
#[path = "shark_hid.rs"]
pub mod shark;
#[path = "sparklink_hid.rs"]
pub mod sparklink;
#[path = "steelseries_hid.rs"]
pub mod steelseries;
#[path = "vanguard_hid.rs"]
pub mod vanguard;
#[path = "witmod_hid.rs"]
pub mod witmod;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Output {
    Interrupt,
    Control,
}

pub trait Transport {
    fn rs8_event(&mut self, _stage: &'static str, _value: u32) {}
    fn revision(&self)->u16 {0}
    fn sonix(&mut self,_:&sonix::Summary,_connected:bool){}
    /// Stage a verified preset until publication. True means the host accepted
    /// the complete factory-to-live map and expects physical depth channels.
    /// Without a desktop keep the protocol's normal standalone mapping.
    fn stage_layout(&mut self, _preset: &'static str, _map: &[(u16, u16)]) -> bool {
        false
    }
    /// Mark the short window in which the verified firmware can suppress
    /// typing. Only a confirmed restore may dismiss an emergency write.
    fn restore_pending(&mut self, _pending: bool) -> io::Result<()> { Ok(()) }
    fn now(&self) -> Duration;
    fn cancelled(&self) -> bool;
    fn write(&mut self, payload: &[u8], output: Output) -> io::Result<()>;
    fn read(&mut self, buffer: &mut [u8], deadline: Duration) -> io::Result<Option<usize>>;
    fn read_cleanup(&mut self, buffer: &mut [u8], deadline: Duration) -> io::Result<Option<usize>> {
        self.read(buffer, deadline)
    }
    fn read_stream(&mut self, buffer: &mut [u8], deadline: Duration) -> io::Result<Option<usize>> {
        self.read(buffer, deadline)
    }
    fn keyboard_released(&self) -> io::Result<bool> {
        Err(io::ErrorKind::Unsupported.into())
    }
    /// Read only the associated physical keyboard. The array starts empty.
    /// No access, incomplete state or a lost device must return an error.
    fn keyboard_state(&mut self, _down: &mut [bool; KEY_COUNT]) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn wait(&self, duration: Duration);
    fn require_idle(&mut self) -> io::Result<()>;
    fn discard_pending(&mut self) -> io::Result<()>;
}

pub(crate) struct Publisher<F> {
    submit: F,
    previous: Option<Depths>,
}

impl<F: FnMut(&Depths) -> io::Result<()>> Publisher<F> {
    pub(crate) fn new(submit: F) -> Self {
        Self {
            submit,
            previous: None,
        }
    }

    pub(crate) fn update(&mut self, depths: Depths) -> io::Result<()> {
        if self.previous != Some(depths) {
            self.previous = Some(depths);
            (self.submit)(&depths)?;
        }
        Ok(())
    }

    pub(crate) fn clear(&mut self) -> io::Result<()> {
        if self
            .previous
            .take()
            .is_some_and(|frame| frame.iter().any(|&value| value != 0.0))
        {
            (self.submit)(&[0.0; KEY_COUNT])?;
        }
        Ok(())
    }
}

fn depth_frame(keys: impl IntoIterator<Item = (u16, f32)>) -> Depths {
    let mut frame = [0.0; KEY_COUNT];
    for (key, value) in keys {
        if key != 0 && let Some(depth) = frame.get_mut(usize::from(key)) {
            *depth = f32::max(*depth, value);
        }
    }
    frame
}


pub(crate) fn reply<T, const N: usize>(
    io: &mut impl Transport,
    wait: Duration,
    mut accept: impl FnMut(&[u8; N], usize) -> io::Result<Option<T>>,
) -> io::Result<Option<T>> {
    let deadline = io.now() + wait;
    let mut packet = [0; N];
    while io.now() < deadline && !io.cancelled() {
        let Some(size) = io.read(&mut packet, deadline)? else {
            break;
        };
        if size <= N
            && let Some(value) = accept(&packet, size)?
        {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

fn error(kind: io::ErrorKind, detail: &'static str) -> io::Error {
    io::Error::new(kind, detail)
}

pub const HE80_USB: (u16, u16) = (0x0c45, 0x8092);

pub const BK_X68_USB: (u16, u16) = (0x0c45, driveall::BK_X68_PID);

fn sonix_write(product: u16, io: &mut impl Transport, command: u8, output: Output) -> io::Result<()> {
    let mut request = [0; 65];
    assert!(driveall::halljoy_sonix_request_v1(product, command, &mut request));
    io.write(&request[1..], output)
}

fn sonix_prove(product: u16, io: &mut impl Transport) -> io::Result<Option<Output>> {
    let mut result = error(io::ErrorKind::TimedOut, "Sonix device info did not respond");
    for output in [Output::Interrupt, Output::Control] {
        if io.cancelled() {
            return Ok(None);
        }
        if let Err(failure) = sonix_write(product, io, 0x10, output) {
            if matches!(
                failure.kind(),
                io::ErrorKind::NotConnected | io::ErrorKind::PermissionDenied
            ) {
                return Err(failure);
            }
            if failure.kind() != io::ErrorKind::Unsupported {
                result = failure;
            }
            continue;
        }
        let identified = reply(io, Duration::from_millis(300), |packet, size| {
            match driveall::halljoy_sonix_identity_v1(product, packet, size) {
                1 => Ok(Some(())),
                2 | 3 => Err(error(
                    io::ErrorKind::InvalidData,
                    "Sonix device info contradicted the USB identity or report envelope",
                )),
                _ => Ok(None),
            }
        })?;
        if identified.is_some() {
            return Ok(Some(output));
        }
    }
    if io.cancelled() {
        return Ok(None);
    }
    Err(result)
}

pub fn drive_he80(
    io: &mut impl Transport,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    drive_sonix(HE80_USB.1, io, submit)
}

pub fn drive_bk_x68(
    io: &mut impl Transport,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    drive_sonix(BK_X68_USB.1, io, submit)
}

fn drive_sonix(
    product: u16,
    io: &mut impl Transport,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let Some(output) = sonix_prove(product, io)? else {
        return Ok(());
    };
    if io.cancelled() {
        return Ok(());
    }

    let keys = std::array::from_fn(|slot| driveall::halljoy_sonix_hid_v1(product, slot as u8));
    let active = sonix_write(product, io, 0x66, output)
        .map_err(|why| io::Error::new(why.kind(), format!("Sonix stream start: {why}")))
        .and_then(|()| {
            if product == driveall::BK_X68_PID {
                return bk_x68_stream(io, keys, submit);
            }
            sonix_stream(io, keys, submit, |packet, size, _| {
                Ok(driveall::sonix_depth_sample(product, packet, size))
            })
        });
    // A SET output which returned a timeout can still have reached the device.
    let stop = sonix_write(product, io, 0x67, output)
        .map_err(|why| io::Error::new(why.kind(), format!("Sonix stream stop: {why}")));
    active.and(stop)
}

fn bk_x68_stream(
    io: &mut impl Transport,
    keys: [u16; 126],
    mut submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    use driveall::BkX68Event::*;
    let mut positions = [0.0; 126];
    let mut frame = [0.0; KEY_COUNT];
    let mut packet = [0; 65];
    let mut first = true;
    let active = (|| {
        while !io.cancelled() {
            // The read deadline only lets the worker check for cancellation.
            let Some(size) = io.read(&mut packet, io.now() + Duration::from_millis(25))? else {
                continue;
            };
            if io.cancelled() {
                break;
            }
            let mut slot = 0;
            match driveall::halljoy_bkx68_apply_v1(&packet, size, &mut positions, &mut slot) {
                Press | Move | Release => {}
                Unchanged if first => {}
                _ => continue,
            }
            // The factory map is one-to-one. Update only the reported position.
            let index = usize::from(slot);
            frame[usize::from(keys[index])] = positions[index];
            first = false;
            submit(&frame)?;
        }
        Ok(())
    })();
    let clear = if frame.iter().any(|&value| value != 0.0) {
        submit(&[0.0; KEY_COUNT])
    } else {
        Ok(())
    };
    active.and(clear)
}

fn sonix_stream<const N: usize>(
    io: &mut impl Transport,
    keys: [u16; 126],
    submit: impl FnMut(&Depths) -> io::Result<()>,
    mut sample: impl FnMut(&[u8; N], usize, Duration) -> io::Result<Option<(u8, f32)>>,
) -> io::Result<()> {
    let mut publisher = Publisher::new(submit);
    let mut positions = [0.0; 126];
    let mut expires = [Duration::ZERO; 126];
    let active = (|| {
        let mut packet = [0; N];
        while !io.cancelled() {
            let received = io.read(&mut packet, io.now() + Duration::from_millis(10))?;
            if io.cancelled() {
                break;
            }
            let now = io.now();
            let reading = sample(&packet, received.unwrap_or(0), now)?;
            if let Some((slot, depth)) = reading {
                positions[usize::from(slot)] = depth;
                expires[usize::from(slot)] = now + Duration::from_millis(50);
            }
            let mut expired = false;
            for (position, &until) in positions.iter_mut().zip(&expires) {
                if *position != 0.0 && now >= until {
                    *position = 0.0;
                    expired = true;
                }
            }
            if reading.is_some() || expired {
                publisher.update(depth_frame(keys.into_iter().zip(positions)))?;
            }
        }
        Ok(())
    })();
    let neutral = publisher.clear();
    active.and(neutral)
}

pub const SAYO_VID: u16 = 0x8089;
pub const SAYO_O3C: u16 = 9;
pub const SAYO_REPORT: u8 = 0x22;
use crate::verified_layout::{O3C_FACTORY as SAYO_FACTORY, O3C_SWITCHES};

fn sayo_reply<T>(
    io: &mut impl Transport,
    echo: u8,
    command: u8,
    index: u8,
    wait: Duration,
    mut inspect: impl FnMut(&[u8]) -> Option<T>,
) -> io::Result<Option<T>> {
    reply::<T, 1024>(io, wait, |packet, size| {
        let bytes = &packet[..size];
        if bytes.get(1) != Some(&echo) || !bytes.get(6..8).is_some_and(|p| p == [command, index]) {
            return Ok(None);
        }
        // SAFETY: packet is an initialized 1024-byte buffer and size is bounded.
        let payload = unsafe { sayo::halljoy_sayo_payload_size(packet.as_ptr(), size) };
        Ok(usize::try_from(payload)
            .ok()
            .and_then(|length| bytes.get(8..8 + length))
            .and_then(&mut inspect))
    })
}

fn sayo_config<T>(
    io: &mut impl Transport,
    command: u8,
    index: u8,
    mut inspect: impl FnMut(&[u8]) -> Option<T>,
) -> io::Result<Option<T>> {
    let mut packet = [0; 1024];
    sayo::halljoy_sayo_read(command, index, &mut packet);
    for _ in 0..2 {
        if io.cancelled() {
            break;
        }
        io.write(&packet[1..8], Output::Interrupt)?;
        if let Some(result) = sayo_reply(
            io,
            0x13,
            command,
            index,
            Duration::from_millis(100),
            &mut inspect,
        )? {
            return Ok(Some(result));
        }
    }
    Ok(None)
}

pub fn drive_sayo(
    io: &mut impl Transport,
    pid: u16,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let mut bindings = SAYO_FACTORY;
    let mut labels = O3C_SWITCHES;
    let mut staged = false;
    let mut o3c = pid == SAYO_O3C;
    if o3c {
        let identity = sayo_config(io, 0, 0, |data| data.get(..4).map(|p| p[..2] == [9, 0]));
        // A contradictory response precludes O3C automatic positions. Missing
        // optional configuration leaves them available after depth proof.
        if matches!(identity, Ok(Some(false))) {
            o3c = false;
        }
        if matches!(identity, Ok(Some(true))) {
            for (index, binding) in bindings.iter_mut().enumerate() {
                if let Ok(Some(key)) = sayo_config(io, 0x10, index as u8, |payload| {
                    let mut key = 0;
                    sayo::halljoy_sayo_binding(payload.try_into().ok()?, index as u8, &mut key)
                        .then_some(key)
                }) {
                    *binding = key;
                    labels[index] = key;
                }
            }
        }
    }
    let mut publisher = Publisher::new(submit);
    let result = (|| {
        let mut last = io.now();
        let mut sample_seen = false;
        while !io.cancelled() {
            let sent = io.now();
            // Existing read-only depth poll, report ID prepended by transport.
            io.write(&[0x12, 0x3c, 0x13, 5, 0, 0x15, 1, 0], Output::Interrupt)?;
            let wait = Duration::from_millis(if sample_seen { 8 } else { 250 });
            let sample = sayo_reply(io, 0x12, 0x15, 1, wait, |payload| {
                let mut raw = [0; 3];
                sayo::halljoy_sayo_depth(payload.try_into().ok()?, &mut raw).then_some(raw)
            })?;
            if io.cancelled() {
                break;
            }
            if let Some(raw) = sample {
                last = io.now();
                sample_seen = true;
                let depths = raw.map(|sample| sayo::halljoy_sayo_depth_ratio(sample));
                if !staged && o3c && publisher.previous.is_none()
                    && let Some(layout) = crate::verified_layout::find("sayo-o3c", "O3C-8089-0009")
                {
                    let pairs: [_; 3] = std::array::from_fn(|i| (O3C_SWITCHES[i], labels[i]));
                    staged = io.stage_layout(layout, &pairs);
                    if io.cancelled() { break; }
                }
                // Hosts with automatic layout support can revert to factory
                // positions immediately while keys are held, without reopening.
                if staged {
                    publisher.update(depth_frame(SAYO_FACTORY.into_iter().zip(depths)))?;
                } else {
                    let assigned = bindings.into_iter().zip(depths);
                    let physical = O3C_SWITCHES.into_iter().zip(depths).filter(|_| o3c);
                    publisher.update(depth_frame(assigned.chain(physical)))?;
                }
            } else if !sample_seen || io.now().saturating_sub(last) >= Duration::from_millis(1800) {
                return Err(error(
                    io::ErrorKind::TimedOut,
                    "Sayo depth stream did not respond",
                ));
            } else if io.now().saturating_sub(last) >= Duration::from_millis(160) {
                publisher.update([0.0; KEY_COUNT])?;
            }
            io.wait(Duration::from_millis(8).saturating_sub(io.now().saturating_sub(sent)));
        }
        Ok(())
    })();
    result.and(publisher.clear())
}

/// Wire report sizes exclude the OS prefix of an unnumbered collection.
pub const HEX_USAGE:u32=0xff60_0061;
pub fn hex_report(id:u8,size:usize)->bool{id==0&&(32..=4096).contains(&size)}
/// A second possible writer makes the entire USB candidate ambiguous.
pub fn unique_candidate<K:Ord,T>(devices:&mut std::collections::BTreeMap<K,Option<T>>,key:K,device:T) {
    devices.entry(key).and_modify(|value|*value=None).or_insert(Some(device));
}

pub struct HexModel {
    keys: &'static [u16],
    maximum: u16,
    zone: u16,
    fallback: u16,
    recover: bool,
    layout: &'static str,
}

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/hex80_catalog.rs"));

pub const RS8_USB: (u16, u16) = (0x373b, 0x12a0);
pub const RS8_ANSI: &str = "ATK RS8 Air ANSI";
// Physical scan order shared by 2.10, 2.11 and 2.13. Slot 66 has
// no matching key on the ANSI TKL, including on newer firmware. Keep the
// empty slots, Menu, and HallJoy's physical Fn regardless of onboard remaps.
pub const RS8_KEYS: [u16; 102] = [
    41, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 0, 70, 71, 72,
    53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 73, 74, 75,
    43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 76, 77, 78,
    57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 0, 0, 40, 0, 0,
    225, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, 0, 229, 0, 0, 82, 0,
    224, 227, 226, 0, 0, 44, 0, 0, 0, 230, 101, 1033, 0, 228, 80, 81, 79,
];
static RS8: HexModel = HexModel {
    keys: &RS8_KEYS, maximum: 0, zone: 8, fallback: 3300, recover: false, layout: RS8_ANSI,
};

pub fn hex_model((vid, pid): (u16, u16)) -> Option<&'static HexModel> {
    if vid != 0x373b {
        return None;
    }
    if (vid, pid) == RS8_USB { return Some(&RS8); }
    let index = HEX_MODELS
        .binary_search_by_key(&pid, |&(pid, _)| pid)
        .ok()?;
    Some(HEX_MODELS[index].1)
}

impl HexModel {
    pub fn report(&self, id: u8, size: usize) -> bool {
        if std::ptr::eq(self, &RS8) { id == 0 && size == 384 } else { hex_report(id, size) }
    }

    pub fn layout(&self) -> &'static str {
        self.layout
    }
}

fn hex_chunk(
    io: &mut impl Transport,
    offset: usize,
    count: u8,
    maximum: u16,
    zone: u16,
    wait: u64,
) -> io::Result<Option<[f32; 4]>> {
    let address = (offset as u16).to_be_bytes();
    let request = [2, 0x96, 0x1c, 0, 0, address[0], address[1], count];
    io.write(&request, Output::Interrupt)?;
    reply::<_, 4096>(io, Duration::from_millis(wait), |packet, size| {
        let data = &packet[..size];
        let mut entries = [hex80::Reading::default(); 4];
        if !data.starts_with(&request[..3]) {
            return Ok(None);
        }
        // SAFETY: data lives for the call and its length is the actual report size.
        let valid = unsafe {
            hex80::halljoy_hex80_chunk(
                data.as_ptr(),
                size,
                offset as u16,
                count,
                maximum,
                zone,
                &mut entries,
            )
        };
        Ok(valid.then(|| entries.map(|entry| hex80::halljoy_hex80_depth(entry.travel, maximum, zone))))
    })
}

struct MatrixLink<'a, T, P, F, const N: usize> {
    io: &'a mut T,
    model: &'a HexModel,
    maximum: u16,
    priority: P,
    slots: [(f32, Duration); N],
    publisher: Publisher<F>,
}

impl<T: Transport, P: FnMut(&[u16], &mut [u8]), F: FnMut(&Depths) -> io::Result<()>, const N: usize>
    crate::rs6::Link<N> for MatrixLink<'_, T, P, F, N>
{
    fn now(&self) -> Duration {
        self.io.now()
    }
    fn cancelled(&self) -> bool {
        self.io.cancelled()
    }
    fn priorities(&mut self, keys: &mut [u8; N]) {
        (self.priority)(self.model.keys, keys);
    }
    fn send(&mut self, offset: u8) -> io::Result<()> {
        self.io
            .write(&[2, 0x96, 0x1c, 0, 0, 0, offset, 4], Output::Interrupt)
    }
    fn receive(&mut self, wait: Duration, packet: &mut [u8; 4096]) -> io::Result<usize> {
        let deadline = self.io.now() + wait;
        Ok(self.io.read(packet, deadline)?.unwrap_or(0))
    }
    fn publish(
        &mut self,
        offset: u8,
        data: &[hex80::Reading; 4],
        _: Duration,
        _: bool,
    ) -> io::Result<()> {
        let now = self.io.now();
        for (slot, value) in self.slots[usize::from(offset)..].iter_mut().zip(data) {
            *slot = (
                hex80::halljoy_hex80_depth(value.travel, self.maximum, self.model.zone),
                now + Duration::from_millis(500),
            );
        }
        self.publisher.update(depth_frame(
            self.model.keys.iter().copied().zip(
                self.slots
                    .iter()
                    .map(|&(v, until)| if now < until { v } else { 0.0 }),
            ),
        ))
    }
    fn event(&mut self, code: u32, value: u32) {
        if let Some(label) = crate::rs6::event_label(code) {
            if N == RS8_KEYS.len() {
                self.io.rs8_event(label, value);
            } else {
                eprintln!("RS6 V2 {label}={value}");
            }
        }
    }
}

pub fn drive_hex(
    io: &mut impl Transport,
    model: &HexModel,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    drive_hex_with_priorities(io, model, |_, keys| keys.fill(0), submit)
}

pub fn drive_hex_with_priorities(
    io: &mut impl Transport,
    model: &HexModel,
    priority: impl FnMut(&[u16], &mut [u8]),
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    if io.cancelled() {
        return Ok(());
    }
    let rs8 = std::ptr::eq(model, &RS8);
    if rs8 { io.rs8_event("probe", u32::from(io.revision())); }
    let mut maximum = model.maximum;
    if maximum == 0 {
        io.write(&[2, 0x96, 0x24], Output::Interrupt).inspect_err(|e| {
            if rs8 { io.rs8_event("scale_write_error", e.raw_os_error().unwrap_or(-1) as u32); }
        })?;
        let scale = reply::<_, 4096>(io, Duration::from_millis(120), |packet, size| {
            let data = &packet[..size];
            if data.len() < 5 || !data.starts_with(&[2, 0x96, 0x24]) {
                return Ok(None);
            }
            let value = u16::from_be_bytes([data[3], data[4]]);
            Ok((256..=20000).contains(&value).then_some(value))
        }).inspect_err(|e| {
            if rs8 { io.rs8_event("scale_read_error", e.raw_os_error().unwrap_or(-1) as u32); }
        })?;
        if io.cancelled() {
            return Ok(());
        }
        maximum = scale.unwrap_or(model.fallback);
        if rs8 {
            io.rs8_event(if scale.is_some() { "scale_um" } else { "fallback_um" }, maximum.into());
        }
        if maximum == 0 {
            return Err(error(
                io::ErrorKind::TimedOut,
                "Hex80 travel scale did not validate",
            ));
        }
    }
    let initial = hex_chunk(io, 0, 4, maximum, model.zone, 120).inspect_err(|e| {
        if rs8 { io.rs8_event("matrix_io_error", e.raw_os_error().unwrap_or(-1) as u32); }
    })?;
    if io.cancelled() {
        return Ok(());
    }
    if initial.is_none() {
        if rs8 { io.rs8_event("matrix_proof_failed", 1); }
        return Err(error(
            io::ErrorKind::TimedOut,
            "Hex80 initial matrix chunk did not validate",
        ));
    }
    if rs8 {
        io.rs8_event("matrix_ready", RS8_KEYS.len() as u32);
        let mut link = MatrixLink {
            io, model, maximum, priority,
            slots: [(0.0, Duration::ZERO); RS8_KEYS.len()],
            publisher: Publisher::new(submit),
        };
        let result = crate::rs6::run_rs8(&mut link, maximum, model.zone);
        let result = result.and(link.publisher.clear());
        link.io.rs8_event("cleanup", u32::from(result.is_ok()));
        return result;
    }
    if model.recover {
        // Only the original Hex80 GET-proven interface may leave calibration.
        io.write(&[3, 0x96, 0x19], Output::Interrupt)?;
    }
    if model.keys.len() == 80
        && hex_model((0x373b, 0x1330)).is_some_and(|rs6| std::ptr::eq(rs6, model))
    {
        let mut link = MatrixLink {
            io, model, maximum, priority,
            slots: [(0.0, Duration::ZERO); 80],
            publisher: Publisher::new(submit),
        };
        let result = crate::rs6::run(&mut link, maximum, model.zone);
        return result.and(link.publisher.clear());
    }
    let mut slots = vec![(0.0, Duration::ZERO); model.keys.len()];
    let mut publisher = Publisher::new(submit);
    let result = (|| {
        let mut failures = 0;
        while !io.cancelled() {
            let started = io.now();
            let turn = hex80::sweep(slots.len(), &mut failures, |offset, count, timeout| {
                if io.cancelled() { return Ok::<_, io::Error>(None); }
                let sample = hex_chunk(io, offset, count, maximum, model.zone, timeout.into())?;
                if io.cancelled() { return Ok(None); }
                let now = io.now();
                if let Some(values) = sample {
                    let count = usize::from(count);
                    for (state, value) in slots[offset..offset + count].iter_mut().zip(values) {
                        *state = (value, now + Duration::from_millis(500));
                    }
                }
                publisher.update(depth_frame(
                    model.keys.iter().copied().zip(
                        slots
                            .iter()
                            .map(|&(value, until)| if now < until { value } else { 0.0 }),
                    ),
                ))?;
                Ok(Some(sample.is_some()))
            })?;
            match turn {
                hex80::Sweep::Cancelled => return Ok(()),
                hex80::Sweep::Lost => return Err(error(
                    io::ErrorKind::TimedOut,
                    "Hex80 repeatedly lost its matrix replies",
                )),
                _ => {}
            }
            io.wait(Duration::from_millis(1).saturating_sub(io.now().saturating_sub(started)));
        }
        Ok(())
    })();
    result.and(publisher.clear())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, collections::VecDeque};

    use crate::qualification::replay::Replay;

    #[test]
    fn magcore87_reports_independent_channels_and_clears_on_lost_reply() {
        let mut io = Replay::new(|io, query, output| {
            assert!(output == Output::Interrupt);
            assert_eq!(query.len(), 32);
            assert_eq!(&query[..3], &[0xf4, 3, 0]);
            assert_eq!(query[5], 0xff);
            let sweep = (io.writes.len() - 1) / 88;
            let position = (query[3], query[4]);
            let mut answer = query.to_vec();
            io.replies.push_back(answer.clone()); // The untouched marker cannot prove depth.
            if sweep >= 2 {
                return Ok(());
            }
            answer[5] = 0;
            answer[6] = match position {
                (2, 14) if sweep == 0 => 73,
                (3, 6) => 156,
                _ => 0,
            };
            io.replies.push_back(answer);
            Ok(())
        });
        let mut frames = Vec::new();
        let error = crate::magcore87::drive(&mut io, |depths| {
            frames.push([depths[4], depths[7]]);
            Ok(())
        }).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(frames, [[73.0 / 255.0, 156.0 / 255.0], [0.0, 156.0 / 255.0], [0.0, 0.0]]);
        let positions: std::collections::BTreeSet<_> = io.writes[..88]
            .iter().map(|(query, _)| (query[3], query[4])).collect();
        assert_eq!(positions.len(), 88);
    }

    #[test]
    fn fury_m30_requires_reviewed_firmware_and_restores_its_flag() {
        for reviewed in [false, true] {
            let mut initial = [0; 256];
            initial[2..4].copy_from_slice(&[0xaa, 0xbb]);
            initial[7] = 4;
            let settings = std::rc::Rc::new(Cell::new(initial));
            let device_settings = settings.clone();
            let mut io = Replay::new(move |io, query, output| {
                assert!(output == Output::Interrupt);
                let mut reply = [0; 64];
                reply[..8].copy_from_slice(&query[..8]);
                reply[0] = 0xaa;
                let address = u16::from_le_bytes([query[5], query[6]]) as usize;
                match query[1] {
                    3 => {
                        reply[4] = 22;
                        reply[8..10].copy_from_slice(&[0x11, if reviewed { 1 } else { 2 }]);
                        let stamp = b"Nov 24 2025,11:42:21";
                        reply[10..10 + stamp.len()].copy_from_slice(stamp);
                    }
                    4 => reply[9] = 4,
                    5 => {
                        let length = usize::from(query[4]);
                        reply[8..8 + length]
                            .copy_from_slice(&device_settings.get()[address..address + length]);
                    }
                    6 => {
                        assert_eq!((address, query[4]), (7, 1));
                        let mut updated = device_settings.get();
                        updated[address] = query[8];
                        device_settings.set(updated);
                    }
                    0xa0 => {}
                    _ => panic!("unexpected FuryCube request"),
                }
                reply[3] = mhub::checksum(&reply);
                io.replies.push_back(reply.to_vec());
                if query[1] == 0xa0 && address == 224 {
                    let mut sample = vec![0; 64];
                    sample[..4].copy_from_slice(&[0xa0, 0x10, 0, 4]);
                    sample[7] = 200;
                    io.replies.push_back(sample.clone());
                    sample[7] = 0;
                    io.replies.push_back(sample);
                    io.replies.push_back(Vec::new());
                }
                Ok(())
            });
            let mut frames = Vec::new();
            let result = fury_m30::drive(&mut io, &mut mhub::Activation::default(), |frame| {
                frames.push(frame[4]);
                Ok(())
            });
            assert_eq!(settings.get(), initial);
            let flags: Vec<_> = io.writes.iter().filter(|(p, _)| p[1] == 6).map(|(p, _)| p[8]).collect();
            if reviewed {
                result.unwrap();
                assert_eq!(flags, [12, 4]);
                assert!(frames.iter().any(|&depth| depth > 0.0));
                assert_eq!(frames.last(), Some(&0.0));
            } else {
                assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
                assert!(flags.is_empty());
            }
        }
    }

    fn melgeek_mode_reply(mode: u8) -> Vec<u8> {
        let mut frame = vec![0; 64];
        frame[..3].copy_from_slice(&[0x0a, 0x14, 1]);
        frame[8] = mode;
        frame
    }

    fn melgeek_positions(a: u8, d: u8) -> Vec<u8> {
        let mut frame = vec![0; 64];
        frame[..3].copy_from_slice(&[8, 9, 8]);
        frame[8..16].copy_from_slice(&[31, a, 0, 0, 33, d, 0, 0]);
        let crc = crate::melgeek::crc(&frame[8..16]).to_le_bytes();
        frame[6..8].copy_from_slice(&crc);
        frame
    }

    #[test]
    fn melgeek_preserves_existing_mode_and_restores_its_own_after_cancel() {
        for initial in [0, 1, 3] {
            let handler: fn(&mut Replay, &[u8], Output) -> io::Result<()> = match initial {
                0 => |io: &mut Replay, request: &[u8], _| {
                    let latest = io.writes.iter().rev()
                        .find(|(packet, _)| packet[1] == 0x93)
                        .map_or(0, |(packet, _)| packet[8]);
                    if request[1] == 0x94 {
                        io.replies.push_back(melgeek_mode_reply(latest));
                        if latest == 2 {
                            io.replies.extend([melgeek_positions(23, 46), melgeek_positions(0, 46), vec![]]);
                        }
                    }
                    Ok(())
                },
                1 => |io: &mut Replay, request: &[u8], _| {
                    assert_eq!(request[1], 0x94);
                    io.replies.extend([melgeek_mode_reply(1), melgeek_positions(23, 46), vec![]]);
                    Ok(())
                },
                _ => |io: &mut Replay, request: &[u8], _| {
                    assert_eq!(request[1], 0x94);
                    io.replies.push_back(melgeek_mode_reply(3));
                    Ok(())
                },
            };
            let mut session = Replay::new(handler);
            let mut values = Vec::new();
            let result = melgeek::drive(&mut session, |frame| {
                values.push((frame[4], frame[7]));
                Ok(())
            });
            match initial {
                0 => {
                    result.unwrap();
                    assert_eq!(values, [(0.5, 1.0), (0.0, 1.0), (0.0, 0.0)]);
                    let restored: Vec<_> = session.writes.iter()
                        .filter(|(packet, _)| packet[1] == 0x93).map(|(packet, _)| packet[8]).collect();
                    assert_eq!(restored, [2, 0]);
                }
                1 => {
                    result.unwrap();
                    assert_eq!(values, [(0.5, 1.0), (0.0, 0.0)]);
                    assert_eq!(session.writes.len(), 1);
                }
                _ => {
                    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
                    assert!(values.is_empty());
                    assert_eq!(session.writes.len(), 1);
                }
            }
        }
    }

    #[test]
    fn sparklink_admits_only_catalog_and_respects_factory_cell_and_live_remaps() {
        assert!(sparklink::candidate((0x38a6, 0x28de)));
        assert!(sparklink::candidate((0x1ca6, 0x0528)));
        assert!(!sparklink::candidate((0x3151, 0x0528)));
        let mut session = Replay::new(|io, request, _| {
            assert_eq!(request.len(), 64);
            let mut answer = request.to_vec();
            match request[0] {
                1 => {
                    assert_eq!(request[..2], [1, 2]);
                    answer[2] = 1;
                    answer[4..8].copy_from_slice(&0x0030_0002u32.to_be_bytes());
                }
                3 if request[3] == 3 => {
                    // A is disabled, D is remapped to M, and a nonphysical slot
                    // has a stale assignment that should not create a key.
                    answer[10..12].copy_from_slice(&16u16.to_le_bytes());
                    answer[34..36].copy_from_slice(&7u16.to_le_bytes());
                }
                4 if request[3] == 3 => {
                    let sweeps = io.writes.iter().filter(|(packet, _)| packet[..4] == [4, 3, 1, 3]).count();
                    if sweeps == 3 {
                        io.replies.push_back(vec![]);
                        return Ok(());
                    }
                    answer[6..8].copy_from_slice(&3500u16.to_le_bytes());
                    answer[34..36].copy_from_slice(&3500u16.to_le_bytes());
                    if sweeps == 1 {
                        answer[10..12].copy_from_slice(&1750u16.to_le_bytes());
                    }
                }
                3 | 4 => (),
                _ => panic!("unexpected SparkLink write"),
            }
            if request[..4] == [4, 3, 1, 3] {
                let mut unrelated = answer.clone();
                unrelated[3] = 7;
                io.replies.push_back(unrelated);
            }
            io.replies.push_back(answer);
            Ok(())
        });
        let mut values = Vec::new();
        sparklink::drive(&mut session, (0x1ca6, 0x3002), |frame| {
            values.push((frame[4], frame[7], frame[16]));
            Ok(())
        }).unwrap();
        assert_eq!(values, [(0.0, 0.0, 0.0), (0.0, 0.0, 0.5), (0.0, 0.0, 0.0)]);
        let mut foreign = Replay::new(|_, _, _| panic!("must not probe a SteelSeries device"));
        assert!(sparklink::drive(&mut foreign, (0x1038, 0x1610), |_| Ok(())).is_err());
    }

    #[test]
    fn sparklink_limit_retires_held_rows_and_reopening_waits_for_a_new_report() {
        use crate::sparklink::Polling;
        let counts = std::sync::Arc::<crate::report_rates::Session>::default();
        let _scope = counts.enter();
        let settings = std::rc::Rc::new(Cell::new(Polling::new(0, 0)));
        let live = settings.clone();
        let cleared = std::rc::Rc::new(Cell::new(false));
        let released = cleared.clone();
        let mut session = Replay::new(move |io, request, _| {
            let mut answer = request.to_vec();
            match request[0] {
                1 => {
                    answer[2] = 1;
                    answer[4..8].copy_from_slice(&0x0030_0002u32.to_be_bytes());
                }
                3 if request[3] == 3 => answer[10..12].copy_from_slice(&7u16.to_le_bytes()),
                3 => {}
                4 => {
                    let step = io.writes.len() - 8;
                    assert_eq!(request[3], [0, 1, 2, 3, 0, 0, 1, 2, 3, 4][step]);
                    match step {
                        3 => answer[10..12].copy_from_slice(&1750u16.to_le_bytes()),
                        4 => {
                            assert!(released.get(), "release must precede the next request");
                            assert_eq!(live.get().limit(), 1);
                        }
                        5 => live.set(Polling::new(2, 0)),
                        8 => answer[10..12].copy_from_slice(&3500u16.to_le_bytes()),
                        9 => {
                            io.replies.push_back(vec![]);
                            return Ok(());
                        }
                        _ => {}
                    }
                }
                _ => panic!(),
            }
            io.replies.push_back(answer);
            Ok(())
        });
        let mut values = Vec::new();
        sparklink::drive_with_settings(&mut session, (0x1ca6, 0x3002), || settings.get(), |frame| {
            values.push(frame[7]);
            if frame[7] == 0.5 {
                settings.set(Polling::new(0, 1));
            } else if values.len() == 3 {
                cleared.set(true);
            }
            Ok(())
        }).unwrap();
        assert_eq!(values, [0.0, 0.5, 0.0, 1.0, 0.0]);
        // Seven proof/map replies, nine live replies, five safe-mode pauses.
        assert_eq!(session.now(), Duration::from_millis(21));
        // One single-row scan. The two interrupted full sweeps do not count.
        assert_eq!(counts.read(crate::report_rates::Kind::MatrixRow).count, 9);
        assert_eq!(counts.read(crate::report_rates::Kind::MatrixScan).count, 1);
    }

    #[test]
    fn sparklink_sparse_prefix_stays_neutral_and_six_misses_end_the_session() {
        use crate::sparklink::Polling;
        let mut session = Replay::new(|io, request, _| {
            let mut answer = request.to_vec();
            match request[0] {
                1 => answer[2] = 1,
                3 if request[3] == 2 => answer[4..6].copy_from_slice(&7u16.to_le_bytes()),
                3 => {}
                4 => {
                    assert_eq!(request[3], 2);
                    if io.writes.len() > 7 { return Ok(()); }
                    answer[4..6].copy_from_slice(&2800u16.to_le_bytes());
                }
                _ => panic!(),
            }
            io.replies.push_back(answer);
            Ok(())
        });
        let mut values = Vec::new();
        let err = sparklink::drive_with_settings(&mut session, (0x38a6, 0x28de),
            || Polling::new(2, 1), |frame| {
                values.push(frame[7]);
                Ok(())
            }).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert_eq!(session.writes.len(), 13);
        assert_eq!(values, [0.0]);
        assert_eq!(session.now(), Duration::from_millis(7 + 15 + 6 * 250 + 5 * 15));
    }

    fn hidpp_depth(index: u8, more: bool, entries: &[(u8, u16)]) -> Vec<u8> {
        let mut frame = vec![0; 20];
        frame[..5].copy_from_slice(&[0x11, 0xff, index, 0, u8::from(more)]);
        for (slot, (id, depth)) in frame[5..].chunks_exact_mut(3).zip(entries.iter().copied()
            .chain(std::iter::repeat((0xff, 0))))
        {
            slot[0] = id;
            slot[1..3].copy_from_slice(&depth.to_be_bytes());
        }
        frame
    }

    #[test]
    fn logitech_rapid_checks_feature_before_arming_and_merges_segmented_frames() {
        let mut session = Replay::new(|io, request, _| {
            assert_eq!(request.len(), 19);
            assert_eq!(request[0], 0xff);
            match request[1..=3] {
                [0, 0x0b, 0x1b] => io.replies.push_back(vec![0x10, 0xff, 0, 0x0b, 7, 0, 2]),
                [7, 0x0b, 0] => {
                    let mut answer = vec![0; 20];
                    answer[..9].copy_from_slice(&[0x11, 0xff, 7, 0x0b, 2, 5, 0x80, 1, 0x90]);
                    io.replies.push_back(answer);
                }
                [7, 0x3b, 1] => {
                    io.replies.extend([
                        vec![0x10, 0xff, 7, 0x3b, 0, 0, 0],
                        hidpp_depth(7, true, &[(0x19, 200)]),
                        hidpp_depth(7, false, &[(0x1b, 400)]),
                        hidpp_depth(7, false, &[(0x1b, 400)]),
                        hidpp_depth(7, false, &[(0x1b, 400)]),
                        vec![],
                    ]);
                }
                [7, 0x3b, 0] => (),
                _ => panic!("unexpected HID++ write"),
            }
            Ok(())
        });
        let mut values = Vec::new();
        logitech_rapid::drive(&mut session, 0xc364, |frame| {
            values.push((frame[4], frame[7]));
            Ok(())
        }).unwrap();
        assert_eq!(values, [(0.5, 1.0), (0.0, 1.0), (0.0, 0.0)]);
        assert_eq!(session.writes.last().unwrap().0[..4], [0xff, 7, 0x3b, 0]);
        let mut excluded = Replay::new(|_, _, _| panic!("excluded firmware must receive no commands"));
        assert!(logitech_rapid::drive(&mut excluded, 0xc35b, |_| Ok(())).is_err());
    }

    struct LocalKeys(VecDeque<Vec<u16>>);
    impl logitech_rapid::KeySource for LocalKeys {
        fn read_downs(&mut self, now: Duration, emit: &mut dyn FnMut(u16, Duration)) -> io::Result<()> {
            for hid in self.0.pop_front().unwrap_or_default() { emit(hid, now); }
            Ok(())
        }
    }

    fn generic_logitech(version: u8, span: u16, frames: Vec<Vec<u8>>) -> Replay {
        Replay::new(move |io, request, _| {
            assert_eq!(request.len(), 19);
            assert_eq!(request[0], 0xff);
            match request[1..=3] {
                [0, 0x0b, 0x1b] => {
                    assert_eq!(request[4], 8);
                    io.replies.push_back(vec![0x10, 0xff, 0, 0x0b, 7, 0, version]);
                }
                [7, 0x0b, 0] => {
                    let mut answer = vec![0; 20];
                    answer[..4].copy_from_slice(&[0x11, 0xff, 7, 0x0b]);
                    if version == 0 { answer[7] = span as u8; }
                    else { answer[7..=8].copy_from_slice(&span.to_be_bytes()); }
                    io.replies.push_back(answer);
                }
                [7, 0x3b, 1] => {
                    io.replies.push_back(vec![0x10, 0xff, 7, 0x3b, 0, 0, 0]);
                    io.replies.extend(frames.iter().cloned());
                    io.replies.push_back(vec![]);
                }
                [7, 0x3b, 0] => (),
                _ => panic!("unexpected HID++ write"),
            }
            Ok(())
        })
    }

    #[test]
    fn generic_rapid_v2_rejects_chord_guess_and_learns_individual_positions() {
        let frame = |items: &[(u8, u16)]| hidpp_depth(7, false, items);
        let mut io = generic_logitech(2, 400, vec![
            frame(&[(0x19, 100), (0x1b, 100)]), frame(&[]), frame(&[]),
            frame(&[(0x19, 200)]), frame(&[(0x19, 400), (0x1b, 50)]),
            frame(&[(0x1b, 400)]), frame(&[(0x1b, 400)]),
        ]);
        let mut out = vec![];
        // Intentionally reverse the two usages from the static X2 table.
        logitech_rapid::drive_with_keys(&mut io, 0xfdee,
            || Ok(LocalKeys(VecDeque::from([vec![4,7], vec![], vec![], vec![7], vec![4]]))),
            |f| { out.push((f[4], f[7])); Ok(()) }).unwrap();
        assert_eq!(out, [(0.,0.5), (0.125,1.), (1.,1.), (1.,0.), (0.,0.)]);
        assert_eq!(io.writes.last().unwrap().0[..4], [0xff, 7, 0x3b, 0]);
    }

    #[test]
    fn generic_rapid_v1_learns_positions_and_never_borrows_the_g512_table() {
        let mut io = generic_logitech(1, 40, vec![
            hidpp_depth(7, false, &[(0x10, 20)]), hidpp_depth(7, false, &[(0x10, 40), (0x19, 0)]),
            hidpp_depth(7, false, &[(0x10, 0)]),
        ]);
        let mut out = vec![];
        logitech_rapid::drive_with_keys(&mut io, 0xfdee,
            || Ok(LocalKeys(VecDeque::from([vec![], vec![4]]))),
            |f| { out.push((f[4], f[26])); Ok(()) }).unwrap();
        assert_eq!(out, [(1.0, 0.0), (0.0, 0.0)]);
    }

    #[test]
    fn generic_rapid_narrow_levels_never_inherit_positions_or_invent_digital_depth() {
        let event = |depth| vec![0x10, 0xff, 7, 0, 0x19, depth, 0];
        let mut io = generic_logitech(0, 40, vec![event(20), event(30), event(0), event(40), event(70)]);
        let mut out = vec![];
        let result = logitech_rapid::drive_with_keys(&mut io, 0xfdee,
            || Ok(LocalKeys(VecDeque::from([vec![], vec![26]]))),
            |f| { out.push((f[26], f[4])); Ok(()) });
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(out, [(0.75,0.), (0.,0.), (1.,0.), (0.,0.)]);
        assert_eq!(io.writes.last().unwrap().0[..4], [0xff, 7, 0x3b, 0]);
        let mut fresh = generic_logitech(0, 40, vec![event(40)]);
        logitech_rapid::drive_with_keys(&mut fresh, 0xfdee, || Ok(LocalKeys(VecDeque::new())),
            |_| panic!("learned position leaked to a different connection")).unwrap();
    }

    #[test]
    fn generic_rapid_requires_self_description_and_a_local_keyboard_before_arm() {
        let mut mouse = Replay::new(|io, _, _| {
            io.replies.push_back(vec![0x10,0xff,0,0x0b,0,0,0]);
            Ok(())
        });
        let result = logitech_rapid::drive_with_keys::<()>(&mut mouse, 0xabcd, || panic!(), |_| panic!());
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(mouse.writes.len(), 1);
        for (version, span) in [(0, 9), (0, 81), (1, 9), (1, 81), (1, 400), (2, 40), (2, 100), (2, 601), (3, 400)] {
            let mut io = generic_logitech(version, span, vec![]);
            assert!(logitech_rapid::drive_with_keys::<()>(&mut io, 0xfdee, || panic!(), |_| panic!()).is_err());
            assert!(io.writes.len() <= 2);
        }
        let mut no_keyboard = generic_logitech(2, 400, vec![]);
        assert!(logitech_rapid::drive(&mut no_keyboard, 0xfdee, |_| panic!()).is_err());
        assert_eq!(no_keyboard.writes.len(), 2);
    }

    #[test]
    fn by_rk68_iso_reads_factory_ids_signed_depth_and_independent_releases() {
        let mut session = Replay::new(|io, request, _| {
            assert_eq!(request.len(), 63);
            assert_eq!(
                request.iter().copied().fold(9u8, u8::wrapping_add),
                255
            );
            let mut answer = vec![0; 64];
            answer[..7].copy_from_slice(&[9, request[0], request[1], 0, 1, 0, 6]);
            if request[..2] == [0x82, 1] {
                answer[7..13].copy_from_slice(&[0x11, 0, 0, 0, 0, 0x3c]);
            } else {
                let position_count = usize::from(request[5]) / 2;
                answer[6] = (position_count * 6) as u8;
                let range = 7..7 + position_count * 6;
                for (id, row) in request[7..7 + position_count * 2].iter().step_by(2)
                    .zip(answer[range].chunks_exact_mut(6)) {
                    row[1] = *id;
                    match request[..2] {
                        [0x83, 0] => row[5] = match *id {
                            43 => 4,
                            45 => 7,
                            105 => 100,
                            _ => 0,
                        },
                        [0x94, 5] => row[2..6].copy_from_slice(&[0x0b, 0xb8, 3, 0xe8]),
                        [0x94, 2] => {
                            let sweeps = io.writes.iter().filter(|(p, _)| p[..2] == [0x94, 2] && p[7..7 + position_count * 2].iter().step_by(2).any(|&i| i == 43)).count();
                            let raw: u16 = match (*id, sweeps) {
                                (43, 1) => 0x8000 | 2000,
                                (45, 1 | 2) => 1000,
                                _ => 3000,
                            };
                            row[2..4].copy_from_slice(&raw.to_be_bytes());
                        }
                        _ => panic!("unexpected BY write"),
                    }
                }
            }
            answer[63] = 255u8.wrapping_sub(answer[..63].iter().copied().fold(0, u8::wrapping_add));
            io.replies.push_back(answer);
            if request[..2] == [0x94, 2] && io.writes.iter().filter(|(p, _)| p[..2] == [0x94, 2] && p[7..7 + usize::from(p[5])].iter().step_by(2).any(|&i| i == 43)).count() == 3 {
                io.replies.push_back(vec![]);
            }
            Ok(())
        });
        let mut frames = Vec::new();
        addressed::drive(&mut session, (0x372e, 0x10c0), true, |frame| {
            frames.push((frame[4], frame[7]));
            Ok(())
        }).unwrap();
        assert!(frames.contains(&(0.5, 1.0)));
        assert!(frames.contains(&(0.0, 1.0)));
        assert_eq!(frames.last(), Some(&(0.0, 0.0)));
        assert!(session.writes.iter().any(|(packet, _)| packet[..2] == [0x83, 0]
            && packet[7..7 + usize::from(packet[5])].iter().step_by(2).any(|&id| id == 105)));
    }

    #[cfg(feature = "portable-hid-catalog")]
    #[test]
    fn mhub_restores_only_its_toggle_and_refuses_a_reboot_or_foreign_flash() {
        for (id, reset_armed, existing) in [
            ((0x41e4, 0x2103), false, false),
            ((0x41e4, 0x211a), true, false),
            ((0x41e4, 0x2132), false, true),
            ((0x3837, 0x3024), false, false),
            ((0x3837, 0x300d), false, false),
        ] {
            let handler = move |io: &mut Replay, request: &[u8], _: Output| {
                let mut answer = request.to_vec();
                answer[0] = 0xaa;
                let arm = id.0 == 0x3837 || id.1 == 0x2132;
                let offset = usize::from(request[5]) | (usize::from(request[6]) << 8)
                    | (usize::from(request[7]) << 16);
                let mut settings = vec![0; if arm { 8192 } else { 256 }];
                settings[0] = u8::from(reset_armed);
                settings[2..4].copy_from_slice(&[0xaa, 0xbb]);
                let flag_byte = io.writes.iter().rev()
                    .find(|(packet, _)| packet[1] == 6)
                    .map_or(if existing { 8 } else { 0 }, |(packet, _)| packet[8]);
                settings[7] = flag_byte;
                match request[1] {
                    3 => {
                        if matches!(id.1, 0x2132 | 0x3024) {
                            assert_eq!(&request[..8], &[0x55, 3, 0, 31, 31, 0, 0, 0]);
                            answer[8..10].copy_from_slice(&0x0116u16.to_le_bytes());
                            if id.1 == 0x2132 {
                                // The 31-byte device info returned by the Air III capture.
                                answer[10..39].copy_from_slice(b"Nov  8 2025,16:25:57GL8KH-PRO");
                            }
                        } else {
                            answer[8] = if id.1 == 0x300d { 0x22 } else { 0x18 };
                            answer[9] = 1;
                        }
                    }
                    4 | 0xe0 if offset == 0 || offset == 0x2a000 => {
                        answer[9] = 1;
                    }
                    5 | 0xe0 if offset < 256 || offset >= 0x2c000 => {
                        let start = if arm { offset - 0x2c000 } else { offset };
                        let count = usize::from(request[4]);
                        answer[8..8 + count].copy_from_slice(&settings[start..start + count]);
                    }
                    0xe0 => {
                        assert_eq!(id.1, 0x300d);
                        assert!((0x131f0..0x131f0 + 1952).contains(&offset));
                    }
                    6 => {
                        assert_eq!(offset, 7);
                        assert_eq!(request[4], 1);
                    }
                    _ => panic!("unexpected M HUB request"),
                }
                answer[3] = answer[5..8 + usize::from(answer[4])]
                    .iter().copied().fold(answer[4], u8::wrapping_add);
                io.replies.push_back(answer);
                let stream_ready = if arm { offset == 0x2a000 } else { request[1] == 4 };
                if stream_ready && flag_byte == 8 {
                    let count = io.writes.iter().filter(|(p, _)| if arm {
                        p[1] == 0xe0 && p[5..8] == [0, 0xa0, 2]
                    } else { p[1] == 4 }).count();
                    if count == if existing { 2 } else { 3 } {
                        for (key, depth) in [(4, 175u16), (7, 350), (4, 0)] {
                            let mut sample = vec![0; 64];
                            sample[..4].copy_from_slice(&[0xa0, 0x10, 0, key]);
                            sample[6..8].copy_from_slice(&depth.to_be_bytes());
                            sample[14..16].copy_from_slice(&350u16.to_be_bytes());
                            io.replies.push_back(sample);
                        }
                        io.replies.push_back(vec![]);
                    }
                }
                Ok(())
            };
            let mut session = Replay::new(handler);
            let mut frames = Vec::new();
            let result = mhub::drive(&mut session, &mut mhub::Activation::default(), mhub::model(id).unwrap(), |frame| {
                frames.push((frame[4], frame[7]));
                Ok(())
            });
            let writes: Vec<_> = session.writes.iter()
                .filter(|(packet, _)| packet[1] == 6).map(|(packet, _)| packet[8]).collect();
            if reset_armed || id.1 == 0x300d {
                assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
                assert!(frames.is_empty());
                assert!(writes.is_empty());
            } else {
                result.unwrap();
                assert_eq!(frames, [(0.5, 0.0), (0.5, 1.0), (0.0, 1.0), (0.0, 0.0)]);
                if existing { assert!(writes.is_empty()); } else { assert_eq!(writes, [8, 0]); }
            }
        }
        assert!(mhub::model((0x373b, 0x106d)).is_none());
    }

    #[cfg(feature = "portable-hid-catalog")]
    #[test]
    fn nano68_keeps_shared_access_read_only_and_restores_both_reviewed_versions() {
        let travel = |depth: u16| {
            let mut sample = vec![0; 64];
            sample[..4].copy_from_slice(&[0xa0, 0x10, 0, 4]);
            sample[6..8].copy_from_slice(&depth.to_be_bytes());
            sample[14..16].copy_from_slice(&350u16.to_be_bytes());
            sample
        };
        let mut shared = Replay::new(|_, _, _| panic!("shared Nano68 must never write"));
        shared.replies.extend([travel(175), vec![]]);
        let mut shared_depths = Vec::new();
        mhub::drive_nano68(&mut shared, &mut mhub::Activation::default(), false, |frame| { shared_depths.push(frame[4]); Ok(()) }).unwrap();
        assert_eq!(shared_depths, [0.5, 0.0]);

        for (version, stamp, accepted) in [
            (0x0108u16, b"Nov  8 2024,17:33:10".as_slice(), true),
            (0x0110, b"Apr  8 2025,15:17:01".as_slice(), true),
            (0x0110, b"Apr  8 2025,15:17:02".as_slice(), false),
        ] {
            let mut io = Replay::new(move |io, request, _| {
                let mut answer = request.to_vec();
                answer[0] = 0xaa;
                let offset = usize::from(request[5]);
                let count = usize::from(request[4]);
                let last = io.writes.iter().rev().find(|(packet, _)| packet[1] == 6);
                match request[1] {
                    3 => {
                        answer[8..10].copy_from_slice(&version.to_le_bytes());
                        answer[10..10 + stamp.len()].copy_from_slice(stamp);
                    }
                    5 if offset == 0 => {
                        answer[10..12].copy_from_slice(&[0xaa, 0xbb]);
                        answer[15] = last.map_or(0, |(packet, _)| packet[8]);
                    }
                    5 => (),
                    6 => assert_eq!((offset, count), (7, 1)),
                    _ => panic!("unexpected Nano68 command"),
                }
                let stream = last.is_some_and(|(packet, _)| packet[8] == 8) && request[1] == 5 && offset + count == 256;
                answer[3] = answer[5..8 + count].iter().copied().fold(answer[4], u8::wrapping_add);
                io.replies.push_back(answer);
                if stream {
                    io.replies.extend([travel(175), vec![]]);
                }
                Ok(())
            });
            let mut frames = Vec::new();
            let result = mhub::drive_nano68(&mut io, &mut mhub::Activation::default(), true, |frame| { frames.push(frame[4]); Ok(()) });
            let flags: Vec<_> = io.writes.iter().filter(|(packet, _)| packet[1] == 6)
                .map(|(packet, _)| packet[8]).collect();
            if accepted {
                result.unwrap();
                assert_eq!(flags, [8, 0]);
                assert_eq!(frames, [0.5, 0.0]);
            } else {
                assert!(result.is_err());
                assert!(flags.is_empty());
            }
        }
    }

    #[test]
    fn mad68_dual_controls_its_stream_and_pairs_independent_keys() {
        let mut io = Replay::new(|io, request, _| {
            let mut answer = vec![6];
            answer.extend_from_slice(request);
            answer[7] = 0x55;
            let position = usize::from(u16::from_le_bytes([request[1], request[2]]));
            let size = usize::from(request[3]);
            match request[0] {
                0x12 => answer[12] = 68,
                0x16 => {
                    let keys: Vec<u8> = (4..72).flat_map(|key| [0x10, 0, key]).collect();
                    answer[8..8 + size].copy_from_slice(&keys[position..position + size]);
                }
                0x36 => assert!(io.protected),
                _ => panic!("unexpected MAD68 Dual request"),
            }
            io.replies.push_back(answer);
            if request[0] == 0x36 && request[7] == 1 {
                for (id, value) in [(0, 1625u16), (3, 3250), (0, 0)] {
                    io.replies.push_back(vec![7, id, 0x40 | (value & 63) as u8]);
                    io.replies.push_back(vec![7, id, 0x40 | (value >> 6) as u8]);
                }
                io.replies.push_back(vec![]);
            }
            Ok(())
        });
        let mut values = Vec::new();
        mad68_dual::drive(&mut io, |frame| { values.push((frame[4], frame[7])); Ok(()) }).unwrap();
        assert_eq!(values, [(0.5, 0.0), (0.5, 1.0), (0.0, 1.0), (0.0, 0.0)]);
        assert_eq!(io.writes.last().unwrap().0[..8], [0x36, 0, 0, 1, 0x37, 0, 0, 0]);
        assert_eq!(io.writes.last().unwrap().0[..], mad68_dual::restore_report()[1..]);
        assert!(!io.protected);
    }

    #[cfg(feature = "portable-hid-catalog")]
    #[test]
    fn exact_mhub_writers_use_only_the_reviewed_builds_and_restore_projection_safe() {
        for (id, version, writable) in [
            (mhub::GT75_USB, 0x0108u16, true),
            (mhub::ACE68GT_USB, 0x0116, true),
            (mhub::ACE68GT_USB, 0x0117, false),
            (mhub::ACE60_USB, 0x0120, true),
        ] {
            let mut io = Replay::new(move |io, request, _| {
                let mut answer = request.to_vec();
                answer[0] = 0xaa;
                let start = usize::from(request[5]);
                let count = usize::from(request[4]);
                let last = io.writes.iter().rev().find(|(packet, _)| packet[1] == 6);
                match request[1] {
                    3 => {
                        answer[4] = 22;
                        answer[8..10].copy_from_slice(&version.to_le_bytes());
                        if id == mhub::ACE60_USB {
                            answer[10..30].copy_from_slice(b"Jan 10 2026,14:58:22");
                        }
                    }
                    4 => {
                        assert_eq!(count, 8);
                        answer[9] = 1;
                        answer[14..16].copy_from_slice(&[0xaa, 0xbb]);
                    }
                    5 if start == 0 => {
                        answer[10..12].copy_from_slice(&[0xaa, 0xbb]);
                        answer[15] = last.map_or(0, |(packet, _)| packet[8]);
                        if id != mhub::ACE60_USB {
                            answer[40] = io.writes.len() as u8;
                        }
                    }
                    5 => (),
                    6 => assert_eq!((start, count), (7, 1)),
                    _ => panic!("unrecognized exact M HUB request"),
                }
                let length = usize::from(answer[4]);
                answer[3] = answer[5..8 + length].iter().copied().fold(answer[4], u8::wrapping_add);
                let bases = io.writes.iter().filter(|(p, _)| p[1] == 4).count();
                let armed = if writable { request[1] == 4 && bases == 4 } else { request[1] == 3 };
                io.replies.push_back(answer);
                if armed {
                    let mut sample = vec![0; 64];
                    sample[..4].copy_from_slice(&[0xa0, 0x10, 0, 4]);
                    sample[6..8].copy_from_slice(&170u16.to_be_bytes());
                    sample[14..16].copy_from_slice(&340u16.to_be_bytes());
                    io.replies.extend([sample, vec![]]);
                }
                Ok(())
            });
            let mut frames = Vec::new();
            mhub::drive_extended(&mut io, &mut mhub::Activation::default(), true, id, |frame| { frames.push(frame[4]); Ok(()) }).unwrap();
            assert_eq!(frames, [0.5, 0.0]);
            let flags: Vec<_> = io.writes.iter().filter(|(packet, _)| packet[1] == 6).map(|(packet, _)| packet[8]).collect();
            if writable { assert_eq!(flags, [8, 0]); } else { assert!(flags.is_empty()); }
        }
    }

    fn k70_reply(request: &[u8], region: u32, firmware: u32, snapshots: usize) -> Vec<u8> {
        assert_eq!(request.len(), 256);
        assert_eq!(request[..2], [8, 2]);
        assert!(request[5..].iter().all(|&b| b == 0));
        let mut reply = vec![0; 256];
        reply[1] = 2;
        let (count, a, d) = match region {
            1 => (63, 10, 28),
            2 => (64, 10, 29),
            4 => (67, 11, 30),
            _ => panic!("test region"),
        };
        let value: u32 = match request[2] {
            0x11 => 0x1b1c,
            0x12 => 0x2b14,
            0x13 => firmware,
            0x41 => region,
            0xc6 | 0xc7 => {
                let mut words = vec![1000u16; count];
                match (request[2], request[4], snapshots) {
                    (0xc6, 2, _) => words.fill(2000),
                    (0xc6, 3, _) => {}
                    (0xc7, 0, 1) => {
                        words[a] = 2000;
                        words[d] = 2000;
                    }
                    (0xc7, 0, 2) => words[d] = 2000,
                    _ => return vec![],
                }
                for (bytes, word) in reply[3..].chunks_exact_mut(2).zip(words) {
                    bytes.copy_from_slice(&word.to_le_bytes());
                }
                return reply;
            }
            _ => panic!("unexpected K70 property"),
        };
        reply[3..7].copy_from_slice(&value.to_le_bytes());
        reply
    }

    #[test]
    fn k70_proves_firmware_and_reads_independent_keys_on_each_region() {
        for on_write in [
            (|wire: &mut Replay, request: &[u8], _| {
                let snapshots = wire.writes.iter().filter(|(r, _)| r[2] == 0xc7).count();
                wire.replies
                    .push_back(k70_reply(request, 1, 0x0036_0c01, snapshots));
                Ok(())
            }) as fn(&mut Replay, &[u8], Output) -> io::Result<()>,
            |wire, request, _| {
                let snapshots = wire.writes.iter().filter(|(r, _)| r[2] == 0xc7).count();
                wire.replies
                    .push_back(k70_reply(request, 2, 0x0036_0c01, snapshots));
                Ok(())
            },
            |wire, request, _| {
                let snapshots = wire.writes.iter().filter(|(r, _)| r[2] == 0xc7).count();
                wire.replies
                    .push_back(k70_reply(request, 4, 0x0036_0c01, snapshots));
                Ok(())
            },
        ] {
            let mut wire = Replay::new(on_write);
            let mut frames = vec![];
            k70::drive(&mut wire, |d| {
                frames.push((d[4], d[7]));
                Ok(())
            })
            .unwrap();
            assert_eq!(frames, [(1.0, 1.0), (0.0, 1.0), (0.0, 0.0)]);
            assert_eq!(
                wire.writes
                    .iter()
                    .map(|(r, _)| (r[2], r[4]))
                    .collect::<Vec<_>>(),
                [
                    (17, 0),
                    (18, 0),
                    (19, 0),
                    (65, 0),
                    (0xc6, 3),
                    (0xc6, 2),
                    (0xc6, 3),
                    (0xc7, 0),
                    (0xc7, 0),
                    (0xc7, 0)
                ]
            );
        }
    }

    #[test]
    fn k70_host_bridge_rejects_partial_frames_and_restarts_from_identity() {
        use std::ffi::{c_void, c_char};
        #[derive(Default)]
        struct Mock { reads: Vec<(u8,u8)>, frames: Vec<(f32,f32)>, region:u32, snapshots:usize }
        extern "C" fn read(ctx:*mut c_void, id:u8, sub:u8, dst:*mut u8)->bool {
            // SAFETY: this test owns the context and the session lends 257 bytes.
            let mock=unsafe{&mut *ctx.cast::<Mock>()};
            mock.reads.push((id,sub));
            mock.snapshots+=usize::from(id==0xc7);
            let mut request=[0;256];
            request[..5].copy_from_slice(&[8,2,id,0,sub]);
            let mut bytes=k70_reply(&request,mock.region,0x0036_0c01,mock.snapshots.min(2));
            if mock.snapshots==3 {bytes[255]=1;}
            if mock.snapshots>3 {return false;}
            unsafe{std::ptr::copy_nonoverlapping(bytes.as_ptr(),dst.add(1),256);}
            true
        }
        extern "C" fn log(_: *const c_char,_:u32,_:u32){}
        extern "C" fn frame(ctx:*mut c_void,region:u32,_:*const u16,d:*const f32,n:usize)->bool{
            let mock=unsafe{&mut *ctx.cast::<Mock>()};
            let (a,b)=match region{1=>(10,28),2=>(10,29),4=>(11,30),_=>return false};
            if n<=b || n>67{return false;}
            let values=unsafe{std::slice::from_raw_parts(d,n)};
            mock.frames.push((values[a],values[b]));
            true
        }
        for region in [1,2,4] {
            let mut mock=Mock{region,..Default::default()};
            let ctx=std::ptr::from_mut(&mut mock).cast();
            assert_eq!(crate::k70_session::halljoy_k70_run_v1(ctx,read,log,frame),0);
            assert_eq!(mock.frames,[(1.,1.),(0.,1.)]);
            assert_eq!(mock.reads,[(17,0),(18,0),(19,0),(65,0),(198,3),(198,2),(198,3),(199,0),(199,0),(199,0)]);
        }
    }

    #[test]
    fn k70_rejects_foreign_firmware_before_reading_calibration() {
        let mut wire = Replay::new(|wire, request, _| {
            wire.replies
                .push_back(k70_reply(request, 1, 0x0037_0c01, 0));
            Ok(())
        });
        let result = k70::drive(&mut wire, |_| panic!("unverified firmware published"));
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert_eq!(wire.writes.len(), 4);
    }

    fn drunkdeer_replay(wire: &mut Replay, request: &[u8], wide: bool) {
        assert_eq!(request.len(), 63);
        if request[0] == 0xa0 {
            let mut reply = vec![0; 64];
            reply[..4].copy_from_slice(&[4, 0xa0, 2, 0]);
            let signature = if wide { [11, 5, 4] } else { [11, 2, 3] };
            reply[5..8].copy_from_slice(&signature);
            wire.replies.push_back(reply);
            return;
        }
        let count = wire.writes.iter().filter(|(r, _)| r[0] != 0xa0).count();
        assert_eq!(&request[..3], &[if wide { 0xfd } else { 0xb6 }, 3, 1]);
        if count == 3 {
            wire.replies.push_back(vec![]);
            return;
        }
        let chunks = if wide { 5 } else { 3 };
        for chunk in (0..chunks).rev() {
            let mut packet = vec![0; 64];
            if wide {
                packet[..4].copy_from_slice(&[4, 0xfd, 6, chunk]);
                if chunk == 2 {
                    let a = if count == 1 { 330u16 } else { 0 };
                    packet[12..14].copy_from_slice(&a.to_le_bytes());
                    packet[16..18].copy_from_slice(&660u16.to_le_bytes());
                }
            } else {
                packet[..5].copy_from_slice(&[4, 0xb7, 0, 0, chunk]);
                if chunk == 1 {
                    packet[10] = if count == 1 { 100 } else { 0 };
                    packet[12] = 200;
                }
            }
            wire.replies.push_back(packet);
        }
    }

    #[test]
    fn drunkdeer_reassembles_and_clears_b7_and_fd() {
        for (product, writer) in [
            (
                0x2390,
                (|io: &mut Replay, r: &[u8], _| {
                    drunkdeer_replay(io, r, false);
                    Ok(())
                }) as fn(&mut Replay, &[u8], Output) -> io::Result<()>,
            ),
            (0x238f, |io, r, _| {
                drunkdeer_replay(io, r, true);
                Ok(())
            }),
        ] {
            let mut wire = Replay::new(writer);
            let mut frames = vec![];
            drunkdeer::drive(&mut wire, product, |d| {
                frames.push((d[4], d[7]));
                Ok(())
            })
            .unwrap();
            assert_eq!(frames, [(0.5, 1.0), (0.0, 1.0), (0.0, 0.0)]);
        }
        let mut wire = Replay::new(|wire, request, _| {
            assert_eq!(request[0], 0xa0);
            wire.replies.push_back(vec![0; 64]);
            Ok(())
        });
        let result = drunkdeer::drive(&mut wire, 0x2387, |_| {
            panic!("foreign USB device published")
        });
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(wire.writes.len(), 1);
    }

    #[test]
    fn apex_legacy_holds_keys_until_a_complete_five_bank_snapshot() {
        let mut wire = Replay::new(|wire, request, mode| {
            assert_eq!(request.len(), 64);
            assert!(mode == Output::Interrupt);
            let mut answer = vec![0; 64];
            match request[0] {
                0x90 => answer[..7].copy_from_slice(b"4.16.8\0"),
                0xda => {
                    let count = usize::from(request[1]);
                    for (i, record) in answer[..count * 5].chunks_exact_mut(5).enumerate() {
                        record[0] = request[2 + i * 5];
                        record[1..3].copy_from_slice(&2000u16.to_le_bytes());
                        record[3..5].copy_from_slice(&1000u16.to_le_bytes());
                    }
                }
                0xd7 => {
                    let frame = wire
                        .writes
                        .iter()
                        .filter(|(r, _)| r[..2] == [0xd7, 1])
                        .count();
                    for sample in answer[28..56].chunks_exact_mut(2) {
                        sample.copy_from_slice(&1000u16.to_le_bytes());
                    }
                    if request[1] == 3 {
                        if frame == 1 {
                            answer[30..32].copy_from_slice(&1500u16.to_le_bytes()); // A
                        }
                        answer[34..36].copy_from_slice(&2000u16.to_le_bytes()); // D
                    }
                    if request[1] == 5 && frame == 3 {
                        answer[63] = 1;
                    }
                }
                _ => panic!("unexpected Apex command"),
            }
            wire.replies.push_back(answer);
            Ok(())
        });
        let mut frames = vec![];
        let error = steelseries::Model::Legacy.drive(&mut wire, |d| {
            frames.push((d[4], d[7]));
            Ok(())
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(frames, [(0.5, 1.0), (0.0, 1.0), (0.0, 0.0)]);
    }

    fn apex_mini_wire(wire: &mut Replay, request: &[u8], radio: bool) {
        let mut reply = vec![0; 64];
        match request[0] {
            0x90 | 0xd0 => reply[..7].copy_from_slice(b"3.24.1\0"),
            0xb4 | 0xf4 => assert_eq!(request[0], if radio { 0xf4 } else { 0xb4 }),
            5 | 0x45 => {
                assert_eq!(request[0], if radio { 0x45 } else { 5 });
                let count = usize::from(request[2]);
                let offset = usize::from(request[3]);
                match request[1] {
                    0x90 => reply[..7].copy_from_slice(b"3.24.1\0"),
                    0xb1 => {
                        reply[..4].copy_from_slice(&[0xb1, count as u8, offset as u8, 0]);
                        for pair in reply[4..].chunks_exact_mut(4).take(count) {
                            pair[..2].copy_from_slice(&1000u16.to_le_bytes());
                            pair[2..].copy_from_slice(&2000u16.to_le_bytes());
                        }
                    }
                    0xa2 => {
                        let frame = wire.writes.iter().filter(|(p, _)| p[1] == 0xa2 && p[3] == 0).count();
                        if frame == 3 && offset == 32 {
                            wire.replies.push_back(if radio {
                                let mut status = vec![0; 64];
                                status[..2].copy_from_slice(&[0x40, 0x0a]);
                                status
                            } else { vec![] });
                            return;
                        }
                        for (i, sample) in reply.chunks_exact_mut(2).take(count).enumerate() {
                            let raw: u16 = match (offset + i, frame) {
                                (29, 1) => 1500,
                                (31, 1 | 2) => 2000,
                                _ => 1000,
                            };
                            sample.copy_from_slice(&raw.to_le_bytes());
                        }
                    }
                    _ => panic!("unexpected STM command"),
                }
            }
            _ => panic!("unexpected Mini command"),
        }
        wire.replies.push_back(reply);
    }

    #[test]
    fn apex_mini_usb_and_radio_prove_and_neutralize_complete_frames() {
        for (model, on_write) in [
            (steelseries::Model::MiniUsb, (|wire: &mut Replay, p: &[u8], _| {
                apex_mini_wire(wire, p, false);
                Ok(())
            }) as fn(&mut Replay, &[u8], Output) -> io::Result<()>),
            (steelseries::Model::MiniRadio, |wire, p, _| {
                apex_mini_wire(wire, p, true);
                Ok(())
            }),
        ] {
            let mut wire = Replay::new(on_write);
            let mut frames = vec![];
            let result = model.drive(&mut wire, |d| {
                frames.push((d[4], d[7]));
                Ok(())
            });
            assert_eq!(frames, [(0.5, 1.0), (0.0, 1.0), (0.0, 0.0)]);
            if model == steelseries::Model::MiniRadio {
                assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
                assert_eq!(wire.writes[0].0[0], 0x90);
                assert_eq!(wire.writes.last().unwrap().0[0], 0x45);
            } else {
                result.unwrap();
                assert_eq!(wire.writes[0].0[0], 0xd0);
            }
        }
        assert_eq!(steelseries::Model::MiniUsb.feature_payload(), 641);
        assert_eq!(steelseries::Model::TklGen3.feature_payload(), 644);
    }

    #[test]
    fn apex_gen3_validates_pages_calibration_and_operating_window() {
        let mut wire = Replay::new(|wire, request, _| {
            let command = request[0];
            let mut reply = vec![0; 64];
            reply[0] = command;
            match command {
                0x90 => reply[2..9].copy_from_slice(b"1.19.7\0"),
                0xf2 => reply[2] = 2,
                0xf5 => reply[2] = 3,
                0xf3 if request[1] == 0x51 => {
                    let count = usize::from(request[3]);
                    reply[2..5].copy_from_slice(&[0x51, 0, count as u8]);
                    for (answers, sent) in reply[5..].chunks_exact_mut(5).zip(request[4..].chunks_exact(5)).take(count) {
                        answers[0] = sent[0];
                        answers[1..3].copy_from_slice(&2000u16.to_le_bytes());
                        answers[3..5].copy_from_slice(&1000u16.to_le_bytes());
                    }
                }
                0xf3 => {
                    assert_eq!(request[1], 0x50);
                    let count = usize::from(request[2]);
                    let frame = wire.writes.iter().filter(|(p, _)| p[..4] == [0xf3, 0x50, 20, 53]).count();
                    reply[2..4].copy_from_slice(&[0x50, count as u8]);
                    for (answers, sent) in reply[4..].chunks_exact_mut(3).zip(request[3..].chunks_exact(3)).take(count) {
                        let raw: u16 = match (frame, sent[0]) {
                            (1, 4) => 1500,
                            (1 | 2, 7) => 2000,
                            (3, 7) => 3971,
                            _ => 1000,
                        };
                        answers[0] = sent[0];
                        answers[1..3].copy_from_slice(&raw.to_le_bytes());
                    }
                }
                _ => panic!("unexpected Gen 3 request"),
            }
            wire.replies.push_back(reply);
            Ok(())
        });
        let mut frames = vec![];
        let error = steelseries::Model::TklGen3.drive(&mut wire, |d| {
            frames.push((d[4], d[7]));
            Ok(())
        }).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(frames, [(0.5, 1.0), (0.0, 1.0), (0.0, 0.0)]);
    }

    use crate::qualification::matrix::rm6x21_response;

    fn rm_wire(refresh: bool) -> Replay {
        Replay::new(move |wire, request, _| {
            let op = request[2];
            let payload = match op {
                1 => {
                    let mut payload = vec![0; 60];
                    payload[1..5].copy_from_slice(&0x0a02_1902u32.to_le_bytes());
                    payload[8] = 16;
                    payload[25] = 16;
                    payload[26..36].copy_from_slice(b"App V1.1.6");
                    payload[42] = 16;
                    payload[43..50].copy_from_slice(b"Feb  4 ");
                    payload[59] = 255;
                    payload
                }
                0 => vec![0, 0x25, 10, 10, 0, 0x48, 0x0d],
                0x2b => {
                    let row = request[5];
                    let mut payload = vec![0; 45];
                    payload[1] = row;
                    payload[23] = row + 1;
                    if row == 0 { payload[2] = 4; }
                    if row == 2 { payload[24] = 7; payload[25] = 1; }
                    payload
                }
                0x23 => {
                    let mut payload = request[4..61].to_vec();
                    for entry in payload[1..].chunks_exact_mut(4) {
                        let function = match entry[0] {
                            1 => 0xf001u16,
                            4 if refresh && wire.now() >= Duration::from_secs(2) => 26,
                            key => u16::from(key),
                        };
                        entry[2..].copy_from_slice(&function.to_le_bytes());
                    }
                    payload
                }
                0x12 => {
                    let frame = wire.writes.iter().filter(|(r, _)| r[2] == 0x12 && r[5] == 1).count();
                    let mut payload = vec![0; 128];
                    payload[1] = 2;
                    let raw: u16 = match (frame, request[5]) {
                        (1, 1) => 1700,
                        (1 | 2, 2) => 3400,
                        _ => 0,
                    };
                    payload[2..4].copy_from_slice(&raw.to_le_bytes());
                    if refresh && frame == 1 && request[5] == 2 {
                        wire.wait(Duration::from_secs(2));
                    }
                    if frame == 3 && request[5] == 2 {
                        wire.replies.push_back(rm6x21_response(op, &payload).remove(0));
                        return Ok(());
                    }
                    payload
                }
                _ => panic!("unexpected RM command"),
            };
            wire.replies.extend(rm6x21_response(op, &payload));
            Ok(())
        })
    }

    #[test]
    fn rm_position_stream_refreshes_held_key_without_double_publication() {
        let mut wire = rm_wire(true);
        let mut frames = vec![];
        let mut maps = vec![];
        let id = rm6x21::board((0x1ca2, 0x1902));
        let result = rm6x21::drive_with_layout(&mut wire, id, |map| {
            maps.push(map.to_vec());
            true
        }, |d| {
            frames.push((d[4], d[7], d[26]));
            Ok(())
        });
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(maps, [vec![(4,4),(7,7),(0x409,0x409)], vec![(4,26),(7,7),(0x409,0x409)]]);
        assert_eq!(frames, [(0.5,1.0,0.0), (0.5,1.0,0.0), (0.0,1.0,0.0), (0.0,0.0,0.0)]);
    }

    #[test]
    fn gamma_gk8440_wired_two_pages_and_disconnect() {
        use crate::aula::round::GAMMA_FACTORY;
        let board = rm6x21::board((0x1ca4, 0x0101));
        assert_eq!(board, Some(0x02040101));
        assert_eq!(rm6x21::layout(board.unwrap()), Some("Dark Project ALU87B Gamma ANSI"));
        assert_eq!(rm6x21::board((0x1ca4, 0x0102)), None);
        for version in [6, 7] {
            let mut wire = Replay::new(move |wire, req, _| {
                let op = req[2];
                let payload = match op {
                    1 => {
                        let mut p = vec![0; 60];
                        p[1..5].copy_from_slice(&0x02040101u32.to_le_bytes());
                        for i in [8, 25, 42] { p[i] = 16; }
                        p[26..36].copy_from_slice(format!("App V1.0.{version}").as_bytes());
                        p[59] = 255;
                        p
                    }
                    0 => vec![0, 37, 100, 100, 0, 116, 14],
                    0x2b => {
                        let mut p = vec![0];
                        for row in [req[5], req[6]] {
                            p.push(row);
                            let start = usize::from(row) * 21;
                            p.extend_from_slice(&GAMMA_FACTORY[start..start + 21]);
                        }
                        p
                    }
                    0x23 => {
                        let mut p = req[4..61].to_vec();
                        for entry in p[1..].chunks_exact_mut(4) {
                            let code = match (version, entry[0]) {
                                (6, _) => 0u16,
                                (_, 1) => 0xf001,
                                (_, 26) => 7,
                                (_, key) => u16::from(key),
                            };
                            entry[2..].copy_from_slice(&code.to_le_bytes());
                        }
                        p
                    }
                    0x12 => {
                        let frame = wire.writes.iter().filter(|(r, _)| r[2] == 18 && r[5] == 1).count();
                        if req[5] == 1 {
                            // Each simulated IN report costs 1 ms. Advance the clock once
                            // to force a live map refresh with no additional idle time.
                            let prior = (frame - 1) as u64;
                            let refresh = version == 7 && prior > 0;
                            let batches = if refresh { prior.min(14) } else { 0 };
                            let elapsed = if refresh { 2000 } else { 0 };
                            assert_eq!(wire.now(), Duration::from_millis(19 + prior * 6 + elapsed + batches));
                            if version == 7 && frame == 1 {
                                wire.wait(Duration::from_secs(2));
                            }
                        }
                        let mut p = vec![0, 2];
                        for i in 0..63 {
                            let slot = 63 * usize::from(req[5] - 1) + i;
                            let raw: u16 = match (frame, slot) {
                                (1, 44) => 100,
                                (1 | 2, 66) => 1850,
                                (1, 111 | 116 | 121) => 3700,
                                _ => 0,
                            };
                            p.extend_from_slice(&raw.to_le_bytes());
                        }
                        let disconnect = if version == 7 { 16 } else { 3 };
                        if frame == disconnect && req[5] == 2 {
                            wire.replies.push_back(rm6x21_response(op, &p).remove(0));
                            return Ok(());
                        }
                        p
                    }
                    _ => panic!("unexpected command"),
                };
                wire.replies.extend(rm6x21_response(op, &payload));
                Ok(())
            });
            let mut frames = vec![];
            let result = rm6x21::drive_with_layout(&mut wire, board, |map| {
                assert_eq!(map.len(), 87);
                assert!(map.contains(&(26, if version == 6 { 26 } else { 7 })));
                true
            }, |depth| {
                frames.push([depth[26], depth[7], depth[44], depth[0x409], depth[79]]);
                Ok(())
            });
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
            assert_eq!(frames, [[100.0/3700.0, 0.5, 1.0, 1.0, 1.0],
                                [0.0, 0.5, 0.0, 0.0, 0.0], [0.0; 5]]);
        }
    }

    #[test]
    fn rm6x21_proves_board_and_whole_matrix_before_updating() {
        let mut wire = rm_wire(false);
        let mut frames = vec![];
        assert_eq!(rm6x21::drive(&mut wire, rm6x21::board((0x1ca2, 0x1902)), |d| {
            frames.push((d[4], d[7]));
            Ok(())
        }).unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(frames, [(0.5, 1.0), (0.0, 1.0), (0.0, 0.0)]);

        let mut wrong = Replay::new(|wire, _, _| {
            wire.replies.extend(rm6x21_response(1, &[0; 60]));
            Ok(())
        });
        assert!(rm6x21::drive(&mut wrong, Some(0x0a02_1902), |_| panic!("unexpected depth")).is_err());
        assert_eq!(wrong.writes.len(), 1);
    }

    fn vanguard_wire(wire: &mut Replay, request: &[u8], firmware: u32) -> io::Result<()> {
        assert_eq!(request.len(), 1024);
        let mut reply = vec![0; 1024];
        reply[2..4].copy_from_slice(&request[2..4]);
        let dir = [0x5b, 0xab, 2, 0, 0xca, 0, 0x4b, 0];
        let switches = [0x67, 0, 1, 4, 0, 20, 0];
        match request[3] {
            27 => {
                reply[5..9].copy_from_slice(&request[5..9]);
                reply[9] = if request[4] == 1 { 7 } else { request[9] };
            }
            13 => assert!(matches!((request[4], request[5]), (0, 0x11) | (1, 0x4b))),
            9 => {
                let bytes = if request[4] == 0 { dir.len() } else { switches.len() } as u32;
                reply[7..11].copy_from_slice(&bytes.to_le_bytes());
            }
            8 if request[4] == 0 => reply[5..5 + dir.len()].copy_from_slice(&dir),
            8 => reply[5..5 + switches.len()].copy_from_slice(&switches),
            5 => assert_eq!(&request[4..6], &[1, 0]), // Directory handle only.
            2 => match u16::from_le_bytes([request[4], request[5]]) {
                0x11 => reply[5..7].copy_from_slice(&0x1b1cu16.to_le_bytes()),
                0x12 => reply[5..7].copy_from_slice(&0x2b0eu16.to_le_bytes()),
                0x13 => reply[5..9].copy_from_slice(&firmware.to_le_bytes()),
                0x105 => reply[5..7].copy_from_slice(&0x0501u16.to_le_bytes()),
                0x41 => reply[5] = 1,
                0xc6 => {
                    let adc: u16 = match request[6] {
                        5 => 1200,
                        6 => 2200,
                        _ => panic!("factory calibration used with saved directory"),
                    };
                    for sample in reply[3..].chunks_exact_mut(2).take(98) {
                        sample.copy_from_slice(&adc.to_le_bytes());
                    }
                }
                0xc7 => {
                    let frame = wire.writes.iter().filter(|(p, _)| p[3..5] == [2, 0xc7]).count();
                    if frame == 3 {
                        wire.replies.push_back(vec![]);
                        return Ok(());
                    }
                    for (i, sample) in reply[5..].chunks_exact_mut(2).take(98).enumerate() {
                        let adc: u16 = if (i == 78 && frame == 1) || i == 88 { 1100 } else { 2200 };
                        sample.copy_from_slice(&adc.to_le_bytes());
                    }
                }
                _ => panic!("unexpected Vanguard property"),
            },
            _ => panic!("unexpected Vanguard opcode"),
        }
        wire.replies.push_back(reply);
        Ok(())
    }

    #[test]
    fn vanguard_host_bridge_cleans_up_after_bad_version_and_failed_read() {
        use crate::vanguard_session::*;
        use std::ffi::c_void;
        extern "C" fn exchange(ctx:*mut c_void,tx:*const u8,rx:*mut u8,cal:bool,cleanup:bool)->bool{
            // SAFETY: session passes two separate PAYLOAD buffers for the call.
            let wire=unsafe{&mut *ctx.cast::<Replay>()};
            let request=unsafe{std::slice::from_raw_parts(tx,1024)};
            if cal!=(request[3..5]==[2,0xc6]) || cleanup!=(request[3..5]==[27,2]){return false;}
            if wire.write(request,Output::Interrupt).is_err(){return false;}
            let Some(reply)=wire.replies.pop_front() else{return false;};
            if reply.len()!=1024{return false;}
            unsafe{std::ptr::copy_nonoverlapping(reply.as_ptr(),rx,1024);}
            true
        }
        extern "C" fn stage(_: *mut c_void,_:u32){}
        for valid in [true,false] {
            let mut wire=if valid {
                Replay::new(|io,r,_|vanguard_wire(io,r,0x00ab_0802))
            } else {
                Replay::new(|io,r,_|vanguard_wire(io,r,0x00ac_0802))
            };
            let mut info=Evidence::default();
            let ptr=halljoy_vanguard_open_v1(std::ptr::from_mut(&mut wire).cast(),exchange,stage,123,&mut info);
            let mut output=[0.;100];
            let mut raw=[0;100];
            let mut frames=vec![];
            // SAFETY: samples and close are sequential, close consumes this owner once.
            while halljoy_vanguard_sample_v1(unsafe{&mut *ptr},&mut output,&mut raw,&mut info) {
                frames.push((output[78],output[88]));
            }
            assert!(unsafe{halljoy_vanguard_close_v1(ptr,&mut info)});
            if valid {assert_eq!(frames,[(1.,1.),(0.,1.)]);} else {assert!(frames.is_empty());}
            let sessions:Vec<_>=wire.writes.iter().filter(|(r,_)|r[3]==27).map(|(r,_)|(r[4],r[5..9].to_vec())).collect();
            assert_eq!(sessions.len(),if valid{4}else{2});
            for pair in sessions.chunks_exact(2){
                assert_eq!((pair[0].0,pair[1].0),(1,2));
                assert_eq!(pair[0].1,pair[1].1);
            }
        }
    }

    #[test]
    fn vanguard_validates_saved_calibration_and_closes_only_its_session() {
        let mut wire = Replay::new(|io, request, _| vanguard_wire(io, request, 0x00ab_0802));
        let mut frames = vec![];
        vanguard::drive(&mut wire, |d| {
            frames.push((d[4], d[7]));
            Ok(())
        }).unwrap();
        assert_eq!(frames, [(1.0, 1.0), (0.0, 1.0), (0.0, 0.0)]);
        assert_eq!(wire.writes.last().unwrap().0[3..5], [27, 2]);
        assert!(wire.staged.as_ref().is_some_and(|(preset, _)| preset.starts_with("Corsair VANGUARD PRO 96 ")));
        let opened = wire.writes.iter().filter(|(p, _)| p[3..5] == [27, 1]).count();
        let closed = wire.writes.iter().filter(|(p, _)| p[3..5] == [27, 2]).count();
        assert_eq!((opened, closed), (2, 2));

        let mut wrong = Replay::new(|io, request, _| vanguard_wire(io, request, 0x00ac_0802));
        assert!(vanguard::drive(&mut wrong, |_| panic!("unreviewed firmware")).is_err());
        assert!(wrong.writes.iter().all(|(p, _)| matches!(p[3], 2 | 27)));
        assert_eq!(wrong.writes.last().unwrap().0[3..5], [27, 2]);
    }

    fn he80_identity(product: u16) -> Vec<u8> {
        let mut reply = vec![0; 64];
        reply[..3].copy_from_slice(&[0x55, 0x10, 48]);
        reply[12..14].copy_from_slice(&0x0c45u16.to_le_bytes());
        reply[14..16].copy_from_slice(&product.to_le_bytes());
        reply
    }

    #[test]
    fn he80_proves_control_path_and_stops_its_temporary_subscription() {
        let mut wire = Replay::new(|wire, request, mode| {
            match request[1] {
                0x10 if mode == Output::Control => wire.replies.push_back(he80_identity(0x8092)),
                0x10 => {}
                0x66 => {
                    assert!(mode == Output::Control);
                    for (slot, travel) in [(49, 170u16), (51, 340), (49, 0)] {
                        let mut report = vec![0; 64];
                        report[..3].copy_from_slice(&[0x55, 0xfb, slot]);
                        report[10..12].copy_from_slice(&travel.to_le_bytes());
                        report[12] = 34;
                        wire.replies.push_back(report);
                    }
                    wire.replies.push_back(vec![]);
                }
                0x67 => assert!(mode == Output::Control),
                _ => panic!("unexpected HE80 command"),
            }
            Ok(())
        });
        let mut frames = vec![];
        drive_he80(&mut wire, |d| {
            frames.push((d[4], d[7]));
            Ok(())
        })
        .unwrap();
        assert_eq!(frames, [(0.5, 0.0), (0.5, 1.0), (0.0, 1.0), (0.0, 0.0)]);
        assert_eq!(
            wire.writes.iter().map(|(r, _)| r[1]).collect::<Vec<_>>(),
            [0x10, 0x10, 0x66, 0x67]
        );
    }

    #[test]
    fn bk_x68_uses_its_own_slots_releases_and_stops() {
        let mut wire = Replay::new(|wire, request, _| {
            assert_eq!(request[6], u8::from(request[1] == 0x10));
            match request[1] {
                0x10 => wire.replies.push_back(he80_identity(0x80cc)),
                0x66 => {
                    for (slot, travel) in [(16, 300u16), (34, 127), (106, 340), (34, 0)] {
                        let mut report = vec![0; 64];
                        report[..3].copy_from_slice(&[0x55, 0xfb, slot]);
                        report[10..12].copy_from_slice(&travel.to_le_bytes());
                        report[12] = if travel == 0 { 0 } else { 34 };
                        wire.replies.push_back(report);
                    }
                    wire.replies.push_back(vec![]);
                }
                0x67 => {}
                _ => panic!("unexpected BK-X68 command"),
            }
            Ok(())
        });
        let mut frames = vec![];
        drive_bk_x68(&mut wire, |d| {
            frames.push((d[26], d[76]));
            Ok(())
        }).unwrap();
        let partial = 127.0 / 340.0;
        assert_eq!(frames, [(partial, 0.0), (partial, 1.0), (0.0, 1.0), (0.0, 0.0)]);
        assert_eq!(wire.writes.iter().map(|(r, _)| r[1]).collect::<Vec<_>>(), [0x10, 0x66, 0x67]);
        let mut other = Replay::new(|wire, _, _| {
            wire.replies.push_back(he80_identity(0x8092));
            Ok(())
        });
        assert!(drive_bk_x68(&mut other, |_| panic!("foreign product")).is_err());
        assert_eq!(other.writes.len(), 1);
    }

    #[test]
    fn bk_x68_silence_preserves_two_keys_until_release_or_disconnect() {
        let mut wire = Replay::new(|wire, request, _| {
            match request[1] {
                0x10 => wire.replies.push_back(he80_identity(0x80cc)),
                0x66 => {
                    for (slot, travel, waits) in [
                        (34, 0u16, 0), (34, 127, 0), (49, 170, 9),
                        (49, 170, 400), (49, 0, 0), (34, 128, 200),
                    ] {
                        let mut report = vec![0; 64];
                        report[..3].copy_from_slice(&[0x55, 0xfb, slot]);
                        report[10..12].copy_from_slice(&travel.to_le_bytes());
                        report[12] = 34;
                        wire.replies.push_back(report);
                        wire.read_steps.push_back(Ok(waits));
                    }
                    wire.read_steps.push_back(Err(io::ErrorKind::UnexpectedEof.into()));
                }
                0x67 => {}
                _ => panic!("unexpected BK-X68 command"),
            }
            Ok(())
        });
        let mut frames = vec![];
        let error = drive_bk_x68(&mut wire, |frame| {
            frames.push((frame[26], frame[4]));
            Ok(())
        }).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
        let a = 127.0 / 340.0;
        assert_eq!(frames, [
            (0.0, 0.0), (a, 0.0), (a, 0.5), (a, 0.0), (128.0 / 340.0, 0.0), (0.0, 0.0)
        ]);
        assert!(wire.now() > Duration::from_secs(15));
        assert_eq!(wire.writes.last().unwrap().0[1], 0x67);
    }

    #[test]
    fn he80_rejects_foreign_product_and_disables_after_an_uncertain_start() {
        let mut foreign = Replay::new(|wire, _, _| {
            wire.replies.push_back(he80_identity(0x8090));
            Ok(())
        });
        assert_eq!(
            drive_he80(&mut foreign, |_| panic!("foreign HE80"))
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(foreign.writes.len(), 1);
        let mut uncertain = Replay::new(|wire, request, _| {
            match request[1] {
                0x10 => wire.replies.push_back(he80_identity(0x8092)),
                0x66 => return Err(io::ErrorKind::TimedOut.into()),
                0x67 => {}
                _ => panic!("unexpected request"),
            }
            Ok(())
        });
        assert_eq!(
            drive_he80(&mut uncertain, |_| panic!("unproved depth"))
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
        assert_eq!(uncertain.writes.last().unwrap().0[1], 0x67);
    }

    #[test]
    fn mini60_reads_the_entire_map_and_cleans_up_its_stream() {
        let mut wire = Replay::new(|wire, request, output| {
            assert!(output == Output::Interrupt);
            let mut answer = vec![0; 64];
            answer[..5].copy_from_slice(&[0x55, request[1], request[2], request[3], request[4]]);
            match request[1] {
                0x10 => {
                    answer[12..14].copy_from_slice(&0x0c45u16.to_le_bytes());
                    answer[14..16].copy_from_slice(&0x80a2u16.to_le_bytes());
                    answer[20..22].copy_from_slice(&0x0166u16.to_le_bytes());
                    wire.replies.push_back(answer);
                }
                0x12 => {
                    let offset = usize::from(u16::from_le_bytes([request[3], request[4]]));
                    let length = usize::from(request[2]);
                    assert_eq!(request[6] != 0, offset + length == 512);
                    if offset == 168 {
                        answer[36..40].copy_from_slice(&[2, 0, 26, 0]); // Physical A emits W.
                    }
                    wire.replies.push_back(answer);
                }
                0x66 => {
                    for (slot, travel) in [(49, 170u16), (51, 340), (49, 0)] {
                        let mut report = vec![0; 64];
                        report[..3].copy_from_slice(&[0x55, 0xfb, slot]);
                        report[10..12].copy_from_slice(&travel.to_le_bytes());
                        report[12] = 34;
                        wire.replies.push_back(report);
                    }
                    wire.replies.push_back(vec![]);
                }
                0x67 => {}
                _ => panic!("unexpected MINI60 command"),
            }
            Ok(())
        });
        let mut frames = vec![];
        mini60::drive(&mut wire, 0x80a2, true, |d| {
            frames.push((d[4], d[26], d[7]));
            Ok(())
        })
        .unwrap();
        assert_eq!(
            frames,
            [
                (0.0, 0.5, 0.0),
                (0.0, 0.5, 1.0),
                (0.0, 0.0, 1.0),
                (0.0, 0.0, 0.0),
            ]
        );
        assert_eq!(wire.writes.iter().filter(|(r, _)| r[1] == 0x12).count(), 10);
        assert_eq!(wire.writes.last().unwrap().0[1], 0x67);
        assert!(mini60::name(0x80b1).is_none());
    }

    #[test]
    fn hero_matches_requested_positions_and_releases_the_key_on_exit() {
        crate::qualification::check_hero().unwrap();
    }

    #[test]
    fn nd75_requires_control_proof_and_releases_keys_independently() {
        let mut wire = Replay::new(|wire, request, mode| {
            match (request[0], request[5]) {
                (0x0d, 0) if mode == Output::Interrupt => {}
                (0x0d, 0) => {
                    let info = b"M484,0,0,0,X86HERGB,V1.01";
                    let mut answer = vec![0; 64];
                    answer[..2].copy_from_slice(&[1, 0x0d]);
                    answer[5] = (5 + info.len()) as u8;
                    answer[6..6 + info.len()].copy_from_slice(info);
                    wire.replies.push_back(answer);
                }
                (0x21, action) => {
                    assert!(mode == Output::Control);
                    assert_eq!(request[4], 0x18);
                    if action == 4 {
                        let mut answer = vec![0; 64];
                        answer[..8].copy_from_slice(&[1, 0x21, 0, 0, 0, 2, 4, 40]);
                        wire.replies.push_back(answer);
                    } else if action == 2 {
                        assert_ne!(request[8] & (1 << 3), 0);
                        for (column, travel) in [(2, 20), (4, 40), (2, 41), (2, 0)] {
                            let mut answer = vec![0; 64];
                            answer[..10]
                                .copy_from_slice(&[1, 0x21, 0, 0, 0, 3, 1, 3, column, travel]);
                            wire.replies.push_back(answer);
                        }
                        wire.replies.push_back(vec![]);
                    } else {
                        assert_eq!(action, 3);
                    }
                }
                _ => panic!("unexpected ND75 command"),
            }
            Ok(())
        });
        let mut states = vec![];
        witmod::drive(&mut wire, (0x0416, 0x7372), |d| {
            states.push((d[4], d[7]));
            Ok(())
        })
        .unwrap();
        assert_eq!(states, [(0.5, 0.0), (0.5, 1.0), (0.0, 1.0), (0.0, 0.0)]);
        assert_eq!(wire.writes.last().unwrap().0[..6], [0x21, 0, 0, 0, 0x18, 3]);
    }

    fn sayo_packet(echo: u8, command: u8, index: u8, payload: &[u8]) -> Vec<u8> {
        let mut packet = vec![0; 64];
        packet[..8].copy_from_slice(&[
            0x22,
            echo,
            0,
            0,
            (payload.len() + 4) as u8,
            0,
            command,
            index,
        ]);
        packet[8..8 + payload.len()].copy_from_slice(payload);
        let checksum = packet.chunks_exact(2).fold(0u16, |sum, word| {
            sum.wrapping_add(u16::from_le_bytes([word[0], word[1]]))
        });
        packet[2..4].copy_from_slice(&checksum.to_le_bytes());
        packet
    }

    #[test]
    fn sayo_identity_and_each_key_readback_are_independent_of_physical_travel() {
        for model in [9, 8] {
            let mut wire = Replay::new(move |wire, req, _| {
                let packet = match (req[0], req[5]) {
                    (0x13, 0) => sayo_packet(0x13, 0, 0, &[model, 0, 0, 0]),
                    (0x13, 0x10) => {
                        let i = req[6];
                        let mut key = [0; 56];
                        key[0] = 1;
                        for (offset, value) in [(4, 1000 + u16::from(i)*2000), (6, 3000), (8, 1800), (10, 1800)] {
                            key[offset..offset+2].copy_from_slice(&value.to_le_bytes());
                        }
                        key[21] = if i == 2 { 0 } else { 4 };
                        sayo_packet(0x13, 0x10, i, &key)
                    }
                    (0x12, 0x15) => {
                        if wire.writes.iter().filter(|(p,_)| p[0] == 0x12).count() > 1 {
                            Vec::new()
                        } else { sayo_packet(0x12, 0x15, 1, &[0xd0,7,0xa0,15,0xd0,7]) }
                    }
                    _ => panic!("unexpected query"),
                };
                wire.replies.push_back(packet);
                Ok(())
            });
            wire.accept_map = true;
            let mut frames = vec![];
            drive_sayo(&mut wire, 9, |data| { frames.push(*data); Ok(()) }).unwrap();
            assert_eq!(frames.len(), 2);
            assert_eq!(frames[0][29], 0.5);
            assert_eq!(frames[0][27], 1.0);
            assert_eq!(frames[1], [0.0; KEY_COUNT]);
            if model != 9 {
                assert!(wire.staged.is_none());
                assert_eq!(frames[0][0x470], 0.0);
                continue;
            }
            let (name, map) = wire.staged.unwrap();
            assert_eq!(name, "SayoDevice O3C ANSI");
            assert_eq!(map, [(0x470, 4), (0x471, 4), (0x472, 0)]);
            let active = crate::verified_layout::remap_depths(&frames[0], &map);
            assert_eq!(&active[0x470..=0x472], &[0.5, 1.0, 0.5]);
            assert_eq!(active[4], 1.0);
            assert_eq!(active[29], 0.0);
            assert_eq!(active[6], 0.0);
        }
    }

    #[test]
    fn sayo_config_loss_uses_factory_keys_and_depth_proves_the_three_positions() {
        let mut wire = Replay::new(|wire, request, _| {
            if request[0] == 0x13 {
                return Ok(());
            }
            let polls = wire
                .writes
                .iter()
                .filter(|(bytes, _)| bytes[0] == 0x12)
                .count();
            let data = match polls {
                1 => sayo_packet(0x12, 0x15, 1, &[0xa0, 0x0f, 0xd0, 7, 0, 0]),
                2 => sayo_packet(0x12, 0x15, 1, &[0, 0, 0xd0, 7, 0, 0]),
                _ => vec![],
            };
            wire.replies.push_back(data);
            Ok(())
        });
        let mut frames = vec![];
        drive_sayo(&mut wire, 9, |d| {
            frames.push((d[0x1d], d[0x470], d[0x471]));
            Ok(())
        })
        .unwrap();
        assert_eq!(frames, [(1.0, 1.0, 0.5), (0.0, 0.0, 0.5), (0.0, 0.0, 0.0)]);
    }

    #[test]
    fn rs6_wired_proof_pairing_profile_change_and_cleanup() {
        let mut wire = Replay::new(|wire, request, output| {
            assert!(output == Output::Interrupt);
            assert_eq!(&request[..2], &[2, 0x96]);
            if wire.writes.len() == 1 {
                assert_eq!(request[2], 0x24);
                wire.replies.push_back(vec![2, 0x96, 0x24, 0x0c, 0xe4]);
            } else {
                assert_eq!(&request[..6], &[2, 0x96, 0x1c, 0, 0, 0]);
                assert_eq!(request[7], 4);
                let mut reply = vec![0; 384];
                reply[..8].copy_from_slice(request);
                match wire.writes.len() {
                    123 | 143 | 161 => {
                        // First priority group after six measured sweeps. Change
                        // profiles between the two batches, with a held key.
                        reply[10..12].copy_from_slice(&2200u16.to_be_bytes());
                    }
                    163 => reply.clear(),
                    _ => {}
                }
                wire.replies.push_back(reply);
            }
            Ok(())
        });
        let mut frames = vec![];
        let mut edits = 0;
        drive_hex_with_priorities(
            &mut wire,
            hex_model((0x373b, 0x1330)).unwrap(),
            |keys, priority| {
                assert_eq!(keys[18], 0x1a);
                priority.fill(0);
                priority[if edits == 0 { 18 } else { 33 }] = 2;
                edits += 1;
            },
            |depth| {
                frames.push((depth[0x2b], depth[0x39]));
                Ok(())
            },
        ).unwrap();
        assert_eq!(wire.writes[122].0[6], 16);
        assert_eq!(wire.writes[142].0[6], 32);
        assert_eq!(frames.first(), Some(&(0.0, 0.0)));
        assert!(frames[frames.len()-2].1 > 0.6);
        assert!(frames.iter().any(|&(first, _)| first > 0.6));
        assert!(frames.iter().any(|&(_, second)| second > 0.6));
        assert_eq!(frames.last(), Some(&(0.0, 0.0)));
    }

    #[test]
    fn hex_catalog_keeps_recovery_exclusive_to_the_original_three_pids() {
        let recovery: Vec<_> = HEX_MODELS
            .iter()
            .filter_map(|&(id, model)| model.recover.then_some(id))
            .collect();
        assert_eq!(recovery, [0x1176, 0x1177, 0x1250]);
        assert_eq!(hex_model((0x373b, 0x1125)).unwrap().maximum, 330);
        let mut wire = Replay::new(|wire, request, _| {
            match request[2] {
                0x24 => wire.replies.push_back(vec![2, 0x96, 0x24, 0x0c, 0xe4]),
                0x1c if wire.writes.len() > 5 => wire.replies.push_back(vec![]),
                0x1c => {
                    let mut reply = vec![0; 32];
                    reply[..8].copy_from_slice(request);
                    let mut stale = reply.clone();
                    stale[6] ^= 0x80;
                    wire.replies.push_back(stale);
                    reply[10..12].copy_from_slice(&3300u16.to_be_bytes());
                    wire.replies.push_back(reply);
                }
                0x19 => assert_eq!(request[0], 3),
                _ => panic!("unexpected Hex80 command"),
            }
            Ok(())
        });
        let mut pressure = vec![];
        drive_hex(&mut wire, hex_model((0x373b, 0x1176)).unwrap(), |d| {
            pressure.push(d[41]);
            Ok(())
        })
        .unwrap();
        assert_eq!(wire.writes[2].0, [3, 0x96, 0x19]);
        assert_eq!(pressure.first(), Some(&1.0));
        assert_eq!(pressure.last(), Some(&0.0));
    }

    #[test]
    fn jingtai_cloud98_live_rows_and_atomic_release() {
        let id = (0x1c4f, 0xee88);
        assert!(jingtai::profile(id, "CLOUD98 Keyboard Pro").is_none());
        assert!(jingtai::profile((id.0, 0xee89), "CLOUD98 Keyboard").is_none());
        let profile = jingtai::profile(id, "CLOUD98 Keyboard ").unwrap();
        let mut wire = Replay::new(|wire, request, _| {
            assert_eq!(request[0], 0x5c);
            let mut response = [0; 132];
            response[0] = 0x5c;
            response[2] = request[2] | 0x80;
            let size = match request[2] {
                1 => {
                    response[5..9].copy_from_slice(&0x17001234u32.to_le_bytes());
                    36
                }
                0x2b => {
                    let row = request[5];
                    assert_eq!(request[6], row + 1);
                    response[5] = row;
                    response[27] = row + 1;
                    match row {
                        0 => response[6] = 4,
                        2 => (),
                        4 => response[6] = 7,
                        _ => panic!("unexpected row"),
                    }
                    49
                }
                0x23 => {
                    assert_eq!((request[5], request[9]), (4, 7));
                    response[5..13].copy_from_slice(&[4, 0, 7, 0, 7, 0, 4, 0]);
                    61
                }
                0x12 => {
                    let poll = wire.writes.iter().filter(|(r, _)| r[2] == 0x12).count();
                    assert_eq!(request[5], if poll % 2 == 1 { 1 } else { 2 });
                    response[5] = 2;
                    match poll {
                        1 | 2 | 5 => (),
                        3 | 7 => response[6..8].copy_from_slice(&1750u16.to_le_bytes()),
                        4 | 6 => response[48..50].copy_from_slice(&3500u16.to_le_bytes()),
                        8 => {
                            wire.replies.push_back(vec![]);
                            return Ok(());
                        }
                        _ => panic!("poll after timeout"),
                    }
                    132
                }
                _ => panic!("unexpected Cloud98 command"),
            };
            response[1] = (size - 4) as u8;
            response[3] =
                crate::aula::halljoy_win_max_checksum(response[1], response[2], response[size - 1]);
            for block in response[..size].chunks(64) {
                let mut packet = vec![0; 64];
                packet[..block.len()].copy_from_slice(block);
                wire.replies.push_back(packet);
            }
            Ok(())
        });
        wire.accept_map = true;
        let mut frames = vec![];
        let result = jingtai::drive(&mut wire, profile, |depths| {
            frames.push((depths[4], depths[7]));
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(wire.staged, Some(("IPI Cloud98 ANSI", vec![(4, 7), (7, 4)])));
        assert_eq!(frames, [(0.5, 1.0), (0.0, 1.0), (0.0, 0.0)]);
    }

    #[test]
    fn jingtai_usb_name_and_multipart_travel_prove_a_real_source() {
        assert!(jingtai::profile((0x1c4f, 0xee88), "other device").is_none());
        let profile = jingtai::profile((0x1c4f, 0xee88), "IROK NA87 PRO").unwrap();
        let mut wire = Replay::new(|wire, request, _| {
            let mut response = [0; 132];
            response[0] = 0x5c;
            response[2] = request[2] | 0x80;
            let size = match request[2] {
                0x23 => {
                    for index in 0..14 {
                        let selector = request[5 + 4 * index];
                        let record = 5 + 4 * index;
                        response[record] = selector;
                        let key = if selector == 1 {
                            0xf001u16
                        } else {
                            u16::from(selector)
                        };
                        response[record + 2..record + 4].copy_from_slice(&key.to_le_bytes());
                    }
                    61
                }
                0x12 => {
                    let polls = wire
                        .writes
                        .iter()
                        .filter(|(bytes, _)| bytes[2] == 0x12)
                        .count();
                    if polls == 6 {
                        wire.replies.push_back(vec![]);
                        return Ok(());
                    }
                    assert_eq!(request[5], if polls % 2 == 1 { 1 } else { 2 });
                    response[5] = 2;
                    if polls == 3 {
                        response[6..8].copy_from_slice(&4000u16.to_le_bytes());
                        response[8..10].copy_from_slice(&2000u16.to_le_bytes());
                    }
                    132
                }
                _ => panic!("unknown JingTai request"),
            };
            response[1] = (size - 4) as u8;
            response[3] =
                crate::aula::halljoy_win_max_checksum(response[1], response[2], response[size - 1]);
            for block in response[..size].chunks(64) {
                let mut packet = vec![0; 64];
                packet[..block.len()].copy_from_slice(block);
                wire.replies.push_back(packet);
            }
            Ok(())
        });
        let mut frames = vec![];
        // The sixth poll ends mid-frame. The previous complete frame is
        // neutralized and no partial half is ever submitted.
        let result = jingtai::drive(&mut wire, profile, |depths| {
            frames.push((depths[41], depths[58]));
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(frames, [(1.0, 0.5), (0.0, 0.0)]);
    }
}
