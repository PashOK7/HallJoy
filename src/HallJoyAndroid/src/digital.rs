//! Android exposes a keyboard input device, not the USB interface number.
//! Only pair a foreground scan code with one unambiguous admitted attachment.
use crate::{
    devices::{self, Attached},
    events::Keyboard,
};
use halljoy_mapping::KEY_COUNT;
use std::{
    io,
    path::Path,
    sync::{Arc, MutexGuard},
    time::Duration,
};

pub(in crate::platform) struct DigitalDevice(Arc<Attached>);
impl DigitalDevice {
    fn state(&self) -> io::Result<MutexGuard<'_, Keyboard>> {
        self.0.check()?;
        if !self.0.unique() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(self.0.keys.lock().unwrap_or_else(|e| e.into_inner()))
    }
    pub(in crate::platform) fn press_seen(&self) -> bool {
        self.state().is_ok_and(|s| s.press_seen())
    }
    pub(in crate::platform) fn drain(
        &self,
        now: Duration,
        emit: &mut dyn FnMut(u16, Duration),
    ) -> io::Result<()> {
        self.state()?.drain(now, emit);
        Ok(())
    }
}
pub(in crate::platform) fn digital_keyboards(usb: &Path) -> io::Result<Vec<DigitalDevice>> {
    digital_keyboards_on(usb, |_| true)
}
pub(in crate::platform) fn digital_keyboards_on(
    usb: &Path,
    accept: impl Fn(Option<u16>) -> bool,
) -> io::Result<Vec<DigitalDevice>> {
    let owner = devices::by_path(usb).ok_or(io::ErrorKind::NotConnected)?;
    Ok(if accept(None) && owner.unique() {
        vec![DigitalDevice(owner)]
    } else {
        vec![]
    })
}
pub(in crate::platform) struct DigitalScans(DigitalDevice);
impl DigitalScans {
    // Android key events start at window focus. They cannot establish an
    // all-keys-up baseline or a device-complete edge stream for MAD 68 Pro R.
    pub(in crate::platform) fn released(&self) -> io::Result<bool> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub(in crate::platform) fn collect_checked(
        &mut self,
        _: &mut [bool; KEY_COUNT],
    ) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub(in crate::platform) fn open(usb: &Path) -> Vec<Self> {
        digital_keyboards(usb)
            .unwrap_or_default()
            .into_iter()
            .map(Self)
            .collect()
    }
    pub(in crate::platform) fn collect(&mut self, down: &mut [bool; KEY_COUNT]) {
        if let Ok(held) = self.0.state() {
            held.collect(down);
        }
    }
}
