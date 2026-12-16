use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Write},
    os::fd::AsRawFd,
    path::PathBuf,
    time::{Duration, Instant},
};

use halljoy_mapping::{
    Depths,
    madlions_hid::{self, Transport},
};

use super::hidraw::{Candidate, UsbInterface, read_raw};
use crate::descriptor::{InputReport, reports};

fn input_report(bytes: &[u8]) -> Option<InputReport> {
    reports(bytes)?.input_with_output(0xff60_0061, InputReport { id: 0, bytes: 32 }, |input| {
        input.id == 0 && (27..4096).contains(&input.bytes)
    })
}

pub struct MadlionsDevice {
    pub usb: PathBuf,
    node: Candidate,
    id: (u16, u16),
    input: InputReport,
}

impl MadlionsDevice {
    #[cfg(feature = "desktop")]
    pub fn layout(&self) -> Option<&'static str> {
        madlions_hid::layout(self.id)
    }

    pub fn discover(inventory: &[UsbInterface]) -> Vec<Self> {
        let mut devices = BTreeMap::new();
        for candidate in inventory {
            if !madlions_hid::supported(candidate.id) {
                continue;
            }
            let Some(input) = candidate.descriptor().and_then(input_report) else {
                continue;
            };
            let usb = candidate.usb.clone();
            let device = Self {
                usb: usb.clone(),
                node: candidate.node.clone(),
                id: candidate.id,
                input,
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
        let file = self.node.open(self.id, true, |bytes| {
            input_report(bytes) == Some(self.input)
        })?;
        // SAFETY: advisory exclusion covers concurrent HallJoy HID writers.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == -1 {
            return Err(io::Error::last_os_error());
        }
        madlions_hid::drive(
            &mut Keyboard {
                file,
                expected: self.input.bytes,
                cancelled,
            },
            self.id,
            update,
        )
    }
}

struct Keyboard<C> {
    file: File,
    expected: usize,
    cancelled: C,
}

impl<C: Fn() -> bool> Transport for Keyboard<C> {
    fn cancelled(&self) -> bool {
        (self.cancelled)()
    }

    fn exchange(&mut self, request: &[u8; 33], reply: &mut [u8]) -> io::Result<usize> {
        let mut empty = false;
        for _ in 0..64 {
            if self.cancelled() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            match self.file.read(reply) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    empty = true;
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        if !empty {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        if self.file.write(request)? != request.len() {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "short MADLIONS request",
            ));
        }
        let deadline = Instant::now() + Duration::from_millis(100);
        // The shared codec consumes the same prefix that Windows supplies for
        // unnumbered reports. hidraw reads only the physical payload.
        reply[0] = 0;
        while let Some(size) = read_raw(&mut self.file, &mut reply[1..], deadline, &self.cancelled)?
        {
            if size == self.expected {
                return Ok(size + 1);
            }
        }
        Err(io::ErrorKind::TimedOut.into())
    }
}
