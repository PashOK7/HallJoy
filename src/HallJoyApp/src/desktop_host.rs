//! Desktop-only OS bindings. File contents, profile transitions, rendering
//! and fallback UI are owned by the shared desktop.
use super::*;
#[cfg(not(target_os = "android"))]
use halljoy_mapping::update_install::{Files, Method, Update};

#[cfg(any(test, target_os = "linux"))]
pub(super) fn preferred(read: impl Fn(&str) -> Option<String>) -> String {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(&read)
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    if matches!(locale.as_str(), "C" | "POSIX") {
        return String::new();
    }
    read("LANGUAGE")
        .filter(|s| !s.is_empty())
        .map_or_else(|| locale.clone(), |list| format!("{list}:{locale}"))
}

#[cfg(any(test, target_os = "android"))]
pub(super) fn android_languages(tags: &str) -> String {
    tags.replace(',', ":")
}

pub(super) fn languages() -> String {
    #[cfg(target_os = "linux")]
    { preferred(|key| std::env::var(key).ok()) }
    #[cfg(target_os = "macos")]
    {
        let languages = objc2_foundation::NSLocale::preferredLanguages();
        (0..languages.count()).map(|i| languages.objectAtIndex(i).to_string())
            .collect::<Vec<_>>().join(":")
    }
    #[cfg(target_os = "android")]
    { android_languages(&crate::host::preferred_languages()) }
    #[cfg(windows)]
    { crate::os::desktop::preferred_language() }
}

/// The isolated test server may only run with a controlling pipe. It
/// cannot be started from an ordinary desktop launch or a regular file.
#[cfg(windows)]
pub(super) fn control_pipe() -> io::Result<bool> {
    use windows_sys::Win32::{
        Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType},
        System::Console::{GetStdHandle, STD_INPUT_HANDLE},
    };
    // SAFETY: query only. The inherited control pipe remains owned by stdio.
    Ok(unsafe { GetFileType(GetStdHandle(STD_INPUT_HANDLE)) } == FILE_TYPE_PIPE)
}

#[cfg(all(unix, not(target_os = "android")))]
pub(super) fn control_pipe() -> io::Result<bool> {
    use std::{fs::File, os::{fd::AsFd, unix::fs::FileTypeExt}};
    let handle = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    Ok(handle.metadata()?.file_type().is_fifo())
}

#[cfg(target_os = "linux")]
#[path = "../../HallJoyLinux/src/desktop_dialogs.rs"]
mod dialogs;
#[cfg(windows)]
use crate::os::dialogs;

#[cfg(not(target_os = "android"))]
pub(super) fn choose(owner: isize, title: &str, filters: &[(&str, &str)], export: Option<(&str, &str)>)
    -> io::Result<Option<PathBuf>>
{
    #[cfg(any(windows, target_os = "linux"))]
    { dialogs::choose(owner, title, filters, export) }
    #[cfg(target_os = "macos")]
    { let _ = (owner, title, filters, export); Err(io::ErrorKind::Unsupported.into()) }
}

#[cfg(not(target_os = "android"))]
pub(super) fn native_program(_path: &std::path::Path) -> bool {
    #[cfg(target_os = "linux")]
    { dialogs::native_program(_path) }
    #[cfg(not(target_os = "linux"))]
    { false }
}

/// Status and body of one HTTPS request for public release information.
///
/// A program of the operating system makes the request, so that HallJoy does
/// not need its own TLS stack. It receives nothing except the fixed address.
#[cfg(not(target_os = "android"))]
pub(super) fn releases(url: &str) -> io::Result<(u16, Vec<u8>)> {
    /// Whole request, in seconds.
    const TIMEOUT_S: &str = "15";
    let result = bounded_output(curl().args(["--max-time", TIMEOUT_S,
        "--header", "Accept: application/vnd.github+json",
        "--write-out", "\n%{http_code}", url]));
    #[cfg(target_os = "linux")]
    if result.as_ref().is_err_and(|error| error.kind() == io::ErrorKind::NotFound) {
        // Ubuntu desktops include wget but not always curl.
        let (success, body) = bounded_output(std::process::Command::new("wget").args(["--no-config", "--quiet",
            "--output-document=-", "--tries=1", "--max-redirect=0", "--timeout", TIMEOUT_S, "--user-agent", UPDATE_AGENT, url]))?;
        return if success { Ok((200, body)) } else { Err(invalid("wget failed")) };
    }
    let (success, bytes) = result?;
    if !success { return Err(invalid("curl failed")); }
    split_status(bytes).ok_or_else(|| invalid("no HTTP status"))
}

/// Name sent to GitHub with every update request.
#[cfg(not(target_os = "android"))]
const UPDATE_AGENT: &str = "HallJoy-Update-Check";

/// The curl program of the operating system, limited to HTTPS.
#[cfg(not(target_os = "android"))]
fn curl() -> std::process::Command {
    #[cfg(windows)]
    let mut command = {
        // A full path: a curl.exe beside HallJoy must never run instead.
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        without_console(PathBuf::from(root).join(r"System32\curl.exe"))
    };
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("/usr/bin/curl");
    #[cfg(target_os = "linux")]
    let mut command = std::process::Command::new("curl");
    // --disable must come first: it ignores the user's curl configuration.
    command.args(["--disable", "--silent", "--proto", "=https", "--user-agent", UPDATE_AGENT]);
    command
}

#[cfg(windows)]
fn without_console(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = std::process::Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// How this copy may be updated. `None` leaves it to the release page: macOS,
/// other package managers, and Windows copies placed by the installer.
#[cfg(not(target_os = "android"))]
pub(super) fn update_method() -> Option<Method> {
    #[cfg(windows)]
    { (!std::env::current_exe().ok()?.with_file_name("Uninstall.exe").exists()).then_some(Method::Program) }
    #[cfg(target_os = "linux")]
    {
        const INSTALLED: &str = "/usr/bin/halljoy-linux";
        const DPKG_RECORD: &str = "/var/lib/dpkg/info/halljoy.list";
        let program = std::env::current_exe().ok()?;
        if program == std::path::Path::new(INSTALLED) {
            return std::path::Path::new(DPKG_RECORD).exists().then_some(Method::Package);
        }
        // Only the portable archive keeps these files beside the program.
        ["halljoy.desktop", "halljoy-access"].iter().all(|name| program.with_file_name(name).exists())
            .then_some(Method::Archive)
    }
    #[cfg(target_os = "macos")]
    { None }
}

/// Name of the release file for one way to update.
#[cfg(not(target_os = "android"))]
pub(super) fn update_file(method: Method) -> &'static str {
    let arm = cfg!(target_arch = "aarch64");
    match method {
        Method::Program => "HallJoy.exe",
        Method::Archive if arm => "HallJoy-Linux-aarch64.tar.gz",
        Method::Archive => "HallJoy-Linux-x86_64.tar.gz",
        Method::Package if arm => "HallJoy-Linux-arm64.deb",
        Method::Package => "HallJoy-Linux-amd64.deb",
    }
}

/// Choose where the download goes.
#[cfg(not(target_os = "android"))]
pub(super) fn prepare_update(method: Method) -> io::Result<Update> {
    Ok(match method {
        Method::Program => Update::Replace(Files::beside(std::env::current_exe()?)),
        Method::Archive => Update::Replace(Files::from_archive(std::env::current_exe()?)),
        Method::Package => Update::Package(downloads()?.join("HallJoy-update.deb")),
    })
}

/// The visible download folder. Ubuntu's sandboxed installer cannot read
/// hidden folders such as ~/.cache.
#[cfg(not(target_os = "android"))]
fn downloads() -> io::Result<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").ok_or(io::ErrorKind::NotFound)?);
    let (_, text) = bounded_output(std::process::Command::new("xdg-user-dir").arg("DOWNLOAD")).unwrap_or_default();
    let folder = PathBuf::from(String::from_utf8_lossy(&text).trim_end());
    Ok(if folder.is_absolute() && folder.is_dir() { folder } else { home })
}

/// Take the program out of a portable archive. A plain program needs nothing.
#[cfg(not(target_os = "android"))]
pub(super) fn unpack(files: &Files) -> io::Result<()> {
    if files.download == files.staged { return Ok(()); }
    extract(&files.download, "halljoy-linux", &files.staged)?;
    #[cfg(unix)]
    std::fs::set_permissions(&files.staged, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    Ok(())
}

/// Write one named archive member to a chosen file. Paths inside the archive
/// never decide where anything is written.
#[cfg(not(target_os = "android"))]
fn extract(archive: &std::path::Path, member: &str, to: &std::path::Path) -> io::Result<()> {
    use std::process::Stdio;
    let status = std::process::Command::new("tar").args(["--extract", "--gzip", "--to-stdout", "--file"])
        .arg(archive).arg(member).stdin(Stdio::null()).stdout(std::fs::File::create(to)?).stderr(Stdio::null()).status()?;
    if status.success() { Ok(()) } else { Err(invalid("tar failed")) }
}

/// After a successful swap, renew the other files of a portable copy and
/// remove the archive. The new program does not depend on them.
#[cfg(not(target_os = "android"))]
pub(super) fn finish_update(files: &Files) {
    const COMPANIONS: [&str; 7] = ["halljoy-access", "halljoy.desktop", "60-halljoy-uinput.rules", "README.md",
        "LINUX_KEYBOARD_ROUTES.md", "LICENSE", "THIRD_PARTY_NOTICES.md"];
    if files.download == files.staged { return; }
    for name in COMPANIONS {
        let target = files.target.with_file_name(name);
        let renewed = extract(&files.download, name, &files.staged)
            .and_then(|()| std::fs::metadata(&target))
            .and_then(|old| std::fs::set_permissions(&files.staged, old.permissions()))
            .and_then(|()| std::fs::rename(&files.staged, &target));
        if renewed.is_err() { let _ = std::fs::remove_file(&files.staged); }
    }
    let _ = std::fs::remove_file(&files.download);
}

/// Version of a downloaded HallJoy package, without installing it.
#[cfg(not(target_os = "android"))]
pub(super) fn package_version(path: &std::path::Path) -> io::Result<String> {
    let (success, text) = bounded_output(std::process::Command::new("dpkg-deb").arg("--field").arg(path)
        .args(["Package", "Version"]))?;
    let text = String::from_utf8_lossy(&text);
    text.strip_prefix("Package: halljoy\nVersion: ").filter(|_| success).map(|version| version.trim_end().to_owned())
        .ok_or_else(|| invalid("The download is not a HallJoy package"))
}

/// Hand a package to the installer of the system, which asks for permission.
#[cfg(not(target_os = "android"))]
pub(super) fn open_package(path: &std::path::Path) -> io::Result<()> {
    let mut child = std::process::Command::new("xdg-open").arg(path).spawn()?;
    std::thread::Builder::new().name("halljoy-package".into()).spawn(move || child.wait()).map(drop)
}

/// Download one release file. `cancelled` is asked several times a second.
#[cfg(not(target_os = "android"))]
pub(super) fn download(url: &str, size: u64, path: &std::path::Path, cancelled: impl Fn() -> bool) -> io::Result<()> {
    use std::process::{Command, Stdio};
    const TIMEOUT: Duration = Duration::from_secs(900);
    const POLL: Duration = Duration::from_millis(100);
    let run = |command: &mut Command| command.arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let result = run(curl().args(["--fail", "--location", "--max-redirs", "5", "--proto-redir", "=https",
        "--connect-timeout", "15", "--output"]).arg(path));
    #[cfg(target_os = "linux")]
    let result = match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => run(Command::new("wget").args(["--no-config", "--quiet",
            "--tries=1", "--max-redirect=5", "--timeout=15", "--user-agent", UPDATE_AGENT, "--output-document"]).arg(path)),
        result => result,
    };
    let mut child = result?;
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() { Ok(()) } else { Err(invalid("The download failed")) };
        }
        let too_large = std::fs::metadata(path).is_ok_and(|file| file.len() > size);
        let stopped = cancelled();
        if stopped || too_large || start.elapsed() > TIMEOUT {
            let _ = child.kill();
            child.wait()?;
            return Err(if stopped { io::ErrorKind::Interrupted.into() } else { invalid("The download was stopped") });
        }
        std::thread::sleep(POLL);
    }
}

/// Start a program and ask for its version, as `HallJoy --version` prints it.
#[cfg(not(target_os = "android"))]
pub(super) fn reported_version(program: &std::path::Path) -> io::Result<String> {
    #[cfg(windows)]
    let mut command = without_console(program);
    #[cfg(not(windows))]
    let mut command = std::process::Command::new(program);
    let (success, text) = bounded_output(command.arg("--version"))?;
    let text = String::from_utf8_lossy(&text);
    text.split_whitespace().nth(1).filter(|_| success && text.starts_with("HallJoy "))
        .map(str::to_owned).ok_or_else(|| invalid("The new version does not run on this computer"))
}

/// Start the new program and make sure that it does not fail right away.
#[cfg(not(target_os = "android"))]
pub(super) fn start_updated(program: &std::path::Path) -> io::Result<()> {
    const WATCH: Duration = Duration::from_secs(8);
    const POLL: Duration = Duration::from_millis(100);
    let mut child = std::process::Command::new(program).spawn()?;
    let start = std::time::Instant::now();
    while start.elapsed() < WATCH {
        match child.try_wait()? {
            Some(status) if !status.success() => return Err(invalid(format!("The new version stopped: {status}"))),
            Some(_) => break,
            None => std::thread::sleep(POLL),
        }
    }
    Ok(())
}

/// Tell the user about a failure after the window has closed.
#[cfg(not(target_os = "android"))]
pub(super) fn report_after_close(_message: &str) {
    #[cfg(windows)]
    crate::os::actions::fatal(&super::locale::plain(_message));
    #[cfg(not(windows))]
    {
        eprintln!("{_message}");
        #[cfg(target_os = "linux")]
        let _ = std::process::Command::new("notify-send").args(["HallJoy", &super::locale::plain(_message)]).status();
    }
}

/// Exit result and output of a program, stopped soon after the accepted size.
#[cfg(not(target_os = "android"))]
fn bounded_output(command: &mut std::process::Command) -> io::Result<(bool, Vec<u8>)> {
    use halljoy_mapping::update_check::RESPONSE_LIMIT;
    use std::{io::Read, process::Stdio};
    /// The status line that follows the body.
    const STATUS_BYTES: u64 = 16;
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let mut bytes = Vec::new();
    let read = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?
        .take(RESPONSE_LIMIT as u64 + STATUS_BYTES).read_to_end(&mut bytes);
    if read.is_err() || bytes.len() > RESPONSE_LIMIT { let _ = child.kill(); }
    let status = child.wait()?;
    read?;
    Ok((status.success(), bytes))
}

#[cfg(not(target_os = "android"))]
fn split_status(mut bytes: Vec<u8>) -> Option<(u16, Vec<u8>)> {
    let line = bytes.iter().rposition(|&b| b == b'\n')?;
    let status = std::str::from_utf8(&bytes[line + 1..]).ok()?.parse().ok()?;
    bytes.truncate(line);
    Some((status, bytes))
}

#[cfg(all(test, not(target_os = "android")))]
#[test]
fn http_status_is_separated_from_a_body_with_line_breaks() {
    assert_eq!(split_status(b"{\n}\n\n200".to_vec()), Some((200, b"{\n}\n".to_vec())));
    assert_eq!(split_status(b"\n000".to_vec()), Some((0, vec![])));
    for damaged in ["", "200", "{}\n", "{}\nabc", "{}\n99999"] {
        assert_eq!(split_status(damaged.into()), None, "{damaged}");
    }
}

#[cfg(windows)]
use crate::os::icons;
#[cfg(target_os = "linux")]
#[path = "../../HallJoyLinux/src/desktop_icons.rs"]
mod icons;
#[cfg(any(windows, target_os = "linux"))]
#[path = "desktop_app_icons.rs"]
mod app_icons;
#[cfg(any(windows, target_os = "linux"))]
pub(super) use app_icons::AppIcons;
#[cfg(target_os = "macos")]
#[derive(Default)]
pub(super) struct AppIcons;
#[cfg(target_os = "macos")]
impl AppIcons {
    pub(super) fn lookup(&mut self, _: &egui::Context, _: &str) -> Option<egui::TextureId> { None }
}

pub(super) fn device_settings() -> Option<fn(&mut App)> {
    #[cfg(target_os = "linux")]
    { Some(|app| app.driver.show()) }
    #[cfg(not(target_os = "linux"))]
    { None }
}

pub(super) const START_LABEL: &str = if cfg!(windows) { "Start with Windows" } else { "Start with system" };

#[cfg(not(target_os = "android"))]
pub(super) fn set_startup(store: &Store, enabled: bool) -> io::Result<()> {
    let result = autostart::set(store.config_directory(), enabled);
    #[cfg(windows)]
    let result = result.map_err(|e| invalid(tr("Could not change Windows startup (error {0}).")
        .replace("{0}", &e.to_string())));
    result
}

pub(super) fn log_error(code: i32) -> String {
    match code {
        0 => tr("Could not write the support log.").to_owned(),
        _ if cfg!(windows) => tr("Could not write the support log. Windows error: %lu")
            .replace("%lu", &code.to_string()),
        _ => format!("{} ({code})", tr("Could not write the support log.")),
    }
}

pub(super) fn log_failure(error: io::Error, requesting: bool) -> io::Error {
    if cfg!(windows) && requesting && let Some(code) = error.raw_os_error() {
        invalid(tr("Could not save the support log. Windows error: %lu. Please try again.")
            .replace("%lu", &code.to_string()))
    } else { error }
}

pub(super) fn recovery_message() -> &'static str {
    if cfg!(windows) {
        "HallJoy is running, but Windows prevented safe recovery or saving.\n\nYour existing files were not replaced without a backup. Changes in this session will not be saved."
    } else { "Profiles cannot be changed in this session." }
}

#[cfg(not(target_os = "android"))]
pub(super) fn restart() -> io::Result<()> {
    // Never replay import, helper, startup or hardware-selection arguments.
    let restart = std::env::current_exe().and_then(|path| std::process::Command::new(path).spawn());
    #[cfg(windows)]
    if restart.is_err() {
        crate::os::actions::fatal(super::locale::native("HallJoy closed safely, but Windows could not restart it automatically.\n\nStart HallJoy again to finish the factory reset."));
    }
    restart.map(drop)
}

#[cfg(target_os = "android")]
pub(super) fn open_local(_: &egui::Context, path: &std::path::Path, _: bool) -> io::Result<()> {
    super::shell::open_file(path)
}

#[cfg(not(target_os = "android"))]
pub(super) fn open_local(ctx: &egui::Context, path: &std::path::Path, report: bool) -> io::Result<()> {
    let path = path.to_owned();
    let ctx = ctx.clone();
    let folder = tr("Open HallJoy folder").to_owned();
    let failure = tr(if cfg!(windows) {
        "Could not open the log in Notepad. Use Open HallJoy folder in Global settings."
    } else { "Could not open the log. Please try again." }).to_owned();
    std::thread::Builder::new().name("halljoy-document".into()).spawn(move || {
        #[cfg(windows)]
        let result = crate::os::actions::open_local(&path, report);
        #[cfg(unix)]
        let result = open_file(&path);
        if let Err(error) = result {
            if report { links::feedback(&ctx, &failure); }
            else { links::feedback(&ctx, &format!("{folder} ({error})")); }
        }
    })?;
    Ok(())
}

#[cfg(all(unix, not(target_os = "android")))]
fn open_file(path: &std::path::Path) -> io::Result<()> {
    let path = path.canonicalize()?;
    #[cfg(target_os = "macos")]
    let command = "/usr/bin/open";
    #[cfg(target_os = "linux")]
    let command = "xdg-open";
    let status = std::process::Command::new(command).arg(path).status()?;
    if status.success() { Ok(()) } else { Err(io::Error::other(status.to_string())) }
}
