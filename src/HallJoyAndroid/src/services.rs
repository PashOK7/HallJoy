//! Android UI service boundaries. Only use the clipboard for explicit
//! copy/paste actions and never pass files or profiles to a web intent.
use crate::host::with_activity;
use jni::{
    jni_sig, jni_str,
    objects::{JObject, JString, JValue},
};
use std::io;

pub fn identity(device: i32) -> Option<(u16, u16)> {
    if device <= 0 {
        return None;
    }
    with_activity(|env, _| {
        let obj = env
            .call_static_method(
                jni_str!("android/view/InputDevice"),
                jni_str!("getDevice"),
                jni_sig!("(I)Landroid/view/InputDevice;"),
                &[JValue::Int(device)],
            )?
            .l()?;
        if obj.is_null()
            || !env
                .call_method(&obj, jni_str!("isExternal"), jni_sig!("()Z"), &[])?
                .z()?
        {
            return Ok(None);
        }
        let vid = env
            .call_method(&obj, jni_str!("getVendorId"), jni_sig!("()I"), &[])?
            .i()?;
        let pid = env
            .call_method(&obj, jni_str!("getProductId"), jni_sig!("()I"), &[])?
            .i()?;
        Ok(((1..=0xffff).contains(&vid) && (1..=0xffff).contains(&pid))
            .then_some((vid as u16, pid as u16)))
    })
    .ok()
    .flatten()
}

pub fn finish() -> io::Result<()> {
    with_activity(|env, act| {
        env.call_method(act, jni_str!("finish"), jni_sig!("()V"), &[])?;
        Ok(())
    })
}
pub fn url(text: &str) -> io::Result<()> {
    let overlay = text
        .strip_prefix("http://127.0.0.1:")
        .and_then(|s| s.strip_suffix('/'))
        .is_some_and(|p| {
            p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u16>().is_ok_and(|v| v > 0)
        });
    if !(text.starts_with("https://") || overlay)
        || text.len() > 2048
        || text.chars().any(|c| c.is_control())
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    with_activity(|env, act| {
        let action = env.new_string("android.intent.action.VIEW")?;
        let address = env.new_string(text)?;
        let uri = env
            .call_static_method(
                jni_str!("android/net/Uri"),
                jni_str!("parse"),
                jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
                &[JValue::Object(&address)],
            )?
            .l()?;
        let intent = env.new_object(
            jni_str!("android/content/Intent"),
            jni_sig!("(Ljava/lang/String;Landroid/net/Uri;)V"),
            &[JValue::Object(&action), JValue::Object(&uri)],
        )?;
        env.call_method(
            act,
            jni_str!("startActivity"),
            jni_sig!("(Landroid/content/Intent;)V"),
            &[JValue::Object(&intent)],
        )?;
        Ok(())
    })
}
fn clipboard<'a>(env: &mut jni::Env<'a>, act: &JObject<'_>) -> jni::errors::Result<JObject<'a>> {
    let key = env.new_string("clipboard")?;
    env.call_method(
        act,
        jni_str!("getSystemService"),
        jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
        &[JValue::Object(&key)],
    )?
    .l()
}
pub fn copy(text: &str) -> io::Result<()> {
    if text.len() > 300_000 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    with_activity(|env, act| {
        let mgr = clipboard(env, act)?;
        let label = env.new_string("HallJoy")?;
        let text = env.new_string(text)?;
        let data = env
            .call_static_method(
                jni_str!("android/content/ClipData"),
                jni_str!("newPlainText"),
                jni_sig!(
                    "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;"
                ),
                &[JValue::Object(&label), JValue::Object(&text)],
            )?
            .l()?;
        env.call_method(
            mgr,
            jni_str!("setPrimaryClip"),
            jni_sig!("(Landroid/content/ClipData;)V"),
            &[JValue::Object(&data)],
        )?;
        Ok(())
    })
}
pub fn paste() -> Option<String> {
    with_activity(|env, act| {
        let mgr = clipboard(env, act)?;
        let data = env
            .call_method(
                mgr,
                jni_str!("getPrimaryClip"),
                jni_sig!("()Landroid/content/ClipData;"),
                &[],
            )?
            .l()?;
        if data.is_null()
            || env
                .call_method(&data, jni_str!("getItemCount"), jni_sig!("()I"), &[])?
                .i()?
                <= 0
        {
            return Ok(None);
        }
        let item = env
            .call_method(
                data,
                jni_str!("getItemAt"),
                jni_sig!("(I)Landroid/content/ClipData$Item;"),
                &[JValue::Int(0)],
            )?
            .l()?;
        let seq = env
            .call_method(
                item,
                jni_str!("getText"),
                jni_sig!("()Ljava/lang/CharSequence;"),
                &[],
            )?
            .l()?;
        if seq.is_null() {
            return Ok(None);
        }
        let text = env
            .call_method(
                seq,
                jni_str!("toString"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        Ok(Some(JString::cast_local(env, text)?.try_to_string(env)?))
    })
    .ok()
    .flatten()
    .filter(|s| s.len() <= 300_000)
}
