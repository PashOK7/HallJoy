use crate::ui_scene::Rect;
use crate::windows_ui_surface::{BitBlt, IntersectClipRect, RestoreDC, SaveDC, Surface};
use std::ffi::c_void;

type Handle = *mut c_void;
const COPY: u32 = 0x00cc0020;

#[repr(u32)]
enum Prepare {
    Failed,
    Ready,
    Draw,
    Busy,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Rows {
    top: i32,
    bottom: i32,
}

impl Rows {
    const fn new(top: i32, bottom: i32) -> Self {
        Self { top, bottom }
    }

    fn contains(self, visible: Self) -> bool {
        visible.top >= self.top && visible.bottom <= self.bottom
    }

    fn empty(self) -> bool {
        self.top >= self.bottom
    }
}

#[repr(C)]
pub struct Viewport {
    scroll_y: i32,
    height: i32,
    overscan: i32,
}

impl Viewport {
    fn visible(&self, content_height: i32) -> Rows {
        let top = self.scroll_y.clamp(0, content_height);
        let bottom = top.saturating_add(self.height.max(0)).min(content_height);
        Rows::new(top, bottom)
    }
}

fn plan_draw(ready: Rows, visible: Rows, height: i32, overscan: i32) -> Option<(Rows, Rows)> {
    if visible.empty() || ready.contains(visible) {
        return None;
    }
    let guard = overscan.max(0);
    let wanted = Rows::new(
        visible.top.saturating_sub(guard).max(0),
        visible.bottom.saturating_add(guard).min(height),
    );
    // A scroll usually extends one edge of the retained interval. If a
    // jump leaves a gap, retain only the requested band at the destination.
    if ready.empty()
        || wanted.bottom <= ready.top
        || wanted.top >= ready.bottom
        || (visible.top < ready.top && visible.bottom > ready.bottom)
    {
        return Some((wanted, wanted));
    }
    if visible.top < ready.top {
        Some((
            Rows::new(wanted.top, ready.top),
            Rows::new(wanted.top, ready.bottom),
        ))
    } else {
        Some((
            Rows::new(ready.bottom, wanted.bottom),
            Rows::new(ready.top, wanted.bottom),
        ))
    }
}

pub struct PageCache {
    surface: Surface,
    rendered_size: [i32; 2],
    rendered_rows: Rows,
    pending_size: [i32; 2],
    pending_rows: Rows,
    saved_dc: i32,
}

impl PageCache {
    fn new(reference: Handle) -> Self {
        Self {
            surface: Surface::create(reference),
            rendered_size: [0; 2],
            rendered_rows: Rows::default(),
            pending_size: [0; 2],
            pending_rows: Rows::default(),
            saved_dc: 0,
        }
    }

    fn prepare(
        &mut self,
        size: [i32; 2],
        dirty: bool,
        viewport: Option<&Viewport>,
        output: &mut Handle,
        draw_bounds: &mut Rect,
    ) -> Prepare {
        if self.saved_dc != 0 {
            return Prepare::Busy;
        }
        if dirty || self.rendered_size != size {
            self.rendered_size = [0; 2];
            self.rendered_rows = Rows::default();
        }
        let height = size[1];
        let (visible, overscan) = viewport.map_or((Rows::new(0, height), 0), |viewport| {
            (viewport.visible(height), viewport.overscan)
        });
        let Some((draw, ready)) = plan_draw(self.rendered_rows, visible, height, overscan) else {
            return Prepare::Ready;
        };
        if !self.surface.ensure(size) {
            return Prepare::Failed;
        }
        let dc = self.surface.dc;
        let saved = unsafe { SaveDC(dc) };
        if saved == 0 {
            return Prepare::Failed;
        }
        if unsafe { IntersectClipRect(dc, 0, draw.top, size[0], draw.bottom) } == 0 {
            unsafe { RestoreDC(dc, saved) };
            return Prepare::Failed;
        }
        self.saved_dc = saved;
        self.pending_size = size;
        self.pending_rows = ready;
        *output = dc;
        *draw_bounds = Rect::new(0, draw.top, size[0], draw.bottom);
        Prepare::Draw
    }

    fn finish(&mut self) -> bool {
        if self.saved_dc == 0 {
            return false;
        }
        if unsafe { RestoreDC(self.surface.dc, self.saved_dc) } == 0 {
            return false;
        }
        self.saved_dc = 0;
        self.rendered_size = self.pending_size;
        self.rendered_rows = self.pending_rows;
        true
    }

    fn blit(&self, target: Handle, width: i32, height: i32, scroll_y: i32) -> bool {
        if self.saved_dc != 0 || self.rendered_size == [0; 2] || target.is_null() {
            return false;
        }
        let viewport = Viewport {
            scroll_y,
            height,
            overscan: 0,
        };
        let visible = viewport.visible(self.rendered_size[1]);
        let width = width.min(self.rendered_size[0]);
        if width <= 0 || visible.empty() {
            return true;
        }
        self.rendered_rows.contains(visible)
            && unsafe {
                BitBlt(
                    target,
                    0,
                    0,
                    width,
                    visible.bottom - visible.top,
                    self.surface.dc,
                    0,
                    visible.top,
                    COPY,
                )
            } != 0
    }
}

impl Drop for PageCache {
    fn drop(&mut self) {
        if self.saved_dc != 0 {
            unsafe { RestoreDC(self.surface.dc, self.saved_dc) };
        }
    }
}

unsafe fn prepare(
    slot: &mut *mut PageCache,
    reference: Handle,
    size: [i32; 2],
    dirty: u32,
    viewport: Option<&Viewport>,
    dc: &mut Handle,
    draw_bounds: &mut Rect,
) -> u32 {
    if size[0] <= 0 || size[1] <= 0 || reference.is_null() {
        return Prepare::Failed as u32;
    }
    if slot.is_null() {
        *slot = Box::into_raw(Box::new(PageCache::new(reference)));
    }
    unsafe { &mut **slot }.prepare(size, dirty != 0, viewport, dc, draw_bounds) as u32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_page_cache_prepare_v1(
    slot: &mut *mut PageCache,
    reference: Handle,
    width: i32,
    height: i32,
    dirty: u32,
    dc: &mut Handle,
) -> u32 {
    unsafe {
        prepare(
            slot,
            reference,
            [width, height],
            dirty,
            None,
            dc,
            &mut Rect::default(),
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_page_cache_prepare_viewport_v1(
    slot: &mut *mut PageCache,
    reference: Handle,
    width: i32,
    height: i32,
    dirty: u32,
    viewport: &Viewport,
    dc: &mut Handle,
    draw_bounds: &mut Rect,
) -> u32 {
    unsafe {
        prepare(
            slot,
            reference,
            [width, height],
            dirty,
            Some(viewport),
            dc,
            draw_bounds,
        )
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_cache_finish_v1(cache: &mut PageCache) -> u32 {
    u32::from(cache.finish())
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_cache_blit_v1(
    cache: &PageCache,
    target: Handle,
    width: i32,
    height: i32,
    scroll_y: i32,
) -> u32 {
    u32::from(cache.blit(target, width, height, scroll_y))
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_page_cache_allocations_v1(cache: &PageCache) -> u32 {
    cache.surface.allocations as u32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_page_cache_destroy_v1(cache: *mut PageCache) {
    if !cache.is_null() {
        unsafe { drop(Box::from_raw(cache)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_scrolls_reuse_the_band_and_crossing_an_edge_draws_only_the_gap() {
        let initial = plan_draw(Rows::default(), Rows::new(100, 300), 1200, 60).unwrap();
        assert_eq!(initial, (Rows::new(40, 360), Rows::new(40, 360)));
        assert_eq!(plan_draw(initial.1, Rows::new(149, 349), 1200, 60), None);
        let down = plan_draw(initial.1, Rows::new(165, 365), 1200, 60).unwrap();
        assert_eq!(down, (Rows::new(360, 425), Rows::new(40, 425)));
        let up = plan_draw(down.1, Rows::new(32, 232), 1200, 60).unwrap();
        assert_eq!(up, (Rows::new(0, 40), Rows::new(0, 425)));
    }

    #[test]
    fn jumps_and_viewports_that_grow_at_both_ends_never_mark_gaps_ready() {
        let jump = plan_draw(Rows::new(0, 200), Rows::new(1000, 1200), 1200, 60);
        assert_eq!(jump, Some((Rows::new(940, 1200), Rows::new(940, 1200))));
        let expand = plan_draw(Rows::new(300, 400), Rows::new(260, 440), 1200, 60);
        assert_eq!(expand, Some((Rows::new(200, 500), Rows::new(200, 500))));
        let empty = Viewport {
            scroll_y: i32::MAX,
            height: i32::MAX,
            overscan: 60,
        }
        .visible(1200);
        assert!(empty.empty());
        assert_eq!(plan_draw(Rows::default(), empty, 1200, 60), None);
    }
}
