//! HID++ position learning uses only the keyboard on the verified USB device.
//! No global key hooks, digital travel estimates or stored character data.
use evdev::{Device, EventSummary, MiscCode};
use halljoy_mapping::vendor_hid::logitech_rapid::KeySource;
use std::{io, path::Path, time::Duration};

pub(super) struct Keyboard {
    device: Device,
    scan: Option<u16>,
    #[cfg(feature = "desktop")]
    filter: Option<std::sync::Arc<super::filter::Physical>>,
    #[cfg(feature = "desktop")]
    previous: [u64; 4],
}

impl Keyboard {
    pub(super) fn open(usb: &Path) -> io::Result<Self> {
        let mut devices = super::vendor::digital_keyboards(usb)?;
        if devices.len() != 1 {
            return Err(io::Error::new(io::ErrorKind::InvalidData,
                "HID++ analog mapping requires one matching USB keyboard input"));
        }
        let device = devices.pop().unwrap();
        device.set_nonblocking(true)?;
        #[cfg(feature = "desktop")]
        let filter = super::filter::Physical::for_device(&device).ok();
        Ok(Self {
            device, scan: None,
            #[cfg(feature = "desktop")]
            previous: filter.as_ref().and_then(|f| f.snapshot()).unwrap_or_default(),
            #[cfg(feature = "desktop")]
            filter,
        })
    }
}

impl KeySource for Keyboard {
    fn read_downs(&mut self, now: Duration, emit: &mut dyn FnMut(u16, Duration)) -> io::Result<()> {
        // EVIOCGRAB suppresses events on the read-only fd. In that case the
        // physical filter is the only source, never the synthesized relay.
        #[cfg(feature = "desktop")]
        let shared = self.filter.as_ref().and_then(|f| f.snapshot());
        #[cfg(not(feature = "desktop"))]
        let shared: Option<[u64; 4]> = None;
        match self.device.fetch_events() {
            Ok(events) => for event in events {
                match event.destructure() {
                    EventSummary::Misc(_, MiscCode::MSC_SCAN, scan) => {
                        self.scan = (scan >> 16 == 7).then_some(scan as u16);
                    }
                    EventSummary::Key(_, _, value) => {
                        if let Some(hid) = self.scan.take()
                            && value == 1 && shared.is_none()
                            && let Ok(age) = event.timestamp().elapsed()
                            && let Some(tick) = now.checked_sub(age)
                        {
                            emit(hid, tick);
                        }
                    }
                    EventSummary::Synchronization(..) => self.scan = None,
                    _ => {}
                }
            },
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {}
            Err(err) => return Err(err),
        }
        #[cfg(feature = "desktop")]
        {
            let current = shared.unwrap_or_default();
            for (i, &word) in current.iter().enumerate() {
                let mut pressed = word & !self.previous[i];
                while pressed != 0 {
                    emit((i * 64 + pressed.trailing_zeros() as usize) as u16, now);
                    pressed &= pressed - 1;
                }
            }
            self.previous = current;
        }
        Ok(())
    }
}
