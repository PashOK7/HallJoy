//! Passive route hints are scoped to one attachment. Neither a digital press
//! nor the presence of a vendor interface ever becomes a travel sample.
use std::{
    path::Path,
    sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}},
    time::{Duration, Instant},
};
#[cfg(target_os = "linux")]
use evdev::{Device, EventSummary};
#[cfg(not(target_os = "linux"))]
use super::hid_host::DigitalDevice as Device;
use halljoy_mapping::nuphy;

pub(crate) const UNSTABLE: &str = "Another app may be interfering. Close keyboard configuration apps and browser configurator tabs, then try again. Keep software required for analog input running. If this continues, check the USB connection.";
pub(crate) const GAMEPAD: &str = "HallJoy is not receiving analog key travel from this keyboard. Turn off Virtual Gamepad in NuPhy IO and reconnect the keyboard.";
pub(crate) const DRIVER: &str = "Razer detected. Press a key. HallJoy needs an active analog stream and leaves the keyboard mode unchanged.";

pub(super) enum Watch {
    Driver(Instant),
    Gamepad {
        travel: Arc<AtomicBool>,
        inputs: Vec<Device>,
        retry: Instant,
        pressed: Option<Instant>,
    },
}

#[cfg(not(target_os = "linux"))]
fn keyboards(usb: &Path) -> Vec<Device> {
    super::hid_host::digital_keyboards_on(usb, |n| matches!(n, Some(1 | 3))).unwrap_or_default()
}

#[cfg(not(target_os = "linux"))]
fn press_seen(input: &mut Device) -> bool { input.press_seen() }

#[cfg(target_os = "linux")]
fn keyboards(usb: &Path) -> Vec<Device> {
    super::vendor::digital_keyboards_on(usb, |path| {
        // Only MI_01/MI_03 of this exact USB parent qualify. Do not listen to
        // the controller (MI_00), receivers or other attached keyboards.
        let Some(child) = path.strip_prefix(usb).ok().and_then(|p| p.iter().next()) else {
            return false;
        };
        matches!(super::hidraw::hex(&usb.join(child).join("bInterfaceNumber")), Some(1 | 3))
    }).unwrap_or_default().into_iter()
        .filter(|input| input.set_nonblocking(true).is_ok())
        .collect()
}

#[cfg(target_os = "linux")]
fn press_seen(input: &mut Device) -> bool {
    if let Ok(mut events) = input.fetch_events()
        && events.any(|e| matches!(e.destructure(), EventSummary::Key(_, _, 1)))
    {
        return true;
    }
    // A held key can predate our fd or be grabbed by the input filter.
    input.get_key_state().is_ok_and(|keys| keys.iter().next().is_some())
}

impl Watch {
    pub(super) fn gamepad() -> Self {
        Self::Gamepad {
            travel: Arc::new(AtomicBool::new(false)),
            inputs: Vec::new(),
            retry: Instant::now(),
            pressed: None,
        }
    }

    pub(super) fn observer(&self) -> Option<Arc<AtomicBool>> {
        match self {
            Self::Gamepad { travel, .. } => Some(Arc::clone(travel)),
            Self::Driver(_) => None,
        }
    }

    pub(super) fn warning(&mut self, usb: &Path, proved: bool, now: Instant) -> Option<&'static str> {
        match self {
            Self::Driver(started) => {
                (!proved && now.saturating_duration_since(*started) >= Duration::from_secs(2))
                    .then_some(DRIVER)
            }
            Self::Gamepad { travel, inputs, retry, pressed } => {
                if travel.load(Relaxed) {
                    inputs.clear();
                    return None;
                }
                if pressed.is_none() {
                    if inputs.is_empty() && now >= *retry {
                        *inputs = keyboards(usb);
                        *retry = now + Duration::from_secs(2);
                    }
                    if inputs.iter_mut().any(press_seen) {
                        *pressed = Some(now);
                        inputs.clear();
                    }
                }
                // Give an independently scheduled analog packet time to arrive.
                let waiting = pressed.is_some_and(|t|
                    now.saturating_duration_since(t) >= Duration::from_millis(250));
                nuphy::missing_travel(true, travel.load(Relaxed), waiting).then_some(GAMEPAD)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_press_is_local_to_this_attachment_and_positive_motion_clears_the_hint() {
        let start = Instant::now();
        let usb = Path::new("/no-device");
        let empty = |pressed| Watch::Gamepad {
            travel: Arc::new(AtomicBool::new(false)),
            inputs: Vec::new(), retry: start + Duration::from_secs(60), pressed,
        };
        let mut a = empty(Some(start));
        let mut b = empty(None);
        let later = start + Duration::from_secs(2);
        assert!(a.warning(usb, false, start).is_none());
        assert_eq!(a.warning(usb, true, later), Some(GAMEPAD));
        assert!(b.warning(usb, false, later).is_none());
        a.observer().unwrap().store(true, Relaxed);
        assert!(a.warning(usb, true, later).is_none());
        let mut stream = Watch::Driver(start);
        assert!(stream.warning(usb, false, start).is_none());
        assert_eq!(stream.warning(usb, false, later), Some(DRIVER));
        assert!(stream.warning(usb, true, later).is_none());
    }
}
