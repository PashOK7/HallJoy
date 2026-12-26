//! Passive route hints are scoped to one attachment. Neither a digital press
//! nor the presence of a vendor interface ever becomes a travel sample.
use std::{
    path::Path,
    sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}},
    time::{Duration, Instant},
};
use super::hid_host::DigitalDevice as Device;
use halljoy_mapping::nuphy;

#[cfg(feature = "desktop")]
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

fn keyboards(usb: &Path) -> Vec<Device> {
    super::hid_host::digital_keyboards_on(usb, |n| matches!(n, Some(1 | 3))).unwrap_or_default()
}

fn press_seen(input: &mut Device) -> bool { input.press_seen() }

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
