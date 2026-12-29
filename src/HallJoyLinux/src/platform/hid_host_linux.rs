//! Linux binding for the portable HID sessions. USB identity and the
//! report descriptor are checked again on the open kernel handle.
pub(super) use std::fs::File;
pub(super) use super::evdev_input::{DigitalDevice, DigitalScans, digital_keyboards, digital_keyboards_on};
pub(super) use std::fs::read_to_string as attribute;
use std::{
    cell::OnceCell,
    fs::{self, OpenOptions},
    io::{self, Read},
    os::{
        fd::AsRawFd,
        unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};
use crate::rongyuan::Report;
use super::hidraw::Feature;

const HID: u32 = b'H' as u32;
const MAX_DESCRIPTOR: usize = 4096;
const USB: u32 = 3;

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

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Candidate {
    node: PathBuf,
    sysfs: PathBuf,
    dev: libc::dev_t,
}

pub(super) fn hex(path: &Path) -> Option<u16> {
    u16::from_str_radix(attribute(path).ok()?.trim(), 16).ok()
}

impl Candidate {
    pub(super) fn same_collection(&self,other:&Self)->bool{self==other}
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

    pub(super) fn access(&self) -> super::access::Access {
        super::access::check(&self.node, Some(self.dev))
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
        verify(&file, id, |descriptor| {
            if !accepts_descriptor(descriptor) { return false; }
            #[cfg(feature = "desktop")]
            super::diagnostics::verified_open(&self.sysfs, descriptor);
            true
        })?;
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

fn pad_event(path: &Path) -> Option<PathBuf> {
    // Match the exact controller interface on this port, never the first
    // joystick on the system or an input node on another USB interface.
    let mut found = None;
    for iface in fs::read_dir(path).ok()?.flatten().map(|e| e.path()) {
        if hex(&iface.join("bInterfaceClass")) != Some(0xff)
            || hex(&iface.join("bInterfaceSubClass")) != Some(0x5d)
            || hex(&iface.join("bInterfaceProtocol")) != Some(1)
        {
            continue;
        }
        for input in fs::read_dir(iface.join("input")).ok()?.flatten() {
            for event in fs::read_dir(input.path()).ok()?.flatten() {
                let name = event.file_name();
                let Some(num) = name.as_encoded_bytes().strip_prefix(b"event") else { continue };
                if !num.is_empty() && num.iter().all(u8::is_ascii_digit) {
                    if found.is_some() { return None; }
                    found = Some(event.path());
                }
            }
        }
    }
    found
}

pub(super) fn pad_attached(path: &Path) -> bool {
    pad_event(path).is_some()
}

/// Linux starts polling xpad when an input consumer opens it. Hold our own
/// read-only, non-exclusive reference through STOP, including when a game
/// closes. The firmware remains the sole source of native report values.
pub(super) struct NativePad(evdev::raw_stream::RawDevice);

impl NativePad {
    pub(super) fn open(root: &Path) -> io::Result<Self> {
        use crate::descriptor::{PID, VID};
        use evdev::{AbsoluteAxisCode as Axis, BusType, KeyCode};
        let changed = || io::Error::from(io::ErrorKind::NotFound);
        let event = pad_event(root).ok_or_else(changed)?.canonicalize()?;
        let name = event.file_name().ok_or_else(changed)?;
        if !event.starts_with(root.canonicalize()?)
            || hex(&root.join("idVendor")) != Some(VID)
            || hex(&root.join("idProduct")) != Some(PID)
            || hex(&root.join("bcdDevice")) != Some(0x1213)
            || !crate::descriptor::is_hjo_serial(&attribute(root.join("serial"))?)
        {
            return Err(changed());
        }
        let file = OpenOptions::new().read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .open(Path::new("/dev/input").join(name))?;
        let meta = file.metadata()?;
        let dev = format!("{}:{}", libc::major(meta.rdev()), libc::minor(meta.rdev()));
        if !meta.file_type().is_char_device()
            || Path::new("/sys/dev/char").join(dev).canonicalize()? != event
        {
            return Err(changed());
        }
        let input = evdev::raw_stream::RawDevice::from_fd(file.into())?;
        let id = input.input_id();
        if (id.bus_type(), id.vendor(), id.product()) != (BusType::BUS_USB, VID, PID)
            || !input.supported_keys().is_some_and(|k| k.contains(KeyCode::BTN_SOUTH))
            || !input.supported_absolute_axes()
                .is_some_and(|a| a.contains(Axis::ABS_X) && a.contains(Axis::ABS_Y))
        {
            return Err(changed());
        }
        Ok(Self(input))
    }

    pub(super) fn service(&mut self) -> io::Result<()> {
        // One bounded, nonblocking read per monitor sample. SYN_DROPPED on
        // this private queue cannot change the mirrored HJO1 report.
        match self.0.fetch_events() {
            Ok(_) => Ok(()),
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => Ok(()),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod endpoint_tests {
    use super::*;
    #[test]
    fn require_xinput_interface_and_event_on_that_interface() {
        let path = std::env::temp_dir().join(format!(
            "halljoy-pad-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        let iface = path.join("1-4:1.2");
        fs::create_dir(&iface).unwrap();
        let a = iface.join("bInterfaceClass");
        let b = iface.join("bInterfaceSubClass");
        let c = iface.join("bInterfaceProtocol");
        for (attr, v) in [(&a, "ff"), (&b, "5d"), (&c, "01")] {
            fs::File::create_new(attr)
                .and_then(|mut f| std::io::Write::write_all(&mut f, v.as_bytes()))
                .unwrap();
        }
        let wrong = path.join("1-4:1.3/input/input2/event1");
        fs::create_dir_all(&wrong).unwrap();
        assert!(!pad_attached(&path));
        fs::create_dir_all(iface.join("input/input3/event5")).unwrap();
        assert!(pad_attached(&path));
        let malformed = iface.join("input/input3/eventOther");
        fs::create_dir(&malformed).unwrap();
        assert_eq!(pad_event(&path), Some(iface.join("input/input3/event5")));
        let ambiguous = iface.join("input/input4/event6");
        fs::create_dir_all(&ambiguous).unwrap();
        assert!(!pad_attached(&path));
        fs::remove_dir(&ambiguous).unwrap();
        assert!(NativePad::open(&path).is_err());
        fs::remove_file(b).unwrap();
        assert!(!pad_attached(&path));
        fs::remove_dir_all(path).unwrap();
    }
}

pub(super) fn xinput(usb: &Path) -> bool {
    fs::read_dir(usb).ok().is_some_and(|entries| {
        entries.filter_map(Result::ok).map(|entry| entry.path()).any(|path| {
            hex(&path.join("bInterfaceNumber")) == Some(0)
                && hex(&path.join("bInterfaceClass")) == Some(0xff)
                && hex(&path.join("bInterfaceSubClass")) == Some(0x5d)
                && hex(&path.join("bInterfaceProtocol")) == Some(1)
        })
    })
}

pub(super) fn lock(file: &File) -> io::Result<()> {
    // SAFETY: advisory exclusion covers concurrent HallJoy HID writers on this node.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(super) fn ready(file: &File, timeout: i32) -> io::Result<bool> {
    let mut poll = libc::pollfd {
        fd: file.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: poll references one descriptor owned by the live file.
    if unsafe { libc::poll(&mut poll, 1, timeout) } < 0 {
        return Err(io::Error::last_os_error());
    }
    if poll.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 {
        return Err(io::ErrorKind::NotConnected.into());
    }
    Ok(poll.revents & libc::POLLIN != 0)
}

pub(super) fn feature(file: &File, op: Feature, report: &mut Report) -> io::Result<()> {
    // HIDRAW keeps the leading zero report ID for unnumbered features.
    let command = match op {
        Feature::Set => libc::_IOWR::<Report>(HID, 6),
        Feature::Get => libc::_IOWR::<Report>(HID, 7),
    };
    // SAFETY: the ioctl encodes the exact size of the live writable buffer.
    match unsafe { libc::ioctl(file.as_raw_fd(), command, report.as_mut_ptr()) } {
        -1 => Err(io::Error::last_os_error()),
        65 => Ok(()),
        _ => Err(io::Error::new(io::ErrorKind::InvalidData, "short HID feature report")),
    }
}

pub(super) fn control_output(file: &File, report: &mut [u8]) -> io::Result<usize> {
    let request = match report.len() {
        64 => libc::_IOWR::<[u8; 64]>(HID, 0x0b),
        65 => libc::_IOWR::<[u8; 65]>(HID, 0x0b),
        _ => return Err(io::Error::new(
            io::ErrorKind::Unsupported, "unsupported control output report size",
        )),
    };
    // SAFETY: HIDIOCSOUTPUT receives the writable buffer and its exact length.
    let sent = unsafe { libc::ioctl(file.as_raw_fd(), request, report.as_mut_ptr()) };
    if sent >= 0 { return Ok(sent as usize); }
    let error = io::Error::last_os_error();
    if matches!(error.raw_os_error(), Some(libc::ENOTTY | libc::EOPNOTSUPP)) {
        Err(io::Error::new(io::ErrorKind::Unsupported, error))
    } else {
        Err(error)
    }
}

pub(super) fn has_keys_down(device: &evdev::Device) -> io::Result<bool> {
    Ok(device.get_key_state()?.iter().next().is_some())
}


pub(super) struct RestoreTarget(File);

impl RestoreTarget {
    pub(super) fn new(file:&File,_node:&Candidate)->io::Result<Self>{
        Ok(Self(file.try_clone()?))
    }
    pub(super) fn configure(&self,cmd:&mut std::process::Command)->io::Result<()>{
        super::typing::unix::configure(cmd,&self.0)
    }
    pub(super) fn share(&self,_child:&std::process::Child)->io::Result<[u64;2]>{
        Ok([self.0.as_raw_fd() as u64,self.0.metadata()?.rdev()])
    }
    pub(super) fn receive(mode:super::typing::Mode,[raw,device]:[u64;2])->io::Result<Self>{
        let file=super::typing::unix::receive(raw)?;
        let metadata=file.metadata()?;
        if !metadata.file_type().is_char_device() || metadata.rdev()!=device{
            return Err(io::ErrorKind::InvalidData.into());
        }
        let hid=PathBuf::from(format!("/sys/dev/char/{}:{}/device",libc::major(device),libc::minor(device))).canonicalize()?;
        let (usb,interface,id)=usb_identity(&hid).ok_or(io::ErrorKind::NotConnected)?;
        if id!=mode.id() || (mode==super::typing::Mode::ProR
            && super::usbfs::endpoints(interface)!=Some((0x82,0x04))){
            return Err(io::ErrorKind::InvalidData.into());
        }
        let number=hex(&interface.join("bInterfaceNumber"));
        let revision=hex(&usb.join("bcdDevice")).unwrap_or(0);
        verify(&file,id,|descriptor|mode.reviewed(revision,number,descriptor))?;
        Ok(Self(file))
    }
    pub(super) fn send(&mut self,report:&[u8])->io::Result<usize>{
        std::io::Write::write(&mut self.0,report)
    }
}
