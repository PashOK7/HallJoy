use crate::ui_scene::buffer_capacity;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null_mut;

type Handle = *mut c_void;
#[repr(C)]
struct BitmapHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bits: u16,
    compression: u32,
    size_image: u32,
    xppm: i32,
    yppm: i32,
    used: u32,
    important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapHeader,
    colors: [u32; 1],
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(reference: Handle) -> Handle;
    fn DeleteDC(dc: Handle) -> i32;
    fn CreateDIBSection(
        dc: Handle,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: Handle,
        offset: u32,
    ) -> Handle;
    pub(super) fn SelectObject(dc: Handle, object: Handle) -> Handle;
    pub(super) fn DeleteObject(object: Handle) -> i32;
    pub(super) fn SaveDC(dc: Handle) -> i32;
    pub(super) fn RestoreDC(dc: Handle, saved: i32) -> i32;
    pub(super) fn IntersectClipRect(
        dc: Handle,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    ) -> i32;
    pub(super) fn BitBlt(
        dst: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        src: Handle,
        sx: i32,
        sy: i32,
        op: u32,
    ) -> i32;
    pub(super) fn GetPixel(dc: Handle, x: i32, y: i32) -> u32;
    pub(super) fn SetPixelV(dc: Handle, x: i32, y: i32, color: u32) -> i32;
    pub(super) fn GdiFlush() -> i32;
}
pub(super) struct Surface {
    pub(super) dc: Handle,
    bitmap: Handle,
    original: Handle,
    pub(super) capacity: [i32; 2],
    pub(super) allocations: usize,
}

impl Surface {
    pub(super) fn create(reference: Handle) -> Self {
        Self {
            dc: unsafe { CreateCompatibleDC(reference) },
            bitmap: null_mut(),
            original: null_mut(),
            capacity: [0; 2],
            allocations: 0,
        }
    }

    pub(super) fn ensure(&mut self, needed: [i32; 2]) -> bool {
        if self.dc.is_null() || needed.iter().any(|side| *side <= 0) {
            return false;
        }
        let capacity = buffer_capacity(self.capacity, needed);
        if capacity == self.capacity {
            return !self.bitmap.is_null();
        }
        let info = BitmapInfo {
            header: BitmapHeader {
                size: size_of::<BitmapHeader>() as u32,
                width: capacity[0],
                height: -capacity[1],
                planes: 1,
                bits: 32,
                compression: 0,
                size_image: 0,
                xppm: 0,
                yppm: 0,
                used: 0,
                important: 0,
            },
            colors: [0],
        };
        let mut pixels = null_mut();
        let bitmap = unsafe { CreateDIBSection(self.dc, &info, 0, &mut pixels, null_mut(), 0) };
        if bitmap.is_null() {
            return false;
        }
        let prev = unsafe { SelectObject(self.dc, bitmap) };
        if prev.is_null() || prev as usize == usize::MAX {
            unsafe {
                DeleteObject(bitmap);
            }
            return false;
        }
        if self.bitmap.is_null() {
            self.original = prev;
        } else {
            unsafe {
                DeleteObject(self.bitmap);
            }
        }
        self.bitmap = bitmap;
        self.capacity = capacity;
        self.allocations += 1;
        true
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.bitmap.is_null() {
                SelectObject(self.dc, self.original);
                DeleteObject(self.bitmap);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
        }
    }
}
