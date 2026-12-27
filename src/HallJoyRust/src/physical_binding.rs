//! Physical binding in the layout editor. Compare unquantized travel. A
//! layout-specific key wins a tie, then the standard keyboard usages and
//! finally the two layer codes that can be bound even in a generic preset.
use crate::{Depths, KEY_COUNT};
use std::sync::atomic::{AtomicU64, Ordering};

const THRESHOLD: f32 = 0.12;
const LAYER: [u16; 2] = [0x403, 0x409];

pub fn winner(depths: &Depths, visible: &[u16]) -> u16 {
    let mut best = 0;
    let mut maximum = 0.0;
    for hid in visible.iter().copied().filter(|&key| key >= 256)
        .chain(1..=239).chain(247..=255).chain(LAYER)
    {
        // 240..246 are mouse buttons and wheel, including the click that
        // arms the inspector. They must never turn into physical keys.
        if let Some(&v) = depths.get(usize::from(hid))
            && v.is_finite() && v > maximum
        {
            maximum = v;
            best = hid;
        }
    }
    if maximum >= THRESHOLD { best } else { 0 }
}

/// # Safety
/// The caller supplies one complete depth frame and either a null pointer
/// with zero length or a valid list of the requested number of HID codes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_physical_binding_v1(
    depths: &Depths, visible: *const u16, count: usize,
) -> u16 {
    if count > KEY_COUNT || (count != 0 && visible.is_null()) { return 0; }
    let visible = if count == 0 { &[][..] } else {
        // SAFETY: the C contract guarantees a live array of at least count elements.
        unsafe { std::slice::from_raw_parts(visible, count) }
    };
    winner(depths, visible)
}

// Only the first new depression belongs to the editor. A frame in flight
// when the window closes or changes selection cannot complete another request.
// The low half is a state or the legacy HID + display depth, the upper half
// identifies the request. The input thread never spins or locks.
const WAIT: u32 = u32::MAX;
const ARMED: u32 = WAIT - 1;
const LOST: u32 = WAIT - 2;
const HIGH: u64 = 0xffff_ffff_0000_0000;

#[derive(Default)]
pub struct Capture(AtomicU64);

impl Capture {
    pub fn reset(&self, enable: bool, held: bool) {
        let state = if !enable { 0 } else if held { WAIT } else { ARMED };
        let mut old = self.0.load(Ordering::Acquire);
        loop {
            let next = (old & HIGH).wrapping_add(1 << 32) | u64::from(state);
            match self.0.compare_exchange_weak(old, next, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return,
                Err(current) => old = current,
            }
        }
    }

    pub fn token(&self) -> u64 {
        let word = self.0.load(Ordering::Acquire);
        if matches!(word as u32, WAIT | ARMED) { word } else { 0 }
    }

    // Only the display-only depth sent to the legacy inspector is rounded.
    pub fn observe(&self, token: u64, sample: Option<(u16, f32)>) -> bool {
        let result = match (token as u32, sample) {
            (WAIT | ARMED, None) => LOST,
            (WAIT, Some((0, _))) => ARMED,
            (ARMED, Some((code, depth))) if code != 0 && depth.is_finite() => {
                u32::from(code) | (((depth.clamp(0., 1.) * 1000.).round() as u32) << 16)
            }
            _ => return false,
        };
        let next = (token & HIGH) | u64::from(result);
        self.0.compare_exchange(token, next, Ordering::AcqRel, Ordering::Acquire).is_ok()
            && result != ARMED
    }

    pub fn get(&self) -> Option<u16> {
        match self.0.load(Ordering::Acquire) as u32 {
            0 | WAIT | ARMED => None,
            LOST => Some(0),
            packed => Some(packed as u16),
        }
    }

    fn take(&self) -> u32 {
        let old = self.0.load(Ordering::Acquire);
        if matches!(old as u32, 0 | WAIT | ARMED | LOST) { return 0; }
        if self.0.compare_exchange(old, old & HIGH, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            old as u32
        } else { 0 }
    }
}

// One editor per process in the native Windows host. Other hosts own
// Capture inside the lifetime of the specific editor request.
static WINDOWS: Capture = Capture(AtomicU64::new(0));

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_capture_reset_v1(enable: u8, held: u8) {
    WINDOWS.reset(enable != 0, held != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_capture_token_v1() -> u64 { WINDOWS.token() }

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_capture_sample_v1(token: u64, winner: u16, depth: f32) -> u8 {
    u8::from(WINDOWS.observe(token, Some((winner, depth))))
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_capture_take_v1() -> u32 { WINDOWS.take() }

#[test]
fn captures_the_first_new_press_only_and_discards_frames_from_cancelled_requests() {
    let c = Capture::default();
    assert_eq!(c.token(), 0);
    c.reset(true, true);
    let held = c.token();
    assert!(!c.observe(held, Some((4, 0.6))));
    assert!(!c.observe(held, Some((0, 0.))));
    assert!(c.get().is_none());
    let first = c.token();
    assert_ne!(first, held);
    assert!(c.observe(first, Some((7, 0.2346))));
    assert!(!c.observe(first, Some((9, 0.99))));
    assert_eq!(c.get(), Some(7));
    assert_eq!(c.token(), 0);
    assert_eq!(c.take(), 7 | (235 << 16));
    assert_eq!(c.take(), 0);
    c.reset(true, false);
    let stale = c.token();
    c.reset(false, false);
    c.reset(true, false);
    assert!(!c.observe(stale, Some((12, 0.8))));
    assert!(c.get().is_none());
    assert!(c.observe(c.token(), None));
    assert_eq!(c.get(), Some(0));
    assert_eq!(c.take(), 0);
}

#[test]
fn raw_capture_threshold_ties_visible_keys_and_reserved_mouse_channels() {
    let mut d = [0.; KEY_COUNT];
    d[0] = 1.;
    d[5] = f32::NAN;
    d[7] = 0.11999;
    d[240..247].fill(1.);
    d[0x480] = 1.;
    assert_eq!(winner(&d, &[]), 0);
    d[7] = 0.12;
    assert_eq!(winner(&d, &[]), 7);
    d[4] = 0.12;
    d[0x409] = 0.12;
    assert_eq!(winner(&d, &[]), 4);
    assert_eq!(winner(&d, &[7, 0x409, 0xffff]), 0x409);
    d[7] = 0.12001;
    assert_eq!(winner(&d, &[0x409]), 7);
    d[0x403] = 0.8;
    assert_eq!(winner(&d, &[]), 0x403);
    let list = [0x480];
    assert_eq!(unsafe { halljoy_physical_binding_v1(&d, list.as_ptr(), 1) }, 0x480);
    assert_eq!(unsafe { halljoy_physical_binding_v1(&d, std::ptr::null(), 1) }, 0);
}
