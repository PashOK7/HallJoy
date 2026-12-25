//! Android USB permission boundary. Neither a device path nor an intent
//! grants access. Only UsbManager.hasPermission followed by openDevice
//! supplies an authorized descriptor. All JNI calls run off the UI path.
use crate::{host, usb, usb_io};
use jni::{
    Env,
    errors::Result as Jni,
    jni_sig, jni_str,
    objects::{JByteArray, JObject, JString, JValue},
    refs::{Global, IntoAuto},
};
use std::{fs::File, io, os::fd::BorrowedFd, sync::Arc};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) struct Key {
    pub device: i32,
    pub id: (u16, u16),
}

#[derive(Clone)]
pub(crate) struct Handle {
    pub key: Key,
    pub name: String,
    pub maker: String,
    pub allowed: bool,
    object: Arc<Global<JObject<'static>>>,
}

fn manager<'a>(env: &mut Env<'a>, activity: &JObject<'_>) -> Jni<JObject<'a>> {
    let key = env.new_string("usb")?;
    env.call_method(
        activity,
        jni_str!("getSystemService"),
        jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
        &[JValue::Object(&key)],
    )?
    .l()
}

fn label(env: &mut Env<'_>, value: JObject<'_>) -> Jni<String> {
    if value.is_null() {
        return Ok(String::new());
    }
    let s = JString::cast_local(env, value)?.try_to_string(env)?;
    Ok(s.chars().filter(|c| !c.is_control()).take(256).collect())
}

macro_rules! number {
    ($env:ident,$obj:expr,$name:literal) => {
        $env.call_method($obj, jni_str!($name), jni_sig!("()I"), &[])?
            .i()?
    };
}

fn authorized(env: &mut Env<'_>, mgr: &JObject<'_>, object: &JObject<'_>) -> Jni<bool> {
    env.call_method(
        mgr,
        jni_str!("hasPermission"),
        jni_sig!("(Landroid/hardware/usb/UsbDevice;)Z"),
        &[JValue::Object(object)],
    )?
    .z()
}

fn inspect(env: &mut Env<'_>, mgr: &JObject<'_>, object: &JObject<'_>) -> Jni<Option<Handle>> {
    let device = number!(env, object, "getDeviceId");
    let vid = number!(env, object, "getVendorId");
    let pid = number!(env, object, "getProductId");
    if device < 0 || !(1..=65535).contains(&vid) || !(0..=65535).contains(&pid) {
        return Ok(None);
    }
    let mut can_open = false;
    for i in 0..number!(env, object, "getInterfaceCount").min(256) {
        let interface = env
            .call_method(
                object,
                jni_str!("getInterface"),
                jni_sig!("(I)Landroid/hardware/usb/UsbInterface;"),
                &[JValue::Int(i)],
            )?
            .l()?;
        let interface = interface.auto();
        if number!(env, &interface, "getInterfaceClass") == 3
            && number!(env, &interface, "getInterfaceSubclass") == 0
            && number!(env, &interface, "getInterfaceProtocol") == 0
            && number!(env, &interface, "getAlternateSetting") == 0
        {
            can_open = true;
            break;
        }
    }
    if !can_open {
        return Ok(None);
    }
    let product = env
        .call_method(
            object,
            jni_str!("getProductName"),
            jni_sig!("()Ljava/lang/String;"),
            &[],
        )?
        .l()?;
    let maker = env
        .call_method(
            object,
            jni_str!("getManufacturerName"),
            jni_sig!("()Ljava/lang/String;"),
            &[],
        )?
        .l()?;
    Ok(Some(Handle {
        key: Key {
            device,
            id: (vid as u16, pid as u16),
        },
        name: label(env, product)?,
        maker: label(env, maker)?,
        allowed: authorized(env, mgr, object)?,
        object: Arc::new(env.new_global_ref(object)?),
    }))
}

pub(crate) fn list() -> io::Result<Vec<Handle>> {
    host::with_activity(|env, act| {
        let mgr = manager(env, act)?;
        let map = env
            .call_method(
                &mgr,
                jni_str!("getDeviceList"),
                jni_sig!("()Ljava/util/HashMap;"),
                &[],
            )?
            .l()?;
        let values = env
            .call_method(
                &map,
                jni_str!("values"),
                jni_sig!("()Ljava/util/Collection;"),
                &[],
            )?
            .l()?;
        let iter = env
            .call_method(
                &values,
                jni_str!("iterator"),
                jni_sig!("()Ljava/util/Iterator;"),
                &[],
            )?
            .l()?;
        let mut devices = vec![];
        while devices.len() < 256
            && env
                .call_method(&iter, jni_str!("hasNext"), jni_sig!("()Z"), &[])?
                .z()?
        {
            let item = env.with_local_frame(32, |env| {
                let obj = env
                    .call_method(
                        &iter,
                        jni_str!("next"),
                        jni_sig!("()Ljava/lang/Object;"),
                        &[],
                    )?
                    .l()?;
                inspect(env, &mgr, &obj)
            });
            match item {
                Ok(Some(item)) => devices.push(item),
                Ok(None) => {}
                Err(_) => {
                    if env.exception_check() {
                        env.exception_clear();
                    }
                }
            }
        }
        devices.sort_by_key(|d| d.key);
        Ok(devices)
    })
}

impl Handle {
    /// Called once per explicit request. On later scans authorization is
    /// checked directly, so an unsolicited broadcast cannot start a session.
    fn permission_reply<'a>(
        &self,
        env: &mut Env<'a>,
        act: &JObject<'_>,
        create: bool,
    ) -> Jni<JObject<'a>> {
        // ONE_SHOT and IMMUTABLE identify the token. NO_CREATE reads the
        // original pending operation without opening a second dialog.
        const ONE_SHOT: i32 = 0x40000000;
        const IMMUTABLE: i32 = 0x04000000;
        const CANCEL_CURRENT: i32 = 0x10000000;
        const NO_CREATE: i32 = 0x20000000;
        let flags = ONE_SHOT | IMMUTABLE | if create { CANCEL_CURRENT } else { NO_CREATE };
        let action = env.new_string("org.halljoy.android.USB_PERMISSION")?;
        let intent = env.new_object(
            jni_str!("android/content/Intent"),
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(&action)],
        )?;
        let package = env
            .call_method(
                act,
                jni_str!("getPackageName"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        env.call_method(
            &intent,
            jni_str!("setPackage"),
            jni_sig!("(Ljava/lang/String;)Landroid/content/Intent;"),
            &[JValue::Object(&package)],
        )?;
        env.call_static_method(
            jni_str!("android/app/PendingIntent"),
            jni_str!("getBroadcast"),
            jni_sig!(
                "(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;"
            ),
            &[
                JValue::Object(act),
                JValue::Int(self.key.device),
                JValue::Object(&intent),
                JValue::Int(flags),
            ],
        )?
        .l()
    }

    /// The one-shot token is consumed on both grant and denial. A reply
    /// racing the inventory must never be treated as an access grant. Ask
    /// Android again and only open from an authorized inventory entry.
    pub fn waiting_or_granted(&self) -> io::Result<bool> {
        host::with_activity(|env, act| {
            if !self.permission_reply(env, act, false)?.is_null() {
                return Ok(true);
            }
            let mgr = manager(env, act)?;
            authorized(env, &mgr, self.object.as_obj())
        })
    }

    pub fn request(&self) -> io::Result<()> {
        host::with_activity(|env, act| {
            let mgr = manager(env, act)?;
            let device = self.object.as_obj();
            if authorized(env, &mgr, device)? {
                return Ok(());
            }
            let reply = self.permission_reply(env, act, true)?;
            env.call_method(
                &mgr,
                jni_str!("requestPermission"),
                jni_sig!("(Landroid/hardware/usb/UsbDevice;Landroid/app/PendingIntent;)V"),
                &[JValue::Object(device), JValue::Object(&reply)],
            )?;
            Ok(())
        })
    }

    pub fn serial(&self) -> io::Result<String> {
        host::with_activity(|env, act| {
            let mgr = manager(env, act)?;
            if !authorized(env, &mgr, self.object.as_obj())? {
                return Ok(String::new());
            }
            let serial = env
                .call_method(
                    self.object.as_obj(),
                    jni_str!("getSerialNumber"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            label(env, serial)
        })
    }

    pub fn open(&self) -> io::Result<(File, usb::Device)> {
        let (file,raw)=host::with_activity(|env,act|{
            let mgr=manager(env,act)?;
            let object=self.object.as_obj();
            if !authorized(env,&mgr,object)? {return Ok(None);}
            let connection=env.call_method(&mgr,jni_str!("openDevice"),
                jni_sig!("(Landroid/hardware/usb/UsbDevice;)Landroid/hardware/usb/UsbDeviceConnection;"),
                &[JValue::Object(object)])?.l()?;
            if connection.is_null(){return Ok(None);}
            let result=(||->Jni<Option<(File,Vec<u8>)>>{
                let fd=number!(env,&connection,"getFileDescriptor");
                if fd<0{return Ok(None);}
                let data=env.call_method(&connection,jni_str!("getRawDescriptors"),jni_sig!("()[B"),&[])?.l()?;
                if data.is_null(){return Ok(None);}
                let array=JByteArray::cast_local(env,data)?;
                let raw=env.convert_byte_array(&array)?;
                // SAFETY: the connection is local, open and unshared here.
                // Clone before closing. No raw fd survives the JNI frame.
                let borrowed=unsafe{BorrowedFd::borrow_raw(fd)};
                Ok(borrowed.try_clone_to_owned().ok().map(|fd|(File::from(fd),raw)))
            })();
            if env.exception_check(){env.exception_clear();}
            env.call_method(&connection,jni_str!("close"),jni_sig!("()V"),&[])?;
            result
        })?.ok_or(io::ErrorKind::PermissionDenied)?;
        let config = usb_io::configuration(&file)?;
        let spec =
            usb::Device::from_raw(&raw, config, self.key.id).ok_or(io::ErrorKind::InvalidData)?;
        Ok((file, spec))
    }
}
