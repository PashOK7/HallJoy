use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write},
    os::fd::AsRawFd,
    path::PathBuf,
    time::Instant,
};

use halljoy_mapping::{
    Depths,
    w669::{self, Report, Transport},
};

use super::hidraw::{Candidate, UsbInterface, read_raw};
use crate::descriptor::{InputReport, reports};

fn compatible(bytes: &[u8]) -> bool {
    reports(bytes).is_some_and(|reports| {
        reports.bidirectional(
            w669::COLLECTION,
            InputReport {
                id: w669::REPORT_ID,
                bytes: w669::REPORT_BYTES,
            },
        )
    })
}

pub struct W669Device {
    pub usb: PathBuf,
    node: Candidate,
}

impl W669Device {
    pub fn discover(inventory: &[UsbInterface]) -> Vec<Self> {
        let mut devices = BTreeMap::new();
        for candidate in inventory {
            if candidate.id != w669::USB_ID || !candidate.descriptor().is_some_and(compatible) {
                continue;
            }
            devices
                .entry(candidate.usb.clone())
                .and_modify(|previous| *previous = None)
                .or_insert(Some(candidate.node.clone()));
        }
        devices
            .into_iter()
            .filter_map(|(usb, node)| Some(Self { usb, node: node? }))
            .collect()
    }

    pub fn drive(
        self,
        cancelled: impl Fn() -> bool,
        update: impl FnMut(&Depths) -> io::Result<()>,
    ) -> io::Result<()> {
        if cancelled() {
            return Ok(());
        }
        let file = self.node.open(w669::USB_ID, true, compatible)?;
        // SAFETY: advisory exclusion covers other HallJoy sessions on this fd.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == -1 {
            return Err(io::Error::last_os_error());
        }
        let name = fs::read_to_string(self.usb.join("product")).unwrap_or_default();
        let mut transport = Keyboard {
            file,
            control: false,
            cancelled,
        };
        let verified = match w669::prove(&mut transport, &name) {
            Ok(verified) => verified,
            Err(error) if transport.cancelled() => return Err(error),
            Err(interrupt) => {
                // Match Windows' separate control-output attempt. Both proofs
                // are read-only and the selected mode is fixed after proof.
                transport.control = true;
                match w669::prove(&mut transport, &name) {
                    Ok(verified) => verified,
                    Err(control) => {
                        let kind = if control.kind() == io::ErrorKind::Unsupported {
                            interrupt.kind()
                        } else if control.kind() == io::ErrorKind::InvalidData
                            || interrupt.kind() == io::ErrorKind::InvalidData
                        {
                            io::ErrorKind::InvalidData
                        } else {
                            control.kind()
                        };
                        return Err(io::Error::new(
                            kind,
                            format!("interrupt output: {interrupt}; control output: {control}"),
                        ));
                    }
                }
            }
        };
        let mut update = update;
        let mut first = true;
        let layout = verified.layout_product().map(str::to_owned);
        w669::stream(&mut transport, verified, |depths| {
            update(depths)?;
            if first {
                if let Some(layout) = &layout {
                    eprintln!("W669 analog profile {layout}");
                }
                first = false;
            }
            Ok(())
        })
    }
}

struct Keyboard<C> {
    file: File,
    control: bool,
    cancelled: C,
}

impl<C: Fn() -> bool> Transport for Keyboard<C> {
    fn cancelled(&self) -> bool {
        (self.cancelled)()
    }

    fn send(&mut self, report: &Report) -> io::Result<()> {
        let size = if self.control {
            let mut report = *report;
            // SAFETY: HIDIOCSOUTPUT covers only the borrowed 64-byte buffer.
            let size = unsafe {
                libc::ioctl(
                    self.file.as_raw_fd(),
                    libc::_IOWR::<Report>(b'H' as u32, 0x0b),
                    report.as_mut_ptr(),
                )
            };
            if size < 0 {
                let error = io::Error::last_os_error();
                if matches!(error.raw_os_error(), Some(libc::ENOTTY | libc::EOPNOTSUPP)) {
                    return Err(io::Error::new(io::ErrorKind::Unsupported, error));
                }
                return Err(error);
            }
            size as usize
        } else {
            self.file.write(report)?
        };
        if size == report.len() {
            return Ok(());
        }
        Err(io::Error::new(
            io::ErrorKind::WriteZero,
            "short numbered HID report",
        ))
    }

    fn read_until(&mut self, deadline: Instant) -> io::Result<Option<Report>> {
        let mut report = [0; w669::REPORT_BYTES + 1];
        while let Some(size) = read_raw(&mut self.file, &mut report, deadline, &self.cancelled)? {
            if size == w669::REPORT_BYTES && report[0] == w669::REPORT_ID {
                return Ok(Some(report[..size].try_into().unwrap()));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::{fd::OwnedFd, unix::net::UnixDatagram},
        time::Duration,
    };

    #[test]
    fn requires_a_single_bidirectional_numbered_collection() {
        let descriptor = [
            0x06, 0x1b, 0xff, 0x09, 0x91, 0xa1, 1, 0x85, 1, 0x75, 8, 0x95, 63, 0x81, 2, 0x91, 2,
            0xc0,
        ];
        assert!(compatible(&descriptor));
        assert!(!compatible(&[descriptor, descriptor].concat()));
        let mut wrong = descriptor;
        wrong[8] = 2;
        assert!(!compatible(&wrong));
    }

    #[test]
    fn numbered_report_keeps_its_id_in_both_directions() -> io::Result<()> {
        let (host, peer) = UnixDatagram::pair()?;
        host.set_nonblocking(true)?;
        peer.set_read_timeout(Some(Duration::from_secs(2)))?;
        let mut keyboard = Keyboard {
            file: File::from(OwnedFd::from(host)),
            control: false,
            cancelled: || false,
        };
        let mut command = [0; w669::REPORT_BYTES];
        command[..2].copy_from_slice(&[1, 0x0d]);
        keyboard.send(&command)?;
        let mut sent = [0; w669::REPORT_BYTES + 1];
        assert_eq!(peer.recv(&mut sent)?, command.len());
        assert_eq!(&sent[..command.len()], &command);
        peer.send(&[1; 63])?;
        peer.send(&[2; 64])?;
        peer.send(&[1; 65])?;
        peer.send(&command)?;
        assert_eq!(
            keyboard.read_until(Instant::now() + Duration::from_secs(1))?,
            Some(command)
        );
        Ok(())
    }
}
