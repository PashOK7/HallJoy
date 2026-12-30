//! Passive diagnostics only. A descriptor does not grant HID permissions.
use std::io;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightListenEventAccess() -> bool;
    fn CGPreflightPostEventAccess() -> bool;
}

include!("../../HallJoyApp/src/platform/passive_interfaces.rs");

pub(super) fn permissions() -> (bool, bool) {
    // SAFETY: preflight queries do not prompt, create taps or dispatch events.
    unsafe { (CGPreflightListenEventAccess(), CGPreflightPostEventAccess()) }
}

// Include only the numeric product version. Avoid host names, hardware
// identifiers, the kernel build string and spawning a child process.
pub(super) fn system_version() -> String {
    let mut buffer = [0u8; 64];
    let mut length = buffer.len();
    // SAFETY: sysctlbyname is passed the writable buffer and its length.
    // The null new-value pointer makes this a read-only query.
    let result = unsafe {
        libc::sysctlbyname(c"kern.osproductversion".as_ptr(), buffer.as_mut_ptr().cast(),
            &mut length, std::ptr::null_mut(), 0)
    };
    if result == 0
        && let Some(data) = buffer.get(..length)
        && let Ok(text) = std::str::from_utf8(data.strip_suffix(&[0]).unwrap_or(data))
        && (2..=3).contains(&text.split('.').count())
        && text.split('.').all(|field| !field.is_empty() && field.bytes().all(|b| b.is_ascii_digit()))
    {
        return text.to_owned();
    }
    "unknown".to_owned()
}

pub fn diagnose() -> io::Result<()> {
    use std::io::Write;
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "HallJoy {} macOS {} metadata_only=1",
        env!("HALLJOY_VERSION"),
        std::env::consts::ARCH
    )?;
    writeln!(out, "macos_version={}", system_version())?;
    let (listen, post) = permissions();
    writeln!(
        out,
        "desktop={} input_monitoring={} post_events={} virtual_hid=unchecked",
        cfg!(feature = "desktop") as u8,
        listen as u8,
        post as u8
    )?;
    let devices = inventory()?;
    writeln!(out, "usb_hid_interfaces={} limit=256", devices.len())?;
    for d in devices.iter().take(256) {
        writeln!(
            out,
            "vid={:04X} pid={:04X} interface={:02X} iokit={} descriptor={}",
            d.vid,
            d.pid,
            d.number,
            d.access.label(),
            u8::from(d.descriptor)
        )?;
    }
    writeln!(
        out,
        "This does not open a device, request permissions or test analog support."
    )
}
