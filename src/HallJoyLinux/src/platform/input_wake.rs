//! A Rust unpark token cannot interrupt an evdev poll. Put a control fd
//! beside the input descriptors so focus changes, pause, lost outputs and
//! shutdown reach each worker even if the device has stopped reporting.
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::sync::Arc;

#[derive(Clone)]
pub(super) struct Wake(Arc<File>);

impl Wake {
    fn new() -> io::Result<Self> {
        // SAFETY: eventfd returns one new descriptor, owned here on success.
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: no other owner has been constructed for this descriptor.
        Ok(Self(Arc::new(unsafe { File::from_raw_fd(fd) })))
    }

    pub(super) fn notify(&self) {
        // One nonblocking write. A full counter is already readable.
        while let Err(e) = self.0.as_ref().write(&1u64.to_ne_bytes()) {
            if e.kind() != io::ErrorKind::Interrupted {
                break;
            }
        }
    }

    // One consumer per eventfd. A notification between the last state read
    // and entry into poll is retained. One read drains all pending changes.
    pub(super) fn wait(&self, descriptors: &mut Vec<libc::pollfd>, timeout: i32) -> bool {
        descriptors.push(libc::pollfd {
            fd: self.0.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        });
        // SAFETY: the vector is not modified until poll returns. The borrowed
        // device fds and this worker's eventfd stay open for the entire call.
        let ready =
            unsafe { libc::poll(descriptors.as_mut_ptr(), descriptors.len() as _, timeout) };
        let control = descriptors.pop().unwrap();
        if ready > 0 && control.revents & libc::POLLIN != 0 {
            let _ = self.0.as_ref().read(&mut [0u8; 8]);
            return true;
        }
        false
    }
}

#[derive(Clone)]
pub(super) struct Workers {
    pub(super) mouse: Wake,
    pub(super) keyboard: Wake,
}
impl Workers {
    pub(super) fn new() -> io::Result<Self> {
        Ok(Self {
            mouse: Wake::new()?,
            keyboard: Wake::new()?,
        })
    }
    pub(super) fn notify(&self) {
        self.mouse.notify();
        self.keyboard.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wake_precedes_poll_merges_commands_and_keeps_each_worker_independent() -> io::Result<()> {
        let w = Workers::new()?;
        let mut fds = Vec::new();
        w.notify();
        w.notify();
        assert!(w.keyboard.wait(&mut fds, 0));
        assert!(!w.keyboard.wait(&mut fds, 0));
        assert!(w.mouse.wait(&mut fds, 0));
        assert!(!w.mouse.wait(&mut fds, 0));
        assert!(fds.is_empty());
        Ok(())
    }
    #[test]
    fn control_and_device_events_in_the_same_poll_are_both_preserved() -> io::Result<()> {
        use std::os::unix::net::UnixStream;
        let (reader, mut writer) = UnixStream::pair()?;
        let wake = Wake::new()?;
        let mut fds = vec![libc::pollfd {
            fd: reader.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        }];
        writer.write_all(&[1])?;
        wake.notify();
        assert!(wake.wait(&mut fds, 0));
        assert_eq!(fds.len(), 1);
        assert_ne!(fds[0].revents & libc::POLLIN, 0);
        assert!(!wake.wait(&mut fds, 0));
        assert_ne!(fds[0].revents & libc::POLLIN, 0);
        Ok(())
    }
    #[test]
    fn wake_interrupts_poll_without_device_traffic() -> io::Result<()> {
        let wake = Wake::new()?;
        let mut fds = Vec::new();
        let other = wake.clone();
        let worker = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(10));
            other.notify();
        });
        assert!(wake.wait(&mut fds, 3000));
        worker.join().unwrap();
        Ok(())
    }
}
