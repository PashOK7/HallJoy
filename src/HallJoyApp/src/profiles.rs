#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::env;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

#[cfg(not(target_os = "android"))]
use halljoy_mapping::gamepad_profile::GamepadProfile;

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
#[cfg(windows)]
pub(crate) use crate::os::default_directory;
const MAX_PROFILE_BYTES: u64 = 4 * 1024 * 1024;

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

pub(crate) fn read_profile(path: &Path, required: bool) -> io::Result<Option<Vec<u8>>> {
    let mut unlimited = u64::MAX;
    read_profile_within(path, required, &mut unlimited)
}

/// Reads a profile and charges its size to a budget shared by several files.
/// `QuotaExceeded` means the budget ran out, not that this file is invalid.
pub(crate) fn read_profile_within(
    path: &Path,
    required: bool,
    remaining: &mut u64,
) -> io::Result<Option<Vec<u8>>> {
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    options.custom_flags(libc::O_NONBLOCK);
    let file = match options.read(true).open(path) {
        Ok(file) => file,
        Err(error) if !required && error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(io::Error::new(
                error.kind(),
                format!("{}: {error}", path.display()),
            ));
        }
    };
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Profile must be a regular file",
        ));
    }
    let mut bytes = Vec::new();
    // One byte past the limit detects a file that grew after its metadata was read.
    let read = file
        .take(MAX_PROFILE_BYTES.min(*remaining) + 1)
        .read_to_end(&mut bytes);
    let size = bytes.len() as u64;
    let exhausted = size > *remaining;
    *remaining = remaining.saturating_sub(size);
    read?;
    if size > MAX_PROFILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Profile exceeds 4 MiB",
        ));
    }
    if exhausted {
        return Err(io::ErrorKind::QuotaExceeded.into());
    }
    Ok(Some(bytes))
}

#[cfg(not(target_os = "android"))]
pub fn load(profile: Option<PathBuf>, bindings: Option<PathBuf>) -> io::Result<GamepadProfile> {
    let implicit = profile.is_none() && bindings.is_none();
    let directory = if implicit { default_directory() } else { None };
    let settings = profile.or_else(|| directory.as_ref().map(|dir| dir.join("settings.ini")));
    let bindings = bindings.or_else(|| directory.as_ref().map(|dir| dir.join("bindings.ini")));
    let settings = settings
        .as_deref()
        .map(|path| read_profile(path, !implicit))
        .transpose()?
        .flatten()
        .unwrap_or_default();
    let invalid = |error: halljoy_mapping::gamepad_profile::ProfileError| {
        io::Error::new(io::ErrorKind::InvalidData, error.to_string())
    };
    let bindings = if GamepadProfile::embeds_bindings(&settings).map_err(invalid)? {
        None
    } else {
        bindings
            .as_deref()
            .map(|path| read_profile(path, !implicit))
            .transpose()?
            .flatten()
    };
    GamepadProfile::from_ini(&settings, bindings.as_deref()).map_err(invalid)
}
