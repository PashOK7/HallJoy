//! Read local application icons without opening the game binary, invoking
//! desktop entries, walking $HOME or parsing SVG on the render thread.
use crate::platform::egui;
use std::{
    env, fs::OpenOptions, io::Read, os::unix::fs::OpenOptionsExt, path::{Path, PathBuf},
};

fn roots() -> Vec<PathBuf> {
    let home = env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    let dirs = env::var_os("XDG_DATA_DIRS").filter(|d| !d.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    home.into_iter().chain(env::split_paths(&dirs))
        .filter(|p| p.is_absolute() && p.parent().is_some()).take(10).collect()
}

fn bytes(path: &Path, max: u64) -> Option<Vec<u8>> {
    let file = OpenOptions::new().read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW).open(path).ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || info.len() > max { return None; }
    let mut data = Vec::new();
    file.take(max + 1).read_to_end(&mut data).ok()?;
    (data.len() as u64 <= max).then_some(data)
}

fn name_ok(name: &str) -> bool {
    !name.is_empty() && name.len() <= 200 && !name.starts_with('.')
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"._+-".contains(&c))
}

fn entry(text: &str) -> Option<&str> {
    let mut main = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') { main = line == "[Desktop Entry]"; }
        if main && let Some(("Icon", value)) = line.split_once('=').map(|(k, v)| (k.trim(), v.trim())) {
            return Some(value);
        }
    }
    None
}

fn png(path: &Path) -> Option<egui::ColorImage> {
    let data = bytes(path, 1024 * 1024)?;
    if !data.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") { return None; }
    for dim in data.get(16..24)?.chunks_exact(4) {
        if !(1..=512).contains(&u32::from_be_bytes(dim.try_into().ok()?)) { return None; }
    }
    let img = eframe::icon_data::from_png_bytes(&data).ok()?;
    let size = [img.width as usize, img.height as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, &img.rgba))
}

fn find(roots: &[PathBuf], name: &str) -> Option<egui::ColorImage> {
    let stem = name.strip_suffix(".png").unwrap_or(name);
    if !name_ok(stem) { return None; }
    for root in roots {
        let icons = root.join("icons/hicolor");
        if icons.is_dir() {
            for n in [32, 48, 64, 24, 22, 16, 96, 128, 256, 512] {
                if let Some(img) = png(&icons.join(format!("{n}x{n}/apps/{stem}.png"))) { return Some(img); }
            }
        }
        if let Some(img) = png(&root.join(format!("pixmaps/{stem}.png"))) { return Some(img); }
    }
    None
}

fn lookup(roots: &[PathBuf], id: &str) -> Option<egui::ColorImage> {
    if !name_ok(id) { return None; }
    for root in roots {
        let Some(data) = bytes(&root.join(format!("applications/{id}.desktop")), 64 * 1024) else { continue; };
        let Some(value) = std::str::from_utf8(&data).ok().and_then(entry) else { continue; };
        if let Some(icon) = find(roots, value) { return Some(icon); }
        break;
    }
    find(roots, id)
}

pub(super) fn extract(path: &str) -> Option<egui::ColorImage> {
    let roots = roots();
    let name = path.rsplit(['/', '\\']).next()?;
    let id = name.strip_suffix(".desktop").or_else(|| name.strip_suffix(".exe")).unwrap_or(name);
    lookup(&roots, id).or_else(|| {
        let lower = id.to_ascii_lowercase();
        if lower == id { None } else { lookup(&roots, &lower) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn icons_stay_within_theme_names_and_ignore_actions_and_exec() {
        let text = "[Desktop Entry]\nExec=never\nIcon = org.example.Game\n[Desktop Action A]\nIcon=other";
        assert_eq!(entry(text), Some("org.example.Game"));
        assert_eq!(entry("[Desktop Action Foo]\nIcon=other"), None);
        for bad in ["..", ".hidden", "../bad", "/tmp/bad", "file:x", "x\\y", "x\0.png"] {
            assert!(!name_ok(bad));
        }
        assert!(name_ok("application-x-executable"));
    }
}
