use std::{
    env, fs,
    io::{self, Read},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

use halljoy_mapping::gamepad_profile::GamepadProfile;

const MAX_PROFILE_BYTES: u64 = 4 * 1024 * 1024;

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
    let file = match fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
    {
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
    file.take(MAX_PROFILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PROFILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Profile exceeds 4 MiB",
        ));
    }
    Ok(Some(bytes))
}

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
