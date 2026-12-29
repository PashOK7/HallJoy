//! Fixed vocabulary shared by the read-only preview and the installed helper.
//! None of the paths, rule bodies or subprocess arguments come from profile
//! files, USB product strings, desktop entries or text supplied by a caller.
use std::{fmt, fs, io, path::{Path, PathBuf}};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Key(pub u16, pub u16, pub u8);

impl Key {
    pub fn parse(value: &str) -> Option<Self> {
        let mut fields = value.split(':');
        let mut next = |length| {
            let item = fields.next()?;
            if item.len() != length || !item.bytes().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            u16::from_str_radix(item, 16).ok()
        };
        let key = Self(next(4)?, next(4)?, u8::try_from(next(2)?).ok()?);
        (fields.next().is_none() && key.0 != 0 && key.1 != 0).then_some(key)
    }

    pub fn format_rule(self, revision: u16) -> String {
        let Self(vid, pid, number) = self;
        // USB interface attributes and device ID live on different parents.
        // Match only the nearest USB device identified by the usb_id builtin.
        // Only fixed-width hex fields enter this output, never product text.
        format!(
            "# HallJoy {self} revision {revision:04X}. Review before installing as 60-halljoy-{vid:04x}-{pid:04x}-{number:02x}.rules\n\
             # Grants read/write access to the active local user for every matching interface.\n\
             ACTION==\"add|change\", SUBSYSTEM==\"hidraw\", SUBSYSTEMS==\"usb\", ATTRS{{bInterfaceNumber}}==\"{number:02x}\", ATTRS{{bInterfaceClass}}==\"03\", ATTRS{{bInterfaceSubClass}}==\"00\", ATTRS{{bInterfaceProtocol}}==\"00\", IMPORT{{builtin}}=\"usb_id\", ENV{{.HALLJOY_IF_{number:02X}}}=\"1\"\n\
             ACTION==\"add|change\", SUBSYSTEM==\"hidraw\", ENV{{.HALLJOY_IF_{number:02X}}}==\"1\", ENV{{ID_USB_VENDOR_ID}}==\"{vid:04x}\", ENV{{ID_USB_MODEL_ID}}==\"{pid:04x}\", ENV{{ID_USB_REVISION}}==\"{revision:04x}\", ENV{{ID_USB_INTERFACE_NUM}}==\"{number:02x}\", TAG+=\"uaccess\"\n"
        )
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04X}:{:04X}:{:02X}", self.0, self.1, self.2)
    }
}

// The normal parser checks collection structure and lengths. For an
// access example also reject *any* standard usage page, including inside
// a vendor application, and short/extended usage ranges from other pages.
pub(crate) fn dedicated_vendor(mut bytes: &[u8]) -> bool {
    if !halljoy_mapping::descriptor::reports(bytes).is_some_and(|r| r.only_vendor_reports()) {
        return false;
    }
    while let Some((&header, rest)) = bytes.split_first() {
        let length = [0, 1, 2, 4][usize::from(header & 3)];
        let Some(data) = rest.get(..length) else {
            return false;
        };
        match header & 0xfc {
            0x04 if !matches!(data, [_, 0xff] | [_, 0xff, 0, 0]) => return false,
            0x08 | 0x18 | 0x28 if length == 4 && data[3] != 0xff => return false,
            _ => {}
        }
        bytes = &rest[length..];
    }
    true
}


#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Rule {
    Gamepad,
    K4Onboard,
    Vendor(Key, u16),
    Keyboard(Key, u16),
    Mouse(Key, u16),
}

pub(crate) const RULES: &str = "/etc/udev/rules.d";
const PREFIX: &str = "70-halljoy-access-";
const HEADER: &str = "# HallJoy managed access v1";

impl Rule {
    pub fn selector(self) -> String {
        match self {
            Self::Gamepad => "uinput".into(),
            Self::K4Onboard => "k4onboard".into(),
            Self::Vendor(key, rev) => format!("hid:{key}:{rev:04X}"),
            Self::Keyboard(key, rev) => format!("keyboard:{key}:{rev:04X}"),
            Self::Mouse(key, rev) => format!("mouse:{key}:{rev:04X}"),
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        if value == "uinput" { return Some(Self::Gamepad); }
        if value == "k4onboard" { return Some(Self::K4Onboard); }
        let (kind, fields) = value.split_once(':')?;
        let (key, rev) = fields.rsplit_once(':')?;
        let key = Key::parse(key)?;
        if rev.len() != 4 || !rev.bytes().all(|c| c.is_ascii_hexdigit()) { return None; }
        let rev = u16::from_str_radix(rev, 16).ok()?;
        match kind {
            "hid" => Some(Self::Vendor(key, rev)),
            "keyboard" => Some(Self::Keyboard(key, rev)),
            "mouse" => Some(Self::Mouse(key, rev)),
            _ => None,
        }
    }

    pub fn filename(self) -> String {
        format!("{PREFIX}{}.rules", self.selector().to_ascii_lowercase().replace(':', "-"))
    }

    pub fn from_filename(name: &str) -> Option<Self> {
        let token = name.strip_prefix(PREFIX)?.strip_suffix(".rules")?;
        let rule = Self::parse(&token.replace('-', ":"))?;
        (rule.filename() == name).then_some(rule)
    }

    pub fn body(self) -> String {
        let lines = match self {
            Self::Gamepad => "ACTION==\"add|change\", SUBSYSTEM==\"misc\", KERNEL==\"uinput\", TAG+=\"uaccess\"\n".into(),
            // HJO1 appends a wired XInput interface and changes only the
            // revision during a lease. Never authorize the keyboard or the
            // entire USB device. Serial and interface have different parents.
            Self::K4Onboard => concat!(
                "ACTION==\"add|change\", SUBSYSTEM==\"hidraw\", SUBSYSTEMS==\"usb\", ATTRS{bInterfaceNumber}==\"01\", ATTRS{bInterfaceClass}==\"03\", ATTRS{bInterfaceSubClass}==\"00\", ATTRS{bInterfaceProtocol}==\"00\", IMPORT{builtin}=\"usb_id\", ENV{.HALLJOY_HJO1}=\"1\"\n",
                "ACTION==\"add|change\", SUBSYSTEM==\"hidraw\", ENV{.HALLJOY_HJO1}==\"1\", ENV{ID_USB_VENDOR_ID}==\"3434\", ENV{ID_USB_MODEL_ID}==\"0e40\", ENV{ID_USB_REVISION}==\"1213\", ENV{ID_USB_INTERFACE_NUM}==\"01\", ATTRS{serial}==\"?*HJO1\", TAG+=\"uaccess\"\n",
                "ACTION==\"add\", SUBSYSTEM==\"usb\", ENV{DEVTYPE}==\"usb_interface\", ATTR{bInterfaceClass}==\"ff\", ATTR{bInterfaceSubClass}==\"5d\", ATTR{bInterfaceProtocol}==\"01\", ATTR{bNumEndpoints}==\"02\", ATTRS{idVendor}==\"3434\", ATTRS{idProduct}==\"0e40\", ATTRS{bcdDevice}==\"1213\", ATTRS{serial}==\"?*HJO1\", RUN{builtin}+=\"kmod load xpad\", RUN{program}+=\"/usr/lib/halljoy/halljoy-access --bind-k4-xpad\"\n",
            ).into(),
            Self::Vendor(key, rev) => key.format_rule(rev).lines()
                .filter(|s| !s.starts_with('#')).map(|s| format!("{s}\n")).collect(),
            Self::Keyboard(Key(vid, pid, number), rev) | Self::Mouse(Key(vid, pid, number), rev) => {
                let kind = if matches!(self, Self::Keyboard(..)) { "KEYBOARD" } else { "MOUSE" };
                // An interface can expose a mixed input node on reconnect.
                // Keep the keyboard exclusion in the persistent rule too.
                let guard = if matches!(self, Self::Mouse(..)) {
                    "ENV{ID_INPUT_KEYBOARD}!=\"1\", "
                } else { "" };
                // Input classification comes from 60-input-id. Restrict both
                // the USB parent and interface, never the entire input class.
                format!(
                    "ACTION==\"add|change\", SUBSYSTEM==\"input\", KERNEL==\"event*\", ENV{{ID_INPUT_{kind}}}==\"1\", {guard}SUBSYSTEMS==\"usb\", ATTRS{{bInterfaceNumber}}==\"{number:02x}\", ATTRS{{bInterfaceClass}}==\"03\", IMPORT{{builtin}}=\"usb_id\", ENV{{.HALLJOY_{kind}_{number:02X}}}=\"1\"\n\
                     ACTION==\"add|change\", SUBSYSTEM==\"input\", KERNEL==\"event*\", ENV{{.HALLJOY_{kind}_{number:02X}}}==\"1\", ENV{{ID_USB_VENDOR_ID}}==\"{vid:04x}\", ENV{{ID_USB_MODEL_ID}}==\"{pid:04x}\", ENV{{ID_USB_REVISION}}==\"{rev:04x}\", ENV{{ID_USB_INTERFACE_NUM}}==\"{number:02x}\", TAG+=\"uaccess\"\n"
                )
            }
        };
        format!("{HEADER} {}\n{lines}", self.selector())
    }

    // Only files created by this version of the helper, with the original
    // contents and system ownership, can be removed or reused by it.
    pub fn installed(self, root: &Path) -> io::Result<bool> {
        use std::os::unix::fs::MetadataExt;
        let path = root.join(self.filename());
        let meta = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            other => other?,
        };
        let expected = self.body();
        if !meta.is_file() || meta.uid() != 0 || meta.mode() & 0o022 != 0 || meta.nlink() != 1
            || meta.len() != expected.len() as u64 || fs::read(&path)? != expected.as_bytes()
        {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "Local device rule differs"));
        }
        Ok(true)
    }
}

pub(crate) fn capability(path: &Path, bit: usize) -> bool {
    let width = usize::BITS as usize;
    fs::read_to_string(path)
        .ok()
        .and_then(|bits| {
            bits.split_ascii_whitespace()
                .rev()
                .nth(bit / width)
                .and_then(|part| usize::from_str_radix(part, 16).ok())
        })
        .is_some_and(|word| word & (1 << (bit % width)) != 0)
}

fn field(base: &Path, name: &str) -> Option<u16> {
    u16::from_str_radix(fs::read_to_string(base.join(name)).ok()?.trim(), 16).ok()
}

pub(crate) fn identity(device: &Path) -> Option<(Key, u16, &Path, &Path)> {
    let interface = device.ancestors().find(|p| p.join("bInterfaceNumber").is_file())?;
    if field(interface, "bInterfaceClass")? != 3 { return None; }
    let usb = interface.ancestors().find(|p| p.join("idVendor").is_file())?;
    let key = Key(field(usb, "idVendor")?, field(usb, "idProduct")?,
        field(interface, "bInterfaceNumber")?.try_into().ok()?);
    if key.0 == 0 || key.1 == 0 { return None; }
    Some((key, field(usb, "bcdDevice")?, interface, usb))
}

pub(crate) fn input_rule(device: &Path) -> Option<(Rule, &Path)> {
    let (key, rev, _, usb) = identity(device)?;
    let caps = device.join("capabilities");
    let keys = caps.join("key");
    let mouse = capability(&caps.join("rel"), 0) && capability(&caps.join("rel"), 1)
        && capability(&keys, 0x110);
    let keyboard = capability(&keys, 30) && capability(&keys, 44);
    // A composite event stream containing keyboard data must never be
    // authorized through the mouse checkbox.
    if keyboard { Some((Rule::Keyboard(key, rev), usb)) }
    else if mouse && !capability(&keys, 30) { Some((Rule::Mouse(key, rev), usb)) }
    else { None }
}

pub(crate) fn nodes(class: &str, prefix: &str) -> impl Iterator<Item = (PathBuf, PathBuf)> + use<> {
    let prefix = prefix.to_owned();
    fs::read_dir(Path::new("/sys/class").join(class)).into_iter().flatten().flatten()
        .take(2048).filter_map(move |item| {
            let name = item.file_name();
            let suffix = name.to_str()?.strip_prefix(&prefix)?;
            if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) { return None; }
            let device = item.path().join("device").canonicalize().ok()?;
            device.starts_with("/sys/devices").then_some((item.path(), device))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn management_tokens_are_canonical_and_cannot_supply_a_path_or_rule() {
        let key = Key(0x3434, 0x0e40, 1);
        for rule in [Rule::Gamepad, Rule::Vendor(key, 0x1234), Rule::Keyboard(key, 42), Rule::Mouse(key, 55)] {
            assert_eq!(Rule::parse(&rule.selector()), Some(rule));
            assert_eq!(Rule::from_filename(&rule.filename()), Some(rule));
            assert!(rule.filename().bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b)));
            assert_eq!(rule.body().matches("TAG+=\"uaccess\"").count(), 1);
            for forbidden in ["MODE=", "GROUP=", "RUN+", "PROGRAM=", "OWNER=", "untrusted"] {
                assert!(!rule.body().contains(forbidden));
            }
        }
        for bad in ["uinput/", "", "hid:3434:0E40:01:*", "keyboard:0000:0E40:01:ffff",
            "usb:3434:0E40:01:0001", "mouse:3434:0e40:01:0001\n", "../foo", "hid:3434:0e40:01:+123"] {
            assert_eq!(Rule::parse(bad), None);
        }
        let k4 = Rule::K4Onboard;
        assert_eq!(Rule::parse(&k4.selector()), Some(k4));
        assert_eq!(Rule::from_filename(&k4.filename()), Some(k4));
        assert_eq!(k4.body().matches("TAG+=\"uaccess\"").count(), 1);
        assert_eq!(k4.body().matches("RUN{program}").count(), 1);
        for guard in ["ATTRS{serial}==\"?*HJO1\"", "ID_USB_REVISION}==\"1213\"",
            "ATTR{bInterfaceSubClass}==\"5d\"", "ATTR{bInterfaceProtocol}==\"01\"",
            "ID_USB_INTERFACE_NUM}==\"01\"", "/usr/lib/halljoy/halljoy-access --bind-k4-xpad"] {
            assert!(k4.body().contains(guard));
        }
        let mouse = Rule::Mouse(key, 0x0102).body();
        assert!(mouse.contains("ENV{ID_INPUT_MOUSE}==\"1\", ENV{ID_INPUT_KEYBOARD}!=\"1\""));
        let keyboard = Rule::Keyboard(key, 0x0102).body();
        assert!(!keyboard.contains("ENV{ID_INPUT_KEYBOARD}!=\"1\""));
        for guard in ["ID_INPUT_KEYBOARD", "ID_USB_INTERFACE_NUM", "ID_USB_REVISION",
            "ID_USB_VENDOR_ID", "ID_USB_MODEL_ID", "bInterfaceClass"] {
            assert!(keyboard.contains(guard));
        }
    }
}
