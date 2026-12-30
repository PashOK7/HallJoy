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

// Group 107 is the multi-size HallJoy.ico linked by build_resources.rs.
// Resizing the 256 px window PNG with CreateIconFromResourceEx discards
// the prepared small artwork and aliases thin strokes in the tray.
pub(crate) struct TrayIcons {
    normal: Icon,
    badge: Option<Icon>,
    size: i32,
}

impl Icon {
    fn load(size: i32) -> Option<Self> {
        use windows_sys::Win32::{System::LibraryLoader::GetModuleHandleW, UI::Controls::LoadIconWithScaleDown};
        if !(1..=256).contains(&size) { return None; }
        let module = unsafe { GetModuleHandleW(ptr::null()) };
        if module.is_null() { return None; }
        let group = 107usize as *const u16;
        let mut handle = ptr::null_mut();
        // Prefer an exact frame. For intermediate DPI, shrink the next larger one.
        if unsafe { LoadIconWithScaleDown(module, group, size, size, &mut handle) } < 0 {
            handle = unsafe { LoadImageW(module, group, IMAGE_ICON, size, size, LR_DEFAULTCOLOR) };
        }
        (!handle.is_null()).then_some(Self(handle))
    }
}

// WM_SETICON borrows both handles. Each window retains its own pair until
// replacement or destruction. Never destroy the previous handles owned by winit.
#[derive(Default)]
pub(crate) struct WindowIcons {
    small: Option<Icon>,
    large: Option<Icon>,
}

fn window_sizes(scale: f64) -> [i32; 2] {
    use windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi;
    let dpi = (scale * 96.).round().clamp(48., 768.) as u32;
    [SM_CXSMICON, SM_CXICON].map(|metric| unsafe { GetSystemMetricsForDpi(metric, dpi) })
}

impl WindowIcons {
    pub(crate) fn apply(&mut self, hwnd: windows_sys::Win32::Foundation::HWND, scale: f64) {
        if hwnd.is_null() { return; }
        let [small, large] = window_sizes(scale);
        for (slot, kind, size) in [
            (&mut self.small, ICON_SMALL, small), (&mut self.large, ICON_BIG, large)
        ] {
            if let Some(icon) = Icon::load(size) {
                // Both the window and its ICON resources belong to this UI thread.
                unsafe { SendMessageW(hwnd, WM_SETICON, kind as usize, icon.0 as isize); }
                *slot = Some(icon);
            }
        }
    }
}

impl TrayIcons {
    pub(crate) fn load(size: i32) -> Option<Self> {
        Some(Self { normal: Icon::load(size)?, badge: None, size })
    }

    pub(crate) fn resize(&mut self, size: i32) -> bool {
        if self.size == size { return false; }
        let Some(next) = Self::load(size) else { return false };
        *self = next;
        true
    }

    pub(crate) fn handle(&mut self, is_paused: bool) -> HICON {
        if is_paused {
            if self.badge.is_none() {
                self.badge = paused(self.normal.0, self.size);
            }
            if let Some(icon) = &self.badge { return icon.0; }
        }
        self.normal.0
    }
}

fn paused(source: HICON, n: i32) -> Option<Icon> {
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
    fn caption_and_taskbar_load_distinct_dpi_sized_antialiased_frames() {
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.5, 3.] {
            let [small, large] = window_sizes(scale);
            assert!(small > 0 && large > small);
            for size in [small, large] {
                let icon = Icon::load(size).unwrap();
                let mut info = ICONINFO::default();
                assert_ne!(unsafe { GetIconInfo(icon.0, &mut info) }, 0);
                let (_mask, color) = (Bitmap(info.hbmMask), Bitmap(info.hbmColor));
                let mut bm = BITMAP::default();
                assert_ne!(unsafe { GetObjectW(color.0, size_of::<BITMAP>() as i32, (&mut bm as *mut BITMAP).cast()) }, 0);
                assert_eq!((bm.bmWidth, bm.bmHeight), (size, size));
                let mut pixels = Pixels::new(size as usize).unwrap();
                assert!(pixels.draw(icon.0, 0));
                assert!(pixels.pixels().iter().any(|px| (1..255).contains(&(px >> 24))), "{size}");
            }
        }
    }

    #[test]
    fn tray_uses_native_frames_and_rebuilds_the_pause_badge_at_new_dpi() {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        fn read(icon: HICON, size: i32) -> Vec<u32> {
            let mut info = ICONINFO::default();
            assert_ne!(unsafe { GetIconInfo(icon, &mut info) }, 0);
            let (_mask, color) = (Bitmap(info.hbmMask), Bitmap(info.hbmColor));
            let mut bm = BITMAP::default();
            assert_ne!(unsafe { GetObjectW(color.0, size_of::<BITMAP>() as i32, (&mut bm as *mut BITMAP).cast()) }, 0);
            assert_eq!((bm.bmWidth, bm.bmHeight), (size, size));
            let mut dib = Pixels::new(size as usize).unwrap();
            assert!(dib.draw(icon, 0xff000000));
            dib.pixels().to_vec()
        }

        let mut icons = TrayIcons::load(16).unwrap();
        for size in [16, 20, 24, 28, 32, 40, 48, 16] {
            icons.resize(size);
            let normal = icons.handle(false);
            let data = read(normal, size);
            if matches!(size, 16 | 24 | 32 | 48) {
                // Independent direct load of the exact-size resource, no PNG scaling.
                let exact = Icon(unsafe {
                    LoadImageW(GetModuleHandleW(ptr::null()), 108usize as *const u16,
                        IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
                });
                assert_eq!(data, read(exact.0, size));
            }
            let badge = icons.handle(true);
            assert_ne!(badge, normal);
            assert!(read(badge, size).iter().any(|pixel| pixel & 0xffffff == 0xffc447));
            assert!(!icons.resize(size));
            assert!(!icons.resize(0));
            assert_eq!(icons.handle(true), badge);
            assert_eq!(icons.handle(false), normal);
        }
    }

    #[test]
    fn icon_extraction_skips_remote_files_and_non_executables() {
        for name in [r"\\server\share\game.exe", "C:\\Games\\game.dll", "relative.exe"] {
            assert!(extract(name).is_none());
        }
    }
}
