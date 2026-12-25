//! Digital hints for verified physical USB parents only. Keyboard usages
//! never become analog movement. Keep transitions in memory until consumed.
use super::{Callback, File, Hid, inventory, status};
use core_foundation::{
    array::{CFArrayGetCount, CFArrayGetValueAtIndex},
    base::CFRelease,
};
use halljoy_mapping::KEY_COUNT;
use std::{
    ffi::c_void,
    io,
    path::Path,
    ptr,
    sync::Mutex,
    time::{Duration, Instant},
};

type Value = *const c_void;
type Changed = unsafe extern "C" fn(*mut c_void, i32, Hid, Value);
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDDeviceRegisterInputValueCallback(d: Hid, cb: Option<Changed>, ctx: *mut c_void);
    fn IOHIDDeviceCopyMatchingElements(
        d: Hid,
        filter: Value,
        options: u32,
    ) -> core_foundation::array::CFArrayRef;
    fn IOHIDDeviceGetValue(d: Hid, element: Value, out: *mut Value) -> i32;
    fn IOHIDValueGetElement(value: Value) -> Value;
    fn IOHIDValueGetTimeStamp(value: Value) -> u64;
    fn IOHIDValueGetIntegerValue(value: Value) -> isize;
    fn IOHIDElementGetUsagePage(element: Value) -> u32;
    fn IOHIDElementGetUsage(element: Value) -> u32;
    fn IOHIDElementGetType(element: Value) -> u32;
}

struct State {
    held: [u64; 4],
    pressed: [u64; 4],
    report_ticks: [u64; 256],
    when: [Option<Instant>; 256],
    complete: bool,
}
impl Default for State {
    fn default() -> Self {
        Self {
            held: [0; 4],
            pressed: [0; 4],
            report_ticks: [0; 256],
            when: [None; 256],
            complete: false,
        }
    }
}
#[derive(Default)]
pub(super) struct Keys(Mutex<State>);

impl Keys {
    fn update(&self, usage: u8, down: bool, initial: bool, ticks: u64) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let index = usize::from(usage);
        let word = index / 64;
        let bit = 1u64 << (index % 64);
        s.report_ticks[index] = ticks;
        if down {
            if s.held[word] & bit == 0 && !initial {
                s.pressed[word] |= bit;
                s.when[index] = Some(Instant::now());
            }
            s.held[word] |= bit;
        } else {
            s.held[word] &= !bit;
        }
    }
}

unsafe fn key(element: Value) -> Option<u8> {
    // SAFETY: element comes from the current input value or retained CFArray.
    unsafe {
        if element.is_null()
            || IOHIDElementGetUsagePage(element) != 7
            || !matches!(IOHIDElementGetType(element), 1..=4)
        {
            return None;
        }
        let usage = IOHIDElementGetUsage(element);
        (4..=0xe7).contains(&usage).then_some(usage as u8)
    }
}

unsafe extern "C" fn changed(ctx: *mut c_void, result: i32, _: Hid, value: Value) {
    // SAFETY: registration and removal happen on the same thread.
    let Some(state) = (unsafe { ctx.cast::<Callback>().as_ref() }) else {
        return;
    };
    if result != 0 || value.is_null() {
        state.disconnect();
        return;
    }
    if let Some(keys) = &state.keys
        && let Some(usage) = unsafe { key(IOHIDValueGetElement(value)) }
    {
        keys.update(
            usage,
            unsafe { IOHIDValueGetIntegerValue(value) } != 0,
            false,
            unsafe { IOHIDValueGetTimeStamp(value) },
        );
    }
}

pub(super) unsafe fn install(raw: Hid, ctx: *mut c_void, keys: &Keys) -> io::Result<()> {
    // SAFETY: the device stays open until uninstall. CopyMatchingElements
    // returns a retained array. GetValue returns a borrowed value.
    unsafe {
        let elements = IOHIDDeviceCopyMatchingElements(raw, ptr::null(), 0);
        if elements.is_null() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut seen = false;
        let mut complete = true;
        for i in 0..CFArrayGetCount(elements) {
            let e = CFArrayGetValueAtIndex(elements, i);
            let Some(usage) = key(e) else {
                continue;
            };
            seen = true;
            let mut value = ptr::null();
            if status(IOHIDDeviceGetValue(raw, e, &mut value)).is_err() || value.is_null() {
                complete = false;
                continue;
            }
            keys.update(usage, IOHIDValueGetIntegerValue(value) != 0, true, 0);
        }
        CFRelease(elements.cast());
        if !seen {
            return Err(io::ErrorKind::NotFound.into());
        }
        keys.0.lock().unwrap_or_else(|e| e.into_inner()).complete = complete;
        IOHIDDeviceRegisterInputValueCallback(raw, Some(changed), ctx);
    }
    Ok(())
}
pub(super) unsafe fn uninstall(raw: Hid, ctx: *mut c_void) {
    unsafe {
        IOHIDDeviceRegisterInputValueCallback(raw, None, ctx);
    }
}

pub(in crate::platform) struct DigitalDevice(File);
impl DigitalDevice {
    fn state(&self) -> io::Result<std::sync::MutexGuard<'_, State>> {
        self.0.live()?;
        let keys = self
            .0
            .0
            .state
            .keys
            .as_ref()
            .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(keys.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
    pub(in crate::platform) fn press_seen(&self) -> bool {
        self.state()
            .is_ok_and(|s| s.held.iter().chain(&s.pressed).any(|&v| v != 0))
    }
    #[cfg(feature = "desktop")]
    pub(in crate::platform) fn transition(&self, key: usize) -> Option<(u64, bool)> {
        if key >= 256 || self.0.live().is_err() {
            return None;
        }
        // Never block a system event callback behind the input worker.
        let s = self.0.0.state.keys.as_ref()?.0.try_lock().ok()?;
        Some((
            s.report_ticks[key],
            s.held[key / 64] & (1u64 << (key % 64)) != 0,
        ))
    }
    pub(in crate::platform) fn drain(
        &self,
        now: Duration,
        emit: &mut dyn FnMut(u16, Duration),
    ) -> io::Result<()> {
        let mut s = self.state()?;
        for word in 0..4 {
            let mut pressed = std::mem::take(&mut s.pressed[word]);
            while pressed != 0 {
                let key = word * 64 + pressed.trailing_zeros() as usize;
                if let Some(time) = s.when[key]
                    .take()
                    .and_then(|at| now.checked_sub(at.elapsed()))
                {
                    emit(key as u16, time);
                }
                pressed &= pressed - 1;
            }
        }
        Ok(())
    }
}

pub(in crate::platform) fn has_keys_down(device: &DigitalDevice) -> io::Result<bool> {
    let s = device.state()?;
    if !s.complete {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(s.held.iter().any(|&v| v != 0))
}

pub(in crate::platform) fn digital_keyboards(usb: &Path) -> io::Result<Vec<DigitalDevice>> {
    digital_keyboards_on(usb, |_| true)
}
pub(in crate::platform) fn digital_keyboards_on(
    usb: &Path,
    accept: impl Fn(Option<u16>) -> bool,
) -> io::Result<Vec<DigitalDevice>> {
    fn keyboard(bytes: &[u8]) -> bool {
        crate::descriptor::reports(bytes).is_some_and(|r| r.input_usage(0x0001_0006))
    }
    inventory()?
        .into_iter()
        .filter(|d| d.usb == usb && accept(d.number()) && keyboard(&d.node.descriptor))
        .map(|d| {
            d.node
                .connect(d.id, false, true, false, keyboard)
                .map(DigitalDevice)
        })
        .collect()
}

pub(in crate::platform) struct DigitalScans(DigitalDevice);
impl DigitalScans {
    pub(in crate::platform) fn open(usb: &Path) -> Vec<Self> {
        digital_keyboards(usb)
            .unwrap_or_default()
            .into_iter()
            .map(Self)
            .collect()
    }
    pub(in crate::platform) fn collect(&mut self, down: &mut [bool; KEY_COUNT]) {
        let _ = self.snapshot(down, false);
    }
    pub(in crate::platform) fn released(&self) -> io::Result<bool> {
        has_keys_down(&self.0).map(|down| !down)
    }
    pub(in crate::platform) fn collect_checked(
        &mut self,
        down: &mut [bool; KEY_COUNT],
    ) -> io::Result<()> {
        self.snapshot(down, true)
    }
    fn snapshot(&self, down: &mut [bool; KEY_COUNT], strict: bool) -> io::Result<()> {
        let s = self.0.state()?;
        if strict && !s.complete {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        for (index, &bits) in s.held.iter().enumerate() {
            let mut held = bits;
            while held != 0 {
                down[index * 64 + held.trailing_zeros() as usize] = true;
                held &= held - 1;
            }
        }

        Ok(())
    }
}
