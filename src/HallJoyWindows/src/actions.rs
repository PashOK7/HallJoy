//! Windows shell requests that need a real success/failure result.
use super::wide;
use std::{ffi::{OsStr, OsString}, io, os::windows::ffi::OsStringExt, path::{Path, PathBuf}, ptr};
use windows_sys::Win32::{
    Foundation::{GlobalFree, HGLOBAL, HWND},
    System::{DataExchange::*, Memory::*},
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::*},
};

struct Block(HGLOBAL);
impl Drop for Block {
    fn drop(&mut self) {
        if !self.0.is_null() { unsafe { GlobalFree(self.0); } }
    }
}

struct Clipboard;
impl Drop for Clipboard {
    fn drop(&mut self) { unsafe { CloseClipboard(); } }
}

const UNICODE: u32 = 13; // CF_UNICODETEXT

pub(crate) fn can_paste() -> bool {
    unsafe { IsClipboardFormatAvailable(UNICODE) != 0 }
}

fn open(owner: isize) -> io::Result<Clipboard> {
    let hwnd = owner as HWND;
    let mut pid = 0;
    if hwnd.is_null() || unsafe { GetWindowThreadProcessId(hwnd, &mut pid) } == 0
        || pid != std::process::id()
    { return Err(io::ErrorKind::InvalidInput.into()); }
    // Never block the UI sleeping/retrying a clipboard held by another app.
    if unsafe { OpenClipboard(hwnd) } == 0 { return Err(io::Error::last_os_error()); }
    Ok(Clipboard)
}

pub(crate) fn copy(owner: isize, text: &str) -> io::Result<()> {
    let units = wide(text)?;
    let bytes = std::mem::size_of_val(units.as_slice());
    let mut block = Block(unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) });
    if block.0.is_null() { return Err(io::Error::last_os_error()); }
    // Prepare everything before emptying the clipboard. The system takes
    // ownership only if SetClipboardData returns a handle.
    unsafe {
        let data = GlobalLock(block.0).cast::<u16>();
        if data.is_null() { return Err(io::Error::last_os_error()); }
        ptr::copy_nonoverlapping(units.as_ptr(), data, units.len());
        GlobalUnlock(block.0);
    }
    let _clipboard = open(owner)?;
    if unsafe { EmptyClipboard() } == 0
        || unsafe { SetClipboardData(UNICODE, block.0) }.is_null()
    { return Err(io::Error::last_os_error()); }
    block.0 = ptr::null_mut();
    Ok(())
}

pub(crate) fn open_link(url: &str) -> io::Result<()> {
    // Only the app's internally generated URLs reach this adapter.
    if !url.starts_with("https://") && !url.starts_with("http://127.0.0.1:") {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    shell_open(OsStr::new(url), None)
}

fn shell_open(file: &OsStr, argument: Option<&OsStr>) -> io::Result<()> {
    let _apartment = super::dialogs::Apartment::new()?;
    let file = wide(file)?;
    let text = argument.map(wide).transpose()?;
    let args = text.as_ref().map_or(ptr::null(), |v| v.as_ptr());
    let result = unsafe {
        ShellExecuteW(ptr::null_mut(), windows_sys::w!("open"), file.as_ptr(),
            args, ptr::null(), SW_SHOWNORMAL)
    } as isize;
    shell_result(result)
}

fn shell_result(result: isize) -> io::Result<()> {
    if result > 32 { Ok(()) } else { Err(io::Error::from_raw_os_error(result as i32)) }
}

fn report_command(report: &Path) -> io::Result<(PathBuf, OsString)> {
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut system = [0u16; 1024];
    let len = unsafe { GetSystemDirectoryW(system.as_mut_ptr(), system.len() as u32) } as usize;
    if len == 0 || len >= system.len() || !report.is_absolute()
        || report.file_name() != Some(OsStr::new("HallJoy.log"))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let file = PathBuf::from(OsString::from_wide(&system[..len])).join("notepad.exe");
    let mut quoted = OsString::from("\"");
    quoted.push(report);
    quoted.push("\"");
    Ok((file, quoted))
}

/// Run on the shell worker. Report files must not depend on the .log association.
pub(crate) fn open_local(path: &Path, report: bool) -> io::Result<()> {
    let path = std::path::absolute(path)?;
    if report && path.is_file() {
        let (file, quoted) = report_command(&path)?;
        shell_open(file.as_os_str(), Some(&quoted))
    } else if !report && path.is_dir() {
        shell_open(path.as_os_str(), None)
    } else {
        Err(io::ErrorKind::NotFound.into())
    }
}

pub(crate) fn fatal(message: &str) {
    let Ok(body) = wide(message.replace('\0', "�")) else { return };
    unsafe {
        MessageBoxW(ptr::null_mut(), body.as_ptr(), windows_sys::w!("HallJoy"),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn report_uses_the_system_editor_and_checks_shell_errors_without_launching_it() {
        use super::*;
        let path = Path::new(r"C:\données clavier\Тест\HallJoy.log");
        let (exe, args) = report_command(path).unwrap();
        assert!(exe.is_absolute());
        assert_eq!(exe.file_name().unwrap(), "notepad.exe");
        assert_eq!(args, OsString::from(format!("\"{}\"", path.display())));
        assert!(report_command(Path::new("HallJoy.log")).is_err());
        assert!(report_command(&path.with_extension("exe")).is_err());
        for code in [0, 2, 5, 32] { assert!(shell_result(code).is_err()); }
        assert!(shell_result(33).is_ok());
    }

    #[test]
    fn invalid_clipboard_requests_never_touch_the_system_clipboard() {
        assert!(super::copy(0, "test").is_err());
        assert!(super::copy(0, "bad\0text").is_err());
    }
}
