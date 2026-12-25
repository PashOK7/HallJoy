//! Raw mouse and optional button suppression share this worker loop.
use super::events::{Event, Handler, Tap};
use super::*;
#[path = "pointer.rs"]
mod pointer;
use pointer::{Buttons, Pointer};

include!("../../HallJoyApp/src/platform/mouse_pipeline.rs");

impl Handler for Buttons {
    // Buttons, drags and vertical scrolling. Never intercept pointer motion.
    const MASK: u64 = (1 << 1)
        | (1 << 2)
        | (1 << 3)
        | (1 << 4)
        | (1 << 6)
        | (1 << 7)
        | (1 << 22)
        | (1 << 25)
        | (1 << 26)
        | (1 << 27);
    fn suppress(&mut self, e: Event<'_>) -> bool {
        if PAUSE.load(Relaxed) {
            self.mask = 0;
        }
        let button = if matches!(e.kind, 25..=27) {
            e.field(3)
        } else {
            0
        };
        let lines = if e.kind == 22 {
            Buttons::discrete_scroll(e.field(11), e.field(12), e.field(88))
        } else {
            0
        };
        self.suppress(e.kind, button, lines)
    }
}

include!("../../HallJoyApp/src/platform/pointer_worker.rs");
