//! Restrict HID++ position learning to the matching physical keyboard.
use super::hid_host::{DigitalDevice, digital_keyboards};
use halljoy_mapping::vendor_hid::logitech_rapid::KeySource;
use std::{io, path::Path, time::Duration};

pub(super) struct Keyboard(DigitalDevice);
impl Keyboard {
    pub(super) fn open(usb: &Path) -> io::Result<Self> {
        let mut devices = digital_keyboards(usb)?;
        if devices.len() != 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "HID++ analog mapping requires one matching USB keyboard input",
            ));
        }
        Ok(Self(devices.pop().unwrap()))
    }
}
impl KeySource for Keyboard {
    fn read_downs(&mut self, now: Duration, emit: &mut dyn FnMut(u16, Duration)) -> io::Result<()> {
        self.0.drain(now, emit)
    }
}
