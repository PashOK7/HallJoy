use halljoy_mapping::gamepad_profile::{GamepadProfile, ProfileDocument};
use std::{
    fs, io,
    os::fd::AsRawFd,
    path::{Path, PathBuf},
};

use crate::profiles::{default_directory, read_profile};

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

pub use halljoy_mapping::profile_files::publish as write;
use halljoy_mapping::{profile_catalog, profile_files};
#[path = "profile_recovery.rs"]
mod recovery;

pub struct Store {
    pub root: PathBuf,
    _lock: fs::File,
    fallback: std::cell::OnceCell<ProfileDocument>,
}

impl Store {
    pub fn open() -> io::Result<Self> {
        Self::at(default_directory().ok_or_else(|| invalid("Set HOME or XDG_CONFIG_HOME."))?)
    }

    pub(super) fn at(root: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&root)?;
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join(".desktop.lock"))?;
        // SAFETY: the live file descriptor is retained for the lifetime of the desktop.
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let error = io::Error::last_os_error();
            return Err(io::Error::new(error.kind(), format!("Could not lock HallJoy profiles: {error}")));
        }
        profile_files::apply_reset(&root)?;
        Ok(Self {
            root,
            _lock: lock,
            fallback: Default::default(),
        })
    }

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
                    .join("profiles")
                    .join(format!("{name}.settings.ini")),
                self.root
                    .join("profiles")
                    .join(format!("{name}.bindings.ini")),
            )
        }
    }

    pub fn names(&self) -> io::Result<Vec<String>> {
        let mut names = vec!["Default".to_owned()];
        let directory = match fs::read_dir(self.root.join("profiles")) {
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
        match self.recover_initial() {
            Ok(name) => Ok(name),
            Err(error) => {
                eprintln!("Profile recovery failed, automatic saves disabled: {error}");
                self.fallback.get_or_init(ProfileDocument::default);
                Ok("Default".into())
            }
        }
    }

    pub fn read_only(&self) -> bool {
        self.fallback.get().is_some()
    }

    pub fn writable(&self) -> io::Result<()> {
        if self.read_only() {
            return Err(invalid("Profiles cannot be changed in this session."));
        }
        Ok(())
    }

    pub fn read(&self, name: &str) -> io::Result<ProfileDocument> {
        if self::name(name)? != name {
            return Err(invalid("Invalid profile name"));
        }
        if name == "Default"
            && let Some(doc) = self.fallback.get()
        {
            return Ok(doc.clone());
        }
        let (settings, bindings) = self.paths(name);
        Self::import(Some(&settings), Some(&bindings), name != "Default", false)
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
        if let Some(data) = settings.as_ref() {
            recovery::validate(data)?;
        }
        let settings = settings.unwrap_or_default();
        let bindings = if GamepadProfile::embeds_bindings(&settings).map_err(invalid)? {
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
        self.save_prepared(name, &doc.bundle().map_err(invalid)?)
    }

    pub fn save_prepared(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.writable()?;
        if self::name(name)? != name || bytes.len() > 4 * 1024 * 1024 {
            return Err(invalid("Invalid profile"));
        }
        write(&self.paths(name).0, bytes, true)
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
