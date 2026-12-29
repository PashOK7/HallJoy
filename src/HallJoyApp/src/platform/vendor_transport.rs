//! System transport selection only. A successful claim and a normal HID
//! handle drive the same protocol and the same per-attachment activation.
use super::*;
#[cfg(target_os = "linux")]
use crate::platform::usbfs;

pub(super) struct Endpoint {
    #[cfg(target_os = "linux")]
    interface: PathBuf,
}

impl Endpoint {
    pub(super) fn from(_candidate: &UsbInterface) -> Self {
        Self {
            #[cfg(target_os = "linux")]
            interface: _candidate.interface.clone(),
        }
    }

    pub(super) fn paired(&self, _read: u32, _write: u32) -> bool {
        #[cfg(target_os = "linux")]
        { usbfs::endpoints(&self.interface) == Some((_read, _write)) }
        #[cfg(not(target_os = "linux"))]
        { true }
    }
}

impl VendorDevice {
    // Check only after a real failed open. Re-evaluate the current node
    // every scan so an ACL grant needs neither a restart nor a replug.
    pub(in crate::platform) fn probe_still_denied(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            use crate::platform::access::Access;
            self.optional_logitech() && matches!(self.node.access(),
                Access::Denied | Access::Read | Access::Write)
        }
        #[cfg(not(target_os = "linux"))]
        { false }
    }

    /// Only the dedicated command channel is always opened read/write.
    /// USBFS routes and MAD68 Pro R have a passive or conditional path.
    #[cfg(target_os = "linux")]
    pub(in crate::platform) fn required_writer(&self) -> Option<&Candidate> {
        let optional = self.optional_logitech()
            || matches!(self.protocol, Protocol::Sayo(pid) if pid != vendor_hid::SAYO_O3C);
        (!self.uses_control_interface() && !optional && !matches!(self.protocol, Protocol::Mad68ProR))
            .then_some(&self.node)
    }

    /// Return true only if a native USB session actually ran. A failure
    /// after a successful claim must not retry the same command through HID.
    pub(super) fn drive_claimed(
        &self, _cancelled: &impl Fn() -> bool,
        _shape: impl Fn(&[u8]) -> bool,
        _update: &mut impl FnMut(&Depths) -> io::Result<()>,
    ) -> io::Result<bool> {
        #[cfg(target_os = "linux")]
        {
            drop(self.node.open(self.id, false, _shape)?);
            match usbfs::Keyboard::claim(&self.usb, &self.endpoint.interface, self.id, _cancelled) {
                Ok(mut keyboard) => {
                    let result = self.drive_control(&mut keyboard, true, _update);
                    result.and(keyboard.release())?;
                    return Ok(true);
                }
                Err(failure) if matches!(failure.kind(), io::ErrorKind::PermissionDenied
                    | io::ErrorKind::WouldBlock | io::ErrorKind::Unsupported | io::ErrorKind::NotFound) => (),
                Err(failure) => return Err(failure),
            }
        }
        Ok(false)
    }
}
