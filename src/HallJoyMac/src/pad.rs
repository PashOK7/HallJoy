//! macOS user-space, input-only virtual gamepad. No kernel extension.
//! IOHIDUserDevice creation is subject to the OS signing and entitlement policy.
use core_foundation::{
    base::{CFRelease, TCFType},
    data::CFData,
    dictionary::CFDictionary,
    number::CFNumber,
    string::CFString,
};
use halljoy_mapping::{
    Frame,
    output_plan::{CAPACITY, hid},
};
use std::{
    ffi::c_void,
    io,
    ptr::{self, NonNull},
};

use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::Relaxed};

// Session totals. No per-frame work on the successful delivery path.
// A null creation result does not identify a particular missing permission.
static API_MISSING: AtomicU32 = AtomicU32::new(0);
static CREATE_FAILED: AtomicU32 = AtomicU32::new(0);
static READY: AtomicU32 = AtomicU32::new(0);
static REPORT_FAILED: AtomicU32 = AtomicU32::new(0);
static LAST_REPORT_ERROR: AtomicI32 = AtomicI32::new(0);

#[cfg(feature = "desktop")]
pub(super) fn write_status(out: &mut Vec<u8>, time: u128) {
    use std::io::Write;
    writeln!(out, "uptime_ms={time} macos.virtual_hid scope=session api_missing={} create_failed={} initial_report_accepted={} report_failed={} last_report_error={:#010x}",
        API_MISSING.load(Relaxed), CREATE_FAILED.load(Relaxed), READY.load(Relaxed),
        REPORT_FAILED.load(Relaxed), LAST_REPORT_ERROR.load(Relaxed)).unwrap();
}

type Create = unsafe extern "C" fn(*const c_void, *const c_void) -> *mut c_void;
type Submit = unsafe extern "C" fn(*mut c_void, *const u8, isize) -> i32;

pub struct Pad {
    device: NonNull<c_void>,
    submit: Submit,
}

// SAFETY: the retained device is never scheduled for callbacks or shared
// between owners. The mixer serializes writes and transfers ownership on retire.
unsafe impl Send for Pad {}

impl Pad {
    pub fn new(index: usize) -> io::Result<Self> {
        if index >= CAPACITY {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // IOKit is linked by the physical HID adapter. Resolve the optional
        // virtual-device API only when an output is explicitly needed.
        let (create, submit) = unsafe {
            let create = libc::dlsym(libc::RTLD_DEFAULT, c"IOHIDUserDeviceCreate".as_ptr());
            let submit = libc::dlsym(libc::RTLD_DEFAULT, c"IOHIDUserDeviceHandleReport".as_ptr());
            if create.is_null() || submit.is_null() {
                API_MISSING.fetch_add(1, Relaxed);
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "macOS virtual HID API unavailable",
                ));
            }
            // SAFETY: these are the two documented IOHIDUserDevice C functions.
            (
                std::mem::transmute::<*mut c_void, Create>(create),
                std::mem::transmute::<*mut c_void, Submit>(submit),
            )
        };
        let product = if index == 0 {
            "HallJoy Virtual Gamepad".to_owned()
        } else {
            format!("HallJoy Virtual Gamepad {}", index + 1)
        };
        let serial = format!("HallJoy-Pad-{}", index + 1);
        let props = CFDictionary::from_CFType_pairs(&[
            (
                CFString::new("ReportDescriptor"),
                CFData::from_buffer(hid::DESCRIPTOR).as_CFType(),
            ),
            (
                CFString::new("Transport"),
                CFString::new("Virtual").as_CFType(),
            ),
            (
                CFString::new("Manufacturer"),
                CFString::new("HallJoy").as_CFType(),
            ),
            (
                CFString::new("Product"),
                CFString::new(&product).as_CFType(),
            ),
            (
                CFString::new("SerialNumber"),
                CFString::new(&serial).as_CFType(),
            ),
            (
                CFString::new("VendorID"),
                CFNumber::from(0x484a).as_CFType(),
            ),
            (CFString::new("ProductID"), CFNumber::from(1).as_CFType()),
            (
                CFString::new("LocationID"),
                CFNumber::from(0x484a0001 + index as i32).as_CFType(),
            ),
        ]);
        // SAFETY: the dictionary and every retained value live through creation.
        let device = NonNull::new(unsafe { create(ptr::null(), props.as_CFTypeRef()) })
            .ok_or_else(|| {
                CREATE_FAILED.fetch_add(1, Relaxed);
                io::Error::new(io::ErrorKind::PermissionDenied,
                    "macOS did not create the virtual gamepad. Check app signing and virtual HID permission.")
            })?;
        let mut pad = Self { device, submit };
        pad.deliver(&Frame::default())?;
        READY.fetch_add(1, Relaxed);
        Ok(pad)
    }

    fn deliver(&mut self, frame: &Frame) -> io::Result<()> {
        let bytes = hid::report(frame);
        // SAFETY: the synchronous call borrows exactly one complete report.
        let status =
            unsafe { (self.submit)(self.device.as_ptr(), bytes.as_ptr(), bytes.len() as isize) };
        if status != 0 {
            LAST_REPORT_ERROR.store(status, Relaxed);
            REPORT_FAILED.fetch_add(1, Relaxed);
            return Err(io::Error::other(format!(
                "IOHIDUserDeviceHandleReport failed ({status:#x})"
            )));
        }
        Ok(())
    }

    pub fn submit(&mut self, previous: &Frame, frame: &Frame) -> io::Result<()> {
        if previous == frame {
            Ok(())
        } else {
            self.deliver(frame)
        }
    }
}

impl Drop for Pad {
    fn drop(&mut self) {
        let _ = self.deliver(&Frame::default());
        // SAFETY: this is the unique +1 from IOHIDUserDeviceCreate.
        unsafe { CFRelease(self.device.as_ptr()) };
    }
}
