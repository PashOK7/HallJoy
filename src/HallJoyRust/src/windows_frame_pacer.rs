use std::{ffi::c_void, ptr, sync::Mutex};

type Handle = *mut c_void;
const HIGH_RESOLUTION: u32 = 2;
const TIMER_ACCESS: u32 = 0x0010_0002; // SYNCHRONIZE | TIMER_MODIFY_STATE

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateWaitableTimerExW(
        attributes: Handle,
        name: *const u16,
        flags: u32,
        access: u32,
    ) -> Handle;
    fn SetWaitableTimer(
        timer: Handle,
        due: *const i64,
        period_ms: i32,
        callback: Handle,
        context: Handle,
        resume: i32,
    ) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
    fn CreateThreadpoolWait(
        callback: unsafe extern "system" fn(Handle, Handle, Handle, u32),
        context: Handle,
        environment: Handle,
    ) -> Handle;
    fn SetThreadpoolWait(wait: Handle, object: Handle, timeout: Handle);
    fn WaitForThreadpoolWaitCallbacks(wait: Handle, cancel_pending: i32);
    fn CloseThreadpoolWait(wait: Handle);
}

#[link(name = "user32")]
unsafe extern "system" {
    fn PostMessageW(window: Handle, message: u32, wparam: usize, lparam: isize) -> i32;
    fn InvalidateRect(window: Handle, rect: *const crate::ui_scene::Rect, erase: i32) -> i32;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pending {
    Idle,
    Waiting,
    Posted(usize),
}

struct Clock {
    pending: Pending,
    last_render: Option<i64>,
    next_ticket: usize,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            pending: Pending::Idle,
            last_render: None,
            next_ticket: 0,
        }
    }
}

impl Clock {
    fn delay(&self, now: i64, vblank: i64, period: i64) -> Option<i64> {
        let last = self.last_render?;
        if period <= 0 {
            return None;
        }
        let elapsed = (now - vblank).rem_euclid(period);
        let slot = now - elapsed;
        (last >= slot).then_some(period - elapsed + period / 16)
    }

    fn reserve_post(&mut self) -> usize {
        self.next_ticket = self.next_ticket.wrapping_add(1).max(1);
        self.pending = Pending::Posted(self.next_ticket);
        self.next_ticket
    }

    fn consume(&mut self, ticket: usize) -> bool {
        if self.pending != Pending::Posted(ticket) {
            return false;
        }
        self.pending = Pending::Idle;
        true
    }

    fn begin_render(&mut self, now: i64) {
        self.last_render = Some(now);
        // A synchronous paint can present a fresher frame before a queued
        // request is delivered. A waiting timer still owns the next interval.
        if matches!(self.pending, Pending::Posted(_)) {
            self.pending = Pending::Idle;
        }
    }
}

struct Timer {
    wait: Handle,
    timer: Handle,
}

impl Timer {
    fn new(context: Handle) -> Option<Self> {
        unsafe {
            let mut timer =
                CreateWaitableTimerExW(ptr::null_mut(), ptr::null(), HIGH_RESOLUTION, TIMER_ACCESS);
            if timer.is_null() {
                timer = CreateWaitableTimerExW(ptr::null_mut(), ptr::null(), 0, TIMER_ACCESS);
                if timer.is_null() {
                    return None;
                }
            }
            let wait = CreateThreadpoolWait(on_timer, context, ptr::null_mut());
            if wait.is_null() {
                CloseHandle(timer);
                return None;
            }
            Some(Self { wait, timer })
        }
    }

    fn arm(&self, ticks: i64, frequency: i64) -> bool {
        // Round up so an early wake never slips into the previous refresh.
        let rate = i128::from(frequency);
        let units = (i128::from(ticks) * 10_000_000 + rate - 1) / rate;
        let due = -(units.clamp(1, i128::from(i64::MAX)) as i64);
        unsafe {
            if SetWaitableTimer(self.timer, &due, 0, ptr::null_mut(), ptr::null_mut(), 0) == 0 {
                return false;
            }
            SetThreadpoolWait(self.wait, self.timer, ptr::null_mut());
        }
        true
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        unsafe {
            SetThreadpoolWait(self.wait, ptr::null_mut(), ptr::null_mut());
            WaitForThreadpoolWaitCallbacks(self.wait, 1);
            CloseThreadpoolWait(self.wait);
            CloseHandle(self.timer);
        }
    }
}

struct Pacer {
    target: Handle,
    message: u32,
    clock: Mutex<Clock>,
    // The timer is only accessed by the UI thread, never the callback.
    timer: Mutex<Option<Timer>>,
}

impl Pacer {
    fn post(&self, clock: &mut Clock) {
        // A slow present can miss every vblank and keep posting new frames
        // without ever leaving the queue empty for WM_PAINT. Tell the UI
        // thread to service pending damage before such immediate frames.
        // Timer delivery already leaves the dispatcher a gap between frames.
        let immediate = clock.pending == Pending::Idle;
        let ticket = clock.reserve_post();
        unsafe {
            if PostMessageW(self.target, self.message, ticket, immediate as isize) == 0 {
                clock.pending = Pending::Idle;
                InvalidateRect(self.target, ptr::null(), 0);
            }
        }
    }
}

unsafe extern "system" fn on_timer(_: Handle, context: Handle, _: Handle, _: u32) {
    let pacer = unsafe { &*context.cast::<Pacer>() };
    let mut clock = pacer.clock.lock().unwrap();
    if clock.pending == Pending::Waiting {
        pacer.post(&mut clock);
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_frame_pacer_create_v1(target: Handle, message: u32) -> *mut Pacer {
    Box::into_raw(Box::new(Pacer {
        target,
        message,
        clock: Mutex::new(Clock::default()),
        timer: Mutex::new(None),
    }))
}

// The owner stops issuing requests before destruction. Release the clock lock
// before joining pool callbacks since a callback may be waiting for that lock.
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_frame_pacer_destroy_v1(owner: *mut Pacer) {
    let pacer = unsafe { &*owner };
    pacer.clock.lock().unwrap().pending = Pending::Idle;
    let timer = pacer.timer.lock().unwrap().take();
    drop(timer);
    drop(unsafe { Box::from_raw(owner) });
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_frame_pacer_request_v1(
    pacer: &Pacer,
    now: i64,
    vblank: i64,
    period: i64,
    frequency: i64,
) -> u32 {
    let mut clock = pacer.clock.lock().unwrap();
    if clock.pending != Pending::Idle {
        return 0;
    }
    if frequency > 0 {
        if let Some(ticks) = clock.delay(now, vblank, period) {
            let mut timer = pacer.timer.lock().unwrap();
            let context = ptr::from_ref(pacer).cast_mut().cast();
            if timer.is_none() {
                *timer = Timer::new(context);
            }
            if timer
                .as_ref()
                .is_some_and(|timer| timer.arm(ticks, frequency))
            {
                clock.pending = Pending::Waiting;
                return 2;
            }
        }
    }
    pacer.post(&mut clock);
    1
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_frame_pacer_pending_v1(pacer: &Pacer) -> bool {
    pacer.clock.lock().unwrap().pending != Pending::Idle
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_frame_pacer_consume_v1(pacer: &Pacer, ticket: usize) -> bool {
    pacer.clock.lock().unwrap().consume(ticket)
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_frame_pacer_begin_render_v1(pacer: &Pacer, now: i64) {
    pacer.clock.lock().unwrap().begin_render(now);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligns_to_refresh_boundaries_and_accepts_a_future_reference() {
        for period in [41_667, 50_000, 69_444, 166_667] {
            let vblank = 9_000_000;
            let previous_slot = vblank - period;
            let mut clock = Clock::default();
            assert_eq!(clock.delay(previous_slot, vblank, period), None);
            clock.begin_render(previous_slot + 5);
            assert_eq!(
                clock.delay(previous_slot + 5, vblank, period),
                Some(period - 5 + period / 16)
            );
            assert_eq!(clock.delay(vblank, vblank, period), None);
            clock.begin_render(vblank);
            assert_eq!(
                clock.delay(vblank + period - 1, vblank, period),
                Some(1 + period / 16)
            );
        }
    }

    #[test]
    fn slow_presents_can_repost_without_a_timer_break() {
        for period in [41_667, 50_000, 166_667] {
            let mut clock = Clock::default();
            let origin = 9_000_000;
            for frame in 0..32 {
                let start = origin + frame * 4 * period;
                clock.begin_render(start);
                assert_eq!(clock.delay(start + 4 * period, origin, period), None);
                assert_eq!(clock.pending, Pending::Idle);
                let ticket = clock.reserve_post();
                clock.begin_render(start + 4 * period);
                assert!(!clock.consume(ticket));
            }
        }
    }

    #[test]
    fn synchronous_paint_invalidates_only_the_already_posted_ticket() {
        let mut clock = Clock::default();
        let stale = clock.reserve_post();
        clock.begin_render(100);
        let current = clock.reserve_post();
        assert_ne!(stale, current);
        assert!(!clock.consume(stale));
        assert!(clock.consume(current));
        assert!(!clock.consume(current));
        clock.pending = Pending::Waiting;
        clock.begin_render(200);
        assert_eq!(clock.pending, Pending::Waiting);
    }
}
