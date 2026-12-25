use halljoy_mapping::gamepad_profile::{GamepadProfile, ProfileDocument};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::profiles::{default_directory, read_profile};
#[cfg(unix)]
use std::os::fd::AsRawFd;

pub fn invalid(error: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

pub fn name(text: &str) -> io::Result<&str> {
    let name = text.trim();
    if name.is_empty()
        || name.chars().count() > 100
        || name.starts_with('.')
        || name.ends_with('.')
        || name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
    {
        return Err(invalid(
            "Enter a name without path separators or punctuation reserved for filenames.",
        ));
    }
    Ok(name)
}

// Always fit the complete suffix and avoid splitting a UTF-16 surrogate pair.
pub(crate) fn fit_stem(base: &str, suffix: &str) -> Option<String> {
    let mut remaining = 80usize.checked_sub(suffix.encode_utf16().count())?;
    let mut end = 0;
    for c in base.chars() {
        let Some(n) = remaining.checked_sub(c.len_utf16()) else { break };
        remaining = n;
        end += c.len_utf8();
    }
    let stem = format!("{}{}", base[..end].trim_end_matches([' ', '.']), suffix);
    profile_catalog::stem(&stem).then_some(stem)
}

pub use halljoy_mapping::profile_files::publish as write;
use halljoy_mapping::{profile_catalog, profile_files};
#[path = "profile_recovery.rs"]
mod recovery;

pub struct Store {
    // Default and the active named profile can have independent pending edits.
    // Drain both before releasing .desktop.lock. Never give one file two writers.
    autosave: [std::cell::OnceCell<halljoy_mapping::profile_autosave::Autosave>; 2],
    preferences: std::cell::RefCell<Option<ProfileDocument>>,
    pub root: PathBuf,
    _lock: fs::File,
    fallback: std::cell::OnceCell<ProfileDocument>,
    pub(crate) recovery_detail: std::cell::OnceCell<String>,
}

impl Store {
    pub fn open() -> io::Result<Self> {
        let root = default_directory()
            .ok_or_else(|| invalid("Could not locate the HallJoy settings folder."))?;
        #[cfg(windows)]
        crate::os::migrate_settings(&root)?;
        Self::at(root)
    }

    pub(super) fn at(root: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&root)?;
        let mut options = fs::OpenOptions::new();
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
        let lock = options
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join(".desktop.lock"))
            .map_err(|error| {
                #[cfg(windows)]
                if error.raw_os_error() == Some(32) {
                    return io::Error::new(io::ErrorKind::WouldBlock, error);
                }
                error
            })?;
        #[cfg(unix)]
        // SAFETY: the live file descriptor is retained for the lifetime of the desktop.
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let error = io::Error::last_os_error();
            return Err(io::Error::new(
                error.kind(),
                format!("Could not lock HallJoy profiles: {error}"),
            ));
        }
        profile_files::apply_reset(&root)?;
        Ok(Self {
            root,
            autosave: Default::default(),
            preferences: Default::default(),
            _lock: lock,
            fallback: Default::default(),
            recovery_detail: Default::default(),
        })
    }

    #[cfg(not(target_os = "android"))]
    pub fn config_directory(&self) -> &Path {
        self.root
            .parent()
            .expect("application directory has a configuration root")
    }

    fn paths(&self, name: &str) -> (PathBuf, PathBuf) {
        if name == "Default" {
            (
                self.root.join("settings.ini"),
                self.root.join("bindings.ini"),
            )
        } else {
            (
                self.root
                    .join(profile_files::PROFILES_DIR)
                    .join(format!("{name}.settings.ini")),
                self.root
                    .join(profile_files::PROFILES_DIR)
                    .join(format!("{name}.bindings.ini")),
            )
        }
    }

    pub fn names(&self) -> io::Result<Vec<String>> {
        let mut names = vec!["Default".to_owned()];
        let directory = match fs::read_dir(self.root.join(profile_files::PROFILES_DIR)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(names),
            Err(error) => return Err(error),
        };
        for entry in directory {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let filename = entry.file_name();
            if let Some(value) = filename
                .to_str()
                .and_then(|value| value.strip_suffix(".settings.ini"))
                && !value.eq_ignore_ascii_case("Default")
                && name(value).ok() == Some(value)
            {
                names.push(value.to_owned());
            }
        }
        names[1..].sort_by_key(|value| value.to_lowercase());
        Ok(names)
    }

    pub fn initial(&self) -> io::Result<String> {
        if self.read_only() {
            return Ok("Default".into());
        }
        self.initial_checked(|_| Ok(()))
    }

    pub(super) fn initial_checked(
        &self,
        check: impl FnMut(halljoy_mapping::profile_storage::SaveStep) -> io::Result<()>,
    ) -> io::Result<String> {
        match self.recover_initial(check) {
            Ok(name) => Ok(name),
            Err(error) => {
                eprintln!("Profile recovery failed, automatic saves disabled: {error}");
                let _ = self.recovery_detail.set(error.to_string());
                self.fallback.get_or_init(ProfileDocument::default);
                Ok("Default".into())
            }
        }
    }

    pub fn read_only(&self) -> bool {
        self.fallback.get().is_some()
    }

    pub fn flush(&self) -> io::Result<()> {
        let mut result = Ok(());
        for writer in self.autosave.iter().filter_map(|cell| cell.get()) {
            // Even if one file failed, drain the other before switching or exiting.
            result = result.and(writer.flush());
        }
        result
    }

    pub fn save_error(&self) -> Option<String> {
        self.autosave.iter().find_map(|cell| cell.get()?.error())
    }

    pub fn retry_save(&self) {
        for writer in self.autosave.iter().filter_map(|cell| cell.get()) {
            writer.retry();
        }
    }

    pub fn edit(
        &self,
        name: &str,
        bytes: Vec<u8>,
        apply: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        if self.read_only() {
            return Err(invalid("Profiles cannot be changed in this session."));
        }
        let path = self.destination(name, &bytes)?;
        let cell = &self.autosave[usize::from(name != "Default")];
        if cell.get().is_none() {
            let writer = halljoy_mapping::profile_autosave::Autosave::start()?;
            cell.set(writer)
                .map_err(|_| invalid("Duplicate profile writer"))?;
        }
        cell.get().unwrap().submit(path, bytes, apply)?;
        if name == "Default" {
            self.preferences.borrow_mut().take();
        }
        Ok(())
    }

    /// The active Default document includes unsaved bindings. While a named
    /// profile is active, use the Default snapshot from selection plus any
    /// pending global edits. Neither path drains the active profile on a drag.
    #[cfg(test)]
    pub fn edit_preferences(
        &self,
        default: Option<&ProfileDocument>,
        change: impl FnOnce(&mut ProfileDocument),
    ) -> io::Result<()> {
        self.edit_preferences_checked(default, change, || Ok(()))
    }

    pub fn edit_preferences_checked(
        &self,
        default: Option<&ProfileDocument>,
        change: impl FnOnce(&mut ProfileDocument),
        apply: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        if self.read_only() {
            return Err(invalid("Profiles cannot be changed in this session."));
        }
        let mut next = if let Some(doc) = default {
            let mut copy = doc.clone();
            copy.set("Main", "ActiveGlobalProfile", "Default");
            copy
        } else {
            let current = self.preferences.borrow().clone();
            match current {
                Some(snapshot) => snapshot,
                None => self.read("Default")?,
            }
        };
        change(&mut next);
        self.edit(
            "Default",
            next.prepare_for_save(true).map_err(invalid)?.0,
            apply,
        )?;
        if default.is_none() {
            self.preferences.replace(Some(next));
        }
        Ok(())
    }

    pub fn writable(&self) -> io::Result<()> {
        if self.read_only() {
            return Err(invalid("Profiles cannot be changed in this session."));
        }
        self.flush()
    }

    pub fn read(&self, name: &str) -> io::Result<ProfileDocument> {
        self.flush()?;
        if self::name(name)? != name {
            return Err(invalid("Invalid profile name"));
        }
        if name == "Default"
            && let Some(doc) = self.fallback.get()
        {
            return Ok(doc.clone());
        }
        let (settings, bindings) = self.paths(name);
        let mut doc = Self::import(Some(&settings), Some(&bindings), name != "Default", false)?;
        if doc.get("Main", "SparkPollMode").is_none_or(str::is_empty) {
            // Complete the main INI before its first conversion to a profile
            // bundle. Legacy named profiles use the Safe default on Windows.
            doc.set(
                "Main",
                "SparkPollMode",
                if name == "Default" { 2 } else { 0 },
            );
        }
        if name == "Default" {
            self.preferences.replace(Some(doc.clone()));
        }
        Ok(doc)
    }

    pub fn import(
        settings: Option<&Path>,
        bindings: Option<&Path>,
        require_settings: bool,
        require_bindings: bool,
    ) -> io::Result<ProfileDocument> {
        let settings = settings
            .map(|p| read_profile(p, require_settings))
            .transpose()?
            .flatten();
        let bundled = settings
            .as_deref()
            .map(GamepadProfile::settings_file)
            .transpose()
            .map_err(invalid)?
            .unwrap_or(false);
        let settings = settings.unwrap_or_default();
        let bindings = if bundled {
            None
        } else {
            bindings
                .map(|p| read_profile(p, require_bindings))
                .transpose()?
                .flatten()
        };
        ProfileDocument::profile(&settings, bindings.as_deref()).map_err(invalid)
    }

    pub fn select(&self, name: &str) -> io::Result<()> {
        self.writable()?;
        let mut default = self.read("Default")?;
        if default.get("Main", "ActiveGlobalProfile") == Some(name) {
            return Ok(());
        }
        default.set("Main", "ActiveGlobalProfile", name);
        self.save("Default", &default)
    }

    pub fn save(&self, name: &str, doc: &ProfileDocument) -> io::Result<()> {
        self.save_prepared(
            name,
            &doc.prepare_for_save(name == "Default").map_err(invalid)?.0,
        )?;
        if name == "Default" {
            self.preferences.replace(Some(doc.clone()));
        }
        Ok(())
    }

    fn destination(&self, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        if self::name(name)? != name || bytes.len() > 4 * 1024 * 1024 {
            return Err(invalid("Invalid profile"));
        }
        Ok(self.paths(name).0)
    }

    fn save_prepared(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.writable()?;
        write(&self.destination(name, bytes)?, bytes, true)
    }

    // Use the common UTF-16 limit on every platform and keep the suffix
    // intact. A legacy bindings file without settings also reserves its name.
    pub fn unique_name(&self, base: &str, suffix: &str) -> io::Result<String> {
        let taken: std::collections::BTreeSet<_> = self.names()?.into_iter().map(|n| n.to_lowercase()).collect();
        for index in 1..10000 {
            let tail = if index == 1 { suffix.to_owned() } else { format!("{suffix} {index}") };
            let Some(candidate) = fit_stem(base, &tail) else { break };
            if !taken.contains(&candidate.to_lowercase()) && !self.paths(&candidate).1.try_exists()? {
                return Ok(candidate);
            }
        }
        Err(invalid("Choose a unique profile name without reserved characters."))
    }

    pub fn create(&self, new_name: &str, doc: &ProfileDocument) -> io::Result<String> {
        self.writable()?;
        let new_name = name(new_name)?;
        if !profile_catalog::stem(new_name) {
            return Err(invalid("Invalid or reserved profile name"));
        }
        if self.paths(new_name).1.try_exists()?
            || self
                .names()?
                .iter()
                .any(|current| current.to_lowercase() == new_name.to_lowercase())
        {
            return Err(invalid("A profile with this name already exists."));
        }
        write(
            &self.paths(new_name).0,
            &doc.bundle().map_err(invalid)?,
            false,
        )?;
        Ok(new_name.to_owned())
    }

    pub fn backup(&self, profile: &str) -> io::Result<PathBuf> {
        self.writable()?;
        if profile == "Default" || name(profile)? != profile {
            return Err(invalid("Default is required."));
        }
        let path = profile_files::backup_folder(&self.root, "deleted")?
            .join(format!("{profile}.settings.ini"));
        let bytes = self.read(profile)?.bundle().map_err(invalid)?;
        write(&path, &bytes, false)?;
        if read_profile(&path, true)?.as_deref() != Some(bytes.as_slice()) {
            return Err(invalid("Profile backup verification failed."));
        }
        Ok(path)
    }

    pub fn delete(&self, name: &str) -> io::Result<()> {
        self.writable()?;
        if name == "Default" || self::name(name)? != name {
            return Err(invalid("Default is required."));
        }
        let (settings, bindings) = self.paths(name);
        if bindings.try_exists()? {
            let folder = profile_files::backup_folder(&self.root, "deleted")?;
            let legacy = folder.join(format!("{name}.bindings.ini"));
            if !bindings.symlink_metadata()?.is_file() {
                return Err(invalid("Invalid bindings"));
            }
            fs::rename(&bindings, &legacy)?;
            if let Err(e) = fs::remove_file(&settings) {
                fs::rename(legacy, bindings)?;
                return Err(e);
            }
            Ok(())
        } else {
            fs::remove_file(settings)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spark_defaults_and_explicit_limits_round_trip_without_rewriting_legacy_files() {
        use halljoy_mapping::sparklink::Polling;
        let root = std::env::temp_dir().join(format!("halljoy-spark-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let store = Store::at(root.clone()).unwrap();
        let fresh = store.read("Default").unwrap();
        assert_eq!(
            fresh.prepare_bundle().unwrap().1.spark_polling,
            Polling::new(2, 0)
        );
        assert!(!root.join("settings.ini").exists());
        let path = store.paths("Legacy").0;
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let legacy = b"[Main]\nVirtualGamepads=1\n";
        fs::write(&path, legacy).unwrap();
        let mut doc = store.read("Legacy").unwrap();
        assert_eq!(
            doc.prepare_bundle().unwrap().1.spark_polling,
            Polling::new(0, 0)
        );
        assert_eq!(fs::read(&path).unwrap(), legacy);
        doc.set("Main", "SparkPollMode", 1);
        doc.set("Main", "SparkRowLimit", 3);
        store.save("Legacy", &doc).unwrap();
        let next = store.read("Legacy").unwrap();
        assert_eq!(
            next.prepare_bundle().unwrap().1.spark_polling,
            Polling::new(1, 3)
        );
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pending_edits_drain_before_reads_switches_and_unlock() {
        let root = std::env::temp_dir().join(format!("halljoy-drain-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let store = Store::at(root.clone()).unwrap();
        let mut doc = ProfileDocument::default();
        let other = store.create("Second", &doc).unwrap();
        for n in 1..=4 {
            doc.set("Main", "VirtualGamepads", n);
            store
                .edit("Default", doc.bundle().unwrap(), || Ok(()))
                .unwrap();
        }
        store.select(&other).unwrap();
        let settings = store.read("Default").unwrap();
        assert_eq!(settings.get("Main", "ActiveGlobalProfile"), Some("Second"));
        assert_eq!(settings.get("Main", "VirtualGamepads"), Some("4"));
        store
            .edit(&other, doc.bundle().unwrap(), || Ok(()))
            .unwrap();
        drop(store);
        let reopened = Store::at(root.clone()).unwrap();
        assert_eq!(
            reopened
                .read(&other)
                .unwrap()
                .get("Main", "VirtualGamepads"),
            Some("4")
        );
        drop(reopened);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interleaved_preferences_and_profiles_drain_to_their_own_files() {
        let root = std::env::temp_dir().join(format!("halljoy-mixed-edits-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let store = Store::at(root.clone()).unwrap();
        let mut default = store.read("Default").unwrap();
        default.set("Main", "VirtualGamepads", 3);
        store
            .edit("Default", default.bundle().unwrap(), || Ok(()))
            .unwrap();
        store
            .edit_preferences(Some(&default), |doc| doc.set("Window", "Language", "ru"))
            .unwrap();
        let rejected = store.edit_preferences_checked(Some(&default),
            |doc| doc.set("Window", "K4OnboardMode", 1),
            || Err(io::Error::other("stale device")));
        assert!(rejected.is_err());
        let saved = store.read("Default").unwrap();
        assert_eq!(saved.get("Window", "Language"), Some("ru"));
        assert_ne!(saved.get("Window", "K4OnboardMode"), Some("1"));
        let mut named = ProfileDocument::default();
        let other = store.create("Second", &named).unwrap();
        store.select(&other).unwrap();
        for n in 1..=4 {
            named.set("Main", "VirtualGamepads", n);
            store
                .edit(&other, named.bundle().unwrap(), || Ok(()))
                .unwrap();
            store
                .edit_preferences(None, |doc| doc.set("Window", "MouseKeepLeftButton", n % 2))
                .unwrap();
            store
                .edit_preferences(None, |doc| {
                    doc.set("Main", "DiagnosticLogging", (n + 1) % 2)
                })
                .unwrap();
        }
        drop(store);
        let reopened = Store::at(root.clone()).unwrap();
        let named = reopened.read(&other).unwrap();
        assert_eq!(named.get("Main", "VirtualGamepads"), Some("4"));
        assert!(named.get("Window", "MouseKeepLeftButton").is_none());
        let global = reopened.read("Default").unwrap();
        assert_eq!(global.get("Main", "ActiveGlobalProfile"), Some("Second"));
        assert_eq!(global.get("Main", "VirtualGamepads"), Some("3"));
        assert_eq!(global.get("Window", "Language"), Some("ru"));
        assert_eq!(global.get("Window", "MouseKeepLeftButton"), Some("0"));
        assert_eq!(global.get("Main", "DiagnosticLogging"), Some("1"));
        drop(reopened);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn preferences_do_not_block_on_a_failed_named_save_and_retry_retains_both() {
        let root = std::env::temp_dir().join(format!("halljoy-mixed-retry-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let store = Store::at(root.clone()).unwrap();
        let other = "Second";
        store.select(other).unwrap();
        let mut named = ProfileDocument::default();
        named.set("Main", "VirtualGamepads", 2);
        let blocked = store.paths(other).0;
        fs::create_dir_all(&blocked).unwrap();
        store
            .edit(other, named.bundle().unwrap(), || Ok(()))
            .unwrap();
        assert!(store.flush().is_err());
        assert!(store.save_error().is_some());
        store
            .edit_preferences(None, |doc| doc.set("Window", "Language", "de"))
            .unwrap();
        assert!(store.flush().is_err());
        assert!(store.paths("Default").0.is_file());
        fs::remove_dir(blocked).unwrap();
        store.retry_save();
        store.flush().unwrap();
        assert!(store.save_error().is_none());
        assert_eq!(
            store.read("Default").unwrap().get("Window", "Language"),
            Some("de")
        );
        assert_eq!(
            store.read(other).unwrap().get("Main", "VirtualGamepads"),
            Some("2")
        );
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn separate_profiles_persist_and_the_legacy_default_is_preserved() {
        let root = std::env::temp_dir().join(format!("halljoy-store-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let store = Store::at(root.clone()).unwrap();
        assert!(Store::at(root.clone()).is_err());
        let mut doc = store.read("Default").unwrap();
        doc.set("Main", "VirtualGamepads", 2);
        store.save("Default", &doc).unwrap();
        doc.drop_binding(0, 0, 0, 4, false, false).unwrap();
        let name = store.create("Игра", &doc).unwrap();
        assert!(store.create("ИГРА", &doc).is_err());
        assert!(store.create("../unsafe", &doc).is_err());
        store.select(&name).unwrap();
        assert_eq!(store.initial().unwrap(), name);
        assert!(
            ProfileDocument::actions(&store.read(&name).unwrap().configurations().unwrap()[0], 4)
                .any(|action| action == 0)
        );
        assert!(
            ProfileDocument::actions(
                &store.read("Default").unwrap().configurations().unwrap()[0],
                4
            )
            .next()
            .is_none()
        );
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }
}
