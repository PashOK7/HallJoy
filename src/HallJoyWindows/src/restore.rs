//! Give the recovery process a duplicate of this collection only. Reopening
//! by VID/PID on exit could select another keyboard or a replacement device.
use super::{Candidate, File, Request, caps, registry};
use crate::platform::typing::Mode;
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle},
    process::{Child, Command},
    ptr,
    sync::Arc,
};
use windows_sys::Win32::{
    Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE},
    System::Threading::GetCurrentProcess,
};

pub(in crate::platform) struct RestoreTarget {
    file: Arc<std::fs::File>,
    interface: Option<u16>,
    sender: Option<Request>,
}

fn duplicate(source: HANDLE, target: HANDLE) -> io::Result<HANDLE> {
    let mut out = ptr::null_mut();
    // SAFETY: DuplicateHandle validates the source and grants no new rights.
    if unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            source,
            target,
            &mut out,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(out)
}

impl RestoreTarget {
    pub(in crate::platform) fn new(file: &File, node: &Candidate) -> io::Result<Self> {
        let file = file
            .0
            .write
            .lock()
            .map_err(|_| io::ErrorKind::Other)?
            .io
            .file()
            .clone();
        Ok(Self {
            file,
            interface: node.number,
            sender: None,
        })
    }
    pub(in crate::platform) fn configure(&self, _cmd: &mut Command) -> io::Result<()> {
        Ok(())
    }
    pub(in crate::platform) fn share(&self, child: &Child) -> io::Result<[u64; 2]> {
        let owned = duplicate(self.file.as_raw_handle(), child.as_raw_handle())?;
        Ok([owned as u64, u64::from(self.interface.unwrap_or(u16::MAX))])
    }
    pub(in crate::platform) fn receive(mode: Mode, [raw, number]: [u64; 2]) -> io::Result<Self> {
        // Duplicate inside the new process before taking ownership. The original
        // incoming reference remains scoped to this short-lived child.
        let raw = duplicate(raw as HANDLE, unsafe { GetCurrentProcess() })?;
        // SAFETY: a successful DuplicateHandle above transferred a new handle.
        let file = Arc::new(unsafe { std::fs::File::from_raw_handle(raw) });
        let (id, revision) = registry::attributes(raw)?;
        let interface = u16::try_from(number).ok();
        if id != mode.id() || !mode.reviewed(revision, interface, &caps::read(raw)?.descriptor) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let sender = Some(Request::new(file.clone(), 65)?);
        Ok(Self {
            file,
            interface,
            sender,
        })
    }
    pub(in crate::platform) fn send(&mut self, report: &[u8]) -> io::Result<usize> {
        self.sender
            .as_mut()
            .ok_or(io::ErrorKind::InvalidInput)?
            .transfer(None, report, false, 150)
    }
}
