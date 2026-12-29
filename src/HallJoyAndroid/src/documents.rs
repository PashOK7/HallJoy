//! Document ownership stays with the system picker. Hold its transient
//! content grant only long enough for the one operation the user requested.
use crate::host::with_activity;
use jni::{
    Env,
    errors::Result as Jni,
    jni_sig, jni_str,
    objects::{JObject, JString, JValue},
    refs::Global,
};
use std::{io, sync::mpsc, time::Duration};

const MAX_PROFILE: usize = 1024 * 1024;
type Object = Global<JObject<'static>>;

pub enum Outcome {
    Exported,
    Imported { name: String, data: Vec<u8> },
    Cancelled,
}

pub struct Picker {
    request: Object,
    export: Option<Vec<u8>>,
    pub(crate) log: bool,
    waiting: Option<mpsc::Receiver<io::Result<Outcome>>>,
}

impl Picker {
    pub fn new(export: Option<(&str, Vec<u8>)>) -> io::Result<Self> {
        if export
            .as_ref()
            .is_some_and(|(_, data)| data.is_empty() || data.len() > MAX_PROFILE)
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let title = export.as_ref().map(|(name, _)| format!("{name}.hjprofile")).unwrap_or_default();
        Self::start(&title, export.map(|(_, bytes)| bytes), false)
    }

    pub(crate) fn save_log(bytes: Vec<u8>) -> io::Result<Self> {
        // Already bounded by the diagnostics worker. Do not truncate a
        // controller trace at the separate import limit for profiles.
        Self::start("HallJoy.log", Some(bytes), true)
    }

    fn start(name: &str, export: Option<Vec<u8>>, log: bool) -> io::Result<Self> {
        let request = with_activity(|env, act| {
            let title = env.new_string(name)?;
            let reply = env
                .call_method(
                    act,
                    jni_str!("selectDocument"),
                    jni_sig!(
                        "(Ljava/lang/String;)Lorg/halljoy/android/HallJoyActivity$DocumentRequest;"
                    ),
                    &[JValue::Object(&title)],
                )?
                .l()?;
            env.new_global_ref(&reply)
        })?;
        Ok(Self {
            request,
            export,
            log,
            waiting: None,
        })
    }

    pub fn poll(&mut self, ctx: &egui::Context) -> io::Result<Option<Outcome>> {
        if let Some(rx) = &self.waiting {
            return match rx.try_recv() {
                Ok(outcome) => outcome.map(Some),
                Err(mpsc::TryRecvError::Disconnected) => Err(io::ErrorKind::BrokenPipe.into()),
                Err(mpsc::TryRecvError::Empty) => Ok(None),
            };
        }
        let (ready, failed, uri) = with_activity(|env, _| {
            let ready = env
                .get_field(&self.request, jni_str!("ready"), jni_sig!("Z"))?
                .z()?;
            if !ready {
                return Ok((false, false, None));
            }
            let failed = env
                .get_field(&self.request, jni_str!("failed"), jni_sig!("Z"))?
                .z()?;
            let uri = env
                .get_field(
                    &self.request,
                    jni_str!("uri"),
                    jni_sig!("Landroid/net/Uri;"),
                )?
                .l()?;
            Ok((
                true,
                failed,
                if uri.is_null() {
                    None
                } else {
                    Some(env.new_global_ref(&uri)?)
                },
            ))
        })?;
        if !ready {
            ctx.request_repaint_after(Duration::from_millis(100));
            return Ok(None);
        }
        if failed {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let Some(uri) = uri else {
            return Ok(Some(Outcome::Cancelled));
        };
        let export = self.export.take();
        let wake = ctx.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("halljoy-document".into())
            .spawn(move || {
                let _ = tx.send(transfer(&uri, export.as_deref()));
                wake.request_repaint();
            })?;
        self.waiting = Some(rx);
        Ok(None)
    }
}

fn read_profile(env: &mut Env<'_>, stream: &JObject<'_>) -> Jni<Option<Vec<u8>>> {
    let mut buffer = vec![0i8; 16 * 1024];
    let array = env.new_byte_array(buffer.len())?;
    let mut data = Vec::new();
    loop {
        let n = env
            .call_method(
                stream,
                jni_str!("read"),
                jni_sig!("([B)I"),
                &[JValue::Object(&array)],
            )?
            .i()?;
        if n == -1 {
            return Ok((!data.is_empty()).then_some(data));
        }
        if n <= 0 || n as usize > buffer.len() || data.len() + n as usize > MAX_PROFILE {
            return Ok(None);
        }
        let part = &mut buffer[..n as usize];
        array.get_region(env, 0, part)?;
        data.extend(part.iter().map(|&v| v as u8));
    }
}

// DISPLAY_NAME is a suggestion, never a filesystem path. The shared
// profile code validates the stem before allowing a new profile.
fn display_name(env: &mut Env<'_>, resolver: &JObject<'_>, uri: &JObject<'_>) -> Jni<String> {
    let class = env.find_class(jni_str!("java/lang/String"))?;
    let column = env.new_string("_display_name")?;
    let columns = env.new_object_array(1, class, &column)?;
    let null = JObject::null();
    let cursor=env.call_method(resolver,jni_str!("query"),
        jni_sig!("(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;"),
        &[JValue::Object(uri),JValue::Object(&columns),JValue::Object(&null),JValue::Object(&null),JValue::Object(&null)])?.l()?;
    if cursor.is_null() {
        return Ok(String::new());
    }
    let result = (|| -> Jni<String> {
        if !env
            .call_method(&cursor, jni_str!("moveToFirst"), jni_sig!("()Z"), &[])?
            .z()?
        {
            return Ok(String::new());
        }
        let value = env
            .call_method(
                &cursor,
                jni_str!("getString"),
                jni_sig!("(I)Ljava/lang/String;"),
                &[JValue::Int(0)],
            )?
            .l()?;
        if value.is_null() {
            return Ok(String::new());
        }
        let name = JString::cast_local(env, value)?.try_to_string(env)?;
        Ok(
            if name.len() <= 255
                && !name.contains(['\\', '/'])
                && !name.chars().any(|c| c.is_control())
            {
                name
            } else {
                String::new()
            },
        )
    })();
    if env.exception_check() {
        env.exception_clear();
    }
    env.call_method(&cursor, jni_str!("close"), jni_sig!("()V"), &[])?;
    result
}

fn transfer(uri: &Object, export: Option<&[u8]>) -> io::Result<Outcome> {
    with_activity(|env, act| {
        let resolver = env
            .call_method(
                act,
                jni_str!("getContentResolver"),
                jni_sig!("()Landroid/content/ContentResolver;"),
                &[],
            )?
            .l()?;
        let name = if export.is_none() {
            let name = display_name(env, &resolver, uri).unwrap_or_default();
            if env.exception_check() {
                env.exception_clear();
            }
            name
        } else {
            String::new()
        };
        let stream = if export.is_some() {
            let mode = env.new_string("wt")?;
            env.call_method(
                &resolver,
                jni_str!("openOutputStream"),
                jni_sig!("(Landroid/net/Uri;Ljava/lang/String;)Ljava/io/OutputStream;"),
                &[JValue::Object(uri), JValue::Object(&mode)],
            )?
            .l()?
        } else {
            env.call_method(
                &resolver,
                jni_str!("openInputStream"),
                jni_sig!("(Landroid/net/Uri;)Ljava/io/InputStream;"),
                &[JValue::Object(uri)],
            )?
            .l()?
        };
        if stream.is_null() {
            return Ok(None);
        }
        let result = (|| -> Jni<Option<Outcome>> {
            if let Some(bytes) = export {
                let array = env.byte_array_from_slice(bytes)?;
                env.call_method(
                    &stream,
                    jni_str!("write"),
                    jni_sig!("([B)V"),
                    &[JValue::Object(&array)],
                )?;
                env.call_method(&stream, jni_str!("flush"), jni_sig!("()V"), &[])?;
                Ok(Some(Outcome::Exported))
            } else {
                Ok(read_profile(env, &stream)?.map(|data| Outcome::Imported { name, data }))
            }
        })();
        if env.exception_check() {
            env.exception_clear();
        }
        env.call_method(&stream, jni_str!("close"), jni_sig!("()V"), &[])?;
        result
    })?
    .ok_or_else(|| io::ErrorKind::InvalidData.into())
}
