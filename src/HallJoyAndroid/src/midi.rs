//! Android MIDI 1.0 destinations. The common worker handles note lifetime,
//! backpressure, late attacks and releases. OS calls never run in the mixer.
use super::{Destination, Endpoint, Status};
use crate::host::with_activity;
use jni::{
    Env,
    errors::Result as Jni,
    jni_sig, jni_str,
    objects::{JObject, JObjectArray, JString, JValue},
    refs::Global,
};
use std::time::{Duration, Instant};
#[path = "midi_names.rs"]
mod names;

pub(crate) const PREFERENCE: &str = "AndroidMidiOutput";
pub(crate) const VIRTUAL: &str = "HallJoy (Android MIDI)";
type Object = Global<JObject<'static>>;

fn property(env: &mut Env<'_>, bundle: &JObject<'_>, key: &str) -> Jni<String> {
    let key = env.new_string(key)?;
    let value = env
        .call_method(
            bundle,
            jni_str!("getString"),
            jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
            &[JValue::Object(&key)],
        )?
        .l()?;
    if value.is_null() {
        return Ok(String::new());
    }
    Ok(JString::cast_local(env, value)?
        .try_to_string(env)?
        .chars()
        .filter(|v| !v.is_control())
        .take(257)
        .collect())
}

struct Selected {
    object: Object,
    device: i32,
    port: i32,
}

fn ports(
    env: &mut Env<'_>,
    manager: &JObject<'_>,
    target: &Destination,
) -> Jni<(Vec<Endpoint>, Option<Selected>)> {
    let devices = env
        .call_method(
            manager,
            jni_str!("getDevices"),
            jni_sig!("()[Landroid/media/midi/MidiDeviceInfo;"),
            &[],
        )?
        .l()?;
    let devices = JObjectArray::<JObject>::cast_local(env, devices)?;
    let count = devices.len(env)?;
    let mut list = Vec::new();
    let mut matching = None;
    let mut ambiguous = count > 256;
    for index in 0..count.min(256) {
        env.with_local_frame(24, |env| -> Jni<()> {
            let info = devices.get_element(env, index)?;
            let inputs = env
                .call_method(&info, jni_str!("getInputPortCount"), jni_sig!("()I"), &[])?
                .i()?;
            if !(1..=256).contains(&inputs) {
                return Ok(());
            }
            let device = env
                .call_method(&info, jni_str!("getId"), jni_sig!("()I"), &[])?
                .i()?;
            let kind = env
                .call_method(&info, jni_str!("getType"), jni_sig!("()I"), &[])?
                .i()?;
            let bundle = env
                .call_method(
                    &info,
                    jni_str!("getProperties"),
                    jni_sig!("()Landroid/os/Bundle;"),
                    &[],
                )?
                .l()?;
            let manufacturer = property(env, &bundle, "manufacturer")?;
            let product = property(env, &bundle, "product")?;
            let name = property(env, &bundle, "name")?;
            let text = if name.trim().is_empty() {
                product.trim()
            } else {
                name.trim()
            };
            for port in 0..inputs {
                if list.len() >= 1024 {
                    ambiguous = true;
                    break;
                }
                let Some(id) = names::identity(kind, &manufacturer, &product, &name, port) else {
                    continue;
                };
                let label = if inputs == 1 {
                    text.to_owned()
                } else {
                    format!("{text} / {}", port + 1)
                };
                if matches!(target,Destination::Named(want) if *want==id) {
                    let selected = Selected {
                        object: env.new_global_ref(&info)?,
                        device,
                        port,
                    };
                    ambiguous |= matching.replace(selected).is_some();
                }
                list.push(Endpoint {
                    id,
                    label,
                    ambiguous: false,
                });
            }
            Ok(())
        })?;
    }
    Ok((list, if ambiguous { None } else { matching }))
}
fn close(object: &Object) {
    let _ = with_activity(|env, _| {
        env.call_method(object, jni_str!("close"), jni_sig!("()V"), &[])?;
        Ok(())
    });
}
struct Subscription {
    pending: Object,
    device: i32,
    port: i32,
    since: Instant,
    receiver: Option<Object>,
}
impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(port) = self.receiver.take() {
            close(&port);
        }
        close(&self.pending);
    }
}
impl Subscription {
    fn complete(&mut self) -> Result<bool, ()> {
        if self.receiver.is_some() {
            return Ok(true);
        }
        let result = with_activity(|env, _| {
            if !env
                .get_field(&self.pending, jni_str!("complete"), jni_sig!("Z"))?
                .z()?
            {
                return Ok(None);
            }
            let device = env
                .get_field(
                    &self.pending,
                    jni_str!("device"),
                    jni_sig!("Landroid/media/midi/MidiDevice;"),
                )?
                .l()?;
            if device.is_null() {
                return Ok(Some(None));
            }
            let input = env
                .call_method(
                    &device,
                    jni_str!("openInputPort"),
                    jni_sig!("(I)Landroid/media/midi/MidiInputPort;"),
                    &[JValue::Int(self.port)],
                )?
                .l()?;
            Ok(Some(if input.is_null() {
                None
            } else {
                Some(env.new_global_ref(&input)?)
            }))
        });
        match result {
            Ok(Some(Some(receiver))) => {
                self.receiver = Some(receiver);
                Ok(true)
            }
            Ok(None) if self.since.elapsed() < Duration::from_secs(8) => Ok(false),
            _ => Err(()),
        }
    }
}

pub(super) struct Port {
    manager: Object,
    selected: Option<Subscription>,
    source: Option<Object>,
    checked: Instant,
    gap: bool,
}
impl Port {
    pub(super) fn open(_target: &Destination) -> Option<Self> {
        let manager = with_activity(|env, act| {
            let name = env.new_string("midi")?;
            let manager = env
                .call_method(
                    act,
                    jni_str!("getSystemService"),
                    jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                    &[JValue::Object(&name)],
                )?
                .l()?;
            if manager.is_null() {
                return Ok(None);
            }
            Ok(Some(env.new_global_ref(&manager)?))
        })
        .ok()??;
        Some(Self {
            manager,
            selected: None,
            source: None,
            checked: Instant::now(),
            gap: false,
        })
    }
    pub(super) fn refresh(&mut self, target: &Destination) -> Option<Vec<Endpoint>> {
        self.checked = Instant::now();
        let Ok((list, selected)) = with_activity(|env, _| ports(env, &self.manager, target)) else {
            self.selected = None;
            return Some(vec![]);
        };
        if let Some(link) = &self.selected {
            if selected
                .as_ref()
                .is_some_and(|s| s.device == link.device && s.port == link.port)
            {
                return Some(list);
            }
            self.selected = None;
            self.gap = true;
            return Some(list);
        }
        if let Some(selected) = selected {
            self.selected=with_activity(|env,act|{
                let call=env.call_method(act,jni_str!("openMidi"),
                    jni_sig!("(Landroid/media/midi/MidiManager;Landroid/media/midi/MidiDeviceInfo;)Lorg/halljoy/android/HallJoyActivity$PortRequest;"),
                    &[JValue::Object(&self.manager),JValue::Object(&selected.object)])?.l()?;
                Ok(Subscription{pending:env.new_global_ref(&call)?,device:selected.device,port:selected.port,
                    since:Instant::now(),receiver:None})
            }).ok();
        }
        Some(list)
    }
    pub(super) fn status(&mut self, target: &Destination) -> Status {
        match target {
            Destination::Virtual => {
                let Ok((source, changed)) = with_activity(|env, act| {
                    let receiver = env
                        .call_method(
                            act,
                            jni_str!("virtualSource"),
                            jni_sig!("()Landroid/media/midi/MidiReceiver;"),
                            &[],
                        )?
                        .l()?;
                    if receiver.is_null() {
                        return Ok((None, false));
                    }
                    let changed = if let Some(old) = &self.source {
                        !env.is_same_object(old, &receiver)?
                    } else {
                        false
                    };
                    Ok((Some(env.new_global_ref(&receiver)?), changed))
                }) else {
                    return Status::Unavailable;
                };
                self.source = source;
                if self.source.is_some() && !changed {
                    Status::Connected
                } else {
                    Status::Listening
                }
            }
            Destination::Monitor => Status::Monitor,
            Destination::Named(_) => {
                // A disconnected receiver may be silent. Query the OS on the
                // MIDI worker even when there are no notes and the UI is hidden.
                if self.selected.is_some() && self.checked.elapsed() >= Duration::from_secs(1) {
                    let _ = self.refresh(target);
                }
                if std::mem::take(&mut self.gap) {
                    return Status::Missing;
                }
                let Some(selected) = &mut self.selected else {
                    return Status::Missing;
                };
                match selected.complete() {
                    Ok(true) => Status::Connected,
                    Ok(false) => Status::Opening,
                    Err(_) => {
                        self.selected = None;
                        Status::Missing
                    }
                }
            }
        }
    }
    pub(super) fn send(&mut self, msg: u32) -> bool {
        if halljoy_mapping::midi_desktop::ump_note_or_control(msg).is_none() {
            return false;
        }
        let Some(receiver) = self
            .source
            .as_ref()
            .or_else(|| self.selected.as_ref()?.receiver.as_ref())
        else {
            return false;
        };
        let success = with_activity(|env, _| {
            let bytes = env.byte_array_from_slice(&msg.to_le_bytes()[..3])?;
            env.call_method(
                receiver,
                jni_str!("send"),
                jni_sig!("([BII)V"),
                &[JValue::Object(&bytes), JValue::Int(0), JValue::Int(3)],
            )?;
            Ok(())
        })
        .is_ok();
        if !success {
            self.selected = None;
            self.source = None;
        }
        success
    }
}
