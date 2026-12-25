//! Host services shared by the Windows input and desktop adapters.
#[cfg(feature="desktop")]
#[path="resources.rs"]
pub(crate) mod resources;
#[cfg(feature="desktop")]
#[path="dialogs.rs"]
pub(crate) mod dialogs;
#[cfg(feature="desktop")]
#[path="actions.rs"]
pub(crate) mod actions;
#[cfg(feature="desktop")]
#[path="prompts.rs"]
pub(crate) mod prompts;
#[cfg(feature="desktop")]
#[path="icons.rs"]
pub(crate) mod icons;
#[path = "settings.rs"]
mod settings;
#[path = "raw.rs"]
pub(crate) mod raw;
#[cfg(feature="desktop")]
#[path="desktop.rs"]
pub(crate) mod desktop;
#[cfg(feature="desktop")]
#[path="hooks.rs"]
pub(crate) mod hooks;
#[path = "interfaces.rs"]
mod interfaces;
pub(crate) use interfaces::{interfaces, device_id};
pub(crate) use settings::default_directory;
#[cfg(feature="desktop")]
pub(crate) use settings::migrate_settings;
use std::{ffi::OsStr, io, os::windows::ffi::OsStrExt, ptr};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE},
    System::{Console, WindowsProgramming::{QueryInterruptTime, QueryUnbiasedInterruptTime}},
};

pub(crate) fn attach_console() {
    // Explorer launches have no console. Do not create one.
    if std::env::args_os().len() > 1 {
        unsafe { Console::AttachConsole(Console::ATTACH_PARENT_PROCESS); }
    }
}

pub(crate) fn wide(s: impl AsRef<OsStr>) -> io::Result<Vec<u16>> {
    let mut data: Vec<_> = s.as_ref().encode_wide().collect();
    if data.contains(&0) { return Err(io::ErrorKind::InvalidInput.into()); }
    data.push(0);
    Ok(data)
}

pub(crate) struct Handle(HANDLE);
impl Handle {
    /// # Safety
    /// Except for a null/error result, h must be an owned kernel handle
    /// released via CloseHandle, with no thread affinity.
    pub(crate) unsafe fn take(h: HANDLE) -> io::Result<Self> {
        if h.is_null() || h == INVALID_HANDLE_VALUE { return Err(io::Error::last_os_error()); }
        Ok(Self(h))
    }

    pub(crate) fn event(manual: bool) -> io::Result<Self> {
        // SAFETY: unnamed, initially reset event, not shared by inheritance.
        unsafe { Self::take(windows_sys::Win32::System::Threading::CreateEventW(
            ptr::null(), manual.into(), 0, ptr::null()
        )) }
    }

    pub(crate) fn get(&self) -> HANDLE { self.0 }
}
// SAFETY: kernel handles used here are process-wide. Ownership and borrowing
// prevent closing a handle while another worker still has a reference.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Drop for Handle {
    fn drop(&mut self) { unsafe { CloseHandle(self.0); } }
}

pub(crate) fn sleep_offset_ms() -> Option<i64> {
    let (mut first, mut clock, mut last) = (0, 0, 0);
    // SAFETY: the three scalar outputs live across these synchronous calls.
    unsafe {
        if QueryUnbiasedInterruptTime(&mut first) == 0 { return None; }
        QueryInterruptTime(&mut clock);
        if QueryUnbiasedInterruptTime(&mut last) == 0 { return None; }
    }
    // All counters have the same 100 ns units. Discard a preempted sample.
    (last.checked_sub(first)? <= 50_000).then_some((clock.saturating_sub(last) / 10_000) as i64)
}

/// Only for dedicated, I/O-bound HID readers and the isolated pad writer.
/// Never boost the process, UI, discovery, rendering or a reusable pool thread.
pub(crate) fn prioritize_input() -> u32 {
    use windows_sys::Win32::System::Threading::*;
    let power = THREAD_POWER_THROTTLING_STATE {
        Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    // SAFETY: pseudo-handle for this thread only. The kernel copies the
    // fixed-size policy synchronously. Either hint may be unavailable.
    unsafe {
        let thread = GetCurrentThread();
        SetThreadPriority(thread, THREAD_PRIORITY_HIGHEST);
        let qos = SetThreadInformation(thread, ThreadPowerThrottling,
            std::ptr::from_ref(&power).cast(), size_of_val(&power) as u32) != 0;
        // A constrained job can accept a request while clamping the base priority.
        let priority = GetThreadPriority(thread) == THREAD_PRIORITY_HIGHEST;
        u32::from(priority) | (u32::from(qos) << 1)
    }
}

#[test]
fn input_priority_is_local_to_worker() {
    use windows_sys::Win32::System::Threading::*;
    let current = || unsafe { GetThreadPriority(GetCurrentThread()) };
    let before = current();
    std::thread::spawn(move || {
        let flags = prioritize_input();
        let actual = current();
        assert_eq!(flags & 1, u32::from(actual == THREAD_PRIORITY_HIGHEST));
        if std::env::var_os("HALLJOY_BUILD_CPU_JOB").is_some() {
            assert!(matches!(actual, THREAD_PRIORITY_NORMAL | THREAD_PRIORITY_HIGHEST));
        } else {
            assert_eq!(actual, THREAD_PRIORITY_HIGHEST);
        }
    }).join().unwrap();
    assert_eq!(current(), before);
}
