//! Windows-owned file dialogs. A dedicated STA keeps the window message pump,
//! the input workers and the overlay live during shell and network I/O.
use super::wide;
use std::{ffi::OsString, io, os::windows::ffi::OsStringExt, path::PathBuf};
use windows_sys::Win32::{
    Foundation::HWND,
    System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
    UI::{Controls::Dialogs::*, WindowsAndMessaging::GetWindowThreadProcessId},
};

pub(crate) struct Apartment;
impl Apartment {
    pub(crate) fn new() -> io::Result<Self> {
        let hr = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
        if hr < 0 { Err(io::Error::from_raw_os_error(hr)) } else { Ok(Self) }
    }
}
impl Drop for Apartment {
    fn drop(&mut self) { unsafe { CoUninitialize() } }
}

fn filter_text(filters: &[(&str, &str)]) -> io::Result<Vec<u16>> {
    let mut words = Vec::new();
    for &(label, pattern) in filters {
        words.extend(wide(label)?);
        words.extend(wide(pattern)?);
    }
    words.push(0);
    Ok(words)
}

fn flags(save: bool) -> OPEN_FILENAME_FLAGS {
    OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY
        | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST }
}

pub(crate) fn choose(
    owner: isize,
    title: &str,
    filters: &[(&str, &str)],
    export: Option<(&str, &str)>,
) -> io::Result<Option<PathBuf>> {
    let _sta = Apartment::new()?;
    let owner = owner as HWND;
    let mut process = 0;
    if owner.is_null() || unsafe { GetWindowThreadProcessId(owner, &mut process) } == 0
        || process != std::process::id()
    {
        return Err(io::ErrorKind::NotConnected.into());
    }
    let title = wide(title)?;
    let filters = filter_text(filters)?;
    let mut path = vec![0_u16; 32768];
    let extension = wide(export.map_or("", |(_, ext)| ext))?;
    if let Some((name, ext)) = export {
        let suggested = wide(format!("{name}.{ext}"))?;
        path.get_mut(..suggested.len()).ok_or(io::ErrorKind::InvalidInput)?
            .copy_from_slice(&suggested);
    }
    let mut spec = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrTitle: title.as_ptr(),
        lpstrFilter: filters.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        Flags: flags(export.is_some()),
        lpstrDefExt: if export.is_some() { extension.as_ptr() } else { std::ptr::null() },
        ..Default::default()
    };
    // Keep all UTF-16 storage alive for the lifetime of the modal call.
    let ok = unsafe {
        if export.is_some() { GetSaveFileNameW(&mut spec) } else { GetOpenFileNameW(&mut spec) }
    };
    if ok == 0 {
        let code = unsafe { CommDlgExtendedError() };
        return if code == 0 { Ok(None) } else {
            Err(io::Error::other(format!("{0} (0x{code:X})", String::from_utf16_lossy(&title[..title.len()-1]))))
        };
    }
    let end = path.iter().position(|u| *u == 0).ok_or(io::ErrorKind::InvalidData)?;
    Ok(Some(PathBuf::from(OsString::from_wide(&path[..end]))))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_filters_keep_unicode_and_only_save_can_replace() {
        let values = filter_text(&[("Профиль", "*.hjprofile"), ("All files", "*.*")]).unwrap();
        assert_eq!(String::from_utf16(&values).unwrap(), "Профиль\0*.hjprofile\0All files\0*.*\0\0");
        assert!(filter_text(&[("Injected\0", "*.exe")]).is_err());
        assert_ne!(flags(false) & OFN_FILEMUSTEXIST, 0);
        assert_eq!(flags(false) & OFN_OVERWRITEPROMPT, 0);
        assert_ne!(flags(true) & OFN_OVERWRITEPROMPT, 0);
        assert_eq!(flags(true) & OFN_FILEMUSTEXIST, 0);
        assert_ne!(flags(false) & flags(true) & OFN_NOCHANGEDIR, 0);
        assert!(choose(0, "", &[], None).is_err());
    }
}
