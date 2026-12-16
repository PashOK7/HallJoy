use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Write},
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use halljoy_mapping::{
    Depths,
    vendor_hid::{self, HexModel, Output, Transport},
};

use super::hidraw::{Candidate, UsbInterface, read_raw};
use crate::descriptor::{InputReport, reports};

#[derive(Clone, Copy)]
enum Protocol {
    He80,
    BkX68,
    Magcore87,
    OpenAir75,
    Hero,
    Witmod,
    CorsairK70,
    CorsairVanguard,
    DrunkDeer(u16),
    Apex(vendor_hid::steelseries::Model),
    Mini60(u16),
    MelGeek,
    SparkLink,
    LogitechRapid(u16),
    Addressed,
    MHub(&'static vendor_hid::mhub::Model),
    Nano68,
    Gt75,
    Ace68Gt,
    Ace60,
    FuryM30,
    Mad68Dual,
    Mad68ProR,
    Rm6x21(Option<u32>),
    Hex(&'static HexModel),
    Sayo(u16),
    JingTai(&'static vendor_hid::jingtai::Profile),
}

impl Protocol {
    fn identify(id: (u16, u16), usb: &Path) -> Option<Self> {
        match id {
            vendor_hid::melgeek::USB => Some(Self::MelGeek),
            (vendor_hid::logitech_rapid::VENDOR, product) if product != 0xc35b => Some(Self::LogitechRapid(product)),
            id if vendor_hid::mhub::model(id).is_some() => vendor_hid::mhub::model(id).map(Self::MHub),
            vendor_hid::fury_m30::USB => Some(Self::FuryM30),
            vendor_hid::mhub::ACE68GT_USB => Some(Self::Ace68Gt),
            vendor_hid::mhub::ACE60_USB => Some(Self::Ace60),
            vendor_hid::mhub::GT75_USB => Some(Self::Gt75),
            vendor_hid::mhub::NANO68_USB => Some(Self::Nano68),
            vendor_hid::mad68pr::USB => Some(Self::Mad68ProR),
            vendor_hid::mad68_dual::USB => Some(Self::Mad68Dual),
            vendor_hid::BK_X68_USB => Some(Self::BkX68),
            vendor_hid::HE80_USB => Some(Self::He80),
            halljoy_mapping::magcore87::USB => Some(Self::Magcore87),
            halljoy_mapping::open_air75::USB => Some(Self::OpenAir75),
            vendor_hid::hero::USB => Some(Self::Hero),
            id if vendor_hid::witmod::candidate(id) => Some(Self::Witmod),
            id if vendor_hid::rm6x21::board(id).is_some() => {
                Some(Self::Rm6x21(vendor_hid::rm6x21::board(id)))
            }
            vendor_hid::k70::USB => Some(Self::CorsairK70),
            vendor_hid::vanguard::USB => Some(Self::CorsairVanguard),
            (vendor_hid::drunkdeer::VENDOR, product)
                if vendor_hid::drunkdeer::candidate(product) =>
            {
                Some(Self::DrunkDeer(product))
            }
            (vendor_hid::steelseries::VENDOR, product) => {
                vendor_hid::steelseries::Model::from_product(product).map(Self::Apex)
            }
            (0x0c45, product) if vendor_hid::mini60::name(product).is_some() => {
                Some(Self::Mini60(product))
            }
            (vendor_hid::SAYO_VID, pid) => Some(Self::Sayo(pid)),
            _ => vendor_hid::hex_model(id).map(Self::Hex).or_else(|| {
                if !vendor_hid::jingtai::candidate(id) {
                    return None;
                }
                let name = fs::read_to_string(usb.join("product")).ok()?;
                vendor_hid::jingtai::profile(id, &name).map(Self::JingTai)
            }),
        }
    }

    fn branded_rm6x21(id: (u16, u16), usb: &Path) -> bool {
        id.0 == 0x1ca2
            || ["product", "manufacturer"].into_iter().any(|field| {
                fs::read_to_string(usb.join(field))
                    .is_ok_and(|label| vendor_hid::rm6x21::family_label(&label))
            })
    }

    fn reports(self, descriptor: &[u8]) -> Option<(InputReport, InputReport)> {
        let desc = reports(descriptor)?;
        match self {
            Self::Magcore87 => {
                let report = InputReport { id: 0, bytes: halljoy_mapping::magcore87::PAYLOAD_BYTES };
                desc.bidirectional(halljoy_mapping::magcore87::COLLECTION, report)
                    .then_some((report, report))
            }
            Self::He80 | Self::BkX68 | Self::Mini60(_) => {
                let expected = InputReport { id: 0, bytes: 64 };
                desc.match_io(
                    0xff68_0061,
                    |input| input == expected,
                    |output| output == expected,
                )
            }
            Self::OpenAir75 => {
                let report = InputReport { id: 0, bytes: halljoy_mapping::open_air75::PACKET_BYTES };
                desc.bidirectional(halljoy_mapping::open_air75::COLLECTION, report)
                    .then_some((report, report))
            }
            Self::MelGeek => {
                let expected = InputReport { id: 0, bytes: 64 };
                desc.match_io(0xff60_0061, |input| input == expected, |output| output == expected)
            }
            Self::SparkLink => {
                let expected = InputReport { id: 0, bytes: 64 };
                desc.match_io(vendor_hid::sparklink::COLLECTION, |input| input == expected, |output| output == expected)
            }
            Self::LogitechRapid(_) => {
                let expected = InputReport { id: 0x11, bytes: 20 };
                desc.match_io_collection(|usage| usage >> 16 >= 0xff00, |input| input == expected, |output| output == expected)
            }
            Self::Addressed => {
                let fixed = |report: InputReport| report.bytes == 64 && matches!(report.id, 0 | 9);
                desc.match_io(0xff60_0061, fixed, fixed)
            }
            Self::MHub(_) | Self::Nano68 | Self::Gt75 | Self::Ace68Gt | Self::Ace60 | Self::FuryM30 | Self::Mad68ProR => {
                let expected = InputReport { id: 0, bytes: 64 };
                desc.match_io(0x0001_0000, |input| input == expected, |output| output == expected)
            }
            Self::Mad68Dual => {
                let expected = InputReport { id: 6, bytes: 64 };
                desc.match_io(0xff87_0020, |input| input == expected, |output| output == expected)
            }
            Self::Hero => {
                let report = InputReport {
                    id: vendor_hid::hero::REPORT_ID,
                    bytes: 64,
                };
                desc.match_io(
                    0xff60_0061,
                    |input| input == report,
                    |output| output == report,
                )
            }
            Self::Witmod => {
                let report = InputReport { id: 1, bytes: 64 };
                desc.match_io(
                    0xff1b_0091,
                    |input| input == report,
                    |output| output == report,
                )
            }
            Self::CorsairVanguard => {
                let report = InputReport { id: 0, bytes: vendor_hid::vanguard::PAYLOAD };
                desc.match_io_collection(|_| true, |input| input == report, |output| output == report)
            }
            Self::CorsairK70 => {
                let expected = InputReport {
                    id: 0,
                    bytes: vendor_hid::k70::PAYLOAD,
                };
                desc.match_io_collection(
                    |usage| usage >> 16 >= 0xff00,
                    |report| report == expected,
                    |report| report == expected,
                )
            }
            Self::DrunkDeer(product) => {
                let expected = InputReport {
                    id: vendor_hid::drunkdeer::REPORT_ID,
                    bytes: vendor_hid::drunkdeer::REPORT_SIZE,
                };
                desc.match_io_collection(
                    |usage| {
                        usage == 0xff00_0000
                            || (usage >> 16 >= 0xff00 && vendor_hid::drunkdeer::legacy_usb(product))
                    },
                    |input| input == expected,
                    |output| {
                        output.id == expected.id && (expected.bytes..=4096).contains(&output.bytes)
                    },
                )
            }
            Self::Apex(model) => {
                let io = InputReport {
                    id: 0,
                    bytes: vendor_hid::steelseries::PAYLOAD,
                };
                let feature = InputReport {
                    id: 0,
                    bytes: model.feature_payload(),
                };
                desc.bidirectional_with_feature(vendor_hid::steelseries::COLLECTION, io, feature)
                    .then_some((io, io))
            }
            Self::Hex(_) => {
                let valid =
                    |report: InputReport| report.id == 0 && (32..=4096).contains(&report.bytes);
                desc.match_io(0xff60_0061, valid, valid)
            }
            Self::Rm6x21(_) => {
                let expected = InputReport { id: 0, bytes: 64 };
                desc.match_io(vendor_hid::rm6x21::COLLECTION, |input| input == expected, |output| output == expected)
            }
            Self::JingTai(_) => {
                let expected = InputReport { id: 0, bytes: 64 };
                desc.match_io(
                    0xffa0_0001,
                    |input| input == expected,
                    |output| output == expected,
                )
            }
            Self::Sayo(_) => desc.match_io(
                0xff12_0002,
                |input| input.id == vendor_hid::SAYO_REPORT && (14..=1024).contains(&input.bytes),
                |output| output.id == vendor_hid::SAYO_REPORT && output.bytes == 1024,
            ),
        }
    }

    fn matches_product(self, id: (u16, u16), usb: &Path) -> bool {
        match self {
            Self::OpenAir75 => fs::read_to_string(usb.join("product")).is_ok_and(|product| {
                product.trim_end_matches(['\r', '\n']) == halljoy_mapping::open_air75::PRODUCT
            }),
            Self::Magcore87 => fs::read_to_string(usb.join("product")).is_ok_and(|product| {
                product.trim_end_matches(['\r', '\n'])
                    .eq_ignore_ascii_case(halljoy_mapping::magcore87::PRODUCT)
            }),
            Self::BkX68 => fs::read_to_string(usb.join("product")).is_ok_and(|product| {
                product.trim_end_matches(['\r', '\n']).eq_ignore_ascii_case("BK-X68")
            }),
            Self::He80 => fs::read_to_string(usb.join("product")).is_ok_and(|product| {
                product
                    .trim_end_matches(['\r', '\n'])
                    .eq_ignore_ascii_case("EPOMAKER HE80")
            }),
            Self::Rm6x21(board) => match board {
                Some(board) => vendor_hid::rm6x21::board(id) == Some(board),
                None => Self::branded_rm6x21(id, usb),
            },
            Self::JingTai(expected) => {
                matches!(Self::identify(id, usb), Some(Self::JingTai(current)) if std::ptr::eq(expected, current))
            }
            _ => true,
        }
    }
}

pub struct VendorDevice {
    pub usb: PathBuf,
    node: Candidate,
    id: (u16, u16),
    protocol: Protocol,
    interface: PathBuf,
    auxiliary: Option<Candidate>,
    input: InputReport,
    output: InputReport,
}

#[cfg(feature = "desktop")]
impl Protocol {
    fn layout(self) -> Option<&'static str> {
        match self {
            Protocol::He80 => Some("EPOMAKER HE80 ANSI"),
            Protocol::BkX68 => Some("Fire Phoenix BK-X68 ANSI"),
            Protocol::Magcore87 => Some("EPOMAKER Magcore 87 ANSI"),
            Protocol::OpenAir75 => Some("NuPhy Air75 HE ANSI"),
            Protocol::MelGeek => Some("MelGeek MADE68 Air ANSI"),
            Protocol::FuryM30 => Some("FuryCube M30HE Keypad"),
            Protocol::LogitechRapid(0xc364) => Some("Logitech G PRO X2 RAPID ANSI"),
            Protocol::Hex(model) => Some(model.layout()),
            Protocol::Rm6x21(Some(id)) => vendor_hid::rm6x21::layout(id),
            _ => None,
        }
    }

}

impl VendorDevice {
    #[cfg(feature = "desktop")]
    pub(super) fn report_route(&self) -> super::diagnostics::RouteId {
        use super::diagnostics::RouteId;
        use vendor_hid::steelseries::Model;
        match self.protocol {
            Protocol::He80 => RouteId::He80,
            Protocol::BkX68 => RouteId::BkX68,
            Protocol::Magcore87 => RouteId::Magcore87,
            Protocol::OpenAir75 => RouteId::OpenAir75,
            Protocol::Hero => RouteId::Hero,
            Protocol::Witmod => RouteId::Witmod,
            Protocol::CorsairK70 => RouteId::CorsairK70,
            Protocol::CorsairVanguard => RouteId::CorsairVanguard,
            Protocol::DrunkDeer(_) => RouteId::DrunkDeer,
            Protocol::Apex(Model::Legacy) => RouteId::ApexLegacy,
            Protocol::Apex(Model::TklGen3) => RouteId::ApexTklGen3,
            Protocol::Apex(Model::MiniUsb) => RouteId::ApexMiniUsb,
            Protocol::Apex(Model::MiniRadio) => RouteId::ApexMiniRadio,
            Protocol::Mini60(_) => RouteId::Mini60,
            Protocol::MelGeek => RouteId::MelGeek,
            Protocol::SparkLink => RouteId::SparkLink,
            Protocol::LogitechRapid(_) => RouteId::LogitechRapid,
            Protocol::Addressed => RouteId::Addressed,
            Protocol::MHub(_) => RouteId::MHub,
            Protocol::Nano68 => RouteId::Nano68,
            Protocol::Gt75 => RouteId::Gt75,
            Protocol::Ace68Gt => RouteId::Ace68Gt,
            Protocol::Ace60 => RouteId::Ace60,
            Protocol::FuryM30 => RouteId::FuryM30,
            Protocol::Mad68Dual => RouteId::Mad68Dual,
            Protocol::Mad68ProR => RouteId::Mad68ProR,
            Protocol::Rm6x21(_) => RouteId::Rm6x21,
            Protocol::Hex(_) => RouteId::Hex,
            Protocol::Sayo(_) => RouteId::Sayo,
            Protocol::JingTai(_) => RouteId::JingTai,
        }
    }

    #[cfg(feature = "desktop")]
    pub fn layout(&self) -> Option<&'static str> {
        self.protocol.layout()
    }

    pub fn uses_usbfs(&self) -> bool {
        matches!(self.protocol, Protocol::Nano68 | Protocol::Gt75 | Protocol::Ace68Gt | Protocol::Ace60 | Protocol::FuryM30)
    }

    pub fn retry_delay(&self) -> Duration {
        if matches!(self.protocol, Protocol::Apex(vendor_hid::steelseries::Model::MiniRadio)) {
            Duration::from_millis(5500)
        } else {
            Duration::from_secs(1)
        }
    }

    pub fn name(&self) -> &'static str {
        match self.protocol {
            Protocol::He80 => "EPOMAKER HE80",
            Protocol::BkX68 => "Fire Phoenix BK-X68",
            Protocol::Magcore87 => halljoy_mapping::magcore87::PRODUCT,
            Protocol::OpenAir75 => halljoy_mapping::open_air75::PRODUCT,
            Protocol::Hero => "AULA HERO",
            Protocol::MelGeek => "MelGeek MADE68 Air",
            Protocol::SparkLink => "SparkLink V2 depth",
            Protocol::Addressed => "BY/IPI addressed key travel",
            Protocol::MHub(model) => model.name,
            Protocol::Nano68 => "MADLIONS Nano 68 Pro",
            Protocol::Gt75 => "MCHOSE GT75",
            Protocol::Ace68Gt => "MCHOSE Ace 68 GT",
            Protocol::Ace60 => "MCHOSE Ace 60",
            Protocol::FuryM30 => "FuryCube M30HE",
            Protocol::Mad68Dual => "MADLIONS MAD 68 V2 Dual",
            Protocol::Mad68ProR => "MADLIONS MAD 68 Pro R",
            Protocol::LogitechRapid(_) => "Logitech HID++ RAPID",
            Protocol::Witmod => "Witmod M484",
            Protocol::CorsairK70 => "Corsair K70 PRO TKL",
            Protocol::CorsairVanguard => "Corsair VANGUARD PRO 96",
            Protocol::DrunkDeer(_) => "DrunkDeer B7 / FD",
            Protocol::Apex(model) => model.name(),
            Protocol::Mini60(product) => {
                vendor_hid::mini60::name(product).expect("known MINI60 USB ID")
            }
            Protocol::Hex(model) => model.layout(),
            Protocol::Rm6x21(Some(0x02040101)) => "Dark Project ALU87B Gamma",
            Protocol::Rm6x21(_) => "AULA / SparkPlayJoy 6x21",
            Protocol::Sayo(_) => "SayoDevice depth",
            Protocol::JingTai(profile) => profile.name,
        }
    }

    pub fn discover(inventory: &[UsbInterface]) -> Vec<Self> {
        let mut devices = BTreeMap::new();
        for candidate in inventory {
            let Some(descriptor) = candidate.descriptor() else { continue };
            let protocol = Protocol::identify(candidate.id, &candidate.usb)
                .filter(|route| route.reports(descriptor).is_some())
                .or_else(|| {
                    (vendor_hid::sparklink::candidate(candidate.id)
                        && Protocol::SparkLink.reports(descriptor).is_some())
                        .then_some(Protocol::SparkLink)
                }).or_else(|| {
                let route = Protocol::Rm6x21(None);
                (route.reports(descriptor).is_some()
                    && Protocol::branded_rm6x21(candidate.id, &candidate.usb))
                    .then_some(route)
            }).or_else(|| {
                (vendor_hid::addressed::candidate(candidate.id) && Protocol::Addressed.reports(descriptor).is_some())
                    .then_some(Protocol::Addressed)
            });
            let Some(protocol) = protocol else {
                continue;
            };
            let interface = match protocol {
                Protocol::CorsairK70 => Some(vendor_hid::k70::INTERFACE),
                Protocol::OpenAir75 => Some(1),
                Protocol::Nano68 | Protocol::Ace68Gt | Protocol::FuryM30 => Some(1),
                Protocol::CorsairVanguard => Some(vendor_hid::vanguard::INTERFACE),
                _ => None,
            };
            if interface.is_some_and(|number| candidate.number() != Some(number)) {
                continue;
            }
            let Some((input, output)) = protocol.reports(descriptor) else {
                continue;
            };
            if !protocol.matches_product(candidate.id, &candidate.usb) {
                continue;
            }
            let device = Self {
                usb: candidate.usb.clone(),
                node: candidate.node.clone(),
                id: candidate.id,
                protocol,
                interface: candidate.interface.clone(),
                auxiliary: if matches!(protocol, Protocol::Mad68Dual) {
                    let mut paths = inventory.iter().filter(|item| item.usb == candidate.usb
                        && item.descriptor().is_some_and(dual_stream));
                    let Some(stream) = paths.next() else { continue };
                    if paths.next().is_some() { continue; }
                    Some(stream.node.clone())
                } else { None },
                input,
                output,
            };
            // Ambiguous vendor paths under the same USB device stay unclaimed.
            devices
                .entry(candidate.usb.clone())
                .and_modify(|previous| *previous = None)
                .or_insert(Some(device));
        }
        let exact_sayo = devices
            .values()
            .flatten()
            .any(|dev| matches!(dev.protocol, Protocol::Sayo(vendor_hid::SAYO_O3C)));
        devices
            .into_values()
            .flatten()
            .filter(|dev| {
                !exact_sayo
                    || !matches!(dev.protocol, Protocol::Sayo(pid) if pid != vendor_hid::SAYO_O3C)
            })
            .collect()
    }

    pub fn drive(
        self,
        cancelled: impl Fn() -> bool,
        on_map: impl FnMut(&[(u16, u16)]) -> bool,
        mut priority: impl FnMut(&[u16], &mut [u8]),
        update: impl FnMut(&Depths) -> io::Result<()>,
    ) -> io::Result<()> {
        if cancelled() {
            return Ok(());
        }
        let shape = |bytes: &[u8]| self.protocol.reports(bytes) == Some((self.input, self.output));
        if self.uses_usbfs() {
            let proof = self.node.open(self.id, false, shape)?;
            drop(proof);
            match super::usbfs::Keyboard::claim(&self.usb, &self.interface, self.id, &cancelled) {
                Ok(mut keyboard) => {
                    let result = match self.protocol {
                        Protocol::Nano68 => vendor_hid::mhub::drive_nano68(&mut keyboard, true, update),
                        Protocol::FuryM30 => vendor_hid::fury_m30::drive(&mut keyboard, update),
                        Protocol::Gt75 | Protocol::Ace68Gt | Protocol::Ace60 => vendor_hid::mhub::drive_extended(&mut keyboard, true, self.id, update),
                        _ => unreachable!("only exclusive M HUB routes claim USBFS"),
                    };
                    return result.and(keyboard.release());
                }
                Err(failure) if matches!(failure.kind(), io::ErrorKind::PermissionDenied | io::ErrorKind::WouldBlock | io::ErrorKind::Unsupported | io::ErrorKind::NotFound) => (),
                Err(failure) => return Err(failure),
            }
        }
        let file = self.node.open(self.id, !self.uses_usbfs(), shape)?;
        if !self.protocol.matches_product(self.id, &self.usb) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "USB product changed before opening the vendor session",
            ));
        }
        // SAFETY: advisory exclusion covers concurrent HallJoy HID writers on this node.
        if !self.uses_usbfs() && unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == -1 {
            return Err(io::Error::last_os_error());
        }
        let mut io = Keyboard {
            file,
            auxiliary: self.auxiliary.map(|node| node.open(self.id, false, dual_stream)).transpose()?,
            digital: if matches!(self.protocol, Protocol::Mad68ProR) {
                digital_keyboards(&self.usb).unwrap_or_default()
            } else { Vec::new() },
            started: Instant::now(),
            input: self.input,
            output: self.output,
            allow_hidpp_short: matches!(self.protocol, Protocol::LogitechRapid(_)),
            read_buffer: vec![0; self.input.bytes + 1],
            write_buffer: vec![0; self.output.bytes + usize::from(self.output.id == 0)],
            cancelled,
        };
        match self.protocol {
            Protocol::He80 => vendor_hid::drive_he80(&mut io, update),
            Protocol::BkX68 => vendor_hid::drive_bk_x68(&mut io, update),
            Protocol::Magcore87 => halljoy_mapping::magcore87::drive(&mut io, update),
            Protocol::OpenAir75 => halljoy_mapping::open_air75::drive(&mut io, update),
            Protocol::Hero => vendor_hid::hero::drive_with_priorities(&mut io, priority, update),
            Protocol::MelGeek => vendor_hid::melgeek::drive(&mut io, update),
            Protocol::SparkLink => vendor_hid::sparklink::drive(&mut io, self.id, update),
            Protocol::Addressed => vendor_hid::addressed::drive_with_priorities(&mut io, self.id, self.output.id == 9, priority, update),
            Protocol::MHub(model) => vendor_hid::mhub::drive(&mut io, model, update),
            Protocol::Nano68 => vendor_hid::mhub::drive_nano68(&mut io, false, update),
            Protocol::FuryM30 => Err(io::Error::new(io::ErrorKind::PermissionDenied, "FuryCube M30HE requires exclusive USB access")),
            Protocol::Gt75 | Protocol::Ace68Gt | Protocol::Ace60 => vendor_hid::mhub::drive_extended(&mut io, false, self.id, update),
            Protocol::Mad68ProR => {
                let revision = super::hidraw::hex(&self.usb.join("bcdDevice")).unwrap_or(0);
                vendor_hid::mad68pr::drive(&mut io, revision, update)
            }
            Protocol::Mad68Dual => {
                eprintln!("MADLIONS MAD 68 V2 Dual firmware suspends typing while analog mode is active.");
                vendor_hid::mad68_dual::drive(&mut io, update)
            }
            Protocol::LogitechRapid(product) => vendor_hid::logitech_rapid::drive(&mut io, product, update),
            Protocol::Witmod => vendor_hid::witmod::drive(&mut io, self.id, update),
            Protocol::CorsairK70 => vendor_hid::k70::drive(&mut io, update),
            Protocol::CorsairVanguard => vendor_hid::vanguard::drive(&mut io, update),
            Protocol::DrunkDeer(product) => vendor_hid::drunkdeer::drive(&mut io, product, update),
            Protocol::Apex(model) => model.drive(&mut io, update),
            Protocol::Mini60(product) => {
                let named_pro = fs::read_to_string(self.usb.join("product"))
                    .is_ok_and(|name| vendor_hid::mini60::pro_name(&name));
                vendor_hid::mini60::drive(&mut io, product, named_pro, update)
            }
            Protocol::Hex(model) => vendor_hid::drive_hex_with_priorities(&mut io, model, |keys, classes| priority(keys, classes), update),
            Protocol::Rm6x21(board) => vendor_hid::rm6x21::drive_with_layout(&mut io, board, on_map, update),
            Protocol::Sayo(pid) => vendor_hid::drive_sayo(&mut io, pid, update),
            Protocol::JingTai(profile) => vendor_hid::jingtai::drive(&mut io, profile, update),
        }
    }
}

pub(super) fn digital_keyboards(usb: &Path) -> io::Result<Vec<evdev::Device>> {
    let mut devices = Vec::new();
    for entry in fs::read_dir("/sys/class/input")?.filter_map(Result::ok) {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
        if !name.starts_with("event") || !entry.path().canonicalize().is_ok_and(|path| path.starts_with(usb)) {
            continue;
        }
        let device = evdev::Device::open(Path::new("/dev/input").join(name))?;
        if device.supported_keys().is_some_and(|keys| keys.contains(evdev::KeyCode::KEY_A)) {
            devices.push(device);
        }
    }
    Ok(devices)
}

fn dual_stream(bytes: &[u8]) -> bool {
    reports(bytes).is_some_and(|desc| desc.has_input(0xff88_0021, InputReport { id: 7, bytes: 3 }))
}

struct Keyboard<C> {
    file: File,
    auxiliary: Option<File>,
    digital: Vec<evdev::Device>,
    started: Instant,
    input: InputReport,
    output: InputReport,
    read_buffer: Vec<u8>,
    write_buffer: Vec<u8>,
    allow_hidpp_short: bool,
    cancelled: C,
}

impl<C: Fn() -> bool> Keyboard<C> {
    fn read_report(&mut self, buffer: &mut [u8], deadline: Duration, cleanup: bool) -> io::Result<Option<usize>> {
        let deadline = self.started + deadline;
        while let Some(size) = read_raw(
            &mut self.file,
            &mut self.read_buffer,
            deadline,
            &|| !cleanup && (self.cancelled)(),
        )? {
            let expected = size == self.input.bytes
                && (self.input.id == 0 || self.read_buffer[0] == self.input.id);
            let short = self.allow_hidpp_short && size == 7 && self.read_buffer[0] == 0x10;
            if !expected && !short {
                continue;
            }
            if size > buffer.len() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "HID report exceeds the decoder buffer",
                ));
            }
            buffer[..size].copy_from_slice(&self.read_buffer[..size]);
            return Ok(Some(size));
        }
        Ok(None)
    }
}

impl<C: Fn() -> bool> Transport for Keyboard<C> {
    fn now(&self) -> Duration {
        self.started.elapsed()
    }

    fn cancelled(&self) -> bool {
        (self.cancelled)()
    }

    fn write(&mut self, payload: &[u8], output: Output) -> io::Result<()> {
        let size = self.write_buffer.len();
        if payload.len() >= size {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "vendor payload exceeds HID report size",
            ));
        }
        self.write_buffer.fill(0);
        self.write_buffer[0] = self.output.id;
        self.write_buffer[1..1 + payload.len()].copy_from_slice(payload);
        let count = match output {
            Output::Interrupt => self.file.write(&self.write_buffer)?,
            Output::Control => {
                // SAFETY: HIDIOCSOUTPUT receives the writable buffer and its exact length.
                let request = match size {
                    64 => libc::_IOWR::<[u8; 64]>(b'H' as u32, 0x0b),
                    65 => libc::_IOWR::<[u8; 65]>(b'H' as u32, 0x0b),
                    _ => {
                        return Err(io::Error::new(
                            io::ErrorKind::Unsupported,
                            "unsupported control output report size",
                        ));
                    }
                };
                let sent = unsafe {
                    libc::ioctl(
                        self.file.as_raw_fd(),
                        request,
                        self.write_buffer.as_mut_ptr(),
                    )
                };
                if sent < 0 {
                    let error = io::Error::last_os_error();
                    return if matches!(error.raw_os_error(), Some(libc::ENOTTY | libc::EOPNOTSUPP))
                    {
                        Err(io::Error::new(io::ErrorKind::Unsupported, error))
                    } else {
                        Err(error)
                    };
                }
                sent as usize
            }
        };
        if count == size {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "short vendor HID write",
            ))
        }
    }

    fn read(&mut self, buffer: &mut [u8], deadline: Duration) -> io::Result<Option<usize>> {
        self.read_report(buffer, deadline, false)
    }

    fn read_cleanup(&mut self, buffer: &mut [u8], deadline: Duration) -> io::Result<Option<usize>> {
        self.read_report(buffer, deadline, true)
    }

    fn read_stream(&mut self, buffer: &mut [u8], deadline: Duration) -> io::Result<Option<usize>> {
        let file = self.auxiliary.as_mut().ok_or(io::ErrorKind::Unsupported)?;
        read_raw(file, buffer, self.started + deadline, &self.cancelled)
    }

    fn keyboard_released(&self) -> io::Result<bool> {
        if self.digital.is_empty() { return Err(io::ErrorKind::PermissionDenied.into()); }
        for keyboard in &self.digital {
            if keyboard.get_key_state()?.iter().next().is_some() { return Ok(false); }
        }
        Ok(true)
    }

    fn require_idle(&mut self) -> io::Result<()> {
        match self.file.read(&mut self.read_buffer) {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(error) => Err(error),
            Ok(0) => Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(_) => Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "unsolicited vendor report before JingTai request",
            )),
        }
    }

    fn discard_pending(&mut self) -> io::Result<()> {
        for _ in 0..64 {
            match self.file.read(&mut self.read_buffer) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(_) => {}
            }
        }
        Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "HID input queue did not become idle",
        ))
    }

    fn wait(&self, duration: Duration) {
        if !self.cancelled() && !duration.is_zero() {
            thread::sleep(duration);
        }
    }
}

#[cfg(all(test, feature = "desktop"))]
#[test]
fn bk_x68_wired_identity_collection_and_automatic_layout() {
    use std::io::Write;
    let root = std::env::temp_dir().join(format!("halljoy-bkx68-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let id = (0x0c45, 0x80cc);
    let route = Protocol::identify(id, &root).unwrap();
    assert!(matches!(route, Protocol::BkX68));
    assert!(!route.matches_product(id, &root));
    for (name, expected) in [("Alumix 104 Arita WL", false), ("BK-X68 ULTRA", false), ("BK-X68", true)] {
        let product = root.join("product");
        writeln!(File::create_new(&product).unwrap(), "{name}").unwrap();
        assert_eq!(route.matches_product(id, &root), expected);
        fs::remove_file(product).unwrap();
    }
    let mut desc = [0x06, 0x68, 0xff, 0x09, 0x61, 0xa1, 1, 0x75, 8, 0x95, 64, 0x81, 2, 0x91, 2, 0xc0];
    assert!(route.reports(&desc).is_some());
    desc[4] = 0x62;
    assert!(route.reports(&desc).is_none());
    desc[4] = 0x61;
    desc[10] = 63;
    assert!(route.reports(&desc).is_none());
    let catalog = crate::layouts::Catalog::load(&root).unwrap();
    let index = catalog.index(route.layout().unwrap()).unwrap();
    let keys = &catalog.items[index].keys;
    assert_eq!(keys.len(), 68);
    assert_eq!(keys[14].hid, 73);
    assert_eq!(keys[29].hid, 76);
    assert_eq!(keys[63].hid, 1033);
    fs::remove_dir(&root).unwrap();
}
