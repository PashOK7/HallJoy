//! User-controlled login launch. Reading preferences never registers a job.
//! The bundle owns the managed agent. Do not edit the user's other jobs.
use objc2::{
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Bool},
};
use objc2_foundation::{NSError, NSString};
use std::{io, path::Path, sync::OnceLock};

const NAME: &str = "org.halljoy.desktop.login.plist";

fn service() -> io::Result<Retained<AnyObject>> {
    static CLASS: OnceLock<Option<&'static AnyClass>> = OnceLock::new();
    let class = CLASS
        .get_or_init(|| unsafe {
            // Keep the system framework loaded. macOS 12 lacks SMAppService.
            let handle = libc::dlopen(
                c"/System/Library/Frameworks/ServiceManagement.framework/ServiceManagement"
                    .as_ptr(),
                libc::RTLD_LOCAL | libc::RTLD_NOW,
            );
            if handle.is_null() {
                return None;
            }
            AnyClass::get(c"SMAppService")
        })
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                "Start at login requires macOS 13 or later.",
            )
        })?;
    let name = NSString::from_str(NAME);
    // SAFETY: SMAppService is looked up dynamically on supported systems.
    let agent: Option<Retained<AnyObject>> =
        unsafe { msg_send![class, agentServiceWithPlistName: &*name] };
    agent.ok_or_else(|| io::Error::other("Open HallJoy from its app bundle to change login items."))
}
fn status(agent: &AnyObject) -> isize {
    unsafe { msg_send![agent, status] }
}
pub fn enabled(_: &Path) -> io::Result<bool> {
    let agent = service()?;
    Ok(status(&agent) == 1)
}
pub fn set(_: &Path, enabled: bool) -> io::Result<()> {
    let agent = service()?;
    let old = status(&agent);
    if old == 3 {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "The HallJoy login item was not found. Open the complete app bundle.",
        ));
    }
    if (enabled && old == 1) || (!enabled && old == 0) {
        return Ok(());
    }
    if old != 2 || !enabled {
        let mut error: *mut NSError = std::ptr::null_mut();
        let ok: Bool = unsafe {
            if enabled {
                msg_send![&*agent,registerAndReturnError: &mut error]
            } else {
                msg_send![&*agent,unregisterAndReturnError: &mut error]
            }
        };
        if !ok.as_bool() {
            let message = unsafe { error.as_ref() }
                .map(|e| e.localizedDescription().to_string())
                .unwrap_or_else(|| "macOS could not update the login item.".to_owned());
            return Err(io::Error::other(message));
        }
    }
    match (enabled, status(&agent)) {
        (true, 1) | (false, 0) => Ok(()),
        (true, 2) => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Approve HallJoy under System Settings > General > Login Items.",
        )),
        _ => Err(io::Error::other(
            "macOS did not confirm the requested login item state.",
        )),
    }
}
