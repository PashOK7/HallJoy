//! Query metadata only. Device availability is established by an actual
//! successful protocol and live sample, never by --diagnose.
use std::io;
include!("../../HallJoyApp/src/platform/passive_interfaces.rs");

pub fn diagnose() -> io::Result<()> {
    use std::io::Write;
    let mut out = io::stdout().lock();
    writeln!(out, "HallJoy {} Windows {} metadata_only=1", env!("HALLJOY_VERSION"), std::env::consts::ARCH)?;
    writeln!(out, "desktop={} vigem_present={}", cfg!(feature="desktop") as u8,
        super::uinput::present() as u8)?;
    let devices = inventory()?;
    writeln!(out, "usb_hid_interfaces={} limit=256", devices.len())?;
    for d in devices.iter().take(256) {
        writeln!(out, "vid={:04X} pid={:04X} interface={:02X} hid={} descriptor={}",
            d.vid,d.pid,d.number,d.access.label(),u8::from(d.descriptor))?;
    }
    Ok(())
}
