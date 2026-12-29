//! Inspect permissions without opening a device, changing profiles or probing firmware.
use std::{
    ffi::CString,
    fs, io,
    os::unix::{ffi::OsStrExt, fs::{FileTypeExt, MetadataExt}},
    path::Path,
};

#[cfg(feature = "desktop")]
pub(super) const INPUT_DENIED: &str = "Linux denied access to an input device. Run halljoy-linux --diagnose to check device permissions.";
#[cfg(feature = "desktop")]
pub(super) const UINPUT_DENIED: &str = "HallJoy needs read and write access to /dev/uinput to create a virtual gamepad.";
#[cfg(feature = "desktop")]
pub(super) const UINPUT_MISSING: &str = "Virtual gamepad unavailable. Check that the uinput kernel module is loaded and /dev/uinput exists.";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum Access {
    ReadWrite,
    Read,
    Write,
    Denied,
    Missing,
    Changed,
    Unknown,
}

impl Access {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::ReadWrite => "rw",
            Self::Read => "read_only",
            Self::Write => "write_only",
            Self::Denied => "denied",
            Self::Missing => "missing",
            Self::Changed => "wrong_node",
            Self::Unknown => "unknown",
        }
    }
}

pub(super) fn check(path: &Path, expected: Option<libc::dev_t>) -> Access {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Access::Missing,
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return Access::Denied,
        Err(_) => return Access::Unknown,
    };
    if !meta.file_type().is_char_device() || expected.is_some_and(|id| id != meta.rdev()) {
        return Access::Changed;
    }
    let Ok(node) = CString::new(path.as_os_str().as_bytes()) else { return Access::Unknown; };
    let allowed = |mode| {
        // SAFETY: node is a live NUL-terminated path. Advisory only. The real
        // open path still verifies identity, type, descriptor and permissions.
        unsafe { libc::faccessat(libc::AT_FDCWD, node.as_ptr(), mode, libc::AT_EACCESS) == 0 }
    };
    match (allowed(libc::R_OK), allowed(libc::W_OK)) {
        (true, true) => Access::ReadWrite,
        (true, false) => Access::Read,
        (false, true) => Access::Write,
        _ => Access::Denied,
    }
}

pub(super) fn uinput() -> Access { check(Path::new("/dev/uinput"), None) }

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Interface {
    pub vid: u16,
    pub pid: u16,
    pub number: u16,
    pub access: Access,
    pub descriptor: bool,
}

#[cfg(feature = "desktop")]
pub(super) fn inventory() -> io::Result<Vec<Interface>> {
    Ok(interfaces(&super::hidraw::inventory()?))
}

fn interfaces(usb: &[super::hidraw::UsbInterface]) -> Vec<Interface> {
    let mut list: Vec<_> = usb.iter().map(|d| Interface {
        vid: d.id.0, pid: d.id.1, number: d.number().unwrap_or(255),
        access: d.node.access(),
        descriptor: d.descriptor().is_some_and(|data| !data.is_empty()),
    }).collect();
    list.sort_unstable();
    list
}

pub fn diagnose() -> io::Result<()> {
    use std::io::Write;
    let mut out = io::stdout().lock();
    let env = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    writeln!(out, "HallJoy {} Linux {} metadata_only=1", env!("HALLJOY_VERSION"), std::env::consts::ARCH)?;
    writeln!(out, "desktop={} wayland={} x11={} session_bus={}",
        cfg!(feature = "desktop") as u8, crate::native_wayland() as u8,
        env("DISPLAY") as u8, env("DBUS_SESSION_BUS_ADDRESS") as u8)?;
    let pad = uinput();
    writeln!(out, "uinput={} alsa_seq={}", pad.label(), check(Path::new("/dev/snd/seq"), None).label())?;
    if pad != Access::ReadWrite {
        writeln!(out, "Virtual gamepads require read and write access to uinput. See Device access in README.md.")?;
    }
    let usb = super::hidraw::inventory()?;
    let devices = interfaces(&usb);
    writeln!(out, "usb_hid_interfaces={} limit=256", devices.len())?;
    for d in devices.iter().take(256) {
        writeln!(out, "vid={:04X} pid={:04X} interface={:02X} hidraw={} descriptor={}",
            d.vid, d.pid, d.number, d.access.label(), u8::from(d.descriptor))?;
    }
    if devices.len() <= 256 {
        use super::access_setup::{self, Rule};
        match access_setup::from_inventory(&usb, pad) {
            Ok(plan) => {
                let keyboard = plan.available.iter().filter(|r| matches!(r, Rule::Keyboard(..))).count();
                let mouse = plan.available.iter().filter(|r| matches!(r, Rule::Mouse(..))).count();
                writeln!(out, "device_setup={} managed_rules={} suggested={} optional_keyboard={} optional_mouse={}",
                    u8::from(plan.authorized_tool), plan.installed.len(), plan.defaults().len(), keyboard, mouse)?;
                for rule in plan.available {
                    if rule == Rule::K4Onboard {
                        writeln!(out, "Optional K4 HE onboard mode: review the native USB and xpad rule under Device access.")?;
                    }
                    if let Rule::Vendor(key, _) = rule {
                        writeln!(out, "Review optional active-user HID rule with: halljoy-linux --print-hid-rule {key}")?;
                    }
                }
            }
            Err(_) => writeln!(out, "device_setup=unavailable Check existing HallJoy rules.")?,
        }
    }
    writeln!(out, "This checks permissions only. It does not open devices or test analog support.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_report_never_treats_a_wrong_node_as_the_device() {
        let null = Path::new("/dev/null");
        let dev = fs::metadata(null).unwrap().rdev();
        assert_eq!(check(null, Some(dev)), Access::ReadWrite);
        assert_eq!(check(null, Some(dev ^ 1)), Access::Changed);
        assert_eq!(check(Path::new("/dev"), None), Access::Changed);
        assert_eq!(check(Path::new("/dev/no-halljoy-device-here"), None), Access::Missing);
    }
}
