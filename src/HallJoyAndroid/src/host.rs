//! Borrow the current activity only while android_main owns it.
//! One process may outlive several consecutive NativeActivity instances.
use android_activity::AndroidApp;
use jni::{Env, JavaVM, errors::Result as Jni, objects::JObject, refs::Global};
use std::{io, sync::Mutex};

static APP: Mutex<Option<AndroidApp>> = Mutex::new(None);

pub(crate) struct Session;
impl Session {
    pub fn new(app: AndroidApp) -> Option<Self> {
        let mut entry = APP.lock().ok()?;
        if entry.is_some() {
            return None;
        }
        *entry = Some(app);
        Some(Self)
    }
}
/// Only constant stage names and OS error categories belong in logcat.
pub(crate) fn stage(text: &str) {
    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(
            priority: i32,
            tag: *const std::ffi::c_char,
            message: *const std::ffi::c_char,
        ) -> i32;
    }
    if let Ok(value) = std::ffi::CString::new(text) {
        // SAFETY: Android copies both strings during this synchronous call.
        unsafe {
            __android_log_write(4, c"HallJoy".as_ptr(), value.as_ptr());
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        crate::devices::shutdown();
        *APP.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

pub(crate) fn app() -> io::Result<AndroidApp> {
    APP.lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .ok_or_else(|| io::ErrorKind::NotConnected.into())
}

pub(crate) fn with_activity<T>(
    f: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> Jni<T>,
) -> io::Result<T> {
    let app = app()?;
    let result: Jni<T> = JavaVM::singleton().and_then(|vm| {
        vm.attach_current_thread(|env| {
            let raw = app.activity_as_ptr() as jni::sys::jobject;
            // SAFETY: this reference is borrowed from the cloned AndroidApp. It
            // is not a local ref and we do not release the runtime's global ref.
            let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
            // Bound local references even when this is the long-lived render
            // thread or when many MIDI messages are sent in the same tick.
            let result = env.with_local_frame(48, |env| f(env, &activity));
            if env.exception_check() {
                env.exception_clear();
                return Err(jni::errors::Error::JavaException);
            }
            result
        })
    });
    result.map_err(|_| io::Error::other("Android service call failed"))
}

/// AConfiguration_getLanguage alone strips the region and script. Read the
/// current app configuration so zh-Hans, zh-Hant and ordered alternatives
/// pass through the same language policy as the desktop.
pub(crate) fn preferred_languages() -> String {
    use jni::{jni_sig, jni_str, objects::JString};
    with_activity(|env, activity| {
        let resources = env
            .call_method(
                activity,
                jni_str!("getResources"),
                jni_sig!("()Landroid/content/res/Resources;"),
                &[],
            )?
            .l()?;
        let config = env
            .call_method(
                &resources,
                jni_str!("getConfiguration"),
                jni_sig!("()Landroid/content/res/Configuration;"),
                &[],
            )?
            .l()?;
        let locales = env
            .call_method(
                &config,
                jni_str!("getLocales"),
                jni_sig!("()Landroid/os/LocaleList;"),
                &[],
            )?
            .l()?;
        let tags = env
            .call_method(
                &locales,
                jni_str!("toLanguageTags"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        JString::cast_local(env, tags)?.try_to_string(env)
    })
    .unwrap_or_else(|_| {
        app()
            .ok()
            .and_then(|a| a.config().language())
            .unwrap_or_default()
    })
}
