//! OS icon extraction and the original paused badge. Keep GDI handles on the
//! thread that created them. Only RGBA pixels cross to the user interface.
use super::wide;
use std::{path::Path, ptr};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    Storage::FileSystem::GetDriveTypeW,
    System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE, DRIVE_RAMDISK},
    UI::{Shell::ExtractIconExW, WindowsAndMessaging::*},
};

struct Bitmap(HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        if !self.0.is_null() { unsafe { DeleteObject(self.0); } }
    }
}

pub(crate) struct Icon(pub(crate) HICON);
impl Drop for Icon {
    fn drop(&mut self) {
        if !self.0.is_null() { unsafe { DestroyIcon(self.0); } }
    }
}

struct Pixels {
    bitmap: Bitmap,
    data: *mut u32,
    size: usize,
}

impl Pixels {
    fn new(size: usize) -> Option<Self> {
        if !(1..=256).contains(&size) { return None; }
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32, biHeight: -(size as i32), biPlanes: 1, biBitCount: 32,
            biCompression: BI_RGB, ..Default::default()
        };
        let mut bits = ptr::null_mut();
        let bitmap = Bitmap(unsafe {
            CreateDIBSection(ptr::null_mut(), &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0)
        });
        if bitmap.0.is_null() || bits.is_null() { return None; }
        Some(Self { bitmap, data: bits.cast(), size })
    }

    fn pixels(&mut self) -> &mut [u32] {
        // A 32-bit top-down DIB has exactly size words per scanline. No DC
        // selects this bitmap outside draw(), which flushes pending GDI work.
        unsafe { std::slice::from_raw_parts_mut(self.data, self.size * self.size) }
    }

    fn draw(&mut self, source: HICON, background: u32) -> bool {
        self.pixels().fill(background);
        let size = self.size as i32;
        unsafe {
            let dc = CreateCompatibleDC(ptr::null_mut());
            if dc.is_null() { return false; }
            let old = SelectObject(dc, self.bitmap.0);
            let ok = !old.is_null()
                && DrawIconEx(dc, 0, 0, source, size, size, 0, ptr::null_mut(), DI_NORMAL) != 0
                && GdiFlush() != 0;
            if !old.is_null() { SelectObject(dc, old); }
            DeleteDC(dc);
            ok
        }
    }
}

pub(crate) fn paused(source: HICON) -> Option<Icon> {
    let n = unsafe { GetSystemMetrics(SM_CXSMICON) };
    let mut image = Pixels::new(n.try_into().ok()?)?;
    if !image.draw(source, 0) { return None; }
    let pixels = image.pixels();
    halljoy_mapping::tray::pause_badge(n as usize, |i, argb| pixels[i] = argb);
    let zero = vec![0_u16; (n as usize).div_ceil(16) * n as usize];
    let mask = Bitmap(unsafe { CreateBitmap(n, n, 1, 1, zero.as_ptr().cast()) });
    if mask.0.is_null() { return None; }
    let info = ICONINFO {
        fIcon: 1, hbmMask: mask.0, hbmColor: image.bitmap.0, ..Default::default()
    };
    let icon = unsafe { CreateIconIndirect(&info) };
    (!icon.is_null()).then_some(Icon(icon))
}

pub(crate) fn extract(path: &str) -> Option<egui::ColorImage> {
    let filename = Path::new(path);
    let [drive, b':', b'\\' | b'/', ..] = path.as_bytes() else { return None; };
    if !drive.is_ascii_alphabetic() || !filename.extension()?.eq_ignore_ascii_case("exe") {
        return None;
    }
    let root = [*drive as u16, 58, 92, 0];
    if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_RAMDISK) {
        return None;
    }
    let name = wide(path).ok()?;
    let mut handle = ptr::null_mut();
    let count = unsafe { ExtractIconExW(name.as_ptr(), 0, &mut handle, ptr::null_mut(), 1) };
    let icon = Icon(handle);
    if count != 1 || icon.0.is_null() { return None; }
    // Draw twice to also handle mask-only icons with no embedded alpha.
    let mut image = Pixels::new(32)?;
    if !image.draw(icon.0, 0xff000000) { return None; }
    let dark = image.pixels().to_vec();
    if !image.draw(icon.0, 0xffffffff) { return None; }
    let mut rgba = Vec::with_capacity(32 * 32 * 4);
    for (black, white) in dark.into_iter().zip(image.pixels()) {
        let [b, g, r, _] = black.to_le_bytes();
        let coverage = 255 - (*white as u8).saturating_sub(b);
        rgba.extend_from_slice(&[r, g, b, coverage.max(r).max(g).max(b)]);
    }
    Some(egui::ColorImage::from_rgba_premultiplied([32, 32], &rgba))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn icon_extraction_skips_remote_files_and_non_executables() {
        for name in [r"\\server\share\game.exe", "C:\\Games\\game.dll", "relative.exe"] {
            assert!(extract(name).is_none());
        }
    }
}
