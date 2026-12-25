//! One event per input queue. A configuration update also wakes an idle pump.
use crate::os::raw;
use std::{io, time::Duration};
#[derive(Clone)]
pub(super) struct Wake(raw::Wake);
impl Wake {
    fn new() -> io::Result<Self> { raw::Wake::new().map(Self) }
    pub(super) fn install(&self) -> &Self { self }
    pub(super) fn wait(&self, duration: Duration) {
        self.0.wait(duration.as_millis().min(u32::MAX as u128 - 1) as u32);
    }
    pub(super) fn notify(&self) { self.0.notify(); }
}
#[derive(Clone)]
pub(super) struct Workers {
    pub(super) mouse: Wake,
    pub(super) keyboard: Wake,
}
impl Workers {
    pub(super) fn new() -> io::Result<Self> {
        Ok(Self {
            mouse: Wake::new()?,
            keyboard: Wake::new()?,
        })
    }
    pub(super) fn notify(&self) {
        self.mouse.notify();
        self.keyboard.notify();
    }
}
