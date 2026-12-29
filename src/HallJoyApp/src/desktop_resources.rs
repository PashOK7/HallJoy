//! Retrieve bundled license resources. The document viewer remains common.
use std::io;

pub(super) fn document(notices: bool) -> io::Result<&'static str> {
    #[cfg(windows)]
    return crate::os::resources::legal(notices);
    #[cfg(not(windows))]
    Ok(if notices {
        include_str!("../../../THIRD_PARTY_NOTICES.md")
    } else {
        include_str!("../../../LICENSE")
    })
}
// Portable packages and the application bundle keep the same appendix
// next to their notices. A bare development binary still has the two
// built-in documents, even when it runs outside its package.
#[cfg(not(windows))]
pub(super) fn dependency_notices() -> io::Result<String> {
    use std::io::Read;
    #[cfg(target_os = "android")]
    let file = crate::host::app()?
        .asset_manager()
        .open(c"THIRD_PARTY_NOTICES.md")
        .ok_or(io::ErrorKind::NotFound)?;
    #[cfg(not(target_os = "android"))]
    let file = {
        let exe = std::env::current_exe()?;
        let root = exe.parent().ok_or(io::ErrorKind::NotFound)?;
        #[cfg(target_os = "macos")]
        let path = root.join("../Resources/THIRD_PARTY_NOTICES.md");
        #[cfg(not(target_os = "macos"))]
        // Installed packages and the AppImage share this layout.
        let path = if root.ends_with("usr/bin") {
            root.join("../share/doc/halljoy/THIRD_PARTY_NOTICES.md")
        } else {
            root.join("THIRD_PARTY_NOTICES.md")
        };
        if !path.is_file() || path.is_symlink() {
            return Ok(String::new());
        }
        std::fs::File::open(path)?
    };
    let mut s = String::new();
    file.take(4 * 1024 * 1024 + 1).read_to_string(&mut s)?;
    if s.len() > 4 * 1024 * 1024 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let Some(offset) = s.find("# HallJoy Rust dependencies on ") else {
        return Ok(String::new());
    };
    Ok(s.split_off(offset))
}


#[cfg(windows)]
pub(super) fn dependency_notices() -> io::Result<String> {
    let extra = crate::os::resources::dependency_notices()?;
    if !extra.starts_with("# HallJoy Rust dependencies on Windows\n")
        || !extra.contains("\n## 1. ")
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(extra)
}
