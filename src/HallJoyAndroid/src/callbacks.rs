//! Callback registration belongs to a single activity. For input Java posts a
//! wake-up. The Rust frame drains the bounded queue on the native thread.
use crate::host::with_activity;
use android_activity::{AndroidApp, AndroidAppWaker};
use jni::{
    EnvUnowned, NativeMethod, jni_sig, jni_str,
    objects::{JObject, JString, JValue},
};
use std::{
    io,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

static READY: AtomicBool = AtomicBool::new(false);
static WAKE: Mutex<Option<AndroidAppWaker>> = Mutex::new(None);

extern "system" fn wake(_: EnvUnowned<'_>, _: JObject<'_>) {
    READY.store(true, Ordering::Release);
    if let Some(waker) = WAKE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        waker.wake();
    }
}

// Equivalent to the desktop's --halljoy-require-full-catalog check. Only
// instrumentation calls it. This reads compiled data, never a USB device,
// user profile or framework object. Do not unwind across the JNI boundary.
extern "system" fn verify_catalog(_: EnvUnowned<'_>, _: JObject<'_>) -> jni::sys::jboolean {
    match std::panic::catch_unwind(crate::platform::release_catalog::full) {
        Ok(Ok(())) => jni::sys::JNI_TRUE,
        _ => jni::sys::JNI_FALSE,
    }
}

pub struct Bridge;
impl Bridge {
    pub fn start(app: &AndroidApp) -> io::Result<Self> {
        let guard = Self;
        *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(app.create_waker());
        with_activity(|env, act| {
            let class = env.get_object_class(act)?;
            // SAFETY: Both HallJoyActivity instance methods take no Java
            // arguments. Their signatures match the process-static functions
            // below, including the JNI boolean return of verifyCatalog.
            unsafe {
                env.register_native_methods(
                    &class,
                    &[
                        NativeMethod::from_raw_parts(
                            jni_str!("wakeNative"),
                            jni_str!("()V"),
                            wake as *mut std::ffi::c_void,
                        ),
                        NativeMethod::from_raw_parts(
                            jni_str!("verifyCatalog"),
                            jni_str!("()Z"),
                            verify_catalog as *mut std::ffi::c_void,
                        ),
                    ],
                )?;
            }
            env.call_method(act, jni_str!("startInput"), jni_sig!("()V"), &[])?;
            Ok(())
        })?;
        Ok(guard)
    }

    pub fn pending(&self) -> bool {
        READY.load(Ordering::Acquire)
    }

    pub fn drain(&self) -> io::Result<Vec<String>> {
        if !READY.swap(false, Ordering::AcqRel) {
            return Ok(Vec::new());
        }
        with_activity(|env, act| {
            let mut messages = Vec::new();
            for _ in 0..128 {
                let item =
                    env.with_local_frame(4, |env| -> jni::errors::Result<Option<String>> {
                        let value = env
                            .call_method(
                                act,
                                jni_str!("nextEvent"),
                                jni_sig!("()Ljava/lang/String;"),
                                &[],
                            )?
                            .l()?;
                        if value.is_null() {
                            return Ok(None);
                        }
                        Ok(Some(JString::cast_local(env, value)?.try_to_string(env)?))
                    })?;
                let Some(message) = item else {
                    return Ok(messages);
                };
                messages.push(message);
            }
            // Yield to rendering even if the IME is producing more events.
            READY.store(true, Ordering::Release);
            Ok(messages)
        })
    }

    pub fn edit(&self, token: i32) -> io::Result<()> {
        with_activity(|env, act| {
            env.call_method(
                act,
                jni_str!("editText"),
                jni_sig!("(I)V"),
                &[JValue::Int(token)],
            )?;
            Ok(())
        })
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        READY.store(false, Ordering::Release);
    }
}
