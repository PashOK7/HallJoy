//! Test-only JNI adapter. The picker, stream transfers and size limits come
//! directly from the production module. This library belongs to the checks
//! APK and must never be embedded in the application.
#![cfg(target_os = "android")]

#[path = "../../src/documents.rs"]
mod documents;

use documents::{Outcome, Picker};
use jni::{
    Env, EnvUnowned, JavaVM,
    errors::{Result as Jni, ThrowRuntimeExAndDefault},
    objects::{JClass, JObject},
    refs::Global,
};
use std::{
    io,
    sync::Mutex,
    time::{Duration, Instant},
};

mod host {
    use super::*;
    pub struct Session {
        pub vm: JavaVM,
        pub activity: Global<JObject<'static>>,
    }
    pub static ACTIVE: Mutex<Option<Session>> = Mutex::new(None);

    pub fn with_activity<T>(
        call: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> Jni<T>,
    ) -> io::Result<T> {
        let session = ACTIVE.lock().map_err(|_| io::ErrorKind::BrokenPipe)?;
        let session = session.as_ref().ok_or(io::ErrorKind::NotConnected)?;
        session
            .vm
            .attach_current_thread(|env| {
                let result = env.with_local_frame(48, |env| call(env, &session.activity));
                if env.exception_check() {
                    env.exception_clear();
                    return Err(jni::errors::Error::JavaException);
                }
                result
            })
            .map_err(|_| io::ErrorKind::Other.into())
    }
}

fn payload() -> Vec<u8> {
    let mut text = format!(
        "[HallJoyExport]\nName=Клавиши 🎹\n; build {}\n",
        env!("HALLJOY_VERSION")
    );
    // Exercise multiple read chunks including the final short chunk.
    for n in 0..1543 {
        text.push_str(&format!("; カーブ {n:05} ♫\n"));
    }
    text.into_bytes()
}

fn run(mode: i32) -> i32 {
    let ctx = egui::Context::default();
    let data = (mode == 0).then(|| ("HallJoy", payload()));
    let Ok(mut picker) = Picker::new(data) else {
        return 2;
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match picker.poll(&ctx) {
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(8)),
            Ok(Some(Outcome::Exported)) if mode == 0 => return 0,
            Ok(Some(Outcome::Imported { name, data })) if mode == 1 => {
                if !name.starts_with("HallJoy") {
                    return 3;
                }
                return if data == payload() { 0 } else { 4 };
            }
            Err(e) if mode == 2 && e.kind() == io::ErrorKind::InvalidData => return 0,
            Err(e) if mode == 3 && e.kind() == io::ErrorKind::PermissionDenied => return 0,
            Ok(Some(Outcome::Cancelled)) if mode == 4 => return 0,
            Err(_) => return 5,
            Ok(None) => return 6,
            _ => return 7,
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_halljoy_tests_HallJoyChecks_checkTransfer(
    mut unowned: EnvUnowned<'_>,
    _class: JClass<'_>,
    activity: JObject<'_>,
    mode: i32,
) -> i32 {
    unowned
        .with_env(|env| -> Jni<i32> {
            let session = host::Session {
                vm: env.get_java_vm()?,
                activity: env.new_global_ref(&activity)?,
            };
            {
                let mut active = host::ACTIVE.lock().unwrap();
                if active.is_some() {
                    return Ok(1);
                }
                *active = Some(session);
            }
            let result = std::thread::spawn(move || run(mode)).join().unwrap_or(8);
            *host::ACTIVE.lock().unwrap() = None;
            Ok(result)
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}
