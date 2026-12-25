//! Preserve the current Windows login command and its ownership check.
use halljoy_mapping::windows_host::login_setting;
use std::{io, path::Path};

pub fn enabled(_: &Path) -> io::Result<bool> {
    login_setting(&std::env::current_exe()?, None)
}

pub fn set(_: &Path, enabled: bool) -> io::Result<()> {
    let actual = login_setting(&std::env::current_exe()?, Some(enabled))?;
    if actual != enabled {
        return Err(io::Error::other("The Windows login setting could not be verified."));
    }
    Ok(())
}
