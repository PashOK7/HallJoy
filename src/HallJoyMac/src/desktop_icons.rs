//! Resolve the local application bundle on the shared icon worker.
use eframe::egui;
use objc2::{AnyThread, rc::autoreleasepool};
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};
use std::path::Path;

fn bundle(path: &str) -> Option<&Path> {
    let path = Path::new(path);
    if !path.is_absolute() || path.to_str()?.starts_with("//") {
        return None;
    }
    path.ancestors().find(|p| p.extension().is_some_and(|s| s.eq_ignore_ascii_case("app")))
}

pub(super) fn extract(path: &str) -> Option<egui::ColorImage> {
    let app = bundle(path)?;
    if !app.is_dir() {
        return None;
    }
    autoreleasepool(|_| {
        let path = NSString::from_str(app.to_str()?);
        let image = NSWorkspace::sharedWorkspace().iconForFile(&path);
        let mut rect = NSRect::new(NSPoint::new(0., 0.), NSSize::new(64., 64.));
        // SAFETY: the proposal is writable for the call. No hints or drawing
        // context are supplied. AppKit objects never leave the worker.
        let pixels = unsafe { image.CGImageForProposedRect_context_hints(&mut rect, None, None) }?;
        let bitmap = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &pixels);
        if !(1..=256).contains(&bitmap.pixelsWide()) || !(1..=256).contains(&bitmap.pixelsHigh()) {
            return None;
        }
        // SAFETY: the empty property dictionary contains no untyped entries.
        let png = unsafe {
            bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
        }?;
        let data = eframe::icon_data::from_png_bytes(&png.to_vec()).ok()?;
        let size = [data.width as usize, data.height as usize];
        Some(egui::ColorImage::from_rgba_unmultiplied(size, &data.rgba))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn use_the_innermost_bundle_for_an_executable() {
        let app = "/Applications/Racing Game.app";
        assert_eq!(bundle(&format!("{app}/Contents/MacOS/Race")), Some(Path::new(app)));
        assert_eq!(bundle(app), Some(Path::new(app)));
        assert_eq!(bundle("Race"), None);
        assert_eq!(bundle("/tmp/game"), None);
        assert_eq!(bundle("//server/Game.app"), None);
    }
}
