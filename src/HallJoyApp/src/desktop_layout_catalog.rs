//! Layout files are shared. Editing the catalog never implicitly assigns a
//! layout to either consumer or disables automatic keyboard selection.
use super::*;
use halljoy_mapping::{profile_catalog, profile_files, profile_storage::SaveStep};
use std::path::Path;

pub(super) fn filename(name: &str) -> io::Result<&str> {
    let name = store::name(name)?;
    if profile_catalog::reserved_device(name) {
        return Err(invalid(tr("Choose a different layout name.")));
    }
    Ok(name)
}

fn changed() -> io::Error {
    invalid(tr("Layout changed on disk. Reload it before saving."))
}

fn same_content(a: &Layout, b: &Layout) -> bool {
    a.options == b.options && a.keys == b.keys && a.brand == b.brand
}

fn verified_source(directory: &Path, old: &Layout) -> io::Result<Option<(PathBuf, Vec<u8>)>> {
    let Some(source) = &old.disk else {
        return if old.built_in() { Ok(None) } else { Err(changed()) };
    };
    let file = directory.join(&source.file);
    let bytes = Layout::file_bytes(&file)?;
    let current = Layout::decode(&file, &bytes)?;
    if old.disk != current.disk || old.name != current.name || !same_content(old, &current) {
        return Err(changed());
    }
    Ok(Some((file, bytes)))
}

fn backup_path(directory: &Path, name: &str) -> io::Result<PathBuf> {
    let backups = directory.join("backups");
    std::fs::create_dir_all(&backups)?;
    if !backups.symlink_metadata()?.is_dir() { return Err(changed()); }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map_err(invalid)?.as_nanos();
    Ok(backups.join(format!("{name}-{stamp}.ini")))
}

fn persist(directory: &Path, name: &str, layout: &Layout, previous: Option<&Layout>) -> io::Result<Layout> {
    let source = match previous {
        Some(old) => verified_source(directory, old)?,
        None => None,
    };
    let file = source.as_ref().map_or_else(|| directory.join(format!("{name}.ini")), |(p, _)| p.clone());
    // Verify the exact file representation BEFORE replacing any user data.
    let bytes = layout.encode()?;
    let saved = Layout::decode(&file, &bytes)?;
    if saved.name != name || !same_content(&saved, layout) {
        return Err(invalid("Layout verification failed."));
    }
    if let Some((_, original)) = source {
        if original != bytes {
            store::write(&backup_path(directory, name)?, &original, false)?;
            profile_files::publish_checked(&file, &bytes, true, |step| {
                if step == SaveStep::Replace && Layout::file_bytes(&file)? != original {
                    return Err(changed());
                }
                Ok(())
            })?;
        }
    } else {
        // Includes a first edit of a factory layout. The compiled original
        // stays intact and a concurrently created override must win.
        store::write(&file, &bytes, false)?;
    }
    if Layout::file_bytes(&file)? != bytes { return Err(changed()); }
    Ok(saved)
}

impl App {
    pub(super) fn catalog_changed(&mut self, current_changed: bool) {
        self.layout_picker = Default::default();
        self.overlay.picker = Default::default();
        if current_changed { self.refresh_assignments(); } else { self.overlay.invalidate(); }
    }

    pub(super) fn replace_layout(&mut self, index: usize, layout: &Layout) -> io::Result<()> {
        self.store.writable()?;
        let old = &self.catalog.items[index];
        if old.name != layout.name || old.brand != layout.brand || filename(&old.name)? != old.name {
            return Err(invalid(tr("Choose a different layout name.")));
        }
        let directory = self.store.root.join(profile_files::LAYOUTS_DIR);
        self.catalog.items[index] = persist(&directory, &old.name, layout, Some(old))?;
        self.catalog_changed(index == self.layout);
        Ok(())
    }

    pub(super) fn insert_layout(&mut self, layout: &Layout, name: &str) -> io::Result<usize> {
        let name = filename(name)?;
        if self.catalog.index(name).is_some() {
            return Err(invalid(tr("A layout with this name already exists.")));
        }
        self.store.writable()?;
        let directory = self.store.root.join(profile_files::LAYOUTS_DIR);
        let saved = persist(&directory, name, layout, None)?;
        let index = self.catalog.items.partition_point(|entry| {
            (&entry.brand, &entry.label) < (&saved.brand, &saved.label)
        });
        self.catalog.items.insert(index, saved);
        if self.layout >= index { self.layout += 1; }
        if let Some(editor) = &mut self.edit { editor.on_layout_insert(index); }
        self.catalog_changed(false);
        Ok(index)
    }
}

// A confirmed deletion is recoverable. A factory layout with no user file
// disappears only from this catalog and becomes available on restart.
fn retire(directory: &Path, old: &Layout, commit: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    let Some((file, bytes)) = verified_source(directory, old)? else {
        return commit();
    };
    let backup = backup_path(directory, filename(&old.name)?)?;
    if Layout::file_bytes(&file)? != bytes { return Err(changed()); }
    profile_files::move_new(&file, &backup)?;
    let result = Layout::file_bytes(&backup).and_then(|current| {
        if current == bytes { commit() } else { Err(changed()) }
    });
    if let Err(error) = result {
        // Never overwrite a file that appeared while saving preferences.
        profile_files::move_new(&backup, &file)?;
        return Err(error);
    }
    Ok(())
}

impl App {
    pub(super) fn locked_layout(&self) -> Option<usize> {
        if automatic_layout(&self.document) {
            self.live.layout.and_then(|name| self.catalog.index(name))
        } else {
            None
        }
    }

    pub(super) fn delete_layout(&mut self, name: &str) -> io::Result<usize> {
        // A stale alias must never delete the merged preset it now resolves to.
        let Some(index) = self.catalog.items.iter().position(|l| l.name == name) else {
            return Err(invalid(tr("Layout is no longer available.")));
        };
        let count = self.catalog.items.len();
        if count <= 1 || self.locked_layout() == Some(index) {
            return Err(invalid(tr("ERROR: Failed to delete preset.")));
        }
        self.store.writable()?;
        let target = &self.catalog.items[index];
        let neighbor = if index + 1 == count { index - 1 } else { index + 1 };
        let points_to_target = |name: &str| self.catalog.index(name) == Some(index);
        let selected = |key| self.document.get("KeyboardLayout", key).is_some_and(points_to_target);
        let active = self.layout == index;
        let manual = selected("PresetName");
        let cached = selected("LastAutomaticPreset");
        let overlay = points_to_target(self.overlay.layout_name());
        #[cfg(not(target_os = "android"))]
        let observed = self.observed_layout.is_some_and(points_to_target);
        let update = |doc: &mut ProfileDocument| {
            if manual || (active && !cached) {
                doc.set("KeyboardLayout", "PresetName", &self.catalog.items[neighbor].name);
            }
            if cached { doc.set("KeyboardLayout", "LastAutomaticPreset", ""); }
            if overlay { doc.set("InputOverlay", "LayoutPresetName", ""); }
        };

        // Drain pending edits first. Commit all affected preferences together
        // before removing any in-memory index, also when a game profile is active.
        let directory = self.store.root.join(profile_files::LAYOUTS_DIR);
        retire(&directory, target, || {
            if active || manual || cached || overlay {
                let mut global = self.store.read("Default")?;
                if active || manual || cached { global.use_layout_from(&self.document); }
                update(&mut global);
                self.store.save("Default", &global)?;
            }
            Ok(())
        })?;
        update(&mut self.document);
        update(&mut self.checkpoint);
        if overlay { self.overlay.follow_main(); }
        #[cfg(not(target_os = "android"))]
        if observed { self.observed_layout = None; }
        self.catalog.items.remove(index);
        if active {
            self.layout = layout_for(&self.catalog, &self.document, self.live.layout, self.live.depths.is_none());
        } else if self.layout > index {
            self.layout -= 1;
        }
        self.catalog_changed(active);
        Ok(index)
    }
}

#[cfg(test)]
#[cfg(not(target_os = "android"))]
#[test]
fn refused_catalog_commit_restores_the_original_file() {
    let temp = isolated::Directory::new().unwrap();
    let mut app = temp.window().unwrap();
    let source = app.catalog.items[app.layout].clone();
    assert!(app.insert_layout(&source, "LPT2.notes").is_err());
    let index = app.insert_layout(&source, "Sample").unwrap();
    let directory = app.store.root.join(profile_files::LAYOUTS_DIR);
    let path = directory.join("Sample.ini");
    let bytes = Layout::file_bytes(&path).unwrap();
    let result = retire(&directory, &app.catalog.items[index], || {
        assert!(!path.exists());
        Err(io::ErrorKind::PermissionDenied.into())
    });
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(Layout::file_bytes(&path).unwrap(), bytes);
}
