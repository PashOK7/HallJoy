//! Optional Linux bridge for the wired K4 HJO1 XInput descriptor.
//! Invoked only by the separately approved native-mode udev rule. No path,
//! ID, report or command is supplied by the UI or taken from the environment.
use super::{File, Path, PathBuf, RULES, Rule, Write, fs, io, trusted_directory};
use halljoy_mapping::descriptor::{PID, REVISION, VID, is_hjo_serial, is_raw_collection};

pub(super) fn passive(device: &Path) -> bool {
    use super::access_rules::Key;
    let Some((key, revision, _, usb)) = super::identity(device) else { return false };
    key == Key(VID, PID, 1)
        && revision == REVISION
        && super::vendor(device) == Some(Rule::Vendor(key, revision))
        && hjo(usb)
        && fs::read(device.join("report_descriptor")).is_ok_and(|d| d.len() <= 4096 && is_raw_collection(&d))
}

fn hjo(usb: &Path) -> bool {
    fs::read_to_string(usb.join("serial")).is_ok_and(|s| is_hjo_serial(&s))
}

fn field(path: &Path, name: &str) -> Option<u16> {
    u16::from_str_radix(fs::read_to_string(path.join(name)).ok()?.trim(), 16).ok()
}

// new_id can constrain the USB class but not the subclass or revision.
// Authorize it only for one matching device with exactly one vendor
// interface, two interrupt endpoints and the HJO1 identification.
fn gamepad(devices: &Path) -> io::Result<PathBuf> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    let mut device = None;
    for entry in fs::read_dir(devices)? {
        let path = entry?.path();
        if field(&path, "idVendor") != Some(VID) || field(&path, "idProduct") != Some(PID) {
            continue;
        }
        if device.is_some() || field(&path, "bcdDevice") != Some(0x1213) || !hjo(&path) {
            return Err(invalid());
        }
        device = Some(path);
    }
    let mut found = None;
    for entry in fs::read_dir(device.ok_or_else(invalid)?)? {
        let interface = entry?.path();
        if field(&interface, "bInterfaceClass") != Some(0xff) { continue; }
        if found.is_some() || field(&interface, "bInterfaceSubClass") != Some(0x5d)
            || field(&interface, "bInterfaceProtocol") != Some(1)
            || field(&interface, "bNumEndpoints") != Some(2)
        {
            return Err(invalid());
        }
        let mut endpoints = [0; 2];
        for ep in fs::read_dir(&interface)? {
            let ep = ep?.path();
            if let Some(address) = field(&ep, "bEndpointAddress") {
                if field(&ep, "bmAttributes") != Some(3) { return Err(invalid()); }
                endpoints[usize::from(address & 0x80 != 0)] += 1;
            }
        }
        if endpoints != [1, 1] { return Err(invalid()); }
        found = Some(interface);
    }
    found.ok_or_else(invalid)
}

fn existing(ids: &str) -> bool {
    // Refuse ambiguous/truncated lists. remove_id only accepts VID and PID
    // and must never remove an administrator's pre-existing registration.
    ids.len() >= 4000 || ids.lines().any(|line| {
        let mut parts = line.split_ascii_whitespace();
        let mut next = || parts.next().and_then(|s| u16::from_str_radix(s, 16).ok());
        match (next(), next()) {
            (Some(vid), Some(pid)) => (vid, pid) == (VID, PID),
            _ => true,
        }
    })
}

pub(super) fn attach() -> io::Result<()> {
    let rules = Path::new(RULES);
    trusted_directory(rules)?;
    let directory = File::open(rules)?;
    directory.try_lock().map_err(io::Error::from)?;
    if !Rule::K4Onboard.installed(rules)? {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let xpad = Path::new("/sys/bus/usb/drivers/xpad");
    let new_id = xpad.join("new_id");
    let mut remove = File::options().write(true).open(xpad.join("remove_id"))?;
    let driver = gamepad(Path::new("/sys/bus/usb/devices"))?.join("driver");
    match fs::canonicalize(&driver) {
        Ok(bound) if bound == xpad.canonicalize()? => return Ok(()),
        Ok(_) => return Err(io::ErrorKind::AlreadyExists.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    if existing(&fs::read_to_string(&new_id)?) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    // The kernel probes on write. Removing our temporary match afterwards
    // leaves the current binding intact and no policy for future devices.
    let mut add = File::options().write(true).open(&new_id)?;
    let result = add.write_all(b"3434 0e40 ff\n");
    if result.is_ok() || fs::read_to_string(&new_id).is_ok_and(|s|
        s.lines().any(|id| id.eq_ignore_ascii_case("3434 0e40 ff")))
    {
        remove.write_all(b"3434 0e40\n")?;
    }
    result?;
    if fs::canonicalize(driver)? != xpad.canonicalize()? {
        return Err(io::ErrorKind::NotConnected.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_remove_an_existing_dynamic_match() {
        assert!(!existing(""));
        assert!(!existing("045e 028e ff\n1234 0e40\n"));
        for ids in ["3434 0e40\n", "3434 0E40 03\n", "0001 0002\n3434 0e40 ff\n", "???"] {
            assert!(existing(ids));
        }
        assert!(existing(&"1234 1234\n".repeat(450)));
    }
}
