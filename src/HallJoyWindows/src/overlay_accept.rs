//! Wait on the listener and shutdown together. A stop cannot be lost while
//! WSAEnumNetworkEvents resets the independent FD_ACCEPT notification.
use crate::os::Handle;
use std::{io, net::{TcpListener, TcpStream}, os::windows::io::AsRawSocket};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    Networking::WinSock::{
        FD_ACCEPT, FD_ACCEPT_BIT, WSAEnumNetworkEvents, WSAEventSelect, WSAGetLastError,
        WSANETWORKEVENTS,
    },
    System::Threading::{INFINITE, SetEvent, WaitForMultipleObjects},
};

pub(super) struct Gate {
    stop: Handle,
    incoming: Handle,
}

fn check(status: i32) -> io::Result<()> {
    if status == 0 { return Ok(()); }
    // SAFETY: read the immediately preceding Winsock call's thread-local error.
    Err(io::Error::from_raw_os_error(unsafe { WSAGetLastError() }))
}

impl Gate {
    pub(super) fn new(listener: &TcpListener) -> io::Result<Self> {
        let gate = Self { stop: Handle::event(true)?, incoming: Handle::event(true)? };
        // SAFETY: the server retains both manual-reset events until the listener
        // and all its workers have closed. Only the accept thread drains events.
        check(unsafe {
            WSAEventSelect(listener.as_raw_socket() as _, gate.incoming.get() as _, FD_ACCEPT as _)
        })?;
        Ok(gate)
    }

    pub(super) fn wait(&self, listener: &TcpListener) -> io::Result<bool> {
        let handles = [self.stop.get(), self.incoming.get()];
        // SAFETY: both owned handles remain live throughout this call.
        let result = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
        if result == WAIT_OBJECT_0 { return Ok(false); }
        if result != WAIT_OBJECT_0 + 1 { return Err(io::Error::last_os_error()); }
        let mut events = WSANETWORKEVENTS::default();
        // SAFETY: the socket and event are the pair registered in new().
        check(unsafe {
            WSAEnumNetworkEvents(listener.as_raw_socket() as _, self.incoming.get() as _, &mut events)
        })?;
        let error = events.iErrorCode[FD_ACCEPT_BIT as usize];
        if events.lNetworkEvents & FD_ACCEPT as i32 != 0 && error != 0 {
            return Err(io::Error::from_raw_os_error(error));
        }
        Ok(true)
    }

    pub(super) fn interrupt(&self) -> io::Result<()> {
        // SAFETY: the stop event is private to this server.
        if unsafe { SetEvent(self.stop.get()) } == 0 { return Err(io::Error::last_os_error()); }
        Ok(())
    }
}

pub(super) fn random(bytes: &mut [u8]) -> io::Result<()> {
    crate::os::desktop::random(bytes)
}

pub(super) fn detach(client: &TcpStream) -> io::Result<()> {
    // SAFETY: an accepted socket inherits the listener's event selection.
    // Cancel it before duplicating the socket or restoring blocking I/O.
    check(unsafe { WSAEventSelect(client.as_raw_socket() as _, 0, 0) })
}
