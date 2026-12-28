//! File publication and restart-safe factory reset. Hosts hold the application lock.
use crate::profile_storage::{SaveStep, save_transaction};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
fn bad() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Profile data changed or could not be verified",
    )
}
// A Linux profile can live on a removable FAT volume. Android also
// restricts hard links. Publish the staged file atomically without replacing
// another writer's file, even if the destination is a dangling symlink.
#[cfg(any(target_os = "android", target_os = "linux"))]
fn rename_new(from: &Path, to: &Path) -> io::Result<bool> {
    use std::ffi::{CString, c_char, c_int, c_uint, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::sync::OnceLock;
    type Rename = unsafe extern "C" fn(c_int, *const c_char, c_int, *const c_char, c_uint) -> c_int;
    static RENAME: OnceLock<Option<Rename>> = OnceLock::new();
    #[link(name = "dl")]
    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    let rename = RENAME.get_or_init(|| {
        // RTLD_DEFAULT is null on bionic LP64 and glibc. 32-bit bionic uses -1.
        let handle = if cfg!(all(target_os = "android", target_pointer_width = "32")) {
            usize::MAX as *mut c_void
        } else {
            std::ptr::null_mut()
        };
        // SAFETY: the name is NUL terminated, the signature matches <stdio.h>,
        // and libc remains loaded for the entire lifetime of this process.
        let ptr = unsafe { dlsym(handle, c"renameat2".as_ptr()) };
        (!ptr.is_null()).then(|| unsafe { std::mem::transmute::<*mut c_void, Rename>(ptr) })
    });
    if let Some(rename) = *rename {
        const AT_FDCWD: c_int = -100;
        const RENAME_NOREPLACE: c_uint = 1;
        let old = CString::new(from.as_os_str().as_bytes())?;
        let new = CString::new(to.as_os_str().as_bytes())?;
        // SAFETY: both paths and their terminating NULs live through the call.
        if unsafe {
            rename(
                AT_FDCWD,
                old.as_ptr(),
                AT_FDCWD,
                new.as_ptr(),
                RENAME_NOREPLACE,
            )
        } == 0
        {
            return Ok(true);
        }
        let err = io::Error::last_os_error();
        // Filesystem or kernel lacks no-replace. Never mask a denial or collision.
        if !matches!(err.raw_os_error(), Some(22 | 38 | 95)) {
            return Err(err);
        }
    }
    Ok(false)
}

// Android API 28/29 can lack renameat2. Only use this fallback in
// the private application store, never on a shared Linux directory.
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
fn private_move(from: &Path, to: &Path) -> io::Result<()> {
    use std::sync::Mutex;
    // Only the app owns this directory. Serialize autosave workers with the UI.
    // The Storage Access Framework never passes external files through this path.
    static WRITER: Mutex<()> = Mutex::new(());
    let _guard = WRITER.lock().map_err(|_| bad())?;
    match to.symlink_metadata() {
        Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => fs::rename(from, to),
        Err(err) => Err(err),
    }
}

/// Preserve the existing Windows data hierarchy across an in-place upgrade.
pub const PROFILES_DIR: &str = if cfg!(windows) { "GlobalProfiles" } else { "profiles" };
pub const LAYOUTS_DIR: &str = if cfg!(windows) { "Layouts" } else { "layouts" };

#[cfg(windows)]
pub fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    // No-replace publication on NTFS and exFAT including portable USB volumes.
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileW(from: *const u16, to: *const u16) -> i32;
    }
    let wide = |p: &Path| -> io::Result<Vec<u16>> {
        let mut value: Vec<_> = p.as_os_str().encode_wide().collect();
        if value.contains(&0) { return Err(bad()); }
        value.push(0);
        Ok(value)
    };
    let (from, to) = (wide(from)?, wide(to)?);
    // SAFETY: two live, NUL-terminated UTF-16 buffers, never retained.
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(unix)]
pub fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(any(target_os = "android", target_os = "linux"))]
    if rename_new(from, to)? {
        return Ok(());
    }
    #[cfg(target_os = "android")]
    return private_move(from, to);
    #[cfg(not(target_os = "android"))]
    {
        fs::hard_link(from, to)?;
        if let Err(error) = fs::remove_file(from) {
            let _ = fs::remove_file(to);
            return Err(error);
        }
        Ok(())
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn private_profile_publication_preserves_concurrent_creates_and_broken_symlinks() {
    for publish in [move_new, private_move] {
        let root = std::env::temp_dir().join(format!("hj-private-{}", stamp().unwrap()));
        fs::create_dir(&root).unwrap();
        let dst = root.join("имя.ini");
        let a = root.join("first");
        let b = root.join("second");
        fs::write(&a, b"A").unwrap();
        fs::write(&b, b"B").unwrap();
        let (first, second) = std::thread::scope(|s| {
            let t = s.spawn(|| publish(&a, &dst));
            let u = s.spawn(|| publish(&b, &dst));
            (t.join().unwrap(), u.join().unwrap())
        });
        let (loser, src, winner, remaining) = match (first, second) {
            (Ok(()), Err(e)) => (e, b, b"A", b"B"),
            (Err(e), Ok(())) => (e, a, b"B", b"A"),
            _ => panic!("expected exactly one new file"),
        };
        assert_eq!(loser.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&dst).unwrap(), winner);
        assert_eq!(fs::read(&src).unwrap(), remaining);
        fs::remove_file(&dst).unwrap();
        std::os::unix::fs::symlink("missing", &dst).unwrap();
        assert_eq!(
            publish(&src, &dst).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert!(dst.is_symlink() && src.is_file());
        fs::remove_dir_all(&root).unwrap();
    }
}

static NEXT: AtomicU64 = AtomicU64::new(0);
pub fn publish(path: &Path, bytes: &[u8], replace: bool) -> io::Result<()> {
    publish_checked(path, bytes, replace, |_| Ok(()))
}

/// The recovery path can verify its snapshot at both ends of a save.
/// The check runs before each action, never before cleanup on an error.
pub fn publish_checked(
    path: &Path, bytes: &[u8], replace: bool, mut check: impl FnMut(SaveStep) -> io::Result<()>,
) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let previous = match path.symlink_metadata() {
        Ok(m) if !m.is_file() || !replace => return Err(io::ErrorKind::AlreadyExists.into()),
        Ok(m) => {
            if m.len() > 16 * 1024 * 1024 {
                return Err(bad());
            }
            Some(fs::read(path)?)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    if previous.as_deref() == Some(bytes) {
        return Ok(());
    }
    let mut stage = PathBuf::new();
    let mut file = None;
    let mut error = None;
    let mut run = |step| -> io::Result<()> {
        if step != SaveStep::Cleanup {
            check(step)?;
        }
        match step {
            SaveStep::Prepare => loop {
                let id = NEXT.fetch_add(1, Ordering::Relaxed);
                let p = parent.join(format!(".halljoy-{}-{id}.tmp", std::process::id()));
                let mut opts = fs::OpenOptions::new();
                opts.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    opts.mode(0o600);
                }
                match opts.open(&p) {
                    Ok(f) => {
                        file = Some(f);
                        stage = p;
                        break;
                    }
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(e),
                }
            },
            SaveStep::Write => file.as_mut().ok_or_else(bad)?.write_all(bytes)?,
            SaveStep::Flush => file.take().ok_or_else(bad)?.sync_all()?,
            SaveStep::Validate => {
                if fs::read(&stage)? != bytes {
                    return Err(bad());
                }
            }
            SaveStep::Replace => {
                if let Some(old) = &previous {
                    if !path.symlink_metadata()?.is_file() || fs::read(path)? != *old {
                        return Err(bad());
                    }
                    fs::rename(&stage, path)?;
                } else {
                    #[cfg(any(windows, unix))]
                    move_new(&stage, path)?;
                    #[cfg(not(any(windows, unix)))]
                    {
                        fs::hard_link(&stage, path)?;
                        let _ = fs::remove_file(&stage);
                    }
                }
                #[cfg(unix)]
                {
                    let _ = fs::File::open(parent).and_then(|d| d.sync_all());
                }
            }
            SaveStep::Cleanup => {
                drop(file.take());
                if !stage.as_os_str().is_empty() {
                    let _ = fs::remove_file(&stage);
                }
            }
        }
        Ok(())
    };
    save_transaction(|step| match run(step) {
        Ok(()) => 0,
        Err(e) => {
            error = Some(e);
            1
        }
    });
    error.map_or(Ok(()), Err)
}
#[cfg(windows)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_publish_profile_v1(
    from: *const u16,
    n: usize,
    to: *const u16,
    m: usize,
    replace: bool,
) -> bool {
    use std::os::windows::ffi::OsStringExt;
    if from.is_null() || to.is_null() || n == 0 || m == 0 || n > 32767 || m > 32767 {
        return false;
    }
    let path = |p, size| {
        PathBuf::from(std::ffi::OsString::from_wide(unsafe {
            std::slice::from_raw_parts(p, size)
        }))
    };
    let src = path(from, n);
    if !src
        .symlink_metadata()
        .is_ok_and(|f| f.is_file() && f.len() <= 16 * 1024 * 1024)
    {
        return false;
    }
    fs::read(src)
        .and_then(|data| publish(&path(to, m), &data, replace))
        .is_ok()
}
// 0 missing, 1 plain file, 2 empty directory, 3 populated directory, 4 invalid.
// Return 0 for already handled, 1 for move, -1 for conflict.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_reset_move_v1(folder: bool, src: u32, dst: u32) -> i32 {
    let fits = |k| if folder { matches!(k, 2 | 3) } else { k == 1 };
    match (src, dst) {
        (0, 0) => 0,
        (s, 0) if fits(s) => 1,
        (s, d) if fits(d) && (s == 0 || folder && s == 2) => 0,
        _ => -1,
    }
}
const TARGETS: [(&str, bool); 8] = [
    ("settings.ini", false),
    ("bindings.ini", false),
    (PROFILES_DIR, true),
    (LAYOUTS_DIR, true),
    ("CurvePresets", true),
    ("settings.ini.pre-bundle.bak", false),
    ("settings.ini.bak", false),
    ("GameProfiles.ini", false),
];
fn kind(p: &Path) -> io::Result<u32> {
    match p.symlink_metadata() {
        Ok(m) if m.is_file() => Ok(1),
        Ok(m) if m.is_dir() => Ok(if fs::read_dir(p)?.next().transpose()?.is_some() {
            3
        } else {
            2
        }),
        Ok(_) => Err(bad()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    }
}
fn recovery(root: &Path) -> io::Result<PathBuf> {
    let r = root.join("recovery");
    match kind(&r)? {
        0 => fs::create_dir(&r)?,
        2 | 3 => {}
        _ => return Err(bad()),
    }
    Ok(r)
}
pub fn backup_folder(root: &Path, prefix: &str) -> io::Result<PathBuf> {
    if !matches!(prefix, "deleted" | "startup" | "manual") {
        return Err(bad());
    }
    let p = recovery(root)?.join(format!("{prefix}-{}", stamp()?));
    fs::create_dir(&p)?;
    Ok(p)
}
fn stamp() -> io::Result<u128> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .map_err(|_| bad())
}
pub fn request_reset(root: &Path) -> io::Result<()> {
    let id = format!("reset-{}", stamp()?);
    let dest = recovery(root)?.join(&id);
    if kind(&dest)? != 0 {
        return Err(bad());
    }
    publish(&root.join(".factory-reset"), id.as_bytes(), false)
}
pub fn apply_reset(root: &Path) -> io::Result<Option<PathBuf>> {
    reset(root, usize::MAX)
}
fn reset(root: &Path, fail_at: usize) -> io::Result<Option<PathBuf>> {
    let marker = root.join(".factory-reset");
    if kind(&marker)? == 0 {
        return Ok(None);
    }
    if kind(&marker)? != 1 || fs::metadata(&marker)?.len() > 50 {
        return Err(bad());
    }
    let id = fs::read_to_string(&marker)?;
    if !id
        .strip_prefix("reset-")
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
    {
        return Err(bad());
    }
    let dest = recovery(root)?.join(&id);
    let fresh = kind(&dest)? == 0;
    if fresh {
        fs::create_dir(&dest)?
    } else if !matches!(kind(&dest)?, 2 | 3) {
        return Err(bad());
    }
    let mut moved = Vec::new();
    let result = (|| -> io::Result<()> {
        for (leaf, dir) in TARGETS {
            let a = root.join(leaf);
            let b = dest.join(leaf);
            match halljoy_reset_move_v1(dir, kind(&a)?, kind(&b)?) {
                0 => continue,
                1 => {
                    fs::rename(&a, &b)?;
                    moved.push((a, b));
                    if moved.len() == fail_at {
                        return Err(bad());
                    }
                }
                _ => return Err(bad()),
            }
        }
        #[cfg(unix)]
        {
            fs::File::open(&dest)?.sync_all()?;
            fs::File::open(root)?.sync_all()?;
        }
        if fs::read_to_string(&marker)? != id {
            return Err(bad());
        }
        fs::remove_file(&marker)
    })();
    if let Err(e) = result {
        for (a, b) in moved.iter().rev() {
            if kind(a)? != 0 {
                return Err(bad());
            }
            fs::rename(b, a)?;
        }
        if fresh {
            fs::remove_dir(&dest)?;
            if fs::read_to_string(&marker)? == id {
                fs::remove_file(&marker)?;
            }
        }
        return Err(e);
    }
    Ok(Some(dest))
}
#[test]
fn reset_rolls_back_restarts_and_keeps_unrelated_files() {
    let root = std::env::temp_dir().join(format!("hj-reset-{}", stamp().unwrap()));
    fs::create_dir(&root).unwrap();
    let p = root.join("settings.ini");
    publish(&p, b"first", false).unwrap();
    assert!(publish(&p, b"second", false).is_err());
    publish(&p, b"active", true).unwrap();
    fs::write(root.join("bindings.ini"), b"map").unwrap();
    fs::create_dir(root.join(PROFILES_DIR)).unwrap();
    fs::write(root.join(PROFILES_DIR).join("test.ini"), b"user").unwrap();
    fs::write(root.join("other"), b"kept").unwrap();
    request_reset(&root).unwrap();
    assert!(reset(&root, 3).is_err());
    assert!(root.join(PROFILES_DIR).join("test.ini").exists());
    assert_eq!(fs::read(&p).unwrap(), b"active");
    request_reset(&root).unwrap();
    let id = fs::read_to_string(root.join(".factory-reset")).unwrap();
    let backup = root.join("recovery").join(id);
    fs::create_dir(&backup).unwrap();
    fs::rename(&p, backup.join("settings.ini")).unwrap();
    assert_eq!(apply_reset(&root).unwrap(), Some(backup.clone()));
    assert!(apply_reset(&root).unwrap().is_none());
    assert!(
        backup.join(PROFILES_DIR).join("test.ini").exists() && root.join("other").exists() && !p.exists()
    );
    assert_eq!(halljoy_reset_move_v1(false, 1, 1), -1);
    assert_eq!(halljoy_reset_move_v1(true, 4, 0), -1);
    fs::remove_dir_all(root).unwrap();
}
