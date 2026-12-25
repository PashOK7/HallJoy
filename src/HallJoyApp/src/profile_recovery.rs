//! Probe settings and bindings together. Never replace an unreadable original
//! unless a byte-for-byte recovery copy has been published and checked.
use super::*;
use halljoy_mapping::profile_storage::{RecoveryProbe, SaveStep, recover_profile};

fn recovery_directory(base: &Path) -> PathBuf {
    if cfg!(windows) {
        base.join(".internal").join("ProfileRecovery")
    } else {
        base.join("recovery")
    }
}

fn ensure_directory(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && path.symlink_metadata()?.is_dir() => {
            Ok(())
        }
        Err(error) => Err(error),
    }
}

impl Store {
    fn protect(&self, items: &[(&str, Option<&[u8]>)]) -> io::Result<PathBuf> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        items.hash(&mut hash);
        let root = recovery_directory(&self.root);
        if cfg!(windows) {
            ensure_directory(&self.root.join(".internal"))?;
        }
        ensure_directory(&root)?;
        let folder = root.join(format!("startup-{:016x}", hash.finish()));
        ensure_directory(&folder)?;
        for (name, bytes) in items {
            if let Some(bytes) = bytes {
                let path = folder.join(name);
                if !path.try_exists()? {
                    write(&path, bytes, false)?
                }
                if !path.symlink_metadata()?.is_file() {
                    return Err(invalid("Invalid recovery file"));
                }
                if read_profile(&folder.join(name), true)?.as_deref() != Some(*bytes) {
                    return Err(invalid("Backup verification failed"));
                }
            }
        }
        // File data was already synchronized by publish. Windows does not
        // support FlushFileBuffers on a directory opened by File::open.
        #[cfg(unix)]
        {
            fs::File::open(&folder)?.sync_all()?;
            fs::File::open(&root)?.sync_all()?;
        }
        for (name, data) in items {
            if read_profile(&self.root.join(name), false)?.as_deref() != *data {
                return Err(invalid("Profile changed during recovery"));
            }
        }
        Ok(folder)
    }
    pub(super) fn recover_initial(
        &self,
        mut check: impl FnMut(SaveStep) -> io::Result<()>,
    ) -> io::Result<String> {
        let paths = [
            "settings.ini",
            "settings.ini.pre-bundle.bak",
            "settings.ini.bak",
        ];
        // Each candidate is probed more than once for partial recovery.
        // Re-use one snapshot through selection and pre-commit verification.
        let mut settings = [None, None, None];
        let mut probed = [false; 3];
        let mut bundled = [None; 3];
        let mut candidate = None;
        let mut load_error = None;
        let mut pair = None;
        let (pick, complete) = recover_profile(3, |kind, index| {
            let i = index as usize;
            match kind {
                RecoveryProbe::Settings => {
                    if probed[i] {
                        return bundled[i].is_some();
                    }
                    probed[i] = true;
                    match read_profile(&self.root.join(paths[i]), false) {
                        Ok(data) => settings[i] = data,
                        Err(e) => {
                            if i == 0 {
                                load_error = Some(e)
                            }
                            return false;
                        }
                    }
                    bundled[i] = settings[i]
                        .as_deref()
                        .and_then(|s| GamepadProfile::settings_file(s).ok());
                    bundled[i].is_some()
                }
                RecoveryProbe::Bindings => {
                    let Some(data) = settings[i].as_deref() else {
                        return false;
                    };
                    let Some(has_bindings) = bundled[i] else {
                        return false;
                    };
                    if has_bindings {
                        candidate = ProfileDocument::profile(data, None).ok();
                    } else {
                        let Ok(legacy) = read_profile(&self.root.join("bindings.ini"), false)
                        else {
                            return false;
                        };
                        if let Some(snapshot) = &pair {
                            if snapshot != &legacy {
                                load_error = Some(invalid("Bindings changed during recovery"));
                                return false;
                            }
                        }
                        pair = Some(legacy.clone());
                        let Some(bytes) = legacy.as_deref() else {
                            return false;
                        };
                        if ProfileDocument::parse(bytes).is_err() || bytes.is_empty() {
                            return false;
                        }
                        candidate = ProfileDocument::profile(data, Some(bytes)).ok();
                    }
                    candidate.is_some()
                }
            }
        });
        if let Some(error) = load_error {
            return Err(error);
        }
        if settings[0].is_none()
            && pick.is_none()
            && !self.root.join("bindings.ini").try_exists()?
        {
            return Ok("Default".into());
        }
        let mut doc = if complete {
            candidate.ok_or_else(|| invalid("Invalid profile"))?
        } else {
            // A broken bundle is authoritative about owning its bindings.
            // Never reactivate an unrelated legacy bindings.ini next to it.
            let modern = settings[0].as_deref().is_some_and(|data| {
                ProfileDocument::parse(data)
                    .map_or(true, |d| d.get("HallJoyProfile", "BundleVersion").is_some())
            });
            if modern {
                let mut defaults = ProfileDocument::default();
                if let Some(bytes) = settings[0].as_deref()
                    && let Ok(parsed) = ProfileDocument::parse(bytes)
                {
                    defaults = parsed.restore_gameplay(&defaults);
                }
                defaults
            } else if let Some(i) = pick {
                ProfileDocument::profile(settings[i as usize].as_deref().unwrap_or_default(), None)
                    .unwrap_or_default()
            } else {
                let legacy = read_profile(&self.root.join("bindings.ini"), false)?;
                let doc = ProfileDocument::profile(&[], legacy.as_deref()).unwrap_or_default();
                pair = Some(legacy);
                doc
            }
        };
        let active = doc
            .get("Main", "ActiveGlobalProfile")
            .unwrap_or("Default")
            .to_owned();
        let selected = if pick != Some(0) || !complete || active.eq_ignore_ascii_case("Default") {
            "Default".to_owned()
        } else {
            self.names()?
                .into_iter()
                .find(|p| p.to_lowercase() == active.to_lowercase() && self.read(p).is_ok())
                .unwrap_or_else(|| "Default".into())
        };
        if pick != Some(0) || !complete || active != selected {
            doc.set("Main", "ActiveGlobalProfile", &selected);
            let publish = (|| -> io::Result<PathBuf> {
                let legacy = read_profile(&self.root.join("bindings.ini"), false)?;
                if pair.as_ref().is_some_and(|snapshot| snapshot != &legacy) {
                    return Err(invalid("Bindings changed during recovery"));
                }
                let data = doc.prepare_for_save(true).map_err(invalid)?.0;
                let folder = self.protect(&[
                    (paths[0], settings[0].as_deref()),
                    ("bindings.ini", legacy.as_deref()),
                ])?;
                let path = self.root.join(paths[0]);
                profile_files::publish_checked(&path, &data, settings[0].is_some(), |step| {
                    check(step)?;
                    if step == SaveStep::Replace
                        && (read_profile(&path, false)? != settings[0]
                            || read_profile(&self.root.join("bindings.ini"), false)? != legacy)
                    {
                        return Err(invalid("Profile changed before recovery commit"));
                    }
                    Ok(())
                })?;
                Ok(folder)
            })();
            let folder = match publish {
                Ok(folder) => folder,
                Err(error) => {
                    let _ = self.fallback.set(doc);
                    return Err(error);
                }
            };
            let _ = self.recovery_detail.set(folder.display().to_string());
            eprintln!(
                "HallJoy profile recovered. Original files: {}",
                folder.display()
            );
        }
        Ok(selected)
    }
}

#[cfg(test)]
#[test]
fn recover_bundle_keeps_originals_and_does_not_revive_stale_bindings() {
    let root = std::env::temp_dir().join(format!("halljoy-recovery-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let store = Store::at(root.clone()).unwrap();
    let mut doc = ProfileDocument::default();
    doc.set("Main", "ActiveGlobalProfile", "Missing");
    doc.drop_binding(0, 0, 0, 4, false, false).unwrap();
    write(
        &root.join("settings.ini.pre-bundle.bak"),
        &doc.bundle().unwrap(),
        false,
    )
    .unwrap();
    write(&root.join("settings.ini"), b"destroyed", false).unwrap();
    write(&root.join("bindings.ini"), b"broken", false).unwrap();
    assert_eq!(store.initial().unwrap(), "Default");
    assert!(
        ProfileDocument::actions(
            &store.read("Default").unwrap().configurations().unwrap()[0],
            4
        )
        .any(|a| a == 0)
    );
    let dir = fs::read_dir(recovery_directory(&root))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(fs::read(dir.join("settings.ini")).unwrap(), b"destroyed");
    assert_eq!(store.initial().unwrap(), "Default");
    assert_eq!(fs::read_dir(recovery_directory(&root)).unwrap().count(), 1);
    profile_files::request_reset(&root).unwrap();
    drop(store);
    assert_eq!(
        Store::at(root.clone()).unwrap().initial().unwrap(),
        "Default"
    );
    assert!(!root.join("settings.ini").exists());
    fs::remove_dir_all(root).unwrap();
}

#[cfg(test)]
#[test]
fn damaged_bundle_cannot_revive_old_buttons_or_overwrite_unprotected_settings() {
    let root = std::env::temp_dir().join(format!("halljoy-profile-fail-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let store = Store::at(root.clone()).unwrap();
    let damaged=b"[HallJoyPersistence]\nKind=ProfileSettings\nSchemaVersion=1\n[HallJoyProfile]\nBundleVersion=1\n[Window]\nLanguage=ru\n[Pad1_Axes]\nLX_Plus=broken\n";
    write(&root.join("settings.ini"), damaged, false).unwrap();
    write(
        &root.join("bindings.ini"),
        b"[Pad1_Axes]\nLX_Plus=9\n",
        false,
    )
    .unwrap();
    write(&recovery_directory(&root), b"occupied", false).unwrap();
    assert_eq!(store.initial().unwrap(), "Default");
    assert!(store.read_only());
    assert!(store.recovery_detail.get().is_some());
    let doc = store.read("Default").unwrap();
    assert_eq!(doc.get("Window", "Language"), Some("ru"));
    assert_eq!(doc.configurations().unwrap()[0].sides[1][0], 0);
    assert!(store.save("Default", &doc).is_err());
    assert_eq!(fs::read(root.join("settings.ini")).unwrap(), damaged);
    drop(store);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(test)]
#[test]
fn changed_root_or_split_file_prevents_recovery_commit() {
    for changed in ["settings.ini", "bindings.ini"] {
        let root = std::env::temp_dir().join(format!(
            "halljoy-interrupt-{}-{changed}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        let store = Store::at(root.clone()).unwrap();
        let original: [(&str, &[u8]); 2] = [
            (
                "settings.ini",
                b"[Window]\nLanguage=ru\n[Main]\nPollingMs=3\n",
            ),
            ("bindings.ini", b"[Pad1_Axes]\nLX_Plus=65543\n"),
        ];
        for (name, data) in original {
            write(&root.join(name), data, false).unwrap();
        }
        let external: &[u8] = b"[External]\nvalue=1\n";
        let selected = store
            .initial_checked(|step| {
                if step == SaveStep::Replace {
                    write(&root.join(changed), external, true)?;
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(selected, "Default");
        assert!(store.read_only());
        let doc = store.read("Default").unwrap();
        assert_eq!(doc.get("Window", "Language"), Some("ru"));
        let backup = fs::read_dir(recovery_directory(&root))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        for (name, data) in original {
            assert_eq!(fs::read(backup.join(name)).unwrap(), data);
            assert_eq!(
                fs::read(root.join(name)).unwrap(),
                if name == changed { external } else { data }
            );
        }
        assert!(
            fs::read_dir(&root).unwrap().all(|e| !e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp"))
        );
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
#[test]
fn bindings_without_settings_are_backed_up_before_conversion() {
    let root = std::env::temp_dir().join(format!("halljoy-split-alone-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let store = Store::at(root.clone()).unwrap();
    let original = b"[Pad1_Axes]\nLX_Plus=7\n";
    write(&root.join("bindings.ini"), original, false).unwrap();
    assert_eq!(store.initial().unwrap(), "Default");
    assert!(!store.read_only());
    assert!(store.recovery_detail.get().is_some());
    let doc = store.read("Default").unwrap();
    assert_eq!(doc.get("HallJoyPersistence", "Kind"), Some("Settings"));
    assert_eq!(
        halljoy_mapping::side_hid(doc.configurations().unwrap()[0].sides[1][0]),
        7
    );
    let backup = fs::read_dir(recovery_directory(&root))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(fs::read(backup.join("bindings.ini")).unwrap(), original);
    assert!(!backup.join("settings.ini").exists());
    let bundle = fs::read(root.join("settings.ini")).unwrap();
    assert_eq!(store.initial().unwrap(), "Default");
    assert_eq!(fs::read(root.join("settings.ini")).unwrap(), bundle);
    drop(store);
    fs::remove_dir_all(root).unwrap();
}
