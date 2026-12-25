use std::{io, time::Duration};

use sha2::{Digest, Sha256};

use super::{Output, Publisher, Transport, depth_frame, error};
use crate::{
    Depths,
    mchose::{halljoy_mhub_fields, halljoy_mhub_hid},
};

/// Stored by the supervisor for this physical attachment, independently
/// of the HID worker. Reopening a failed pipe must not rewrite flash.
/// A deliberate pause/resume starts a new generation after clean restoration.
#[derive(Default)]
pub struct Activation {
    generation:u32,
    spent:bool,
    pending:Option<u8>,
    recovering:bool,
}
impl Activation {
    pub fn generation(&mut self,generation:u32) {
        if self.generation!=generation && self.pending.is_none(){
            *self=Self{generation,..Self::default()};
        }
    }
    pub(super) fn reserve(&mut self,restore:Option<u8>)->io::Result<()>{
        if self.spent || self.pending.is_some() {
            return Err(error(io::ErrorKind::InvalidData,"M HUB activation already attempted on this attachment"));
        }
        self.spent=true;
        self.pending=restore;
        Ok(())
    }
    pub(super) fn restored(&mut self){self.pending=None;}
    /// Only for the audited primary profile of Nano68 and M30. Check the
    /// exact identity, version and profile format before consulting this.
    pub(super) fn recovery(&mut self,settings:&[u8])->io::Result<Option<u8>>{
        let Some(original)=self.pending else {return Ok(None)};
        if self.recovering || settings.len()!=256 || settings[2..4]!=[0xaa,0xbb]
            || settings[0]&1!=0 || !(settings[7]==original || settings[7]==original|FLAG){
            return Err(error(io::ErrorKind::InvalidData,"M HUB pending recovery is not safe"));
        }
        self.recovering=true;
        Ok(Some(original))
    }
}

#[path = "qualification/mhub.rs"]
pub(crate) mod fixture;
type Packet = [u8; 64];
type Base = [u8; 8];
type Settings = Box<[u8]>;
const FLAG: u8 = 8;
const BASE_ADDRESS: u32 = 0x2a000;
const SETTINGS_ADDRESS: u32 = 0x2c000;
const EXCHANGE_TIMEOUT: Duration = Duration::from_millis(800);
const TRANSACTION_TIMEOUT: Duration = Duration::from_secs(10);

fn finish_flag_session(
    active: io::Result<()>,
    neutral: io::Result<()>,
    restore: io::Result<()>,
    wrote: bool,
) -> io::Result<()> {
    restore.map_err(|failure| {
        if failure.kind() == io::ErrorKind::NotConnected {
            failure
        } else {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("M HUB analog flag restoration failed: {failure}"),
            )
        }
    })?;
    neutral?;
    active.map_err(|failure| {
        if wrote && failure.kind() == io::ErrorKind::WouldBlock {
            io::Error::new(io::ErrorKind::InvalidData, failure)
        } else {
            failure
        }
    })
}

#[derive(Clone, Copy)]
enum BaseRule {
    Counted,
    Bounded,
    BoundedUnchecked,
}

#[derive(Clone, Copy)]
enum Kind {
    Arm { fingerprint: bool },
    RiscV { base: BaseRule, reboots: bool },
}

pub struct Model {
    id: (u16, u16),
    pub name: &'static str,
    keys: &'static [u8],
    kind: Kind,
}

const MODELS: &[Model] = include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/mhub_catalog.rs"));
const FINGERPRINTS: &[(u32, usize, [u8; 32])] =
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/mhub_fingerprints.rs"));

pub const NANO68_USB: (u16, u16) = (0x373b, 0x106d);
pub const GT75_USB: (u16, u16) = (0x3837, 0x302d);
pub const ACE68GT_USB: (u16, u16) = (0x3837, 0x3007);
pub const ACE60_USB: (u16, u16) = (0x41e4, 0x2101);
const ACE68GT_KEYS: &[u8] = include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/mhub_ace68gt_keys.rs"));
const ACE60_KEYS: &[u8] = include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/mhub_ace60_keys.rs"));
const GT75_KEYS: &[u16] = include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/mhub_gt75_keys.rs"));
const NANO68_KEYS: &[u8] = include!(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/mhub_nano68_keys.rs"));

impl Model {
    pub fn is_arm(&self) -> bool {
        matches!(self.kind, Kind::Arm { .. })
    }
}

/// Exact USB family and the control application. Devices with an audited
/// interface number may not redirect requests to a sibling interface.
pub fn control_pair(id:(u16,u16),interface:Option<u16>,usage:u32,input:usize,output:usize)->bool {
    if (usage,input,output)!=(0x0001_0000,64,64){return false;}
    match id {
        NANO68_USB | ACE68GT_USB | super::fury_m30::USB => interface==Some(1),
        GT75_USB | ACE60_USB => true,
        _=>model(id).is_some(),
    }
}
pub fn model(id: (u16, u16)) -> Option<&'static Model> {
    MODELS.iter().find(|model| model.id == id)
}

#[cfg(test)]
#[test]
fn ace68_arm_analog_keys_match_the_captured_factory_map() {
    // OpenMouse obtained the same factory usages on Air III and V2 III with
    // firmware 116. Fn is a configurator action, not an analog HID usage.
    let factory_usage_mask = [0x03db_ffff_ffff_fff0, 0x0000_0000_0007_da00, 0, 0x0000_007f_0000_0000];
    for id in [(0x41e4, 0x2132), (0x3837, 0x3024)] {
        let mut actual = [0u64; 4];
        let keys = model(id).unwrap().keys;
        for &usage in keys {
            actual[usize::from(usage / 64)] |= 1 << (usage % 64);
        }
        assert_eq!(keys.len(), 67);
        assert_eq!(actual, factory_usage_mask, "{id:04x?}");
    }
}

pub(super) fn checksum(packet: &Packet) -> u8 {
    packet[5..8 + usize::from(packet[4])]
        .iter()
        .copied()
        .fold(packet[4], u8::wrapping_add)
}

pub(super) fn request(op: u8, address: u32, length: u8) -> Packet {
    let mut packet = [0; 64];
    packet[0] = 0x55;
    packet[1] = op;
    packet[4] = length;
    packet[5..8].copy_from_slice(&address.to_le_bytes()[..3]);
    packet[3] = checksum(&packet);
    packet
}

fn profile(base: &Base, kind: Kind) -> Option<usize> {
    let current = usize::from(base[0]);
    let count = usize::from(base[1]);
    let current = match kind {
        Kind::Arm { .. } if !(1..=4).contains(&count) || current >= count => return None,
        Kind::Arm { .. } => current,
        Kind::RiscV {
            base: BaseRule::Counted,
            ..
        } => {
            if current < count {
                current
            } else {
                0
            }
        }
        Kind::RiscV { .. } => {
            if current <= 3 {
                current
            } else {
                0
            }
        }
    };
    if current > 3 {
        return None;
    }
    let entry = usize::from(base[current + 2]);
    if entry <= 3 {
        Some(entry)
    } else if matches!(
        kind,
        Kind::RiscV {
            base: BaseRule::Counted | BaseRule::Bounded,
            ..
        }
    ) {
        Some(0)
    } else {
        None
    }
}

struct Session<'a, T> {
    io: &'a mut T,
    kind: Kind,
}

impl<T: Transport> Session<'_, T> {
    fn exchange(&mut self, request: Packet, cleanup: bool, end: Duration) -> io::Result<Packet> {
        if self.io.now() >= end || (!cleanup && self.io.cancelled()) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.io.write(&request, Output::Interrupt)?;
        let deadline = end.min(self.io.now() + EXCHANGE_TIMEOUT);
        let mut response = [0; 64];
        while self.io.now() < deadline {
            let size = if cleanup {
                self.io.read_cleanup(&mut response, deadline)?
            } else {
                self.io.read(&mut response, deadline)?
            };
            let Some(size) = size else { break };
            if size == 64
                && response[0] == 0xaa
                && response[1] == request[1]
                && response[2] == 0
                && response[4..8] == request[4..8]
                && response[3] == checksum(&response)
            {
                return Ok(response);
            }
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "M HUB timed out waiting for the matching reply",
        ))
    }

    fn read(
        &mut self,
        op: u8,
        address: u32,
        buffer: &mut [u8],
        cleanup: bool,
        end: Duration,
    ) -> io::Result<()> {
        for (index, chunk) in buffer.chunks_mut(56).enumerate() {
            let reply = self.exchange(
                request(op, address + (index * 56) as u32, chunk.len() as u8),
                cleanup,
                end,
            )?;
            chunk.copy_from_slice(&reply[8..8 + chunk.len()]);
        }
        Ok(())
    }

    fn read_base(&mut self, cleanup: bool, end: Duration) -> io::Result<Base> {
        let mut base = [0; 8];
        match self.kind {
            Kind::Arm { .. } => self.read(0xe0, BASE_ADDRESS, &mut base, cleanup, end)?,
            Kind::RiscV { .. } => self.read(4, 0, &mut base[..6], cleanup, end)?,
        }
        Ok(base)
    }

    fn read_settings(&mut self, cleanup: bool, end: Duration) -> io::Result<Settings> {
        let (op, address, size) = match self.kind {
            Kind::Arm { .. } => (0xe0, SETTINGS_ADDRESS, 8192),
            Kind::RiscV { .. } => (5, 0, 256),
        };
        let mut settings = vec![0; size].into_boxed_slice();
        self.read(op, address, &mut settings, cleanup, end)?;
        Ok(settings)
    }

    fn state(&mut self, cleanup: bool, end: Duration) -> io::Result<(Base, usize, Settings)> {
        let base = self.read_base(cleanup, end)?;
        let p = profile(&base, self.kind).ok_or_else(|| {
            error(
                io::ErrorKind::InvalidData,
                "M HUB could not resolve the active firmware profile",
            )
        })?;
        let settings = self.read_settings(cleanup, end)?;
        if self.read_base(cleanup, end)? != base {
            return Err(error(
                io::ErrorKind::WouldBlock,
                "M HUB profile changed while reading settings",
            ));
        }
        let valid = match self.kind {
            Kind::Arm { .. } => {
                settings[256..].iter().all(|&b| b == 0) || settings[256..].iter().all(|&b| b == 255)
            }
            Kind::RiscV { .. } => settings[p * 64 + 2..p * 64 + 4] == [0xaa, 0xbb],
        };
        if !valid {
            return Err(error(
                io::ErrorKind::InvalidData,
                "M HUB firmware settings are outside the reviewed format",
            ));
        }
        Ok((base, p, settings))
    }

    fn change(
        &mut self,
        base: Base,
        profile: usize,
        mut settings: Settings,
        new_byte: u8,
        cleanup: bool,
        end: Duration,
    ) -> io::Result<()> {
        let offset = profile * 64 + 7;
        let mut packet = request(6, offset as u32, 1);
        packet[8] = new_byte;
        packet[3] = checksum(&packet);
        let _acknowledgement = self.exchange(packet, cleanup, end);
        let after = self.read_settings(cleanup, end)?;
        let current = self.read_base(cleanup, end)?;
        settings[offset] = new_byte;
        let stable = settings[..256] == after[..256]
            && settings[256..]
                .iter()
                .zip(&after[256..])
                .all(|(&before, &after)| after == before || after == 255)
            && current == base;
        if !stable {
            return Err(error(
                io::ErrorKind::InvalidData,
                "M HUB flag write could not be verified against the complete settings",
            ));
        }
        // A missing acknowledgement can still be resolved by a full readback.
        Ok(())
    }

    fn prove_keys(&mut self, model: &Model) -> io::Result<([bool; 256], bool)> {
        let arm = matches!(model.kind, Kind::Arm { .. });
        let length = if arm { 31 } else { 22 };
        let end = self.io.now() + TRANSACTION_TIMEOUT;
        let info = self.exchange(request(3, 0, length), false, end)?;
        let version = u16::from_le_bytes([info[8], info[9]]);
        let mut keys = [false; 256];
        let exact = matches!(self.kind, Kind::Arm { fingerprint: true }) && version == 0x0122;
        if !exact {
            for &key in model.keys {
                keys[usize::from(key)] = true;
            }
            return Ok((keys, false));
        }
        for &(address, size, expected) in FINGERPRINTS {
            let mut bytes = vec![0; size];
            self.read(0xe0, address, &mut bytes, false, end)?;
            let digest: [u8; 32] = Sha256::digest(&bytes).into();
            if digest != expected {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "Mix87 III firmware 1.22 did not match its saved fingerprint",
                ));
            }
            if address == 0x15da6 {
                for key in bytes.chunks_exact(3) {
                    let hid = usize::from(halljoy_mhub_hid(key[0], key[1], key[2], false));
                    if hid != 0 && std::mem::replace(&mut keys[hid], true) {
                        return Err(error(
                            io::ErrorKind::InvalidData,
                            "Mix87 III factory key table has duplicates",
                        ));
                    }
                }
            }
        }
        if keys.iter().filter(|&&key| key).count() != 86 {
            return Err(error(
                io::ErrorKind::InvalidData,
                "Mix87 III factory key table is incomplete",
            ));
        }
        Ok((keys, true))
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Inspection { InfoUnavailable, ForeignFirmware, SettingsUnavailable, InvalidSettings, Enabled, Disabled }

/// The shared query never creates a settings-write lease. A live stream
/// can prove itself when metadata is absent, but not on a known foreign build.
pub fn inspect_nano68(io:&mut impl Transport)->(Inspection,u16){
    use Inspection::*;
    let end=io.now()+TRANSACTION_TIMEOUT;
    let mut session=Session{io,kind:Kind::RiscV{base:BaseRule::Bounded,reboots:true}};
    let Ok(info)=session.exchange(request(3,0,22),false,end) else {return (InfoUnavailable,0);};
    let version=u16::from_le_bytes([info[8],info[9]]);
    if !reviewed_nano68(&info){return (ForeignFirmware,version);}
    let Ok(settings)=session.exchange(request(5,0,8),false,end) else {return (SettingsUnavailable,version);};
    let state=if settings[10..12]!=[0xaa,0xbb]{InvalidSettings}else if settings[15]&FLAG!=0{Enabled}else{Disabled};
    (state,version)
}

/// A second writer must fail specifically because sharing was denied.
/// A driver ignoring share flags is not proof of exclusive write ownership.
pub fn with_readers<F>(first:io::Result<F>,probe:impl FnOnce()->io::Result<F>)->io::Result<F>{
    let file=first?;
    match probe() {
        Err(e) if e.raw_os_error()==Some(32)=>Ok(file),
        _=>Err(error(io::ErrorKind::WouldBlock,"Nano68 writer ownership unconfirmed")),
    }
}

fn reviewed_nano68(info: &Packet) -> bool {
    let version = u16::from_le_bytes([info[8], info[9]]);
    match version {
        0x0108 => info[10..].starts_with(b"Nov  8 2024,17:33:10\0"),
        0x0110 => info[10..].starts_with(b"Apr  8 2025,15:17:01\0"),
        _ => false,
    }
}

fn extended_listen(
    io: &mut impl Transport,
    exclusive: bool,
    route: Extended,
    publisher: &mut Publisher<impl FnMut(&Depths) -> io::Result<()>>,
) -> io::Result<()> {
    let start = io.now();
    let mut observed = false;
    let mut packet = [0; 64];
    let mut depths = [0.0; 256];
    let mut fn_depth = 0.0;
    while !io.cancelled() {
        let deadline = io.now() + Duration::from_millis(100);
        if io.read(&mut packet, deadline)? != Some(64) {
            if !exclusive && !observed && io.now() >= start + Duration::from_secs(5) {
                return Err(error(
                    io::ErrorKind::TimedOut,
                    "M HUB has no A0 stream and its vendor interface could not be claimed",
                ));
            }
            continue;
        }
        if matches!(packet[0], 0xa1..=0xa3) || (!exclusive && packet[..2] == [0xaa, 6]) {
            return Err(error(
                io::ErrorKind::WouldBlock,
                "M HUB configuration changed",
            ));
        }
        if packet[0] != 0xa0 {
            continue;
        }
        let key = halljoy_mhub_hid(packet[1], packet[2], packet[3], true);
        let mut fields = [0; 2];
        halljoy_mhub_fields(&packet, &mut fields);
        let [raw, range] = fields;
        if !route.valid_range(range) || raw > range || !route.has_key(key) {
            continue;
        }
        let value = crate::halljoy_depth_ratio(raw.into(), range.into());
        if key == 0x409 {
            fn_depth = value;
        } else {
            depths[usize::from(key)] = value;
        }
        observed = true;
        publisher.update(depth_frame(
            (1..=255)
                .zip(depths[1..].iter().copied())
                .chain(std::iter::once((0x409, fn_depth))),
        ))?;
    }
    Ok(())
}

pub fn drive_nano68(
    io: &mut impl Transport,
    activation:&mut Activation,
    exclusive: bool,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let mut publisher = Publisher::new(submit);
    if !exclusive {
        return extended_listen(io, false, Extended::Nano68, &mut publisher).and(publisher.clear());
    }
    let mut session = Session {
        io,
        kind: Kind::RiscV {
            base: BaseRule::Bounded,
            reboots: true,
        },
    };
    let end = session.io.now() + TRANSACTION_TIMEOUT;
    let info = session.exchange(request(3, 0, 22), false, end)?;
    if !reviewed_nano68(&info) {
        return Err(error(
            io::ErrorKind::InvalidData,
            "Nano 68 Pro firmware is outside the reviewed 1.08 and 1.10 builds",
        ));
    }
    let settings = session.read_settings(false, end)?;
    if settings[2..4] != [0xaa, 0xbb] {
        return Err(error(
            io::ErrorKind::InvalidData,
            "Nano 68 Pro primary saved profile is invalid",
        ));
    }
    if let Some(original)=activation.recovery(&settings)? {
        if settings[7]!=original {
            let check=session.read_settings(false,end)?;
            if check!=settings {return Err(error(io::ErrorKind::InvalidData,"Nano68 settings changed before recovery"));}
            nano68_flag(&mut session,original,settings,true,end)?;
        }
        activation.restored();
        return Err(error(io::ErrorKind::InvalidData,"Nano68 restored the previous activation. Resume to try again."));
    }
    let original = settings[7];
    let mut owned = false;
    let active = (|| {
        if original & FLAG == 0 && !session.io.cancelled() {
            if settings[0] & 1 != 0 {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "Nano 68 Pro has a pending reset and declines flash changes",
                ));
            }
            let check = session.read_settings(false, end)?;
            if check != settings {
                return Err(error(
                    io::ErrorKind::WouldBlock,
                    "Nano 68 Pro saved settings changed before activation",
                ));
            }
            activation.reserve(Some(original))?;
            owned = true;
            nano68_flag(&mut session, original | FLAG, settings, false, end)?;
        }
        extended_listen(session.io, true, Extended::Nano68, &mut publisher)
    })();
    let neutral = publisher.clear();
    let restore = if owned {
        let end = session.io.now() + TRANSACTION_TIMEOUT;
        session.read_settings(true, end).and_then(|settings| {
            if settings[2..4] != [0xaa, 0xbb] || settings[0] & 1 != 0 {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "Nano 68 Pro settings no longer permit safe restoration",
                ));
            }
            if settings[7] == original {
                return Ok(());
            }
            if settings[7] != original | FLAG {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "Nano 68 Pro analog flag byte changed during the session",
                ));
            }
            nano68_flag(&mut session, original, settings, true, end)
        })
    } else {
        Ok(())
    };
    let active = if session.io.cancelled()
        && active
            .as_ref()
            .is_err_and(|e| e.kind() == io::ErrorKind::Interrupted)
    {
        Ok(())
    } else {
        active
    };
    if owned && restore.is_ok(){activation.restored();}
    finish_flag_session(active, neutral, restore, owned)
}

fn nano68_flag(
    session: &mut Session<'_, impl Transport>,
    new: u8,
    mut before: Settings,
    cleanup: bool,
    end: Duration,
) -> io::Result<()> {
    let mut packet = request(6, 7, 1);
    packet[8] = new;
    packet[3] = checksum(&packet);
    let _acknowledgement = session.exchange(packet, cleanup, end);
    before[7] = new;
    if session.read_settings(cleanup, end)? == before {
        Ok(())
    } else {
        Err(error(
            io::ErrorKind::InvalidData,
            "Nano 68 Pro analog flag readback did not match",
        ))
    }
}

#[derive(Clone, Copy)]
enum Extended {
    Nano68,
    Gt75,
    Ace68Gt,
    Ace60,
}

impl Extended {
    fn has_key(self, key: u16) -> bool {
        match self {
            Self::Nano68 => {
                key == 0x409 || (key <= 255 && NANO68_KEYS.binary_search(&(key as u8)).is_ok())
            }
            Self::Gt75 => key != 0 && GT75_KEYS[..96].contains(&key),
            Self::Ace68Gt => key <= 255 && ACE68GT_KEYS.binary_search(&(key as u8)).is_ok(),
            Self::Ace60 => {
                key == 0x409 || (key <= 255 && ACE60_KEYS.binary_search(&(key as u8)).is_ok())
            }
        }
    }

    fn valid_range(self, range: u16) -> bool {
        match self {
            Self::Nano68 | Self::Ace68Gt => (200..=600).contains(&range),
            Self::Gt75 | Self::Ace60 => range != 0,
        }
    }
}

fn routed_state(
    session: &mut Session<'_, impl Transport>,
    route: Extended,
    cleanup: bool,
    end: Duration,
) -> io::Result<(usize, Settings)> {
    let mut base = [0; 8];
    let mut verify = [0; 8];
    session.read(4, 0, &mut base, cleanup, end)?;
    let settings = session.read_settings(cleanup, end)?;
    session.read(4, 0, &mut verify, cleanup, end)?;
    let profile = profile(&base, session.kind).ok_or_else(|| {
        error(
            io::ErrorKind::InvalidData,
            "M HUB profile index is outside saved settings",
        )
    })?;
    let stable = if matches!(route, Extended::Gt75) {
        Some(profile) == self::profile(&verify, session.kind)
    } else {
        base == verify && (!matches!(route, Extended::Ace68Gt) || base[6..8] == [0xaa, 0xbb])
    };
    if !stable {
        return Err(error(
            io::ErrorKind::WouldBlock,
            "M HUB profile changed before the flag transaction",
        ));
    }
    Ok((profile, settings))
}

fn routed_flag(
    session: &mut Session<'_, impl Transport>,
    mut settings: Settings,
    profiles: (Extended, usize, usize),
    new: u8,
    cleanup: bool,
    end: Duration,
) -> io::Result<()> {
    let (route, active, target) = profiles;
    let offset = target * 64 + 7;
    let mut packet = request(6, offset as u32, 1);
    packet[8] = new;
    packet[3] = checksum(&packet);
    let _acknowledgement = session.exchange(packet, cleanup, end);
    let (current, mut after) = routed_state(session, route, cleanup, end)?;
    settings[offset] = new;
    if !matches!(route, Extended::Ace60) {
        for profile in 0..4 {
            let projection = profile * 64 + 32;
            settings[projection] = 0;
            after[projection] = 0;
        }
    }
    if current == active && after == settings {
        Ok(())
    } else {
        Err(error(
            io::ErrorKind::InvalidData,
            "M HUB flag readback did not match",
        ))
    }
}

fn reviewed_extended(io: &mut impl Transport, route: Extended) -> bool {
    if io.cancelled(){return false;}
    if matches!(route, Extended::Gt75) {
        return true;
    }
    let length = if matches!(route, Extended::Ace60) {
        22
    } else {
        0
    };
    if io.write(&request(3, 0, length), Output::Interrupt).is_err() {
        return false;
    }
    let deadline = io.now() + EXCHANGE_TIMEOUT;
    let mut info = [0; 64];
    while let Ok(Some(size)) = io.read(&mut info, deadline) {
        let length = info[4];
        if size != 64
            || info[..3] != [0xaa, 3, 0]
            || !(2..=56).contains(&length)
            || info[5..8] != [0; 3]
            || info[3] != checksum(&info)
        {
            continue;
        }
        let version = u16::from_le_bytes([info[8], info[9]]);
        return if matches!(route, Extended::Ace68Gt) {
            version == 0x0116
                || (length >= 8
                    && info[10..14] == [255; 4]
                    && matches!((version, info[15]), (0x0113, b'F') | (0x117a, b'J')))
        } else {
            version == 0x0120 && length == 22 && info[10..].starts_with(b"Jan 10 2026,14:58:22")
        };
    }
    false
}

pub fn drive_extended(
    io: &mut impl Transport,
    activation:&mut Activation,
    exclusive: bool,
    id: (u16, u16),
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let route = match id {
        GT75_USB => Extended::Gt75,
        ACE68GT_USB => Extended::Ace68Gt,
        ACE60_USB => Extended::Ace60,
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    let mut publisher = Publisher::new(submit);
    if !exclusive {
        return extended_listen(io, false, route, &mut publisher).and(publisher.clear());
    }
    let writer = reviewed_extended(io, route);
    let mut session = Session {
        io,
        kind: Kind::RiscV {
            base: BaseRule::Bounded,
            reboots: true,
        },
    };
    if matches!(route, Extended::Ace60) {
        session.kind = Kind::RiscV {
            base: BaseRule::Counted,
            reboots: true,
        };
    }
    let end = session.io.now() + TRANSACTION_TIMEOUT;
    // The audited GT75 remains eligible for passive A0 when metadata is missing.
    let mut lease = None;
    let active = (|| {
        if writer
            && let Ok((profile, settings)) = routed_state(&mut session, route, false, end)
            && !session.io.cancelled()
        {
            let start = profile * 64;
            let prior = settings[start + 7];
            let allowed = settings[0] & 1 == 0 && settings[start + 2..start + 4] == [0xaa, 0xbb];
            if allowed && prior & FLAG == 0 && !activation.spent {
                activation.reserve(None)?;
                lease = Some((profile, prior));
                routed_flag(
                    &mut session,
                    settings,
                    (route, profile, profile),
                    prior | FLAG,
                    false,
                    end,
                )?;
            }
        }
        extended_listen(session.io, true, route, &mut publisher)
    })();
    let neutral = publisher.clear();
    let restore = if let Some((target, original)) = lease {
        let end = session.io.now() + TRANSACTION_TIMEOUT;
        routed_state(&mut session, route, true, end).and_then(|(current, settings)| {
            let valid = |p: usize| settings[p * 64 + 2..p * 64 + 4] == [0xaa, 0xbb];
            if settings[0] & 1 != 0 || !valid(target) || !valid(current) {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "M HUB settings no longer permit safe restoration",
                ));
            }
            if settings[target * 64 + 7] == original {
                return Ok(());
            }
            if settings[target * 64 + 7] != original | FLAG {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "M HUB saved flag byte changed during the session",
                ));
            }
            routed_flag(
                &mut session,
                settings,
                (route, current, target),
                original,
                true,
                end,
            )
        })
    } else {
        Ok(())
    };
    let active = if session.io.cancelled()
        && active
            .as_ref()
            .is_err_and(|e| e.kind() == io::ErrorKind::Interrupted)
    {
        Ok(())
    } else {
        active
    };
    finish_flag_session(active, neutral, restore, lease.is_some())
}

pub fn drive(
    io: &mut impl Transport,
    activation:&mut Activation,
    model: &Model,
    submit: impl FnMut(&Depths) -> io::Result<()>,
) -> io::Result<()> {
    let mut session = Session {
        io,
        kind: model.kind,
    };
    let (keys, exact) = session.prove_keys(model)?;
    let end = session.io.now() + TRANSACTION_TIMEOUT;
    let (base, p, settings) = session.state(false, end)?;
    let offset = p * 64 + 7;
    let original = settings[offset];
    let enabled = original | FLAG;
    let mut own_attempt = false;
    let mut publisher = Publisher::new(submit);
    let active = (|| {
        if session.io.cancelled() {
            return Ok(());
        }
        if original != enabled {
            if matches!(session.kind, Kind::RiscV { reboots: true, .. }) && settings[0] & 1 != 0 {
                return Err(error(
                    io::ErrorKind::InvalidData,
                    "M HUB fresh-reset flag would reboot this device during write",
                ));
            }
            activation.reserve(None)?;
            own_attempt = true;
            session.change(base, p, settings, enabled, false, end)?;
        }
        let mut packet = [0; 64];
        let mut depths = [0.0; 256];
        while !session.io.cancelled() {
            let deadline = session.io.now() + Duration::from_millis(100);
            if session.io.read(&mut packet, deadline)? != Some(64) {
                continue;
            }
            match packet[0] {
                0xa0 => {
                    let key = usize::from(halljoy_mhub_hid(packet[1], packet[2], packet[3], false));
                    if key == 0 || !keys[key] {
                        continue;
                    }
                    let mut fields = [0; 2];
                    halljoy_mhub_fields(&packet, &mut fields);
                    let [raw, range] = fields;
                    let valid_range = if exact {
                        range == 341
                    } else {
                        (200..=600).contains(&range)
                    };
                    if !valid_range || raw > range {
                        return Err(error(
                            io::ErrorKind::InvalidData,
                            "M HUB travel sample uses an unverified range",
                        ));
                    }
                    depths[key] = crate::halljoy_depth_ratio(raw.into(), range.into());
                    publisher.update(depth_frame((1..=255).zip(depths[1..].iter().copied())))?;
                }
                0xa1..=0xa3 | 0xaa | 0xab => {
                    return Err(error(
                        io::ErrorKind::WouldBlock,
                        "M HUB configuration changed during the analog session",
                    ));
                }
                _ => (),
            }
        }
        Ok(())
    })();
    let neutral = publisher.clear();
    let restore = if own_attempt {
        let end = session.io.now() + TRANSACTION_TIMEOUT;
        session
            .state(true, end)
            .and_then(|(current, current_profile, settings)| {
                if settings[offset] == original {
                    return Ok(());
                }
                if current != base
                    || current_profile != p
                    || settings[offset] != enabled
                    || (matches!(session.kind, Kind::RiscV { reboots: true, .. })
                        && settings[0] & 1 != 0)
                {
                    return Err(error(
                        io::ErrorKind::InvalidData,
                        "M HUB profile changed, so the analog flag could not be restored safely",
                    ));
                }
                session.change(base, p, settings, original, true, end)
            })
    } else {
        Ok(())
    };
    let active = if session.io.cancelled()
        && active
            .as_ref()
            .is_err_and(|e| e.kind() == io::ErrorKind::Interrupted)
    {
        Ok(())
    } else {
        active
    };
    finish_flag_session(active, neutral, restore, own_attempt)
}
