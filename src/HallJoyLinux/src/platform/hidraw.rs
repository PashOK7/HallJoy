use std::{
    cell::OnceCell,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::mpsc::{self, TryRecvError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use halljoy_mapping::{
    Depths, KEY_COUNT,
    keychron_depth::{PACKET_BYTES, Packet, Transport},
    keychron_hid, neo65_hid,
    rongyuan::wired_usb_candidate,
};

use crate::{
    descriptor::{
        InputReport, PID, Passive, REVISION, VID, is_hjo_serial, is_raw_collection, reports,
    },
    rongyuan::{self, Input, MAX_TRAVEL, Report, Wire},
};

const HID: u32 = b'H' as u32;
const MAX_DESCRIPTOR: usize = 4096;
const USB: u32 = 3;
const REPLY_TIMEOUT: Duration = Duration::from_millis(120);
const READ_SLICE_MS: i32 = 10;

#[repr(C)]
struct RawInfo {
    bus: u32,
    vendor: u16,
    product: u16,
}

#[repr(C)]
struct ReportDescriptor {
    size: u32,
    bytes: [u8; MAX_DESCRIPTOR],
}

#[derive(Clone)]
pub(super) struct Candidate {
    node: PathBuf,
    sysfs: PathBuf,
    dev: libc::dev_t,
}

pub(super) fn hex(path: &Path) -> Option<u16> {
    u16::from_str_radix(fs::read_to_string(path).ok()?.trim(), 16).ok()
}

impl Candidate {
    pub(super) fn at(entry: &Path) -> Option<(Self, PathBuf)> {
        let name = entry.file_name()?.to_str()?;
        if !name
            .strip_prefix("hidraw")?
            .bytes()
            .all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
        let sysfs = entry.canonicalize().ok()?;
        let hid = sysfs.join("device").canonicalize().ok()?;
        let device = fs::read_to_string(sysfs.join("dev")).ok()?;
        let (major, minor) = device.trim().split_once(':')?;
        let dev = libc::makedev(major.parse().ok()?, minor.parse().ok()?);
        Some((
            Self {
                node: Path::new("/dev").join(name),
                sysfs,
                dev,
            },
            hid,
        ))
    }

    pub(super) fn descriptor(hid: &Path) -> Option<Vec<u8>> {
        let mut descriptor = Vec::new();
        File::open(hid.join("report_descriptor"))
            .ok()?
            .take(MAX_DESCRIPTOR as u64 + 1)
            .read_to_end(&mut descriptor)
            .ok()?;
        (descriptor.len() <= MAX_DESCRIPTOR).then_some(descriptor)
    }

    pub(super) fn open(
        &self,
        id: (u16, u16),
        writable: bool,
        accepts_descriptor: impl Fn(&[u8]) -> bool,
    ) -> io::Result<File> {
        let file = OpenOptions::new()
            .read(true)
            .write(writable)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .open(&self.node)?;
        let info = file.metadata()?;
        let class_entry = Path::new("/sys/class/hidraw").join(self.node.file_name().unwrap());
        if !info.file_type().is_char_device()
            || info.rdev() != self.dev
            || class_entry.canonicalize()? != self.sysfs
        {
            return Err(io::Error::new(io::ErrorKind::NotFound, "HID node changed"));
        }
        verify(&file, id, accepts_descriptor)?;
        Ok(file)
    }
}

fn verify(
    file: &File,
    id: (u16, u16),
    accepts_descriptor: impl Fn(&[u8]) -> bool,
) -> io::Result<()> {
    let mut info = RawInfo {
        bus: 0,
        vendor: 0,
        product: 0,
    };
    let mut size = 0i32;
    let fd = file.as_raw_fd();
    // SAFETY: requests encode the fixed Linux HIDRAW ABI sizes; writable
    // locals outlive each synchronous ioctl and fd belongs to the open file.
    unsafe {
        if libc::ioctl(fd, libc::_IOR::<RawInfo>(HID, 3), &mut info) == -1
            || libc::ioctl(fd, libc::_IOR::<i32>(HID, 1), &mut size) == -1
        {
            return Err(io::Error::last_os_error());
        }
    }
    if (info.bus, info.vendor, info.product) != (USB, id.0, id.1) || !(1..4096).contains(&size) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unexpected hidraw identity",
        ));
    }
    let mut descriptor = ReportDescriptor {
        size: size as u32,
        bytes: [0; MAX_DESCRIPTOR],
    };
    // SAFETY: the length was bounded to the attached buffer and the request
    // encodes its exact C layout.
    if unsafe { libc::ioctl(fd, libc::_IOR::<ReportDescriptor>(HID, 2), &mut descriptor) } == -1 {
        return Err(io::Error::last_os_error());
    }
    if !accepts_descriptor(&descriptor.bytes[..size as usize]) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unexpected hidraw report descriptor",
        ));
    }
    Ok(())
}

pub(super) struct UsbInterface {
    pub node: Candidate,
    pub usb: PathBuf,
    pub id: (u16, u16),
    pub interface: PathBuf,
    hid: PathBuf,
    descriptor: OnceCell<Option<Vec<u8>>>,
}

impl UsbInterface {
    pub fn number(&self) -> Option<u16> {
        hex(&self.interface.join("bInterfaceNumber"))
    }

    pub fn descriptor(&self) -> Option<&[u8]> {
        self.descriptor
            .get_or_init(|| Candidate::descriptor(&self.hid))
            .as_deref()
    }
}

pub(super) fn inventory() -> io::Result<Vec<UsbInterface>> {
    let directory = match fs::read_dir("/sys/class/hidraw") {
        Ok(directory) => directory,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    Ok(directory
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let (node, hid) = Candidate::at(&entry.path())?;
            let (usb, interface, id) = usb_identity(&hid)?;
            Some(UsbInterface {
                node,
                usb: usb.to_path_buf(),
                id,
                interface: interface.to_path_buf(),
                hid,
                descriptor: OnceCell::new(),
            })
        })
        .collect())
}

// Match only the alternate NuPhy USB identities and their proven MI_00 controller.
pub(super) fn nuphy_gamepad_modes(
    inventory: &[UsbInterface],
) -> std::collections::BTreeMap<PathBuf, &'static str> {
    let mut found = std::collections::BTreeMap::new();
    for device in inventory {
        let name = match device.id {
            (0x19f5, 0x6113) => "NuPhy Halo65 HE",
            (0x19f5, 0x6135) => "NuPhy BH65",
            (0x19f5, 0xfe71) => "NuPhy Field75 HE",
            (0x19f5, 0x6139) => "NuPhy WH80",
            _ => continue,
        };
        let hid_pad = device.number() == Some(0) && device.descriptor().and_then(reports)
            .is_some_and(|geometry| geometry.input_usage(0x0001_0005));
        let xinput = device.id == (0x19f5, 0x6139)
            && fs::read_dir(&device.usb).ok().is_some_and(|entries| {
                entries.filter_map(Result::ok).map(|entry| entry.path()).any(|path| {
                    hex(&path.join("bInterfaceNumber")) == Some(0)
                        && hex(&path.join("bInterfaceClass")) == Some(0xff)
                        && hex(&path.join("bInterfaceSubClass")) == Some(0x5d)
                        && hex(&path.join("bInterfaceProtocol")) == Some(1)
                })
            });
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
    let mut poll = libc::pollfd {
        fd: file.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    while !cancelled() {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        let timeout = remaining
            .as_nanos()
            .div_ceil(1_000_000)
            .clamp(1, READ_SLICE_MS as u128) as i32;
        // SAFETY: poll references one descriptor owned by the live file.
        let status = unsafe { libc::poll(&mut poll, 1, timeout) };
        if status < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        if poll.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 {
            return Err(io::ErrorKind::NotConnected.into());
        }
        if poll.revents & libc::POLLIN == 0 {
            continue;
        }
        match file.read(buffer) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(size) => return Ok(Some(size)),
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
    control: Candidate,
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
            let Some(descriptor) = device.descriptor().and_then(reports) else {
                continue;
            };
            let usb = &device.usb;
            let candidate = &device.node;
            let interface = hex(&device.interface.join("bInterfaceNumber"));
            let require_mi02 = receiver || id == HATOR || id == (0x39ab, 0x9016);
            let pair: &mut Collections = keyboards.entry((usb.to_path_buf(), id)).or_default();
            if (!require_mi02 || interface == Some(2)) && descriptor.rongyuan_control(require_mi02)
            {
                pair.controls.push(candidate.clone());
            }
            if descriptor.rongyuan_input().is_some() {
                pair.stream.push(candidate.clone());
            } else if id == (0x3151, 0x502c)
                && interface == Some(1)
                && descriptor.jedel_input().is_some()
                && fs::read_to_string(usb.join("product"))
                    .is_ok_and(|value| value.trim_end().eq_ignore_ascii_case("JEDEL KL166"))
            {
                pair.alternate.push(candidate.clone());
            }
        }
        let mut devices = Vec::new();
        for ((usb, id), pair) in keyboards {
            let [control] = pair.controls.as_slice() else {
                continue;
            };
            let receiver = rongyuan::receiver::candidate(id);
            let (inputs, alternate) = if !receiver && pair.stream.is_empty() {
                (&pair.alternate, true)
            } else {
                (&pair.stream, false)
            };
            let input = match inputs.as_slice() {
                [input] => Some(input.clone()),
                [] if receiver => None,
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
        let require_ffff = rongyuan::receiver::candidate(self.id) || self.id == HATOR || self.id == (0x39ab, 0x9016);
        let control = self.control.open(self.id, true, |bytes| {
            reports(bytes).is_some_and(|descriptor| descriptor.rongyuan_control(require_ffff))
        })?;
        // SAFETY: this locks the open control descriptor against a second HallJoy writer.
        if unsafe { libc::flock(control.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == -1 {
            return Err(io::Error::last_os_error());
        }
        let input = self.input.map(|node| node.open(self.id, false, |bytes| {
            reports(bytes).is_some_and(|descriptor| {
                (if self.alternate {
                    descriptor.jedel_input()
                } else {
                    descriptor.rongyuan_input()
                })
                .is_some()
            })
        })).transpose()?;
        let wire = Wire {
            vendor: self.id.0,
            product: self.id.1,
            alternate_input: self.alternate,
        };
        Ok(RongYuan {
            control,
            input,
            wire,
            reader: None,
            started: Instant::now(),
            cancelled,
        })
    }
}

fn usb_identity(hid: &Path) -> Option<(&Path, &Path, (u16, u16))> {
    let interface = hid
        .ancestors()
        .find(|p| p.join("bInterfaceNumber").is_file())?;
    let usb = interface
        .ancestors()
        .find(|p| p.join("idVendor").is_file())?;
    let vendor = hex(&usb.join("idVendor"))?;
    let product = hex(&usb.join("idProduct"))?;
    Some((usb, interface, (vendor, product)))
}

pub(super) fn feature_report(file: &File, request: u32, report: &mut Report) -> io::Result<()> {
    // HIDRAW keeps the leading zero report ID for unnumbered features.
    // SAFETY: the ioctl encodes the exact size of the live writable buffer.
    let size = unsafe { libc::ioctl(file.as_raw_fd(), request as _, report.as_mut_ptr()) };
    match size {
        -1 => Err(io::Error::last_os_error()),
        65 => Ok(()),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "short HID feature report",
        )),
    }
}

fn rongyuan_exchange(file: &File, mut request: Report) -> io::Result<Report> {
    use halljoy_mapping::rongyuan::{
        halljoy_ry_board, halljoy_ry_travel, halljoy_ry_valid_assignments,
    };
    let command = request[1];
    feature_report(file, libc::_IOWR::<Report>(HID, 6) as u32, &mut request)?;
    let deadline = Instant::now() + Duration::from_millis(100);
    loop {
        // Match the existing control exchange gap before checking for readiness.
        thread::sleep(Duration::from_millis(10));
        let mut reply = [0; 65];
        feature_report(file, libc::_IOWR::<Report>(HID, 7) as u32, &mut reply)?;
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
        let thread = thread::Builder::new()
            .name("rongyuan-depth".into())
            .spawn(move || {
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

#[cfg(test)]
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
    fn wire(&self) -> Wire {
        self.wire
    }

    fn send(&mut self, mut report: Report) -> io::Result<()> {
        feature_report(
            &self.control,
            libc::_IOWR::<Report>(HID, 6) as u32,
            &mut report,
        )
    }

    fn exchange(&mut self, report: Report) -> io::Result<Report> {
        rongyuan_exchange(&self.control, report)
    }

    fn receiver_get(&mut self) -> io::Result<Report> {
        let mut report = [0; 65];
        feature_report(&self.control, libc::_IOWR::<Report>(HID, 7) as u32, &mut report)?;
        Ok(report)
    }

    fn receiver_input(&self) -> bool {
        self.input.is_some()
    }

    fn read(&mut self, wait: bool) -> io::Result<Input> {
        let Some(input) = self.input.as_mut() else { return Ok(Input::Idle) };
        let mut poll = libc::pollfd {
            fd: input.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let timeout = if wait { READ_SLICE_MS } else { 0 };
        // SAFETY: poll uses one live descriptor for the owned file handle.
        let ready = unsafe { libc::poll(&mut poll, 1, timeout) };
        if ready < 0 {
            return Err(io::Error::last_os_error());
        }
        if poll.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 {
            return Err(io::ErrorKind::NotConnected.into());
        }
        if poll.revents & libc::POLLIN == 0 {
            return Ok(Input::Idle);
        }
        let mut bytes = [0; MAX_TRAVEL + 1];
        match input.read(&mut bytes) {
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
    id: (u16, u16),
    reports: Vec<(Passive, InputReport)>,
    buffer: [u8; 4097],
    depth: halljoy_mapping::Depths,
}

impl PassiveDevice {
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
        for device in inventory {
            let id = device.id;
            if !matches!(id, (0x31e3 | 0x19f5, _) | (0x03eb, 0xff01 | 0xff02))
                && halljoy_mapping::razer::report_id(id.0, id.1) == 0
                && id != halljoy_mapping::razer::TARTARUS_USB
            {
                continue;
            }
            if halljoy_mapping::nuphy::passive_layout(id.0, id.1).is_some()
                && device.number() != Some(1)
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
        devices.into_values().collect()
    }

    pub fn open(self) -> io::Result<PassiveKeyboard> {
        let file = self.node.open(self.id, false, |bytes| {
            reports(bytes).is_some_and(|geometry| {
                let current = geometry.passive_input(self.id.0, self.id.1, self.revision);
                self.reports.iter().all(|report| current.contains(report))
            })
        })?;
        Ok(PassiveKeyboard {
            file,
            id: self.id,
            reports: self.reports,
            buffer: [0; 4097],
            depth: [0.0; halljoy_mapping::KEY_COUNT],
        })
    }
}

impl PassiveKeyboard {
    pub fn read(&mut self) -> io::Result<Option<halljoy_mapping::Depths>> {
        let mut poll = libc::pollfd {
            fd: self.file.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: poll points to a single live descriptor for the owned file.
        let ready = unsafe { libc::poll(&mut poll, 1, READ_SLICE_MS) };
        if ready < 0 {
            let error = io::Error::last_os_error();
            return if error.kind() == io::ErrorKind::Interrupted {
                Ok(None)
            } else {
                Err(error)
            };
        }
        if poll.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 {
            return Err(io::ErrorKind::NotConnected.into());
        }
        if poll.revents & libc::POLLIN == 0 {
            return Ok(None);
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
                match halljoy_mapping::nuphy::passive_input(
                    self.id.0,
                    self.id.1,
                    &self.buffer[..size],
                ) {
                    Some(halljoy_mapping::nuphy::PassiveSample::Travel { code, depth }) => {
                        self.depth[usize::from(code)] = depth
                    }
                    Some(halljoy_mapping::nuphy::PassiveSample::Reset) => self.depth.fill(0.0),
                    None => return Ok(None),
                }
                Some(self.depth)
            }
        })
    }
}

struct DigitalScans {
    #[cfg(feature = "desktop")]
    physical: Option<std::sync::Arc<super::filter::Physical>>,
    device: evdev::Device,
    keys: std::collections::BTreeMap<evdev::KeyCode, (usize, bool)>,
    scan: Option<usize>,
}

impl DigitalScans {
    fn open(usb: &Path) -> Vec<Self> {
        super::vendor::digital_keyboards(usb)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|device| {
                device.set_nonblocking(true).ok()?;
                Some(Self {
                    #[cfg(feature = "desktop")]
                    physical: super::filter::Physical::for_device(&device).ok(),
                    device, keys: Default::default(), scan: None
                })
            })
            .collect()
    }

    fn collect(&mut self, down: &mut [bool; KEY_COUNT]) {
        use evdev::{EventSummary, MiscCode};
        match self.device.fetch_events() {
            Ok(events) => {
                for event in events {
                    match EventSummary::from(event) {
                        EventSummary::Misc(_, MiscCode::MSC_SCAN, scan) => {
                            self.scan = ((scan >> 16) == 7).then_some((scan & 0xff) as usize);
                        }
                        EventSummary::Key(_, code, value) => {
                            let scan = self.scan.take();
                            if let Some(hid) = scan {
                                self.keys.insert(code, (hid, value != 0));
                            } else if let Some((_, pressed)) = self.keys.get_mut(&code) {
                                *pressed = value != 0;
                            }
                        }
                        EventSummary::Synchronization(..) => self.scan = None,
                        _ => {}
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(_) => {
                self.keys.clear();
                self.scan = None;
            }
        }
        #[cfg(feature = "desktop")]
        if self.physical.as_ref().is_some_and(|shared| shared.merge(down)) {
            self.keys.clear();
            self.scan = None;
            return;
        }
        for &(hid, pressed) in self.keys.values() {
            down[hid] |= pressed;
        }
    }
}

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
    node: Candidate,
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
        update: impl FnMut(&Depths) -> io::Result<()>,
    ) -> io::Result<()> {
        if cancelled() {
            return Ok(());
        }
        let file = self.node.open(self.id, true, keychron_travel_collection)?;
        // SAFETY: advisory exclusion covers concurrent HallJoy HID writers.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == -1 {
            return Err(io::Error::last_os_error());
        }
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
            RawTravel::Keychron(model) => keychron_hid::drive(&mut transport, model, update),
            RawTravel::Neo65(matrix) => neo65_hid::drive(&mut transport, matrix, update),
        }
    }
}

pub struct K4Device {
    pub usb: PathBuf,
    node: Candidate,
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
                || !fs::read_to_string(usb.join("serial"))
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
        // SAFETY: advisory exclusion covers concurrent HallJoy HID writers.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == -1 {
            return Err(io::Error::last_os_error());
        }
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
        update: impl FnMut(&Depths) -> io::Result<()>,
    ) -> io::Result<()> {
        self.digital = DigitalScans::open(usb);
        let model = keychron_hid::model((VID, PID)).expect("K4 HE in Keychron catalog");
        keychron_hid::drive(self, model, update)
    }

    fn read_report(&mut self, deadline: Instant) -> Option<Packet> {
        let mut report = [0; PACKET_BYTES + 1];
        let mut poll = libc::pollfd {
            fd: self.file.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        while !self.cancelled() {
            let remaining = deadline.checked_duration_since(Instant::now())?;
            let wait = (remaining.as_millis() as i32).clamp(1, READ_SLICE_MS);
            // SAFETY: poll points to a single live pollfd for the owned file.
            let result = unsafe { libc::poll(&mut poll, 1, wait) };
            if result == -1 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            if result < 0 || poll.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
                return None;
            }
            if poll.revents & libc::POLLIN == 0 {
                continue;
            }
            match self.file.read(&mut report) {
                Ok(PACKET_BYTES) => return report[..PACKET_BYTES].try_into().ok(),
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

#[cfg(test)]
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
