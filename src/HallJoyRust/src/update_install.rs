//! Put a downloaded program in place of the current one, or leave it alone.
use sha2::{Digest, Sha256};
use std::{fs, io, path::{Path, PathBuf}};

/// How this copy of HallJoy receives an update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// The release contains the program file itself.
    Program,
    /// The release contains a portable archive with the program.
    Archive,
    /// The package manager of the system owns the program.
    Package,
}

/// What to do with a checked download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    Replace(Files),
    /// A package file for the installer of the system.
    Package(PathBuf),
}

impl Update {
    pub fn download(&self) -> &Path {
        match self {
            Self::Replace(files) => &files.download,
            Self::Package(path) => path,
        }
    }
}

/// Files of one update. They stay in the program's folder, because a rename
/// within a folder either happens completely or not at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Files {
    pub target: PathBuf,
    /// The published file: `staged` itself, or an archive that contains it.
    pub download: PathBuf,
    pub staged: PathBuf,
    pub previous: PathBuf,
}

impl Files {
    pub fn beside(target: PathBuf) -> Self {
        Self {
            download: target.with_file_name("HallJoy.update.exe"),
            staged: target.with_file_name("HallJoy.update.exe"),
            previous: target.with_file_name("HallJoy.previous.exe"),
            target,
        }
    }

    /// For a program that was unpacked from a portable archive.
    pub fn from_archive(target: PathBuf) -> Self {
        Self {
            download: target.with_file_name("HallJoy.update.tar.gz"),
            staged: target.with_file_name("HallJoy.update"),
            previous: target.with_file_name("HallJoy.previous"),
            target,
        }
    }
}

/// Compare a file with the size and SHA-256 published for the release.
pub fn verify(path: &Path, size: u64, sha256: &[u8; 32]) -> io::Result<()> {
    let mut file = fs::File::open(path)?;
    if file.metadata()?.len() != size {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "The download has a different size"));
    }
    let mut hash = Sha256::new();
    let mut block = vec![0; 64 * 1024];
    loop {
        let read = io::Read::read(&mut file, &mut block)?;
        if read == 0 { break; }
        hash.update(&block[..read]);
    }
    if hash.finalize().as_slice() != sha256 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "The download has a different SHA-256"));
    }
    Ok(())
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// How a failed replacement left the program.
#[derive(Debug)]
pub enum Failure {
    /// The program was never moved.
    Unchanged(io::Error),
    /// The old program is back under its own name.
    Restored(io::Error),
    /// The old program could not be moved back and is still at `previous`.
    NotRestored { previous: PathBuf, error: io::Error },
}

/// Swap the files and start the new program. If it cannot be put in place or
/// does not start, move the old program back under its own name.
/// The old file is kept as `previous` after a success.
pub fn replace(files: &Files, start: impl FnOnce(&Path) -> io::Result<()>) -> Result<(), Failure> {
    remove(&files.previous).map_err(Failure::Unchanged)?;
    fs::rename(&files.target, &files.previous).map_err(Failure::Unchanged)?;
    let result = fs::rename(&files.staged, &files.target).and_then(|()| {
        start(&files.target).inspect_err(|_| {
            // Moving works even while a scanner still holds the file open.
            let _ = fs::rename(&files.target, &files.staged);
        })
    });
    let Err(error) = result else { return Ok(()) };
    let failure = match fs::rename(&files.previous, &files.target) {
        Ok(()) => Failure::Restored(error),
        Err(error) => Failure::NotRestored { previous: files.previous.clone(), error },
    };
    let _ = remove(&files.staged);
    Err(failure)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> Files {
        let path = std::env::temp_dir().join(format!("halljoy-update-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        let files = Files::beside(path.join("HallJoy.exe"));
        fs::write(&files.target, "old").unwrap();
        fs::write(&files.staged, "new").unwrap();
        files
    }

    fn text(path: &Path) -> Option<String> { fs::read_to_string(path).ok() }

    #[test]
    fn a_working_update_replaces_the_program_and_keeps_the_old_one() {
        let files = folder("works");
        fs::write(&files.previous, "older").unwrap();
        replace(&files, |path| { assert_eq!(text(path).unwrap(), "new"); Ok(()) }).unwrap();
        assert_eq!(text(&files.target).as_deref(), Some("new"));
        assert_eq!(text(&files.previous).as_deref(), Some("old"));
        assert!(!files.staged.exists());
        fs::remove_dir_all(files.target.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_program_that_does_not_start_or_a_missing_download_restores_the_old_one() {
        let files = folder("fails");
        assert!(matches!(replace(&files, |_| Err(io::ErrorKind::Other.into())), Err(Failure::Restored(_))));
        assert_eq!(text(&files.target).as_deref(), Some("old"));
        assert!(!files.staged.exists() && !files.previous.exists());
        assert!(matches!(replace(&files, |_| panic!("nothing to start")), Err(Failure::Restored(_))));
        assert_eq!(text(&files.target).as_deref(), Some("old"));
        fs::remove_dir_all(files.target.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_locked_program_is_not_touched() {
        let files = folder("missing");
        fs::remove_file(&files.target).unwrap();
        assert!(matches!(replace(&files, |_| panic!("must not start")), Err(Failure::Unchanged(_))));
        assert_eq!(text(&files.staged).as_deref(), Some("new"));
        fs::remove_dir_all(files.target.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_failed_restore_names_the_file_that_is_left() {
        let files = folder("stranded");
        // Something takes the place of the program while the new one starts.
        let blocked = replace(&files, |path| {
            fs::remove_file(path)?;
            fs::create_dir(path)?;
            fs::write(path.join("occupied"), "")?;
            fs::create_dir(&files.staged)?;
            fs::write(files.staged.join("occupied"), "")?;
            Err(io::ErrorKind::Other.into())
        });
        let Err(Failure::NotRestored { previous, .. }) = blocked else { panic!("{blocked:?}") };
        assert_eq!(previous, files.previous);
        assert_eq!(text(&previous).as_deref(), Some("old"));
        fs::remove_dir_all(files.target.parent().unwrap()).unwrap();
    }

    #[test]
    fn only_the_published_file_is_accepted() {
        let files = folder("verify");
        let sum: [u8; 32] = Sha256::digest("new").into();
        verify(&files.staged, 3, &sum).unwrap();
        assert!(verify(&files.staged, 4, &sum).is_err());
        assert!(verify(&files.target, 3, &sum).is_err());
        assert!(verify(&files.previous, 3, &sum).is_err());
        fs::remove_dir_all(files.target.parent().unwrap()).unwrap();
    }
}
