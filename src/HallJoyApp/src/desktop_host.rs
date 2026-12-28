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
