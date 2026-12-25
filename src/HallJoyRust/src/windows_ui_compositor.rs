use crate::ui_scene::Rect;
use crate::windows_ui_surface::{
    BitBlt, GdiFlush, GetPixel, IntersectClipRect, RestoreDC, SaveDC, SetPixelV, Surface,
};
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};

type Handle = *mut c_void;
const COPY: u32 = 0x00cc0020;
static ENABLED: AtomicBool = AtomicBool::new(false);

struct Slot {
    surface: Option<Surface>,
    saved_dc: i32,
}

thread_local! {
    static POOL: RefCell<[Slot; 4]> = const {
        RefCell::new([const { Slot { surface: None, saved_dc: 0 } }; 4])
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ui_compositor_set_enabled_v1(enabled: u32) {
    ENABLED.store(enabled != 0, Ordering::Relaxed);
}

// This must run on the painting thread after its last paint, before the CRT
// starts process detach. A Rust TLS destructor can run after GDI teardown.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ui_compositor_release_thread_v1() {
    POOL.with_borrow_mut(|pool| {
        for slot in pool {
            if let Some(surface) = slot.surface.take() {
                if slot.saved_dc != 0 {
                    unsafe { RestoreDC(surface.dc, slot.saved_dc) };
                    slot.saved_dc = 0;
                }
            }
        }
    });
    crate::windows_ui_surface::release_scratch();
}

fn acquire(reference: Handle, width: i32, height: i32, damage: &Rect, output: &mut Handle) -> u32 {
    POOL.with(|pool| {
        let Ok(mut pool) = pool.try_borrow_mut() else {
            return 0;
        };
        let Some((index, slot)) = pool
            .iter_mut()
            .enumerate()
            .find(|(_, slot)| slot.saved_dc == 0)
        else {
            return 0;
        };
        let surface = slot
            .surface
            .get_or_insert_with(|| Surface::create(reference));
        if surface.dc.is_null() {
            slot.surface = None;
            return 0;
        }
        let [w, h] = surface.capacity;
        // Keeping both high-water dimensions avoids repeated allocation when
        // a nested paint alternates between wide and tall pages.
        if !surface.ensure([w.max(width), h.max(height)]) {
            return 0;
        }
        let saved = unsafe { SaveDC(surface.dc) };
        if saved == 0 {
            return 0;
        }
        let clipped = unsafe {
            IntersectClipRect(
                surface.dc,
                damage.left,
                damage.top,
                damage.right,
                damage.bottom,
            )
        };
        if clipped == 0 {
            unsafe {
                RestoreDC(surface.dc, saved);
            }
            return 0;
        }
        slot.saved_dc = saved;
        *output = surface.dc;
        (index + 1) as u32
    })
}

// A zero token asks the host to use its original fallback. Otherwise the host
// borrows the clipped memory DC until presentation, on the same UI thread.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ui_compositor_acquire_v1(
    reference: Handle,
    width: i32,
    height: i32,
    damage: &Rect,
    output: &mut Handle,
) -> u32 {
    if !ENABLED.load(Ordering::Relaxed) || reference.is_null() || width <= 0 || height <= 0 {
        return 0;
    }
    acquire(reference, width, height, damage, output)
}

pub(super) fn with_surface(token: u32, paint: impl FnOnce(&mut Surface)) -> bool {
    POOL.with_borrow_mut(|pool| {
        let Some(slot) = token
            .checked_sub(1)
            .and_then(|index| pool.get_mut(index as usize))
        else {
            return false;
        };
        let Some(surface) = slot.surface.as_mut().filter(|_| slot.saved_dc != 0) else {
            return false;
        };
        paint(surface);
        true
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ui_compositor_present_v1(token: u32, target: Handle, damage: &Rect) {
    POOL.with(|pool| {
        let mut pool = pool.borrow_mut();
        let Some(slot) = token
            .checked_sub(1)
            .and_then(|index| pool.get_mut(index as usize))
        else {
            return;
        };
        let Some(surface) = slot.surface.as_ref() else {
            return;
        };
        if slot.saved_dc == 0 {
            return;
        }
        unsafe {
            if !target.is_null() && damage.width() > 0 && damage.height() > 0 {
                BitBlt(
                    target,
                    damage.left,
                    damage.top,
                    damage.width(),
                    damage.height(),
                    surface.dc,
                    damage.left,
                    damage.top,
                    COPY,
                );
            }
            RestoreDC(surface.dc, slot.saved_dc);
        }
        slot.saved_dc = 0;
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_ui_compositor_verify_v1() -> u32 {
    const BACKGROUND: u32 = 0x001d_263b;
    const CONTENT: u32 = 0x0052_a7f1;
    let mut target = Surface::create(null_mut());
    if !target.ensure([100, 88]) {
        return 0;
    }
    let mut outer = null_mut();
    let mut inner = null_mut();
    let damage = Rect::new(13, 9, 87, 71);
    let next_damage = Rect::new(5, 3, 10, 7);
    let a = acquire(target.dc, 100, 88, &damage, &mut outer);
    let b = acquire(target.dc, 120, 80, &next_damage, &mut inner);
    let mut ok = a != 0 && b != 0 && a != b && outer != inner;
    if ok {
        unsafe {
            for y in 0..88 {
                for x in 0..100 {
                    SetPixelV(target.dc, x, y, BACKGROUND);
                    SetPixelV(outer, x, y, CONTENT);
                }
            }
            SetPixelV(inner, 6, 4, BACKGROUND);
        }
    }
    halljoy_ui_compositor_present_v1(b, null_mut(), &next_damage);
    halljoy_ui_compositor_present_v1(a, target.dc, &damage);
    ok &= unsafe { GdiFlush() } != 0
        && (0..88).all(|y| {
            (0..100).all(|x| {
                let expected = if damage.contains(x, y) {
                    CONTENT
                } else {
                    BACKGROUND
                };
                unsafe { GetPixel(target.dc, x, y) == expected }
            })
        });

    let mut recycled = null_mut();
    let reused = acquire(target.dc, 100, 88, &next_damage, &mut recycled);
    ok &= reused == a && recycled == outer;
    if reused != 0 {
        unsafe {
            SetPixelV(recycled, 6, 4, CONTENT);
        }
        halljoy_ui_compositor_present_v1(reused, target.dc, &next_damage);
        ok &= unsafe {
            GdiFlush() != 0
                && GetPixel(target.dc, 6, 4) == CONTENT
                && GetPixel(target.dc, 11, 6) == BACKGROUND
        };
    }
    // Exit status alone can hide a fault in CRT teardown. Exercise two
    // complete allocation/release cycles on the isolated self-test thread.
    // Never query a deleted handle: its type bits can survive deletion.
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetGuiResources(process: Handle, flags: u32) -> u32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> Handle;
    }
    let gdi_count = || unsafe { GetGuiResources(GetCurrentProcess(), 0) };
    halljoy_ui_compositor_release_thread_v1();
    let baseline = gdi_count();
    for _ in 0..2 {
        let mut pending = null_mut();
        let token = acquire(target.dc, 32, 32, &next_damage, &mut pending);
        ok &= token != 0 && crate::windows_ui_surface::verify_scratch(true);
        // Pool, graph and icon each own a memory DC and a DIB.
        ok &= baseline != 0 && gdi_count() >= baseline + 6;
        // Deliberately leave a saved DC to exercise interrupted painting.
        halljoy_ui_compositor_release_thread_v1();
        halljoy_ui_compositor_release_thread_v1();
        ok &= POOL.with_borrow(|pool| {
            pool.iter()
                .all(|slot| slot.surface.is_none() && slot.saved_dc == 0)
        }) && crate::windows_ui_surface::verify_scratch(false)
            && gdi_count() == baseline;
    }
    u32::from(ok)
}
