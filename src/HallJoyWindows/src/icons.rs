//! OS icon extraction and the original paused badge. Keep GDI handles on the
//! thread that created them. Only RGBA pixels cross to the user interface.
use super::wide;
use std::{collections::{HashMap, VecDeque}, path::Path, ptr, sync::mpsc};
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

fn badge(data: &mut [u32], size: usize) {
    let n = (size * 3 / 4) as i32;
    let inset = size - n as usize;
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (2 * x + 1 - n, 2 * y + 1 - n);
            if dx * dx + dy * dy > n * n { continue; }
            let bar = (n / 4..n - n / 4).contains(&y) &&
                ((n / 4..n * 5 / 12).contains(&x) || (n * 7 / 12..n * 3 / 4).contains(&x));
            data[(inset + y as usize) * size + inset + x as usize] =
                if bar { 0xff202020 } else { 0xffffc447 };
        }
    }
}

pub(crate) fn paused(source: HICON) -> Option<Icon> {
    let n = unsafe { GetSystemMetrics(SM_CXSMICON) };
    let mut image = Pixels::new(n.try_into().ok()?)?;
    if !image.draw(source, 0) { return None; }
    badge(image.pixels(), n as usize);
    let zero = vec![0_u16; (n as usize).div_ceil(16) * n as usize];
    let mask = Bitmap(unsafe { CreateBitmap(n, n, 1, 1, zero.as_ptr().cast()) });
    if mask.0.is_null() { return None; }
    let info = ICONINFO {
        fIcon: 1, hbmMask: mask.0, hbmColor: image.bitmap.0, ..Default::default()
    };
    let icon = unsafe { CreateIconIndirect(&info) };
    (!icon.is_null()).then_some(Icon(icon))
}

fn extract(path: &str) -> Option<egui::ColorImage> {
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

type Reply = (String, Option<egui::ColorImage>);
struct Worker {
    sender: mpsc::SyncSender<String>,
    results: mpsc::Receiver<Reply>,
}
impl Worker {
    fn new(ctx: egui::Context) -> Option<Self> {
        let (sender, jobs) = mpsc::sync_channel::<String>(64);
        let (output, results) = mpsc::sync_channel(64);
        std::thread::Builder::new().name("halljoy-game-icons".into()).spawn(move || {
            while let Ok(path) = jobs.recv() {
                let pixels = extract(&path);
                if output.send((path, pixels)).is_err() { break; }
                ctx.request_repaint();
            }
        }).ok()?;
        Some(Self { sender, results })
    }
}

#[derive(Default)]
pub(crate) struct Cache {
    worker: std::cell::OnceCell<Option<Worker>>,
    entries: HashMap<String, Option<egui::TextureHandle>>,
    order: VecDeque<String>,
}
impl Cache {
    pub(crate) fn lookup(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureId> {
        if path.is_empty() || !Path::new(path).is_absolute() { return None; }
        let worker = self.worker.get_or_init(|| Worker::new(ctx.clone())).as_ref()?;
        while let Ok((name, data)) = worker.results.try_recv() {
            if let Some(entry) = self.entries.get_mut(&name) {
                *entry = data.map(|pixels| ctx.load_texture("application icon", pixels, egui::TextureOptions::LINEAR));
            }
        }
        if let Some(found) = self.entries.get(path) {
            return found.as_ref().map(egui::TextureHandle::id);
        }
        if worker.sender.try_send(path.into()).is_ok() {
            if self.entries.len() >= 128 && let Some(expired) = self.order.pop_front() {
                self.entries.remove(&expired);
            }
            self.order.push_back(path.into());
            self.entries.insert(path.into(), None);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn amber_badge_preserves_uncovered_pixels_at_tray_sizes() {
        for n in [16, 20, 24, 32, 48, 64] {
            let mut pixels = vec![0x01010101; n * n];
            badge(&mut pixels, n);
            assert_eq!(pixels[0], 0x01010101);
            assert!(pixels.contains(&0xff202020) && pixels.contains(&0xffffc447));
        }
    }
    #[test]
    fn icon_extraction_skips_remote_files_and_non_executables() {
        for name in [r"\\server\share\game.exe", "C:\\Games\\game.dll", "relative.exe"] {
            assert!(extract(name).is_none());
        }
    }
}
