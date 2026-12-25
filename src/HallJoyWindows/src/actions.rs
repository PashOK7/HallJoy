//! Windows shell requests that need a real success/failure result.
use super::wide;
use std::{io, ptr};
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
    let _apartment = super::dialogs::Apartment::new()?;
    // Only the app's internally generated URLs reach this adapter.
    if !url.starts_with("https://") && !url.starts_with("http://127.0.0.1:") {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let file = wide(url)?;
    let result = unsafe {
        ShellExecuteW(ptr::null_mut(), windows_sys::w!("open"), file.as_ptr(),
            ptr::null(), ptr::null(), SW_SHOWNORMAL)
    } as isize;
    if result > 32 { Ok(()) } else { Err(io::Error::from_raw_os_error(result as i32)) }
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
    fn invalid_clipboard_requests_never_touch_the_system_clipboard() {
        assert!(super::copy(0, "test").is_err());
        assert!(super::copy(0, "bad\0text").is_err());
    }
}
