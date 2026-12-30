//! Keep both HallJoy processes on chosen processor threads.
//!
//! CPU Sets are the way Windows offers for this next to a game. Unlike an
//! affinity mask, they work with more than 64 threads and leave the final
//! decision to the scheduler when the system needs it.
use std::{io, os::windows::io::{AsRawHandle, RawHandle}, sync::Mutex};
use windows_sys::Win32::System::{
    SystemInformation::{CpuSetInformation, GetSystemCpuSetInformation, SYSTEM_CPU_SET_INFORMATION},
    Threading::{GetCurrentProcess, SetProcessDefaultCpuSets},
};

use crate::desktop::processors::Thread;

/// The CPU Set identifiers in use. Empty means that Windows decides.
static CHOSEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());

pub(crate) fn threads() -> io::Result<Vec<Thread>> {
    // Aligned for the records, which start with two 32-bit fields and contain a u64.
    let mut buffer = vec![0u64; 512];
    let used = loop {
        let mut used = 0;
        let size = u32::try_from(size_of_val(buffer.as_slice())).map_err(|_| io::ErrorKind::InvalidData)?;
        // SAFETY: the kernel writes at most `size` bytes into the owned buffer.
        let done = unsafe { GetSystemCpuSetInformation(buffer.as_mut_ptr().cast(), size, &mut used, GetCurrentProcess(), 0) };
        if done != 0 { break used as usize; }
        if used as usize <= size as usize { return Err(io::Error::last_os_error()); }
        buffer.resize((used as usize).div_ceil(8), 0);
    };
    let mut found = Vec::new();
    let mut offset = 0;
    while offset + size_of::<SYSTEM_CPU_SET_INFORMATION>() <= used {
        // SAFETY: a complete record lies inside the written part. Reading a copy
        // needs no alignment, and every bit pattern is valid for its fields.
        let record = unsafe { buffer.as_ptr().cast::<u8>().add(offset).cast::<SYSTEM_CPU_SET_INFORMATION>().read_unaligned() };
        if record.Size == 0 { break; }
        offset += record.Size as usize;
        if record.Type != CpuSetInformation { continue; }
        // SAFETY: the type above selects this member of the union.
        let set = unsafe { record.Anonymous.CpuSet };
        found.push(Thread {
            number: u32::from(set.Group) * 64 + u32::from(set.LogicalProcessorIndex),
            speed: u32::from(set.EfficiencyClass),
            id: set.Id,
        });
    }
    Ok(found)
}

pub(crate) fn apply(chosen: &[Thread]) -> io::Result<()> {
    let ids: Vec<_> = chosen.iter().map(|thread| thread.id).collect();
    // SAFETY: pseudo-handle of this process.
    assign(unsafe { GetCurrentProcess() }, &ids)?;
    *CHOSEN.lock().unwrap_or_else(|error| error.into_inner()) = ids;
    // The gamepad output runs in a process of its own.
    crate::platform::with_pad_process(follow);
    Ok(())
}

/// Give a child process the same threads. It is not worth failing the gamepad for.
pub(crate) fn follow(child: &std::process::Child) {
    let ids = CHOSEN.lock().unwrap_or_else(|error| error.into_inner()).clone();
    let _ = assign(child.as_raw_handle(), &ids);
}

fn assign(process: RawHandle, ids: &[u32]) -> io::Result<()> {
    let list = if ids.is_empty() { std::ptr::null() } else { ids.as_ptr() };
    // SAFETY: a live process handle and a list that the call copies. No list clears the choice.
    let done = unsafe { SetProcessDefaultCpuSets(process, list, ids.len() as u32) };
    if done == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_lists_its_threads_and_accepts_a_choice() {
        let all = threads().unwrap();
        assert!(!all.is_empty());
        // SAFETY: pseudo-handle of this process. The last call takes the choice back.
        let own = unsafe { GetCurrentProcess() };
        assert!(assign(own, &[all.last().unwrap().id]).is_ok());
        assert!(assign(own, &[u32::MAX]).is_err());
        assert!(assign(own, &[]).is_ok());
    }
}
