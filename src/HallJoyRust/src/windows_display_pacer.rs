use std::ffi::c_void;
use std::mem::MaybeUninit;
use std::ptr::{NonNull, null_mut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

type Handle = *mut c_void;
type HResult = i32;

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const IID_DXGI_FACTORY1: Guid = Guid {
    data1: 0x770aae78,
    data2: 0xf26f,
    data3: 0x4dba,
    data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
};

// Prefixes of the COM vtables in the Windows SDK's dxgi.h. The COM references
// and their calls stay on the worker that created them.
type Slot = unsafe extern "system" fn();
type Enumerate = unsafe extern "system" fn(Handle, u32, *mut Handle) -> HResult;

#[repr(C)]
struct UnknownVtable {
    query_interface: Slot,
    add_ref: Slot,
    release: unsafe extern "system" fn(Handle) -> u32,
}

#[repr(C)]
struct DxgiObjectVtable {
    unknown: UnknownVtable,
    private_data_and_parent: [Slot; 4],
}

#[repr(C)]
struct FactoryVtable {
    object: DxgiObjectVtable,
    factory_methods: [Slot; 5],
    enum_adapters1: Enumerate,
    is_current: unsafe extern "system" fn(Handle) -> i32,
}

#[repr(C)]
struct AdapterVtable {
    object: DxgiObjectVtable,
    enum_outputs: Enumerate,
}

#[repr(C)]
struct OutputVtable {
    object: DxgiObjectVtable,
    get_desc: unsafe extern "system" fn(Handle, *mut OutputDesc) -> HResult,
    get_display_mode_list: Slot,
    find_closest_matching_mode: Slot,
    wait_for_vblank: unsafe extern "system" fn(Handle) -> HResult,
}

#[repr(C)]
struct OutputDesc {
    name: [u16; 32],
    desktop_coordinates: [i32; 4],
    attached: i32,
    rotation: u32,
    monitor: Handle,
}

#[link(name = "dxgi")]
unsafe extern "system" {
    fn CreateDXGIFactory1(iid: *const Guid, output: *mut Handle) -> HResult;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryPerformanceCounter(value: *mut i64) -> i32;
    fn QueryPerformanceFrequency(value: *mut i64) -> i32;
    fn GetCurrentThread() -> Handle;
    fn SetThreadPriority(thread: Handle, priority: i32) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn PostMessageW(window: Handle, message: u32, wparam: usize, lparam: isize) -> i32;
}

struct ComRef(NonNull<c_void>);

impl ComRef {
    fn receive(call: impl FnOnce(*mut Handle) -> HResult) -> Option<Self> {
        let mut output = null_mut();
        if call(&mut output) < 0 {
            return None;
        }
        NonNull::new(output).map(Self)
    }

    fn as_ptr(&self) -> Handle {
        self.0.as_ptr()
    }

    // The caller must select a prefix of this interface's actual vtable.
    unsafe fn vtable<T>(&self) -> &T {
        unsafe { &**self.as_ptr().cast::<*const T>() }
    }
}

impl Drop for ComRef {
    fn drop(&mut self) {
        unsafe { (self.vtable::<UnknownVtable>().release)(self.as_ptr()) };
    }
}

fn output_for(factory: &ComRef, monitor: Handle) -> Option<ComRef> {
    let enumerator = unsafe { factory.vtable::<FactoryVtable>().enum_adapters1 };
    for adapter_index in 0.. {
        let Some(adapter) =
            ComRef::receive(|out| unsafe { enumerator(factory.as_ptr(), adapter_index, out) })
        else {
            break;
        };
        let outputs = unsafe { adapter.vtable::<AdapterVtable>().enum_outputs };
        for output_index in 0.. {
            let Some(output) =
                ComRef::receive(|out| unsafe { outputs(adapter.as_ptr(), output_index, out) })
            else {
                break;
            };
            let mut desc = MaybeUninit::uninit();
            let found = unsafe {
                (output.vtable::<OutputVtable>().get_desc)(output.as_ptr(), desc.as_mut_ptr()) >= 0
                    && desc.assume_init().monitor == monitor
            };
            if found {
                return Some(output);
            }
        }
    }
    None
}

#[derive(Default)]
struct DisplayClock {
    output: Option<ComRef>,
    factory: Option<ComRef>,
    monitor: usize,
    retry_at: Option<Instant>,
    instant_returns: u8,
}

impl DisplayClock {
    fn wait(&mut self, monitor: usize) {
        if self.monitor != monitor || self.retry_at.is_some_and(|time| Instant::now() >= time) {
            self.monitor = monitor;
            self.output = None;
            self.retry_at = None;
            self.instant_returns = 0;
            if monitor != 0 {
                let current = self.factory.as_ref().is_some_and(|factory| unsafe {
                    (factory.vtable::<FactoryVtable>().is_current)(factory.as_ptr()) != 0
                });
                if !current {
                    self.factory = ComRef::receive(|out| unsafe {
                        CreateDXGIFactory1(&IID_DXGI_FACTORY1, out)
                    });
                }
                self.output = self
                    .factory
                    .as_ref()
                    .and_then(|factory| output_for(factory, monitor as Handle));
            }
        }

        if let Some(output) = &self.output {
            let before = Instant::now();
            let waited =
                unsafe { (output.vtable::<OutputVtable>().wait_for_vblank)(output.as_ptr()) >= 0 };
            if waited && before.elapsed() >= Duration::from_micros(300) {
                self.instant_returns = 0;
                return;
            }
            if waited && self.instant_returns < 3 {
                self.instant_returns += 1;
                return;
            }
            self.output = None;
        }
        if monitor != 0 && self.retry_at.is_none() {
            self.retry_at = Some(Instant::now() + Duration::from_millis(500));
        }
        thread::sleep(Duration::from_millis(8));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_display_pacer_now_v1() -> f64 {
    static FREQUENCY: OnceLock<f64> = OnceLock::new();
    let frequency = FREQUENCY.get_or_init(|| {
        let mut frequency = 0;
        unsafe { QueryPerformanceFrequency(&mut frequency) };
        frequency as f64
    });
    let mut counter = 0;
    unsafe { QueryPerformanceCounter(&mut counter) };
    counter as f64 / frequency
}

static NEXT_SESSION: AtomicUsize = AtomicUsize::new(1);

#[derive(Clone, Copy)]
struct Session {
    window: usize,
    message: u32,
    monitor: usize,
    ticket: usize,
}

#[derive(Default)]
struct State {
    session: Option<Session>,
    pending_time: Option<f64>,
    shutdown: bool,
}

#[derive(Default)]
struct Worker {
    state: Mutex<State>,
    wake: Condvar,
}

impl Worker {
    fn run(&self) {
        // Use the previous pacer's priority while synchronizing with the display.
        unsafe { SetThreadPriority(GetCurrentThread(), 1) };
        let mut clock = DisplayClock::default();
        loop {
            let state = self
                .wake
                .wait_while(self.state.lock().unwrap(), |state| {
                    !state.shutdown && (state.session.is_none() || state.pending_time.is_some())
                })
                .unwrap();
            if state.shutdown {
                return;
            }
            let session = state.session.unwrap();
            drop(state);

            clock.wait(session.monitor);

            let mut state = self.state.lock().unwrap();
            if state.session.is_some_and(|current| {
                current.ticket == session.ticket && current.monitor == session.monitor
            }) {
                let frame_time = halljoy_display_pacer_now_v1();
                let posted = unsafe {
                    PostMessageW(session.window as Handle, session.message, session.ticket, 0)
                };
                if posted != 0 {
                    state.pending_time = Some(frame_time);
                }
            }
        }
    }
}

struct Pacer(Arc<Worker>);

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_display_pacer_create_v1() -> Handle {
    let worker = Arc::new(Worker::default());
    let runner = Arc::clone(&worker);
    if thread::Builder::new()
        .name("HallJoy display pacing".into())
        .spawn(move || runner.run())
        .is_err()
    {
        return null_mut();
    }
    // The worker owns its copy until shutdown, including across a DXGI wait.
    Box::into_raw(Box::new(Pacer(worker))).cast()
}

// Each live opaque handle belongs to a single UI-side Pacer object.
unsafe fn worker<'a>(handle: Handle) -> &'a Worker {
    unsafe { &(*handle.cast::<Pacer>()).0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_display_pacer_start_v1(
    handle: Handle,
    window: Handle,
    message: u32,
    monitor: Handle,
) {
    let worker = unsafe { worker(handle) };
    let mut state = worker.state.lock().unwrap();
    if let Some(session) = &mut state.session {
        session.monitor = monitor as usize;
        return;
    }
    let ticket = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
    state.session = Some(Session {
        window: window as usize,
        message,
        monitor: monitor as usize,
        ticket,
    });
    worker.wake.notify_one();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_display_pacer_stop_v1(handle: Handle) {
    let mut state = unsafe { worker(handle) }.state.lock().unwrap();
    state.session = None;
    state.pending_time = None;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_display_pacer_set_monitor_v1(handle: Handle, monitor: Handle) {
    let mut state = unsafe { worker(handle) }.state.lock().unwrap();
    if let Some(session) = &mut state.session {
        session.monitor = monitor as usize;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_display_pacer_consume_v1(handle: Handle, ticket: usize) -> f64 {
    let worker = unsafe { worker(handle) };
    let mut state = worker.state.lock().unwrap();
    if !state
        .session
        .is_some_and(|session| session.ticket == ticket)
    {
        return 0.0;
    }
    let Some(frame_time) = state.pending_time.take() else {
        return 0.0;
    };
    worker.wake.notify_one();
    frame_time
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_display_pacer_destroy_v1(handle: Handle) {
    let pacer = unsafe { Box::from_raw(handle.cast::<Pacer>()) };
    let mut state = pacer.0.state.lock().unwrap();
    state.session = None;
    state.pending_time = None;
    state.shutdown = true;
    pacer.0.wake.notify_one();
}

// A producer publishes state first, then arms one wake until the UI takes a
// display frame. The UI acknowledges before reading the newest snapshots.
#[derive(Default)]
struct WakeGate {
    posted_to: AtomicUsize,
}

impl WakeGate {
    fn arm(&self, window: usize) -> bool {
        window != 0
            && self
                .posted_to
                .compare_exchange(0, window, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
    }

    fn release(&self, window: usize) {
        let _ = self
            .posted_to
            .compare_exchange(window, 0, Ordering::AcqRel, Ordering::Acquire);
    }

    fn reset(&self) {
        self.posted_to.store(0, Ordering::Release);
    }
}

static PREVIEW_WINDOW: AtomicUsize = AtomicUsize::new(0);
static PREVIEW_WAKE: WakeGate = WakeGate {
    posted_to: AtomicUsize::new(0),
};

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_preview_set_window_v1(window: Handle) {
    let next = window as usize;
    if PREVIEW_WINDOW.swap(next, Ordering::AcqRel) != next {
        PREVIEW_WAKE.reset();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_preview_ack_v1() {
    PREVIEW_WAKE.release(PREVIEW_WINDOW.load(Ordering::Acquire));
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_preview_notify_v1(message: u32) {
    let window = PREVIEW_WINDOW.load(Ordering::Acquire);
    if PREVIEW_WAKE.arm(window)
        && (PREVIEW_WINDOW.load(Ordering::Acquire) != window
            || unsafe { PostMessageW(window as Handle, message, 0, 0) } == 0)
    {
        PREVIEW_WAKE.release(window);
    }
}

#[cfg(test)]
mod wake_tests {
    use super::WakeGate;

    #[test]
    fn producers_share_one_wake_and_stale_release_cannot_clear_a_new_window() {
        let wake = WakeGate::default();
        assert!(!wake.arm(0));
        assert!(wake.arm(10));
        for _ in 0..100 {
            assert!(!wake.arm(10));
        }
        wake.release(10);
        assert!(wake.arm(10));
        wake.reset();
        assert!(wake.arm(20));
        wake.release(10);
        assert!(!wake.arm(20));
        wake.release(20);
        assert!(wake.arm(20));
    }
}

// WM_SIZE has already updated the window by the time the UI takes this slot.
// The consumer reads the current client rect once, even after an event burst.
static RESIZE_PENDING: AtomicBool = AtomicBool::new(false);

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_resize_queue_v1() -> bool {
    !RESIZE_PENDING.swap(true, Ordering::AcqRel)
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_resize_take_v1() -> bool {
    RESIZE_PENDING.swap(false, Ordering::AcqRel)
}

#[cfg(test)]
#[test]
fn resize_coalesces_until_the_latest_native_rect_is_taken() {
    assert!(!halljoy_resize_take_v1());
    assert!(halljoy_resize_queue_v1());
    for _ in 0..100 {
        assert!(!halljoy_resize_queue_v1());
    }
    assert!(halljoy_resize_take_v1());
    assert!(!halljoy_resize_take_v1());
    assert!(halljoy_resize_queue_v1());
    assert!(halljoy_resize_take_v1());
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_animation_ease_out_v1(elapsed: u32, duration: u32) -> f32 {
    let fraction = (elapsed as f32 / duration.max(1) as f32).clamp(0.0, 1.0);
    let remaining = 1.0 - fraction;
    1.0 - remaining * remaining * remaining
}

#[cfg(test)]
#[test]
fn short_binding_animations_preserve_cubic_motion() {
    assert_eq!(halljoy_animation_ease_out_v1(0, 140), 0.0);
    assert_eq!(halljoy_animation_ease_out_v1(70, 140), 0.875);
    assert_eq!(halljoy_animation_ease_out_v1(140, 140), 1.0);
    assert_eq!(halljoy_animation_ease_out_v1(200, 140), 1.0);
}
