//! Crash-only, privacy-limited report. No input history, panic payload,
//! command line, stack, module path or raw process address belongs here.
use std::{
    io::Write,
    path::Path,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(windows)]
#[path = "../../HallJoyWindows/src/crash.rs"]
mod native;

#[cfg(not(windows))]
mod native {
    use std::{
        fs,
        io::{self, Write},
        os::unix::fs::OpenOptionsExt,
        path::{Path, PathBuf},
    };

    pub(super) struct Files {
        destination: PathBuf,
        staging: PathBuf,
    }
    impl Files {
        pub(super) fn new(root: &Path) -> io::Result<Self> {
            Ok(Self {
                destination: root.join(super::NAME),
                staging: root.join(format!(".crash-{}.tmp", std::process::id())),
            })
        }
        pub(super) fn save(&self, bytes: &[u8]) {
            let Ok(mut stage) = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&self.staging)
            else {
                return;
            };
            let ready = stage
                .write_all(bytes)
                .and_then(|_| stage.sync_all())
                .is_ok();
            drop(stage);
            if !ready || fs::rename(&self.staging, &self.destination).is_err() {
                let _ = fs::remove_file(&self.staging);
            }
        }
    }
}

const NAME: &str = "HallJoyCrash.txt";
static TARGET: OnceLock<native::Files> = OnceLock::new();
static WRITING: AtomicBool = AtomicBool::new(false);

enum Fault<'a> {
    Panic {
        file: &'a str,
        line: u32,
    },
    #[cfg(windows)]
    Exception {
        code: u32,
        module: &'a str,
        offset: usize,
    },
}

fn leaf(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    if name.len() > 96
        || name.starts_with('.')
        || !name.is_ascii()
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return "unknown";
    }
    if ["rs", "exe", "dll", "drv"].iter().any(|e| {
        name.rsplit_once('.')
            .is_some_and(|(_, s)| s.eq_ignore_ascii_case(e))
    }) {
        name
    } else {
        "unknown"
    }
}

fn encode<'a>(fault: Fault<'_>, buffer: &'a mut [u8]) -> Option<&'a [u8]> {
    let capacity = buffer.len();
    let mut out = &mut *buffer;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    writeln!(
        out,
        "HallJoy production crash report\nversion={}\ntime_unix_ms={}",
        env!("HALLJOY_VERSION"),
        now.as_millis()
    )
    .ok()?;
    match fault {
        Fault::Panic { file, line } => {
            writeln!(out, "source=Rust\nfault={}:{}", leaf(file), line).ok()?;
        }
        #[cfg(windows)]
        Fault::Exception {
            code,
            module,
            offset,
        } => {
            writeln!(
                out,
                "source=SetUnhandledExceptionFilter\nexception=0x{code:08X}\nfault={}+0x{offset:X}",
                leaf(module)
            )
            .ok()?;
        }
    }
    #[cfg(windows)]
    writeln!(out, "thread={}", native::thread_id()).ok()?;
    #[cfg(not(windows))]
    writeln!(out, "thread={:?}", std::thread::current().id()).ok()?;
    writeln!(
        out,
        "checkpoint=desktop\nmemory_context=omitted_in_production"
    )
    .ok()?;
    let filled = capacity - out.len();
    Some(&buffer[..filled])
}

fn report(fault: Fault<'_>) {
    let Some(target) = TARGET.get() else { return };
    if WRITING.swap(true, Ordering::Acquire) {
        return;
    }
    if let Some(bytes) = encode(fault, &mut [0; 512]) {
        target.save(bytes);
    }
    WRITING.store(false, Ordering::Release);
}

pub(super) fn install(root: &Path) {
    let Ok(files) = native::Files::new(root) else {
        return;
    };
    // An Android process can host a sequence of activities. The path is
    // process-wide and no second wrapper may retain the first panic hook.
    if TARGET.set(files).is_err() {
        return;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let (file, line) = info.location().map_or(("", 0), |l| (l.file(), l.line()));
        report(Fault::Panic { file, line });
        previous(info);
    }));
    #[cfg(windows)]
    native::install();
}

#[cfg(not(target_os = "android"))]
pub(crate) fn verify() -> std::io::Result<()> {
    use std::{fs, io};
    let temp = super::isolated::Directory::new()?;
    let target = native::Files::new(&temp.path)?;
    let dest = temp.path.join(NAME);
    if dest.exists() {
        return Err(io::Error::other("Unexpected normal-operation report"));
    }
    let mut buf = [0; 512];
    let expected = encode(
        Fault::Panic {
            file: "C:\\Users\\UserName\\private\\desktop.rs",
            line: 99,
        },
        &mut buf,
    )
    .ok_or(io::ErrorKind::InvalidData)?;
    target.save(expected);
    let read = fs::read_to_string(&dest)?;
    if read.as_bytes() != expected
        || read.contains("private")
        || read.contains("UserName")
        || !read.contains("memory_context=omitted_in_production")
        || !read.contains("fault=desktop.rs:99")
    {
        return Err(io::Error::other("Invalid crash report"));
    }
    #[cfg(windows)]
    native::verify(&target, &dest)?;
    temp.cleanup()?;
    println!("CRASH_REPORT=PASS isolated=1");
    Ok(())
}

#[cfg(all(test, not(target_os = "android")))]
#[test]
fn crash_report_excludes_personal_data() {
    verify().unwrap();
    assert_eq!(leaf("x\nusername.rs"), "unknown");
    assert_eq!(leaf("user-keystrokes.txt"), "unknown");
    assert_eq!(leaf(""), "unknown");
    assert!(
        encode(
            Fault::Panic {
                file: "a.rs",
                line: 14
            },
            &mut [0; 25]
        )
        .is_none()
    );
}
