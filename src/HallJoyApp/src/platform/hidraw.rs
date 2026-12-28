use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, TryRecvError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use halljoy_mapping::{
    Depths, KEY_COUNT,
    keychron_depth::{PACKET_BYTES, Packet, Transport},
    keychron_hid, neo65_hid,
    nuphy::bloody,
    rongyuan::{MX82_USB, wired_usb_candidate},
};

use crate::{
    descriptor::{
        InputReport, PID, Passive, REVISION, VID, is_hjo_serial, is_raw_collection, reports,
    },
    rongyuan::{self, Input, MAX_TRAVEL, Report, Wire},
};

use super::hid_host::{self, File, attribute, lock, ready};
pub(super) use super::hid_host::{Candidate, UsbInterface, hex, inventory};
use halljoy_mapping::report_rates::{Kind, received};

const REPLY_TIMEOUT: Duration = Duration::from_millis(120);
const READ_SLICE_MS: i32 = 10;

#[derive(Clone, Copy)]
pub(super) enum Feature { Set, Get }

// Match only the alternate NuPhy USB identities and their proven MI_00 controller.
pub(super) fn nuphy_gamepad_modes(
    inventory: &[UsbInterface],
) -> std::collections::BTreeMap<PathBuf, &'static str> {
    let mut found = std::collections::BTreeMap::new();
    for device in inventory {
        let Some((name, xinput_capable)) =
            halljoy_mapping::nuphy::gamepad_model(device.id.0, device.id.1)
        else { continue };
        let hid_pad = device.number() == Some(0) && device.descriptor().and_then(reports)
            .is_some_and(|geometry| geometry.input_usage(0x0001_0005));
        let xinput = xinput_capable && hid_host::xinput(&device.usb);
        if hid_pad || xinput {
            found.insert(device.usb.clone(), name);
        }
    }
    found
}

pub(super) fn read_raw(
    file: &mut File,
    buffer: &mut [u8],
    deadline: Instant,
    cancelled: &impl Fn() -> bool,
) -> io::Result<Option<usize>> {
    while !cancelled() {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        let timeout = remaining
            .as_nanos()
            .div_ceil(1_000_000)
            .clamp(1, READ_SLICE_MS as u128) as i32;
        match ready(file, timeout) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
        match file.read(buffer) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(size) => {
                received(Kind::HidInput);
                return Ok(Some(size));
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

pub const HATOR: (u16, u16) = (0x379a, 0x1809);

pub struct RongYuan<C> {
    usb:PathBuf,
    reference:Option<Vec<DigitalScans>>,
    control: File,
    input: Option<File>,
    wire: Wire,
    reader: Option<DepthReader>,
    started: Instant,
    cancelled: C,
}

#[derive(Default)]
struct Collections {
    controls: Vec<Candidate>,
    stream: Vec<Candidate>,
    alternate: Vec<Candidate>,
}

pub struct RongYuanDevice {
    pub usb: PathBuf,
    id: (u16, u16),
    pub(super) control: Candidate,
    input: Option<Candidate>,
    alternate: bool,
}

impl RongYuanDevice {
    #[cfg(feature = "desktop")]
    pub(super) fn receiver(&self) -> bool { rongyuan::receiver::candidate(self.id) }

    pub fn discover(devices: &[UsbInterface], hator_only: bool) -> Vec<Self> {
        let mut keyboards = std::collections::BTreeMap::new();
        for device in devices {
            let id = device.id;
            let receiver = rongyuan::receiver::candidate(id);
            if (!wired_usb_candidate(id.0, id.1) && !receiver) || (hator_only && id != HATOR) {
                continue;
            }
            let usb = &device.usb;
            // Keep a discovery receipt even if the host cannot read any descriptors.
            let pair: &mut Collections = keyboards.entry((usb.to_path_buf(), id)).or_default();
            let Some(descriptor) = device.descriptor().and_then(reports) else {
                continue;
            };
            let candidate = &device.node;
            let interface = device.number();
            let require_mi02 = receiver || id == HATOR || id == (0x39ab, 0x9016);
            if (!require_mi02 || interface == Some(2)) && descriptor.rongyuan_control(require_mi02 || id == MX82_USB)
            {
                pair.controls.push(candidate.clone());
            }
            if descriptor.rongyuan_input().is_some() {
                pair.stream.push(candidate.clone());
            } else if id == (0x3151, 0x502c)
                && interface == Some(1)
                && descriptor.jedel_input().is_some()
                && attribute(usb.join("product"))
                    .is_ok_and(|value| value.trim_end().eq_ignore_ascii_case("JEDEL KL166"))
            {
                pair.alternate.push(candidate.clone());
            }
        }
        #[cfg(feature = "desktop")]
        super::diagnostics::rongyuan_inventory(keyboards.iter().map(|((_, id), pair)| {
            (*id, pair.controls.len(), pair.stream.len())
        }));
        let mut devices = Vec::new();
        for ((usb, id), pair) in keyboards {
            let [control] = pair.controls.as_slice() else {
                continue;
            };
            let receiver = rongyuan::receiver::candidate(id);
            let feature_only = id == MX82_USB && pair.stream.is_empty();
            let (inputs, alternate) = if !receiver && !feature_only && pair.stream.is_empty() {
                (&pair.alternate, true)
            } else {
                (&pair.stream, false)
            };
            let input = match inputs.as_slice() {
                [input] => Some(input.clone()),
                [] if receiver || feature_only => None,
                _ => continue,
            };
            devices.push(Self {
                usb,
                id,
                control: control.clone(),
                input,
                alternate,
            });
        }
        devices
    }

    pub fn open<C: Fn() -> bool>(self, cancelled: C) -> io::Result<RongYuan<C>> {
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let require_ffff = rongyuan::receiver::candidate(self.id) || matches!(self.id, HATOR | MX82_USB | (0x39ab, 0x9016));
        let same=self.input.as_ref().is_some_and(|node|self.control.same_collection(node));
        let accepts=|descriptor:&crate::descriptor::Reports| {
            if self.alternate {descriptor.jedel_input()}else{descriptor.rongyuan_input()}
        };
        #[cfg(target_os="android")]
        use super::hid_host::lock_input;
        #[cfg(not(target_os="android"))]
        let lock_input=lock;
        let report = |_stage: &'static str| move |_e: &io::Error| {
            #[cfg(feature = "desktop")]
            if halljoy_mapping::rongyuan::trace_wired(self.id) {
                super::diagnostics::wired(self.id, rongyuan::WiredEvent::OpenFailed {
                    stage: _stage, kind: _e.kind(),
                });
            }
        };
        let (control,input)=rongyuan::open_pair(&cancelled,
            ||self.control.open(self.id,true,|bytes|reports(bytes).is_some_and(|d|
                d.rongyuan_control(require_ffff)&&(!same||accepts(&d).is_some())))
                .inspect_err(report("open_control")),
            |file| lock(file).inspect_err(report("claim_control")),
            |control|self.input.map(|node|if same{
                control.try_clone()
            }else{
                // IOHID opens are nonseizing. macOS uses the writable flag
                // to acquire the cooperating per-service lease.
                node.open(self.id,cfg!(target_os="macos"),|bytes|
                    reports(bytes).is_some_and(|d|accepts(&d).is_some()))
            }).transpose().inspect_err(report("open_input")),
            |input|if same{Ok(())}else{lock_input(input).inspect_err(report("claim_input"))})
            .inspect_err(|_e|{
                #[cfg(feature="desktop")]
                if rongyuan::busy(_e){super::diagnostics::rongyuan_busy(self.id,_e);}
            })?;
        let wire = Wire {
            vendor: self.id.0,
            product: self.id.1,
            alternate_input: self.alternate,
        };
        Ok(RongYuan {
            usb:self.usb,reference:None,
            control,
            input,
            wire,
            reader: None,
            started: Instant::now(),
            cancelled,
        })
    }
}

pub(super) fn feature_report(file: &File, op: Feature, report: &mut Report) -> io::Result<()> {
    hid_host::feature(file, op, report)?;
    if let Feature::Get = op { received(Kind::FeatureRead); }
    Ok(())
}

fn rongyuan_exchange(file: &File, mut request: Report) -> io::Result<Report> {
    use halljoy_mapping::rongyuan::{
        halljoy_ry_board, halljoy_ry_travel, halljoy_ry_valid_assignments,
    };
    let command = request[1];
    feature_report(file, Feature::Set, &mut request)?;
    let deadline = Instant::now() + Duration::from_millis(100);
    loop {
        // Match the existing control exchange gap before checking for readiness.
        thread::sleep(Duration::from_millis(10));
        let mut reply = [0; 65];
        feature_report(file, Feature::Get, &mut reply)?;
        let ready = match command {
            0x8f => halljoy_ry_board(&reply) != 0,
            0x80 => reply[..2] == [0, 0x80],
            0xe6 => reply[..3] == [0, 0xe6, 0xaa],
            0x84 => reply[..2] == [0, 0x84] && reply[2] < 8,
            0x8a => halljoy_ry_valid_assignments(&reply),
            0xe5 => halljoy_ry_travel(&reply, 1000, &mut [0; 32]),
            _ => false,
        };
        if ready {
            return Ok(reply);
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("RongYuan feature {command:02x} reply did not become ready"),
            ));
        }
    }
}

struct DepthReader {
    requests: mpsc::SyncSender<Report>,
    replies: mpsc::Receiver<io::Result<Report>>,
    thread: JoinHandle<()>,
}

impl DepthReader {
    fn start(control: File) -> io::Result<Self> {
        let (requests, receive) = mpsc::sync_channel(1);
        let (send, replies) = mpsc::channel();
        let counts = halljoy_mapping::report_rates::Session::current();
        let thread = thread::Builder::new()
            .name("rongyuan-depth".into())
            .spawn(move || {
                let _scope = counts.as_ref().map(|session| session.enter());
                while let Ok(request) = receive.recv() {
                    if send.send(rongyuan_exchange(&control, request)).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            requests,
            replies,
            thread,
        })
    }

    fn finish(self) -> io::Result<()> {
        drop(self.requests);
        self.thread
            .join()
            .map_err(|_| io::Error::other("RongYuan depth reader stopped"))
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn depth_worker_reports_a_control_error_and_joins() -> io::Result<()> {
    let reader = DepthReader::start(File::open("/dev/null")?)?;
    reader
        .requests
        .try_send([0; 65])
        .map_err(io::Error::other)?;
    let result = reader
        .replies
        .recv_timeout(Duration::from_secs(2))
        .map_err(io::Error::other)?;
    assert_eq!(result.unwrap_err().raw_os_error(), Some(libc::ENOTTY));
    reader.finish()
}

impl<C: Fn() -> bool> rongyuan::Transport for RongYuan<C> {
    fn wired(&mut self, _event: rongyuan::WiredEvent) {
        #[cfg(feature = "desktop")]
        super::diagnostics::wired((self.wire.vendor, self.wire.product), _event);
    }
    fn wireless(&mut self,_event:rongyuan::receiver::Progress){
        #[cfg(feature="desktop")]
        super::diagnostics::wireless(_event);
    }
    fn womier(&mut self,_event:rongyuan::womier::Evidence){
        #[cfg(feature="desktop")]
        super::diagnostics::womier(_event);
    }
    fn reference(&mut self,down:&mut[bool;KEY_COUNT])->bool{
        let sources=self.reference.get_or_insert_with(||DigitalScans::open(&self.usb));
        !sources.is_empty()&&sources.iter_mut().all(|source|source.collect_checked(down).is_ok())
    }
    fn wire(&self) -> Wire {
        self.wire
    }

    fn send(&mut self, mut report: Report) -> io::Result<()> {
        feature_report(
            &self.control,
            Feature::Set,
            &mut report,
        )
    }

    fn exchange(&mut self, report: Report) -> io::Result<Report> {
        rongyuan_exchange(&self.control, report)
    }

    fn receiver_get(&mut self) -> io::Result<Report> {
        let mut report = [0; 65];
        feature_report(&self.control, Feature::Get, &mut report)?;
        Ok(report)
    }

    fn has_interrupt(&self) -> bool {
        self.input.is_some()
    }

    fn read(&mut self, wait: bool) -> io::Result<Input> {
        let Some(input) = self.input.as_mut() else { return Ok(Input::Idle) };
        let timeout = if wait { READ_SLICE_MS } else { 0 };
        if !ready(input, timeout)? { return Ok(Input::Idle); }
        let mut bytes = [0; MAX_TRAVEL + 1];
        let result = input.read(&mut bytes);
        if matches!(result, Ok(n) if n != 0) { received(Kind::HidInput); }
        match result {
            Ok(0) => Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(size)
                if size == 32
                    || (self.wire.alternate_input && (5..=MAX_TRAVEL).contains(&size)) =>
            {
                Ok(Input::Travel(bytes[..MAX_TRAVEL].try_into().unwrap(), size))
            }
            Ok(_) => Ok(Input::Malformed),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(Input::Idle),
            Err(error) => Err(error),
        }
    }

    fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    fn request_depth_page(&mut self, request: Report) -> io::Result<()> {
        if self.reader.is_none() {
            self.reader = Some(DepthReader::start(self.control.try_clone()?)?);
        }
        self.reader
            .as_ref()
            .unwrap()
            .requests
            .try_send(request)
            .map_err(|error| io::Error::other(format!("RongYuan depth request queue: {error}")))
    }

    fn take_depth_page(&mut self) -> Option<io::Result<Report>> {
        match self.reader.as_ref()?.replies.try_recv() {
            Ok(reply) => Some(reply),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                let ended = self.finish_depth_reads();
                Some(ended.and(Err(io::Error::other("RongYuan depth reader disconnected"))))
            }
        }
    }

    fn finish_depth_reads(&mut self) -> io::Result<()> {
        self.reader.take().map_or(Ok(()), DepthReader::finish)
    }

    fn cancelled(&self) -> bool {
        (self.cancelled)()
    }
}

pub struct PassiveDevice {
    pub usb: PathBuf,
    node: Candidate,
    id: (u16, u16),
    revision: u16,
    reports: Vec<(Passive, InputReport)>,
}

pub struct PassiveKeyboard {
    file: File,
    #[cfg(feature = "desktop")]
    ms98: super::diagnostics::Ms98Evidence,
    repair: Option<(super::otiim::Recovery, Candidate, u16)>,
    id: (u16, u16),
    reports: Vec<(Passive, InputReport)>,
    buffer: [u8; 4097],
    depth: halljoy_mapping::Depths,
}

impl PassiveDevice {
    pub(super) fn alternate_gamepad(&self) -> bool {
        halljoy_mapping::nuphy::gamepad_model(self.id.0, self.id.1).is_some()
    }

    pub(super) fn requires_driver_stream(&self) -> bool {
        matches!(self.reports[0].0, Passive::Razer | Passive::Tartarus)
    }

    pub fn layout(&self) -> Option<&'static str> {
        halljoy_mapping::nuphy::passive_layout(self.id.0, self.id.1)
    }

    #[cfg(feature = "desktop")]
    pub(super) fn report_route(&self) -> super::diagnostics::RouteId {
        use super::diagnostics::RouteId;
        match self.reports[0].0 {
            Passive::Wooting(_) => RouteId::Wooting,
            Passive::A0 => RouteId::A0,
            Passive::Razer => RouteId::Razer,
            Passive::Tartarus => RouteId::Tartarus,
        }
    }

    pub fn name(&self) -> &'static str {
        match self.reports[0].0 {
            Passive::Wooting(_) => "Wooting",
            Passive::A0 => self.layout().unwrap_or("NuPhy / DrunkDeer A0"),
            Passive::Razer => "Razer Huntsman analog",
            Passive::Tartarus => "Razer Tartarus Pro",
        }
    }

    pub fn discover(inventory: &[UsbInterface]) -> Vec<Self> {
        let mut devices = std::collections::BTreeMap::new();
        let mut ambiguous = std::collections::BTreeSet::new();
        #[cfg(feature = "desktop")]
        let mut ms98 = super::diagnostics::Ms98Scan::default();
        for device in inventory {
            let id = device.id;
            #[cfg(feature = "desktop")]
            if id == bloody::USB {
                ms98.found = true;
                ms98.mi01 += usize::from(device.number() == Some(1));
            }
            if !matches!(id, (0x31e3 | 0x19f5, _) | (0x03eb, 0xff01 | 0xff02) | bloody::USB)
                && halljoy_mapping::razer::report_id(id.0, id.1) == 0
                && id != halljoy_mapping::razer::TARTARUS_USB
            {
                continue;
            }
            if !halljoy_mapping::nuphy::passive_interface(id.0,id.1,device.number())
            {
                continue;
            }
            let usb = &device.usb;
            let revision = hex(&usb.join("bcdDevice")).unwrap_or(0);
            let Some(geometry) = device.descriptor().and_then(reports) else {
                continue;
            };
            let node = device.node.clone();
            let mut candidates = geometry.passive_input(id.0, id.1, revision);
            #[cfg(feature = "desktop")]
            if id == bloody::USB {
                ms98.descriptors += 1;
                for (_, field, bytes) in geometry.wire_reports() {
                    if field == 0 {
                        ms98.unique_inputs += 1;
                        ms98.max_input_bytes = ms98.max_input_bytes.max(bytes);
                    }
                }
                ms98.ready += usize::from(candidates.len() == 1);
            }
            // The newer Wooting protocol carries the split-key aliases.
            if candidates
                .iter()
                .any(|&(protocol, _)| protocol == Passive::Wooting(0xff53))
            {
                candidates.retain(|&(protocol, _)| protocol == Passive::Wooting(0xff53));
            }
            if candidates.is_empty()
                || (candidates.len() > 1 && candidates.iter().any(|(_, report)| report.id == 0))
            {
                continue;
            }
            let device = Self {
                usb: usb.to_path_buf(),
                node,
                id,
                revision,
                reports: candidates,
            };
            if matches!(device.reports[0].0, Passive::Razer | Passive::Tartarus)
                && (ambiguous.contains(usb) || devices.remove(usb).is_some())
            {
                ambiguous.insert(usb.clone());
                continue;
            }
            let prefer = devices.get(usb).is_none_or(|previous: &Self| {
                previous.reports[0].0 != Passive::Wooting(0xff53)
                    && device.reports[0].0 == Passive::Wooting(0xff53)
            });
            if prefer {
                devices.insert(usb.to_path_buf(), device);
            }
        }
        #[cfg(feature = "desktop")]
        super::diagnostics::ms98_inventory(ms98);
        devices.into_values().collect()
    }

    pub fn open(self) -> io::Result<PassiveKeyboard> {
        let file = self.node.open(self.id, false, |bytes| {
            reports(bytes).is_some_and(|geometry| {
                let current = geometry.passive_input(self.id.0, self.id.1, self.revision);
                self.reports.iter().all(|report| current.contains(report))
            })
        }).inspect_err(|_e| {
            #[cfg(feature = "desktop")]
            if self.id == bloody::USB {
                super::diagnostics::ms98(format_args!("open=failed stage=read_or_revalidation kind={:?}", _e.kind()));
            }
        })?;
        #[cfg(feature = "desktop")]
        if self.id == bloody::USB {
            super::diagnostics::ms98(format_args!("open=ok mode=read_only waiting_for=A0"));
        }
        Ok(PassiveKeyboard {
            file,
            #[cfg(feature = "desktop")]
            ms98: Default::default(),
            repair: halljoy_mapping::nuphy::otiim_layout(self.id.0, self.id.1)
                .map(|_| (super::otiim::Recovery::new(Instant::now()), self.node, self.revision)),
            id: self.id,
            reports: self.reports,
            buffer: [0; 4097],
            depth: [0.0; halljoy_mapping::KEY_COUNT],
        })
    }
}

impl PassiveKeyboard {
    pub fn read(&mut self, cancelled: &impl Fn() -> bool) -> io::Result<Option<halljoy_mapping::Depths>> {
        match ready(&self.file, READ_SLICE_MS) {
            Ok(false) => {
                if let Some((repair, node, revision)) = &mut self.repair {
                    repair.service(node, self.id, *revision, cancelled);
                }
                return Ok(None);
            }
            Ok(true) => {}
            Err(e) if e.kind() == io::ErrorKind::Interrupted => return Ok(None),
            Err(e) => return Err(e),
        }
        let size = match self.file.read(&mut self.buffer) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(size) => size,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        #[cfg(all(test, feature = "desktop", target_os = "linux"))]
        super::usb_fixture_timing::received();
        received(Kind::HidInput);
        let Some(&(protocol, report)) = self.reports.iter().find(|&&(_, shape)| {
            shape.bytes == size && (shape.id == 0 || self.buffer[0] == shape.id)
        }) else {
            return Ok(None);
        };
        Ok(match protocol {
            Passive::Wooting(page) => halljoy_mapping::wooting::input_payload(
                self.id.0,
                self.id.1,
                page,
                &self.buffer[usize::from(report.id != 0)..size],
            ),
            Passive::Razer => {
                halljoy_mapping::razer::decode_depth(self.id.0, self.id.1, &self.buffer[..size])
            }
            Passive::Tartarus => halljoy_mapping::razer::tartarus_snapshot(&self.buffer[..size]),
            Passive::A0 => {
                let packet = &self.buffer[..size];
                let travel = halljoy_mapping::nuphy::apply_passive(self.id.0, self.id.1, packet, &mut self.depth);
                #[cfg(feature = "desktop")]
                if self.id == bloody::USB { self.ms98.packet(packet, travel); }
                if let Some((repair, ..)) = &mut self.repair {
                    if travel { repair.travel(); } else { repair.observe(packet, Instant::now()); }
                }
                travel.then_some(self.depth)
            }
        })
    }
}

pub(super) use super::hid_host::DigitalScans;

pub struct KeychronTransport<C> {
    file: File,
    digital: Vec<DigitalScans>,
    since: Instant,
    cancelled: C,
}

enum RawTravel {
    Keychron(keychron_hid::Model),
    Neo65(&'static [u16; 80]),
}

pub struct RawTravelDevice {
    pub usb: PathBuf,
    pub(super) node: Candidate,
    id: (u16, u16),
    route: RawTravel,
}

fn keychron_travel_collection(bytes: &[u8]) -> bool {
    reports(bytes).is_some_and(|reports| {
        reports.bidirectional(
            keychron_hid::COLLECTION,
            InputReport {
                id: 0,
                bytes: PACKET_BYTES,
            },
        )
    })
}

impl RawTravelDevice {
    #[cfg(feature = "desktop")]
    pub(super) fn report_route(&self) -> super::diagnostics::RouteId {
        use super::diagnostics::RouteId;
        match self.route {
            RawTravel::Keychron(_) => RouteId::KeychronTravel,
            RawTravel::Neo65(_) => RouteId::Neo65,
        }
    }

    #[cfg(feature = "desktop")]
    pub fn layout(&self) -> Option<&'static str> {
        match self.route {
            RawTravel::Keychron(model) => Some(model.layout()),
            RawTravel::Neo65(_) if self.id == (0xe560, 0xee65) => Some("Neo Neo65 Sonic HE+ ANSI"),
            RawTravel::Neo65(_) => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self.route {
            RawTravel::Keychron(_) => "Keychron / Lemokey travel",
            RawTravel::Neo65(_) => "Neo65 travel",
        }
    }

    pub fn discover(inventory: &[UsbInterface]) -> Vec<Self> {
        let mut devices = std::collections::BTreeMap::new();
        for device in inventory {
            let id = device.id;
            let Some(route) = keychron_hid::model(id)
                .map(RawTravel::Keychron)
                .or_else(|| neo65_hid::factory(id).map(RawTravel::Neo65))
            else {
                continue;
            };
            if id == (VID, PID)
                && matches!(hex(&device.usb.join("bcdDevice")), Some(0x1212 | 0x1213))
            {
                // The HJO1 and keyboard-owned onboard modes use their own routes.
                continue;
            }
            if !device.descriptor().is_some_and(keychron_travel_collection) {
                continue;
            }
            let usb = device.usb.clone();
            let device = Self {
                usb: usb.clone(),
                node: device.node.clone(),
                id,
                route,
            };
            devices
                .entry(usb)
                .and_modify(|previous| *previous = None)
                .or_insert(Some(device));
        }
        devices.into_values().flatten().collect()
    }

    pub fn drive(
        self,
        cancelled: impl Fn() -> bool,
        on_stock: impl FnMut(bool, u16),
        update: impl FnMut(&Depths) -> io::Result<()>,
    ) -> io::Result<()> {
        if cancelled() {
            return Ok(());
        }
        let file = self.node.open(self.id, true, keychron_travel_collection)?;
        lock(&file)?;
        let mut transport = KeychronTransport {
            file,
            digital: if matches!(self.route, RawTravel::Keychron(_)) {
                DigitalScans::open(&self.usb)
            } else {
                Vec::new()
            },
            cancelled,
            since: Instant::now(),
        };
        match self.route {
            RawTravel::Keychron(model) => keychron_hid::drive_measured(&mut transport, model, on_stock, update),
            RawTravel::Neo65(matrix) => neo65_hid::drive(&mut transport, matrix, update),
        }
    }
}

pub struct K4Device {
    pub usb: PathBuf,
    pub(super) node: Candidate,
}

impl K4Device {
    pub fn discover(inventory: &[UsbInterface]) -> Vec<Self> {
        Self::at_revision(inventory, REVISION)
    }

    pub(super) fn at_revision(inventory: &[UsbInterface], revision: u16) -> Vec<Self> {
        if !matches!(revision, REVISION | 0x1213) { return Vec::new(); }
        let mut devices = std::collections::BTreeMap::new();
        for device in inventory {
            let usb = &device.usb;
            if device.id != (VID, PID)
                || hex(&usb.join("bcdDevice")) != Some(revision)
                || !attribute(usb.join("serial"))
                    .is_ok_and(|serial| is_hjo_serial(&serial))
                || !device.descriptor().is_some_and(is_raw_collection)
            {
                continue;
            }
            devices
                .entry(usb.clone())
                .and_modify(|previous| *previous = None)
                .or_insert(Some(device.node.clone()));
        }
        devices
            .into_iter()
            .filter_map(|(usb, node)| Some(Self { usb, node: node? }))
            .collect()
    }

    pub fn open<C: Fn() -> bool>(self, cancelled: C) -> io::Result<KeychronTransport<C>> {
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let file = self.node.open((VID, PID), true, is_raw_collection)?;
        lock(&file)?;
        Ok(KeychronTransport {
            file,
            digital: Vec::new(),
            since: Instant::now(),
            cancelled,
        })
    }
}

impl<C: Fn() -> bool> KeychronTransport<C> {
    pub fn drive_k4_fallback(
        &mut self,
        usb: &Path,
        on_stock: impl FnMut(bool, u16),
        update: impl FnMut(&Depths) -> io::Result<()>,
    ) -> io::Result<()> {
        self.digital = DigitalScans::open(usb);
        let model = keychron_hid::model((VID, PID)).expect("K4 HE in Keychron catalog");
        keychron_hid::drive_measured(self, model, on_stock, update)
    }

    fn read_report(&mut self, deadline: Instant) -> Option<Packet> {
        let mut report = [0; PACKET_BYTES + 1];
        while !self.cancelled() {
            let remaining = deadline.checked_duration_since(Instant::now())?;
            let wait = (remaining.as_millis() as i32).clamp(1, READ_SLICE_MS);
            match ready(&self.file, wait) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return None,
            }
            match self.file.read(&mut report) {
                Ok(PACKET_BYTES) => {
                    received(Kind::HidInput);
                    return report[..PACKET_BYTES].try_into().ok();
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) => {}
                _ => return None,
            }
        }
        None
    }
}

impl<C: Fn() -> bool> Transport for KeychronTransport<C> {
    fn digital_keys(&mut self, down: &mut [bool; KEY_COUNT]) {
        for keyboard in &mut self.digital {
            keyboard.collect(down);
        }
    }

    fn now_ms(&self) -> u64 {
        self.since.elapsed().as_millis() as u64
    }
    fn cancelled(&self) -> bool {
        (self.cancelled)()
    }

    fn flush_read_queue(&mut self) -> bool {
        let mut packet = [0; PACKET_BYTES + 1];
        // Bounded even when another process continuously polls this collection.
        for _ in 0..64 {
            if self.cancelled() {
                return false;
            }
            match self.file.read(&mut packet) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return true,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Ok(0) | Err(_) => return false,
                Ok(_) => {}
            }
        }
        false
    }

    fn exchange(&mut self, request: &Packet) -> Option<Packet> {
        let mut wire = [0; PACKET_BYTES + 1];
        wire[1..].copy_from_slice(request);
        let deadline = Instant::now() + REPLY_TIMEOUT;
        // hidraw writes require a leading zero for unnumbered reports.
        // A short write is a failed report, not a byte stream to complete.
        if self.cancelled() || self.file.write(&wire).ok()? != wire.len() {
            return None;
        }
        self.read_report(deadline)
    }

    fn read(&mut self) -> Option<Packet> {
        self.read_report(Instant::now() + REPLY_TIMEOUT)
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::{
        os::{fd::OwnedFd, unix::net::UnixDatagram},
        thread,
    };

    #[test]
    fn exchanges_unnumbered_reports_and_rejects_numbered_or_short_input() -> io::Result<()> {
        let (host, peer) = UnixDatagram::pair()?;
        host.set_nonblocking(true)?;
        peer.set_read_timeout(Some(Duration::from_secs(2)))?;
        let mut transport = KeychronTransport {
            file: File::from(OwnedFd::from(host)),
            digital: Vec::new(),
            since: Instant::now(),
            cancelled: || false,
        };
        let mut command = [0; PACKET_BYTES];
        command[..2].copy_from_slice(&[0xa9, 0x70]);
        let responder = thread::spawn(move || {
            let mut wire = [0; PACKET_BYTES + 2];
            assert_eq!(peer.recv(&mut wire).unwrap(), PACKET_BYTES + 1);
            assert_eq!(wire[0], 0);
            assert_eq!(&wire[1..=PACKET_BYTES], &command);
            let packet = [1; PACKET_BYTES];
            peer.send(&packet).unwrap();
            peer.send(&[0; PACKET_BYTES + 1]).unwrap();
            peer.send(&[0; PACKET_BYTES - 1]).unwrap();
        });
        assert_eq!(transport.exchange(&command), Some([1; PACKET_BYTES]));
        assert_eq!(transport.read(), None);
        assert_eq!(transport.read(), None);
        assert!(transport.flush_read_queue());
        responder.join().unwrap();
        Ok(())
    }
}
