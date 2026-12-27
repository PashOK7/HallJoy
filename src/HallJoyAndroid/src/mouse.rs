//! Android feeds NativeActivity motion events into the desktop mouse engine.
//! Poll only the wake fd when motion has settled and the wheel is at rest.
use super::*;
use crate::events::{Batch, Pointers};
include!("../../HallJoyApp/src/platform/mouse_pipeline.rs");

struct NativeEvents {
    wake: input_wake::Wake,
    pointer: Arc<Mutex<Pointers>>,
    batch: Batch,
    descriptors: Vec<libc::pollfd>,
}

pub(super) fn run(output: Output, wake: input_wake::Wake, pointer: Arc<Mutex<Pointers>>) {
    run_source(output, NativeEvents { wake, pointer, batch: Batch::default(), descriptors: Vec::with_capacity(1) });
}

impl PointerSource for NativeEvents {
    fn read(&mut self, request: PollRequest, reports: &mut Vec<(u8, i32)>) -> Reading {
        self.pointer.lock().unwrap_or_else(|e| e.into_inner()).drain(&mut self.batch);
        if request.active {
            reports.extend(self.batch.transitions.drain(..));
        }
        Reading {
            connected: request.active, counts: self.batch.counts,
            reset: self.batch.reset || request.reset, ..Default::default()
        }
    }

    fn wait(&mut self, timer: Option<Duration>) {
        self.descriptors.clear();
        self.wake.wait(&mut self.descriptors, timer.map_or(-1, |d| d.as_millis() as i32));
    }
}
