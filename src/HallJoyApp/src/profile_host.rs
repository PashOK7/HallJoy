//! Operating-system file and directory conventions. Parsing, recovery
//! decisions, startup and all profile transactions stay in the shared store.
use std::{fs, io, path::{Path, PathBuf}};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::env;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
#[cfg(windows)]
pub(crate) use crate::os::default_directory;

#[cfg(target_os = "android")]
pub(crate) fn default_directory() -> Option<PathBuf> {
    crate::host::app().ok()?.internal_data_path().filter(|p| p.is_absolute())
        .map(|p| p.join("HallJoy"))
}

#[cfg(target_os = "macos")]
pub(crate) fn default_directory() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from).filter(|path| path.is_absolute())
        .map(|home| home.join("Library/Application Support/HallJoy"))
}

#[cfg(target_os = "linux")]
pub(crate) fn default_directory() -> Option<PathBuf> {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".config"))
        })
        .map(|root| root.join("halljoy"))
}

pub(super) fn open_read(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    options.custom_flags(libc::O_NONBLOCK);
    options.read(true).open(path)
}

#[cfg(feature = "desktop")]
pub(crate) fn migrate(_root: &Path) -> io::Result<()> {
    #[cfg(windows)]
    crate::os::migrate_settings(_root)?;
    Ok(())
}

#[cfg(feature = "desktop")]
pub(crate) fn acquire(root: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    // Hold an exclusive open on Windows. The same lock remains compatible
    // with an earlier HallJoy desktop using flock on Unix.
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
    #[cfg(unix)]
    options.mode(0o600).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    let lock = options.read(true).write(true).create(true).truncate(false)
        .open(root.join(".desktop.lock"))
        .map_err(|error| {
            #[cfg(windows)]
            if error.raw_os_error() == Some(32) {
                return io::Error::new(io::ErrorKind::WouldBlock, error);
            }
            error
        })?;
    if !lock.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    #[cfg(unix)]
    lock.try_lock().map_err(io::Error::from)?;
    Ok(lock)
}

#[cfg(feature = "desktop")]
pub(crate) fn recovery_directory(base: &Path) -> PathBuf {
    if cfg!(windows) {
        base.join(".internal").join("ProfileRecovery")
    } else {
        base.join("recovery")
    }
}

#[cfg(feature = "desktop")]
pub(crate) fn sync_directory(_path: &Path) -> io::Result<()> {
    // File data is already synchronized by publish. Windows does not
    // support FlushFileBuffers on a directory opened by File::open.
    #[cfg(unix)]
    fs::File::open(_path)?.sync_all()?;
    Ok(())
}
