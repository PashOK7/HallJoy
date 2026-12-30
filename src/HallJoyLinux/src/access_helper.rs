//! One-shot device setup. This binary has no GUI, profile reader, network,
//! plug-ins, elevated service, setuid bit or polkit authorization exception.
//! The system administrator authorizes each operation through pkexec.
mod access_rules;
mod k4_xpad;
use access_rules::{RULES, Rule, dedicated_vendor, identity, input_rule, nodes};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};

const VERSION: &str = env!("HALLJOY_VERSION");
const UDEVADM: &str = "/usr/bin/udevadm";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action { Allow, Remove }

fn args(mut args: impl Iterator<Item = String>) -> io::Result<(Action, BTreeSet<Rule>)> {
    let bad = || io::ErrorKind::InvalidInput;
    let action = match args.next().as_deref() {
        Some("allow") => Action::Allow,
        Some("remove") => Action::Remove,
        _ => return Err(bad().into()),
    };
    let mut rules = BTreeSet::new();
    for token in args {
        let rule = Rule::parse(&token).ok_or_else(bad)?;
        if rule.selector() != token || !rules.insert(rule) || rules.len() > 16 {
            return Err(bad().into());
        }
    }
    if rules.is_empty() { return Err(bad().into()); }
    Ok((action, rules))
}

fn trusted_directory(path: &Path) -> io::Result<()> {
    for parent in path.ancestors() {
        let meta = fs::symlink_metadata(parent)?;
        if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(())
}

fn run(program: &str, args: &[&str], paths: &[PathBuf]) -> io::Result<()> {
    let status = Command::new(program)
        .env_clear().env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin").current_dir("/")
        .stdin(Stdio::null()).stdout(Stdio::null()).args(args).args(paths).status()?;
    if !status.success() { return Err(io::Error::other("System device command failed")); }
    Ok(())
}

fn vendor(device: &Path) -> Option<Rule> {
    let (key, rev, iface, _) = identity(device)?;
    for attr in ["bInterfaceSubClass", "bInterfaceProtocol"] {
        if fs::read_to_string(iface.join(attr)).ok()?.trim() != "00" { return None; }
    }
    let mut data = Vec::new();
    File::open(device.join("report_descriptor")).ok()?.take(4097).read_to_end(&mut data).ok()?;
    (data.len() <= 4096 && dedicated_vendor(&data)).then_some(Rule::Vendor(key, rev))
}

// Revalidate after the authorization dialog. Never trust a /dev index,
// supplied sysfs path, a file with rules or a descriptor from the client.
fn targets(rule: Rule) -> io::Result<PathBuf> {
    let mut list: Vec<_> = match rule {
        Rule::Gamepad => vec![PathBuf::from("/sys/class/misc/uinput")],
        Rule::K4Onboard => nodes("hidraw", "hidraw")
            .filter_map(|(p, dev)| k4_xpad::passive(&dev).then_some(p)).collect(),
        Rule::Vendor(..) => nodes("hidraw", "hidraw")
            .filter_map(|(p, dev)| (vendor(&dev) == Some(rule)).then_some(p)).collect(),
        Rule::Keyboard(..) | Rule::Mouse(..) => nodes("input", "event")
            .filter_map(|(p, dev)| (input_rule(&dev)?.0 == rule).then_some(p)).collect(),
    };
    if list.len() != 1 { return Err(io::ErrorKind::NotFound.into()); }
    let path = list.remove(0).canonicalize()?;
    if !path.starts_with("/sys/devices") || !path.join("dev").is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(path)
}

fn create(root: &Path, rule: Rule) -> io::Result<()> {
    let temp = root.join(format!(".halljoy-{}.tmp", std::process::id()));
    let mut file = OpenOptions::new().create_new(true).write(true)
        .mode(0o644).custom_flags(libc::O_NOFOLLOW).open(&temp)?;
    let result = (|| {
        file.write_all(rule.body().as_bytes())?;
        file.sync_all()?;
        // Never replace an existing rule, even if it appeared mid-operation.
        fs::hard_link(&temp, root.join(rule.filename()))
    })();
    fs::remove_file(temp)?;
    result
}

fn apply(root: &Path, rule: Rule, action: Action) -> io::Result<bool> {
    let installed = rule.installed(root)?;
    match (action, installed) {
        (Action::Allow, false) => create(root, rule)?,
        (Action::Remove, true) => fs::remove_file(root.join(rule.filename()))?,
        _ => return Ok(false),
    }
    Ok(true)
}

fn update(root: &Path, rules: &BTreeSet<Rule>, action: Action, reload: impl Fn() -> io::Result<()>) -> io::Result<()> {
    let mut changed = Vec::new();
    let result = (|| {
        for &rule in rules {
            if apply(root, rule, action)? { changed.push(rule); }
        }
        File::open(root)?.sync_all()?;
        reload()
    })();
    if result.is_err() && !changed.is_empty() {
        // Only undo this transaction. Never remove a pre-existing rule.
        let undo = if action == Action::Allow { Action::Remove } else { Action::Allow };
        for rule in changed.into_iter().rev() { let _ = apply(root, rule, undo); }
        let _ = reload();
    }
    result
}

// The optional onboard rule must survive unplug/replug after the AppImage
// exits. Keep a copy of this exact running helper only for that rule.
// Never install from a caller-supplied path or overwrite a package file.
fn install_for_reconnect() -> io::Result<fs::Metadata> {
    use std::os::unix::fs::PermissionsExt;
    let dir = Path::new("/usr/lib/halljoy");
    trusted_directory(Path::new("/usr/lib"))?;
    match fs::create_dir(dir) {
        Ok(()) => fs::set_permissions(dir, fs::Permissions::from_mode(0o755))?,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e),
    }
    trusted_directory(dir)?;
    let temp = dir.join(format!(".access-{}.tmp", std::process::id()));
    let mut image = File::open("/proc/self/exe")?;
    let mut out = OpenOptions::new().create_new(true).write(true).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW).open(&temp)?;
    let result = (|| {
        let size = image.metadata()?.len();
        if !(1..=4 * 1024 * 1024).contains(&size) || io::copy(&mut image, &mut out)? != size {
            return Err(io::ErrorKind::InvalidData.into());
        }
        out.set_permissions(fs::Permissions::from_mode(0o755))?;
        out.sync_all()?;
        let identity = out.metadata()?;
        drop(out);
        fs::hard_link(&temp, RECONNECT)?;
        Ok(identity)
    })();
    let _ = fs::remove_file(temp);
    result
}

const RECONNECT: &str = "/usr/lib/halljoy/halljoy-access";

fn configure(action: Action, rules: BTreeSet<Rule>, portable: bool) -> io::Result<bool> {
    let root = Path::new(RULES);
    trusted_directory(root)?;
    // Serialize HallJoy transactions without leaving a lock file behind.
    let directory = File::open(root)?;
    directory.try_lock().map_err(io::Error::from)?;
    for &rule in &rules { rule.installed(root)?; }
    let mut paths = Vec::new();
    if action == Action::Allow {
        if rules.contains(&Rule::Gamepad) && !Path::new("/sys/class/misc/uinput").exists() {
            let program = if Path::new("/usr/sbin/modprobe").is_file() { "/usr/sbin/modprobe" } else { "/sbin/modprobe" };
            run(program, &["uinput"], &[])?;
        }
        for &rule in &rules { paths.push(targets(rule)?); }
    }
    let saved = (portable && action == Action::Allow && rules.contains(&Rule::K4Onboard))
        .then(install_for_reconnect).transpose()?;
    if let Err(e) = update(root, &rules, action, || run(UDEVADM, &["control", "--reload-rules"], &[])) {
        if let Some(saved) = saved && fs::symlink_metadata(RECONNECT)
            .is_ok_and(|m| (m.dev(), m.ino()) == (saved.dev(), saved.ino()))
        {
            let _ = fs::remove_file(RECONNECT);
        }
        return Err(e);
    }
    // A disconnected device may need reconnection. Its persistent rule is
    // valid even when the kernel node disappears before this narrow refresh.
    Ok(paths.is_empty() || run(UDEVADM, &["trigger", "--action=change", "--settle"], &paths).is_ok())
}

fn main() -> ExitCode {
    let mut input = std::env::args_os().skip(1);
    let Some(action) = input.next() else { return ExitCode::from(2); };
    if action == "--version" && input.next().is_none() {
        println!("HallJoy access {VERSION}");
        return ExitCode::SUCCESS;
    }
    if action == "--list" && input.next().is_none() {
        let root = Path::new(RULES);
        let Ok(entries) = fs::read_dir(root) else { return ExitCode::FAILURE; };
        for file in entries.flatten() {
            if let Some(rule) = Rule::from_filename(&file.file_name().to_string_lossy())
                && rule.installed(root).unwrap_or(false)
            {
                println!("{}", rule.selector());
            }
        }
        return ExitCode::SUCCESS;
    }
    if action == "--bind-k4-xpad" && input.next().is_none() {
        // SAFETY: geteuid has no arguments or preconditions.
        if unsafe { libc::geteuid() } != 0 { return ExitCode::from(3); }
        return match k4_xpad::attach() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => { eprintln!("HallJoy K4 XInput: {e}"); ExitCode::FAILURE }
        };
    }
    let portable = action == "--halljoy-access";
    let action = if portable { input.next().unwrap_or_default() } else { action };
    let Ok((action, rules)) = args(std::iter::once(action).chain(input).map(|s| s.into_string().unwrap_or_default()))
        else { return ExitCode::from(2); };
    // SAFETY: geteuid has no arguments or preconditions.
    if unsafe { libc::geteuid() } != 0 { return ExitCode::from(3); }
    match configure(action, rules, portable) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(4),
        Err(e) => { eprintln!("HallJoy device access: {e}"); ExitCode::FAILURE }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use access_rules::Key;

    #[test]
    fn only_a_bounded_list_of_explicit_scopes_is_accepted() {
        let parse = |s: &str| args(s.split(' ').map(str::to_owned));
        assert!(parse("allow uinput hid:3434:0E40:01:0100").is_ok());
        assert!(parse("remove keyboard:3434:0E40:00:0100").is_ok());
        for cmd in ["grant uinput", "allow", "allow uinput uinput", "remove ../../foo",
                    "allow --all", "allow uinput -c", "allow hid:0000:0001:02:0000"] {
            assert!(parse(cmd).is_err());
        }
        let list = (1..=17).map(|i| format!("hid:3434:{i:04X}:01:0001")).collect::<Vec<_>>().join(" ");
        assert!(parse(&format!("allow {list}")).is_err());
    }

    #[test]
    fn never_replace_an_existing_file_or_link() {
        let root = std::env::temp_dir().join(format!("halljoy-rights-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let other = root.join("other");
        fs::write(&other, b"keep").unwrap();
        let rule = Rule::Gamepad;
        let path = root.join(rule.filename());
        std::os::unix::fs::symlink(&other, &path).unwrap();
        assert!(create(&root, rule).is_err());
        assert!(apply(&root, rule, Action::Remove).is_err());
        assert_eq!(fs::read(&other).unwrap(), b"keep");
        fs::remove_file(path).unwrap();
        fs::remove_file(other).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn rule_changes_are_idempotent_and_roll_back_on_reload_failure() {
        // Root ownership is part of the production invariant. This test is
        // exercised inside the disposable Linux guest, never against /etc.
        if unsafe { libc::geteuid() } != 0 { return; }
        let root = std::env::temp_dir().join(format!("halljoy-rollback-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let rules = BTreeSet::from([Rule::Gamepad, Rule::Vendor(Key(0x3434,0xe40,1), 0x0102)]);
        let fail = || Err(io::Error::other("fixture"));
        assert!(apply(&root, Rule::Gamepad, Action::Allow).unwrap());
        assert!(update(&root, &rules, Action::Allow, fail).is_err());
        assert!(Rule::Gamepad.installed(&root).unwrap());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        update(&root, &rules, Action::Allow, || Ok(())).unwrap();
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        assert!(update(&root, &rules, Action::Remove, fail).is_err());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        update(&root, &rules, Action::Remove, || Ok(())).unwrap();
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        fs::remove_dir(root).unwrap();
    }
}
