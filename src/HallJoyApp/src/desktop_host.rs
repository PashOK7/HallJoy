//! Desktop-only OS bindings. File contents, profile transitions, rendering
//! and fallback UI are owned by the shared desktop.
use super::*;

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
pub(super) fn choose(owner: isize, title: &str, filters: &[(&str, &str)], export: Option<&str>)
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

/// The program file that HallJoy may replace itself. `None` leaves the update
/// to the release page: other systems, and copies placed by the installer.
#[cfg(not(target_os = "android"))]
pub(super) fn update_target() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let program = std::env::current_exe().ok()?;
        (!program.with_file_name("Uninstall.exe").exists()).then_some(program)
    }
    #[cfg(not(windows))]
    { None }
}

/// Download one release file. `cancelled` is asked several times a second.
#[cfg(not(target_os = "android"))]
pub(super) fn download(url: &str, size: u64, path: &std::path::Path, cancelled: impl Fn() -> bool) -> io::Result<()> {
    use std::process::Stdio;
    /// Whole download, in seconds.
    const TIMEOUT_S: &str = "900";
    const POLL: Duration = Duration::from_millis(100);
    let limit = size.to_string();
    let mut child = curl().args(["--fail", "--location", "--max-redirs", "5", "--proto-redir", "=https",
        "--connect-timeout", "15", "--max-time", TIMEOUT_S, "--max-filesize", &limit, "--output"])
        .arg(path).arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() { Ok(()) } else { Err(invalid("curl failed")) };
        }
        if cancelled() {
            let _ = child.kill();
            child.wait()?;
            return Err(io::ErrorKind::Interrupted.into());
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
    eprintln!("{_message}");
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
        crate::os::actions::fatal(&super::locale::plain(tr("HallJoy closed safely, but Windows could not restart it automatically.\n\nStart HallJoy again to finish the factory reset.")));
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
