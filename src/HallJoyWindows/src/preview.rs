//! Keep the native Raw Input subscription alive while the common preview is attached.
use super::*;
use crate::platform::{commands::Commands, digital_preview::Preview};

// Keep the shared sink alive independently of optional MIDI and learning
// subscriptions. No second registration, keyboard hook or per-key polling.
pub(in crate::platform) struct PreviewReader(Arc<Worker>);

impl PreviewReader {
    pub(in crate::platform) fn start(target: Weak<Commands>) -> io::Result<Self> {
        let active = worker()?;
        let _ = active.preview.target.set(target);
        Ok(Self(active))
    }

    pub(in crate::platform) fn display(&self) -> Arc<Preview> { self.0.preview.clone() }

    pub(in crate::platform) fn finished(&self) -> bool {
        self.0.task.as_ref().is_none_or(|t| t.is_finished())
    }
}
