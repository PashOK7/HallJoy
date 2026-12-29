//! Read-only device access plan for the desktop and diagnostics. No raw device opens, profile
//! changes or automatic authorization. The administrator helper independently
//! resolves each selected identifier after the user has confirmed it.
use super::{Device, Source, access::{self, Access}, access_rules::{Key, RULES, input_rule, nodes}, hidraw, hid_rules};
pub(crate) use super::access_rules::Rule;
use std::{
    collections::{BTreeMap, BTreeSet}, fs, io,
    os::unix::fs::MetadataExt,
    path::Path,
};
#[cfg(feature = "desktop")]
use std::process::{Command, Stdio};

const HELPER: &str = "/usr/lib/halljoy/halljoy-access";
const PKEXEC: &str = "/usr/bin/pkexec";

#[derive(Default)]
pub(crate) struct Plan {
    pub available: BTreeSet<Rule>,
    pub installed: BTreeSet<Rule>,
    confirmed: BTreeSet<Rule>,
    pub authorized_tool: bool,
}

impl Plan {
    pub fn defaults(&self) -> BTreeSet<Rule> {
        self.available.iter().copied()
            .filter(|rule| matches!(rule, Rule::Gamepad | Rule::Vendor(..))).take(16).collect()
    }
    #[cfg(any(test, feature = "desktop"))]
    pub fn granted(&self, selected: &BTreeSet<Rule>) -> bool {
        !selected.is_empty() && selected.is_subset(&self.installed)
            && selected.is_subset(&self.confirmed) && selected.is_disjoint(&self.available)
    }
    #[cfg(any(test, feature = "desktop"))]
    pub fn contains(&self, remove: bool, selected: &BTreeSet<Rule>) -> bool {
        !selected.is_empty() && selected.len() <= 16
            && selected.is_subset(if remove { &self.installed } else { &self.available })
    }
}

fn trusted(path: &Path) -> bool {
    path.is_absolute() && path.ancestors().all(|p| {
        fs::symlink_metadata(p).is_ok_and(|m| m.uid() == 0 && m.mode() & 0o022 == 0
            && if p == path { m.is_file() && m.mode() & 0o111 != 0 } else { m.is_dir() })
    })
}

fn installed_helper() -> bool {
    trusted(Path::new(HELPER)) && trusted(Path::new(PKEXEC))
        && Path::new("/run/udev/control").exists()
        && Path::new("/run/systemd/seats").is_dir()
        && std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some()
}

#[cfg(feature = "desktop")]
pub(crate) fn plan() -> io::Result<Plan> {
    from_inventory(&hidraw::inventory()?, access::uinput())
}

pub(super) fn from_inventory(devices: &[hidraw::UsbInterface], pad: Access) -> io::Result<Plan> {
    let rules = Path::new(RULES);
    let mut result = Plan { authorized_tool: installed_helper(), ..Plan::default() };
    if let Ok(files) = fs::read_dir(rules) {
        for entry in files.flatten().take(4096) {
            if let Some(rule) = Rule::from_filename(&entry.file_name().to_string_lossy())
                && rule.installed(rules)?
            {
                result.installed.insert(rule);
            }
        }
    }
    match pad {
        Access::ReadWrite => { result.confirmed.insert(Rule::Gamepad); }
        Access::Denied | Access::Read | Access::Write | Access::Missing => { result.available.insert(Rule::Gamepad); }
        _ => (),
    }
    let supported = Device::from_inventory(Source::Auto, devices, &mut BTreeMap::new());
    // Explicit, separately removable native-mode permission. A passive
    // grant remains valid without the additional XInput integration.
    let mut k4 = supported.iter().filter_map(|(_, d)| match d {
        Device::K4(k4) => Some(&k4.node),
        _ => None,
    });
    if let Some(node) = k4.next() && k4.next().is_none()
        && devices.iter().any(|d| &d.node == node && Key::from_usb(d) == Some(Key(0x3434, 0x0e40, 1)))
    {
        if result.installed.contains(&Rule::K4Onboard) {
            result.confirmed.insert(Rule::K4Onboard);
        } else {
            result.available.insert(Rule::K4Onboard);
        }
    }
    for (key, rev) in hid_rules::suggestions_for(devices, &supported) {
        result.available.insert(Rule::Vendor(key, rev));
    }
    for device in devices {
        if let Some(key) = Key::from_usb(device)
            && let Some(rev) = hidraw::hex(&device.usb.join("bcdDevice"))
            && device.node.access() == Access::ReadWrite
        {
            result.confirmed.insert(Rule::Vendor(key, rev));
        }
    }
    let mut events = BTreeMap::new();
    for (path, device) in nodes("input", "event") {
        let Some((rule, usb)) = input_rule(&device) else { continue; };
        let Some(file) = path.file_name() else { continue; };
        let Some((a, b)) = fs::read_to_string(path.join("dev")).ok().and_then(|s| {
            let (a, b) = s.trim().split_once(':')?;
            Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?))
        }) else { continue; };
        let candidate = Path::new("/dev/input").join(file);
        let rights = access::check(&candidate, Some(libc::makedev(a, b)));
        let relevant = matches!(rule, Rule::Mouse(..)) || supported.iter().any(|(root, _)| root == usb);
        if relevant && matches!(rights, Access::Read | Access::ReadWrite) {
            result.confirmed.insert(rule);
        }
        let needs = relevant && matches!(rights, Access::Denied | Access::Write);
        // More than one node with this selector is ambiguous, including
        // repeated instances of the same model or revision.
        events.entry(rule).and_modify(|unique| *unique = false).or_insert(needs);
    }
    result.available.extend(events.into_iter().filter_map(|(rule, needs)| needs.then_some(rule)));
    Ok(result)
}

#[cfg(feature = "desktop")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Outcome { Applied, Pending, Cancelled, Removed }

#[cfg(feature = "desktop")]
pub(crate) fn submit(remove: bool, selected: &BTreeSet<Rule>) -> io::Result<(Plan, Outcome)> {
    let current = plan()?;
    if !current.authorized_tool || !current.contains(remove, selected) {
        return Err(io::ErrorKind::NotFound.into());
    }
    let status = Command::new(PKEXEC).arg("--disable-internal-agent").arg(HELPER)
        .arg(if remove { "remove" } else { "allow" })
        .args(selected.iter().map(|&rule| rule.selector()))
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
    let after = plan()?;
    let outcome = match status.code() {
        Some(126) => Outcome::Cancelled,
        Some(4) if !remove => Outcome::Pending,
        Some(0) if remove && after.installed.is_disjoint(selected) => Outcome::Removed,
        Some(0) if !remove && after.granted(selected) => Outcome::Applied,
        Some(0) if !remove => Outcome::Pending,
        _ => return Err(io::Error::other("Device setup failed")),
    };
    Ok((after, outcome))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disappearing_device_is_not_success_after_authentication() {
        let selection = BTreeSet::from([Rule::Gamepad]);
        let mut plan = Plan { installed: selection.clone(), ..Plan::default() };
        assert!(!plan.granted(&selection));
        plan.confirmed = selection.clone();
        assert!(plan.granted(&selection));
        plan.installed.clear();
        assert!(!plan.granted(&selection));
    }
    #[test]
    fn only_narrow_scopes_are_preselected_and_unlisted_requests_are_refused() {
        let key = Key(0x3434, 0x0e40, 1);
        let hid = Rule::Vendor(key, 0x102);
        let keyboard = Rule::Keyboard(key, 0x102);
        let mouse = Rule::Mouse(key, 0x102);
        let plan = Plan {
            available: BTreeSet::from([Rule::Gamepad, hid, keyboard, mouse]),
            installed: BTreeSet::from([keyboard]),
            ..Plan::default()
        };
        assert_eq!(plan.defaults(), BTreeSet::from([Rule::Gamepad, hid]));
        assert!(plan.contains(false, &plan.defaults()));
        assert!(!plan.contains(true, &plan.defaults()));
        assert!(!plan.contains(false, &BTreeSet::new()));
        assert!(!plan.contains(false, &BTreeSet::from([Rule::Vendor(key, 0x103)])));
        assert!(plan.contains(true, &BTreeSet::from([keyboard])));
        assert!(!trusted(Path::new("halljoy-access")));
        assert!(!trusted(Path::new("/tmp/halljoy-access")));
    }
}
