//! One cancellation pair per local server. No periodic accept timer.
use std::{
    io,
    net::{Shutdown, TcpListener},
    os::{fd::AsRawFd, unix::net::UnixStream},
};

pub(super) fn random(bytes: &mut [u8]) -> io::Result<()> {
    use std::io::Read;
    std::fs::File::open("/dev/urandom")?.read_exact(bytes)
}

// Unix accept has no inherited listener event registration.
pub(super) fn detach(_: &std::net::TcpStream) -> io::Result<()> { Ok(()) }

pub(super) struct Gate {
    stop: UnixStream,
    wake: UnixStream,
}

impl Gate {
    pub(super) fn new(_: &TcpListener) -> io::Result<Self> {
        let (stop, wake) = UnixStream::pair()?;
        Ok(Self { stop, wake })
    }

    pub(super) fn wait(&self, listener: &TcpListener) -> io::Result<bool> {
        let input = |fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let mut fds = [input(self.stop.as_raw_fd()), input(listener.as_raw_fd())];
        loop {
            // SAFETY: both descriptors and pollfd entries outlive the poll call.
            if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, -1) } < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted { continue; }
                return Err(error);
            }
            if fds[0].revents != 0 { return Ok(false); }
            if fds[1].revents & libc::POLLIN != 0 { return Ok(true); }
            return Err(listener.take_error()?.unwrap_or_else(|| {
                io::Error::other("Overlay listener unavailable.")
            }));
        }
    }

    pub(super) fn interrupt(&self) -> io::Result<()> {
        self.wake.shutdown(Shutdown::Write)
    }
}
