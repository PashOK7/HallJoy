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

pub fn diagnose() -> io::Result<()> {
    use std::io::Write;
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "HallJoy {} macOS {} metadata_only=1",
        env!("HALLJOY_VERSION"),
        std::env::consts::ARCH
    )?;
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
