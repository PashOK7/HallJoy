#[cfg(target_os = "linux")]
use std::fs;
use super::hidraw::DigitalScans;
use super::hid_host::{File, attribute, lock};
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PollPolicy {
    BoundKeys,
    Rs6,
}

#[cfg(not(target_os = "android"))]
pub(super) fn restore_collection(mode:super::typing::Mode,descriptor:&[u8])->bool{
    let protocol=match mode{
        super::typing::Mode::ProR=>Protocol::Mad68ProR,
        super::typing::Mode::Dual=>Protocol::Mad68Dual,
    };
    protocol.reports(descriptor).is_some()
}

#[derive(Clone, Copy)]
enum Protocol {
    He80,
    BkX68,
    Boom68,
    Yotei104,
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
        Self::identify_by(id, || attribute(usb.join("product")).ok())
    }

    fn identify_by(id: (u16, u16), product: impl FnOnce() -> Option<String>) -> Option<Self> {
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
            vendor_hid::alumix104::USB => Some(Self::Yotei104),
            vendor_hid::boom68::USB => Some(Self::Boom68),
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
            (vendor_hid::steelseries::VENDOR, _) => {
                vendor_hid::steelseries::Model::from_usb(id).map(Self::Apex)
            }
            (0x0c45, product) if vendor_hid::mini60::name(product).is_some() => {
                Some(Self::Mini60(product))
            }
            (vendor_hid::SAYO_VID, pid) => Some(Self::Sayo(pid)),
            _ => vendor_hid::hex_model(id).map(Self::Hex).or_else(|| {
                if !vendor_hid::jingtai::candidate(id) {
                    return None;
                }
                let name = product()?;
                vendor_hid::jingtai::profile(id, &name).map(Self::JingTai)
            }),
        }
    }

    fn branded_rm6x21(id: (u16, u16), usb: &Path) -> bool {
        id.0 == 0x1ca2
            || ["product", "manufacturer"].into_iter().any(|field| {
                attribute(usb.join(field))
                    .is_ok_and(|label| vendor_hid::rm6x21::family_label(&label))
            })
    }

    fn exact(self)->Option<vendor_hid::exact::Device>{
        match self {
            Self::OpenAir75 => Some(vendor_hid::exact::AIR75),
            Self::He80 => Some(vendor_hid::exact::HE80),
            Self::BkX68 => Some(vendor_hid::exact::BK_X68),
            Self::Magcore87 => Some(vendor_hid::exact::MAGCORE87),
            _ => None,
        }
    }

    fn reports(self, descriptor: &[u8]) -> Option<(InputReport, InputReport)> {
        let desc = reports(descriptor)?;
        match self {
            Self::OpenAir75 | Self::He80 | Self::BkX68 | Self::Magcore87 => {
                let device=self.exact()?;
                let accept=|report: InputReport| device.matches_report(report.id,report.bytes);
                desc.match_io(device.usage,accept,accept)
            }
            Self::Boom68 => {
                let valid = |report: InputReport| report.id == 0 && matches!(report.bytes, 32 | 64);
                desc.match_io(vendor_hid::boom68::USAGE, valid, valid)
            }
            Self::Yotei104 | Self::Mini60(_) => {
                let expected = InputReport { id: 0, bytes: 64 };
                desc.match_io(
                    0xff68_0061,
                    |input| input == expected,
                    |output| output == expected,
                )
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
                let fixed = |report: InputReport| vendor_hid::addressed::report_shape(report.id,report.bytes);
                desc.match_io(0xff60_0061, fixed, fixed)
            }
            Self::Nano68 | Self::Gt75 | Self::Ace68Gt | Self::Ace60 | Self::FuryM30 => {
                let expected=InputReport{id:0,bytes:64};
                desc.dedicated_mhub_pair().then_some((expected,expected))
            }
            Self::MHub(_) | Self::Mad68ProR => {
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
                let valid = |r: InputReport| vendor_hid::hex_report(r.id,r.bytes);
                desc.match_io(vendor_hid::HEX_USAGE, valid, valid)
            }
            Self::Rm6x21(_) => {
                let valid=|r:InputReport|vendor_hid::rm6x21::report(r.id,r.bytes);
                desc.match_io(vendor_hid::rm6x21::COLLECTION,valid,valid)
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
            Self::OpenAir75 | Self::He80 | Self::BkX68 | Self::Magcore87 => self.exact().is_some_and(|d|
                attribute(usb.join("product")).is_ok_and(|p| d.product_matches(id,&p))),
            Self::Yotei104 => attribute(usb.join("product")).is_ok_and(|name| vendor_hid::alumix104::identity(id,&name)),
            Self::Boom68 => attribute(usb.join("product")).is_ok_and(|name| vendor_hid::boom68::identity(id, &name)),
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

type Control=std::sync::Arc<std::sync::Mutex<vendor_hid::mhub::Activation>>;

#[derive(Default)]
pub(super) struct ActivationHistory(BTreeMap<PathBuf,(super::Attachment,(u16,u16),Control)>);
impl ActivationHistory {
    pub(super) fn bind(&mut self,device:&mut VendorDevice,attachment:Option<super::Attachment>,generation:u32){
        if !device.uses_usbfs() && !matches!(device.protocol,Protocol::MHub(_)){return;}
        let Some(identity)=attachment else {return;};
        let slot=self.0.entry(device.usb.clone()).or_insert_with(||(identity,device.id,Control::default()));
        if (slot.0,slot.1)!=(identity,device.id){
            *slot=(identity,device.id,Control::default());
        }
        device.control=Some((slot.2.clone(),generation));
    }
    pub(super) fn prune(&mut self) {
        // One small item per physical port. Keep transient read failures and
        // pauses, never transfer a pending setting to a different generation.
        if self.0.len()>64 {
            self.0.retain(|path,(_,_,guard)|std::sync::Arc::strong_count(guard)>1 || super::Attachment::at(path).is_some());
        }
    }
}

pub struct VendorDevice {
    control:Option<(Control,u32)>,
    pub usb: PathBuf,
    node: Candidate,
    id: (u16, u16),
    protocol: Protocol,
    mad_control: bool,
    #[cfg(target_os = "linux")]
    interface: PathBuf,
    auxiliary: Option<Candidate>,
    input: InputReport,
    output: InputReport,
}

#[cfg(feature = "desktop")]
impl Protocol {
    fn layout(self) -> Option<&'static str> {
        match self {
            Protocol::He80 => Some(vendor_hid::exact::HE80.layout),
            Protocol::Boom68 => Some(vendor_hid::boom68::LAYOUT),
            Protocol::BkX68 => Some(vendor_hid::exact::BK_X68.layout),
            Protocol::Magcore87 => Some(vendor_hid::exact::MAGCORE87.layout),
            Protocol::JingTai(p) if p.name == halljoy_mapping::cloud98::NAME => Some("IPI Cloud98 ANSI"),
            Protocol::OpenAir75 => Some(vendor_hid::exact::AIR75.layout),
            Protocol::MelGeek => Some("MelGeek MADE68 Air ANSI"),
            Protocol::LogitechRapid(0xc364) => Some("Logitech G PRO X2 RAPID ANSI"),
            Protocol::Mini60(pid) => vendor_hid::mini60::name(pid),
            Protocol::Mad68ProR => Some("MADLIONS MAD 68 Pro R ANSI"),
            // O3C identity may be contradicted by configuration. Stage only with valid travel.
            Protocol::Hex(model) => Some(model.layout()),
            Protocol::Rm6x21(Some(id)) => vendor_hid::rm6x21::layout(id),
            _ => None,
        }
    }

}

#[cfg(feature = "desktop")]
pub(super) fn catalog_route(id:(u16,u16),product:&str)->Option<&'static str>{
    let route=Protocol::identify_by(id,||Some(product.to_owned()))?.report_route();
    Some(super::diagnostics::GROUPS[route as usize])
}

#[cfg(feature = "desktop")]
impl Protocol {
    fn report_route(self) -> super::diagnostics::RouteId {
        use super::diagnostics::RouteId;
        use vendor_hid::steelseries::Model;
        match self {
            Protocol::He80 => RouteId::He80,
            Protocol::Boom68 => RouteId::Boom68,
            Protocol::Yotei104 => RouteId::Yotei104,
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
}

impl VendorDevice {
    #[cfg(feature = "desktop")]
    pub(super) fn advisory_protocol(&self) -> u8 {
        // IDs in native_analog_routing.h. Only a *connected* protocol may
        // supply a model advisory. A USB match is not a connection.
        match self.protocol {
            Protocol::Hex(_) => 2,
            Protocol::Addressed => 3,
            Protocol::SparkLink => 4,
            Protocol::Rm6x21(_) => 6,
            Protocol::Hero => 12,
            Protocol::JingTai(p) if p.slice75() => 20,
            Protocol::JingTai(_) => 18,
            Protocol::Apex(_) => 25,
            Protocol::Mad68Dual => 26,
            Protocol::MHub(m) if m.is_arm() => 27,
            Protocol::Ace68Gt => 27,
            Protocol::MHub(_) | Protocol::Ace60 | Protocol::Nano68 | Protocol::FuryM30 => 29,
            Protocol::LogitechRapid(_) => 30,
            Protocol::MelGeek => 32,
            Protocol::CorsairVanguard => 33,
            Protocol::CorsairK70 => 34,
            Protocol::He80 => 43,
            Protocol::Magcore87 => 45,
            Protocol::Boom68 => 35,
            Protocol::BkX68 => 46,
            _ => 0,
        }
    }

    #[cfg(feature = "desktop")]
    pub(super) fn report_route(&self) -> super::diagnostics::RouteId {
        self.protocol.report_route()
    }

    #[cfg(feature = "desktop")]
    pub fn layout(&self) -> Option<&'static str> {
        use halljoy_mapping::verified_layout::{find, mhub};
        match self.protocol {
            Protocol::Gt75 | Protocol::Ace68Gt | Protocol::Ace60 | Protocol::MHub(_) | Protocol::FuryM30 | Protocol::Nano68 => mhub(self.id),
            Protocol::Apex(_) if self.id == (0x1038, 0x1610) => find("steelseries-apex", "APEXPRO-1038-1610"),
            _ => self.protocol.layout(),
        }
    }

    pub(super) fn observation_only(&self) -> bool { matches!(self.protocol,Protocol::Yotei104) }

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
            Protocol::Boom68 => "LANGTU BOOM68-USB",
            Protocol::Yotei104 => "Red Square Alumix 104 Yotei",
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

    pub(super) fn optional_logitech(&self) -> bool {
        matches!(self.protocol, Protocol::LogitechRapid(pid)
            if pid != vendor_hid::logitech_rapid::PRO_X2)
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
                Protocol::CorsairVanguard => Some(vendor_hid::vanguard::INTERFACE),
                _ => protocol.exact().and_then(|d|d.interface),
            };
            if interface.is_some_and(|number| candidate.number() != Some(number)) {
                continue;
            }
            let Some((input, output)) = protocol.reports(descriptor) else {
                continue;
            };
            if matches!(protocol,Protocol::Nano68 | Protocol::Ace68Gt | Protocol::FuryM30 | Protocol::MHub(_) | Protocol::Gt75 | Protocol::Ace60)
                && !vendor_hid::mhub::control_pair(candidate.id,candidate.number(),0x0001_0000,input.bytes,output.bytes)
            {continue;}
            if !protocol.matches_product(candidate.id, &candidate.usb) {
                continue;
            }
            let device = Self {
                control:None,
                usb: candidate.usb.clone(),
                node: candidate.node.clone(),
                id: candidate.id,
                protocol,
                mad_control: matches!(protocol, Protocol::Mad68ProR) && candidate.number() == Some(1)
                    && !cfg!(target_os = "android"),
                #[cfg(target_os = "linux")]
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
            vendor_hid::unique_candidate(&mut devices, candidate.usb.clone(), device);
        }
        // Multiple matching Yotei collections (even across USB ports) are ambiguous.
        if inventory.iter().filter(|item|item.id==vendor_hid::alumix104::USB &&
            item.descriptor().is_some_and(|d|Protocol::Yotei104.reports(d).is_some()) &&
            Protocol::Yotei104.matches_product(item.id,&item.usb)).take(2).count()>1 {
            devices.retain(|_,v|!v.as_ref().is_some_and(Self::observation_only));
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

    /// Only the dedicated command channel is always opened read/write.
    /// USBFS routes and MAD68 Pro R have a passive or conditional path.
    #[cfg(target_os = "linux")]
    pub(super) fn required_writer(&self) -> Option<&Candidate> {
        let optional = self.optional_logitech()
            || matches!(self.protocol, Protocol::Sayo(pid) if pid != vendor_hid::SAYO_O3C);
        (!self.uses_usbfs() && !optional && !matches!(self.protocol, Protocol::Mad68ProR))
            .then_some(&self.node)
    }

    pub(super) fn is_spark(&self) -> bool {
        matches!(self.protocol, Protocol::SparkLink)
    }

    pub fn drive(
        self,
        cancelled: impl Fn() -> bool,
        proof: &std::cell::Cell<super::Proof>,
        mut stage: impl FnMut(&'static str, &[(u16, u16)]) -> bool,
        mut priority: impl FnMut(PollPolicy, &[u16], &mut [u8]),
        spark: Option<&std::sync::atomic::AtomicU16>,
        observe_hero: impl FnMut(&[vendor_hid::hero::Reading]),
        update: impl FnMut(&Depths) -> io::Result<()>,
    ) -> io::Result<()> {
        if cancelled() {
            return Ok(());
        }
        // Only control sessions acquire this mutex. The discovery and UI
        // threads never wait for it or retain a pointer to device settings.
        let activation=||->io::Result<_>{
            let (guard,generation)=self.control.as_ref().ok_or(io::ErrorKind::NotConnected)?;
            let mut value=guard.try_lock().map_err(|_|io::ErrorKind::WouldBlock)?;
            value.generation(*generation);
            Ok(value)
        };
        let shape = |bytes: &[u8]| self.protocol.reports(bytes) == Some((self.input, self.output));
        #[cfg(target_os = "linux")]
        if self.uses_usbfs() {
            let proof = self.node.open(self.id, false, shape)?;
            drop(proof);
            match super::usbfs::Keyboard::claim(&self.usb, &self.interface, self.id, &cancelled) {
                Ok(mut keyboard) => {
                    let result = match self.protocol {
                        Protocol::Nano68 => vendor_hid::mhub::drive_nano68(&mut keyboard, &mut *activation()?, true, update),
                        Protocol::FuryM30 => vendor_hid::fury_m30::drive(&mut keyboard, &mut *activation()?, update),
                        Protocol::Gt75 | Protocol::Ace68Gt | Protocol::Ace60 => vendor_hid::mhub::drive_extended(&mut keyboard, &mut *activation()?, true, self.id, update),
                        _ => unreachable!("only exclusive M HUB routes claim USBFS"),
                    };
                    return result.and(keyboard.release());
                }
                Err(failure) if matches!(failure.kind(), io::ErrorKind::PermissionDenied | io::ErrorKind::WouldBlock | io::ErrorKind::Unsupported | io::ErrorKind::NotFound) => (),
                Err(failure) => return Err(failure),
            }
        }
        // Android already owns its USB host interface exclusively. Active
        // M HUB needs the same endpoint proof as the Linux USBFS backend.
        #[cfg(target_os = "android")]
        let exclusive = self.uses_usbfs() && self.node.exclusive_pair();
        #[cfg(any(windows,target_os="macos"))]
        let control = if self.uses_usbfs() {
            match self.node.open_control(self.id,shape) {
                Ok(owned)=>Some(owned),
                Err(denied) if matches!(denied.kind(),io::ErrorKind::PermissionDenied | io::ErrorKind::WouldBlock | io::ErrorKind::Unsupported) => None,
                Err(error)=>return Err(error),
            }
        }else{None};
        #[cfg(any(windows,target_os="macos"))]
        let exclusive = control.is_some();
        #[cfg(any(target_os="android",target_os="linux"))]
        let control:Option<File>=None;
        #[cfg(target_os="linux")]
        let exclusive = false;
        // The reviewed firmware can suppress typing and rebase sensors.
        // Leave the passive stream available if control is not established.
        let mad = matches!(self.protocol, Protocol::Mad68ProR);
        let digital = if mad && !cfg!(target_os = "android") {
            DigitalScans::open(&self.usb)
        } else { Vec::new() };
        let mut mad_revision = 0;
        if self.mad_control && !digital.is_empty() {
            #[cfg(target_os = "linux")]
            let pair = super::usbfs::endpoints(&self.interface) == Some((0x82, 0x04));
            #[cfg(not(target_os = "linux"))]
            let pair = true;
            if pair {
                mad_revision = super::hidraw::hex(&self.usb.join("bcdDevice")).unwrap_or(0);
            }
        }
        let shared_nano=cfg!(windows) && matches!(self.protocol,Protocol::Nano68) && !exclusive;
        let mut writer = if mad {
            mad_revision == vendor_hid::mad68pr::REVIEWED
        } else {
            !self.uses_usbfs() || exclusive || shared_nano
        };
        let file = match control.map_or_else(||self.node.open(self.id, writer, shape), Ok) {
            Err(denied) if mad && writer && denied.kind() == io::ErrorKind::PermissionDenied => {
                mad_revision = 0;
                writer = false;
                self.node.open(self.id, false, shape)?
            }
            Err(_) if shared_nano && writer => {
                writer=false;
                self.node.open(self.id,false,shape)?
            }
            result => result?,
        };
        if !self.protocol.matches_product(self.id, &self.usb) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "USB product changed before opening the vendor session",
            ));
        }
        if writer { lock(&file)?; }
        #[cfg(not(target_os="android"))]
        let restore = match self.protocol {
            Protocol::Mad68ProR if writer => {
                match super::typing::Guard::start(super::typing::Mode::ProR, &file, &self.node) {
                    Ok(guard)=>Some(guard),
                    Err(_error)=>{
                        // A passive A0 stream remains useful with no A8 commands.
                        #[cfg(feature="desktop")]
                        super::diagnostics::guard_unavailable(self.id,&_error);
                        mad_revision=0;
                        None
                    }
                }
            }
            Protocol::Mad68Dual => Some(super::typing::Guard::start(
                super::typing::Mode::Dual, &file, &self.node
            ).map_err(|error|io::Error::new(error.kind(),format!("MAD68 Dual typing recovery unavailable: {error}")))?),
            _=>None,
        };
        let mut io = Keyboard {
            #[cfg(not(target_os="android"))]
            restore,
            stage: &mut stage,
            file,
            revision: if matches!(self.protocol,Protocol::Boom68) {
                super::hidraw::hex(&self.usb.join("bcdDevice")).unwrap_or(0)
            }else{0},
            auxiliary: self.auxiliary.map(|node| node.open(self.id, false, dual_stream)).transpose()?,
            digital,
            started: Instant::now(),
            input: self.input,
            output: self.output,
            allow_hidpp_short: matches!(self.protocol, Protocol::LogitechRapid(_)),
            read_buffer: vec![0; self.input.bytes + 1],
            write_buffer: vec![0; self.output.bytes + usize::from(self.output.id == 0)],
            cancelled,
        };
        if shared_nano && writer {
            let (state,_version)=vendor_hid::mhub::inspect_nano68(&mut io);
            #[cfg(feature="desktop")]
            super::diagnostics::nano68(state,_version);
            if state==vendor_hid::mhub::Inspection::ForeignFirmware {
                return Err(io::Error::new(io::ErrorKind::InvalidData,"Nano68 shared firmware is unreviewed"));
            }
            io.file=self.node.open(self.id,false,shape)?;
        }
        match self.protocol {
            Protocol::He80 => vendor_hid::drive_he80(&mut io, update),
            Protocol::Yotei104 => vendor_hid::alumix104::observe(&mut io, |_report| {
                #[cfg(feature="desktop")]
                super::diagnostics::yotei(_report);
            }),
            Protocol::Boom68 => vendor_hid::boom68::drive(
                &mut io, (self.input.bytes, self.output.bytes),
                |keys, classes| priority(PollPolicy::BoundKeys, keys, classes),
                || proof.set(super::Proof::BoomStatus), update,
            ),
            Protocol::BkX68 => vendor_hid::drive_bk_x68(&mut io, update),
            Protocol::Magcore87 => halljoy_mapping::magcore87::drive(&mut io, update),
            Protocol::OpenAir75 => halljoy_mapping::open_air75::drive(&mut io, update),
            Protocol::Hero => vendor_hid::hero::drive_observed(
                &mut io, |keys, classes| priority(PollPolicy::BoundKeys, keys, classes), observe_hero, update,
            ),
            Protocol::MelGeek => vendor_hid::melgeek::drive(&mut io, update),
            Protocol::SparkLink => vendor_hid::sparklink::drive_with_settings(&mut io, self.id, || {
                spark.map(|live| halljoy_mapping::sparklink::Polling::unpack(
                    live.load(std::sync::atomic::Ordering::Relaxed),
                )).unwrap_or_default()
            }, update),
            Protocol::Addressed => vendor_hid::addressed::drive_with_priorities(
                &mut io, self.id, self.output.id == 9,
                |keys, classes| priority(PollPolicy::BoundKeys, keys, classes), update,
            ),
            Protocol::MHub(model) => vendor_hid::mhub::drive(&mut io, &mut *activation()?, model, update),
            Protocol::Nano68 => vendor_hid::mhub::drive_nano68(&mut io, &mut *activation()?, exclusive, update),
            Protocol::FuryM30 if exclusive => vendor_hid::fury_m30::drive(&mut io, &mut *activation()?, update),
            Protocol::FuryM30 => Err(io::Error::new(io::ErrorKind::PermissionDenied, "FuryCube M30HE requires exclusive USB access")),
            Protocol::Gt75 | Protocol::Ace68Gt | Protocol::Ace60 => vendor_hid::mhub::drive_extended(&mut io, &mut *activation()?, exclusive, self.id, update),
            Protocol::Mad68ProR => vendor_hid::mad68pr::drive(&mut io, mad_revision, update),
            Protocol::Mad68Dual => {
                eprintln!("MADLIONS MAD 68 V2 Dual firmware suspends typing while analog mode is active.");
                vendor_hid::mad68_dual::drive(&mut io, update)
            }
            Protocol::LogitechRapid(product) => vendor_hid::logitech_rapid::drive_with_keys(
                &mut io, product, || super::logitech::Keyboard::open(&self.usb), update,
            ),
            Protocol::Witmod => vendor_hid::witmod::drive(&mut io, self.id, update),
            Protocol::CorsairK70 => vendor_hid::k70::drive(&mut io, update),
            Protocol::CorsairVanguard => vendor_hid::vanguard::drive(&mut io, update),
            Protocol::DrunkDeer(product) => vendor_hid::drunkdeer::drive(&mut io, product, update),
            Protocol::Apex(model) => model.drive(&mut io, update),
            Protocol::Mini60(product) => {
                let named_pro = attribute(self.usb.join("product"))
                    .is_ok_and(|name| vendor_hid::mini60::pro_name(&name));
                vendor_hid::mini60::drive(&mut io, product, named_pro, update)
            }
            Protocol::Hex(model) => vendor_hid::drive_hex_with_priorities(
                &mut io, model, |keys, classes| priority(PollPolicy::Rs6, keys, classes), update,
            ),
            Protocol::Rm6x21(board) => vendor_hid::rm6x21::drive(&mut io, board, update),
            Protocol::Sayo(pid) => vendor_hid::drive_sayo(&mut io, pid, update),
            Protocol::JingTai(profile) => vendor_hid::jingtai::drive(&mut io, profile, update),
        }
    }
}

#[cfg(target_os = "linux")]
pub(super) fn digital_keyboards(usb: &Path) -> io::Result<Vec<evdev::Device>> {
    digital_keyboards_on(usb, |_| true)
}

// A USB port name and an event number can both be reused. Verify that
// the read-only fd still names this sysfs device after the open.
#[cfg(target_os = "linux")]
pub(super) fn digital_keyboards_on(
    usb: &Path,
    accepts: impl Fn(&Path) -> bool,
) -> io::Result<Vec<evdev::Device>> {
    use std::os::unix::fs::MetadataExt;
    let mut devices = Vec::new();
    for entry in fs::read_dir("/sys/class/input")?.filter_map(Result::ok) {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
        if !name.starts_with("event") { continue; }
        let Ok(path) = entry.path().canonicalize() else { continue };
        if !path.starts_with(usb) || !accepts(&path) { continue; }
        let fd = File::open(Path::new("/dev/input").join(name))?;
        let id = fd.metadata()?.rdev();
        let sys = format!("/sys/dev/char/{}:{}", libc::major(id), libc::minor(id));
        if fs::canonicalize(sys)? != path { return Err(io::ErrorKind::NotConnected.into()); }
        let device = evdev::Device::from_fd(fd.into())?;
        if device.supported_keys().is_some_and(|keys| keys.contains(evdev::KeyCode::KEY_A)) {
            devices.push(device);
        }
    }
    Ok(devices)
}

fn dual_stream(bytes: &[u8]) -> bool {
    reports(bytes).is_some_and(|desc| desc.has_input(0xff88_0021, InputReport { id: 7, bytes: 3 }))
}

struct Keyboard<'a, C> {
    #[cfg(not(target_os="android"))]
    restore:Option<super::typing::Guard>,
    stage: &'a mut super::StageLayout<'a>,
    file: File,
    revision: u16,
    auxiliary: Option<File>,
    digital: Vec<DigitalScans>,
    started: Instant,
    input: InputReport,
    output: InputReport,
    read_buffer: Vec<u8>,
    write_buffer: Vec<u8>,
    allow_hidpp_short: bool,
    cancelled: C,
}

impl<C: Fn() -> bool> Keyboard<'_, C> {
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

impl<C: Fn() -> bool> Transport for Keyboard<'_, C> {
    #[cfg(not(target_os="android"))]
    fn restore_pending(&mut self, pending:bool)->io::Result<()>{
        self.restore.as_mut().ok_or(io::ErrorKind::NotConnected)?.set(pending)
    }
    fn revision(&self)->u16 {self.revision}
    fn sonix(&mut self,_data:&vendor_hid::sonix::Summary,_connected:bool){
        #[cfg(feature="desktop")]
        super::diagnostics::sonix(_data,_connected);
    }

    fn stage_layout(&mut self, preset: &'static str, map: &[(u16, u16)]) -> bool {
        (self.stage)(preset, map)
    }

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
            Output::Control => super::hid_host::control_output(&self.file, &mut self.write_buffer)?,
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
            if !keyboard.released()? { return Ok(false); }
        }
        Ok(true)
    }

    fn keyboard_state(&mut self, down: &mut [bool; halljoy_mapping::KEY_COUNT]) -> io::Result<()> {
        if self.digital.is_empty() { return Err(io::ErrorKind::PermissionDenied.into()); }
        for keyboard in &mut self.digital {
            keyboard.collect_checked(down)?;
        }
        Ok(())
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
#[cfg(target_os = "linux")]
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
