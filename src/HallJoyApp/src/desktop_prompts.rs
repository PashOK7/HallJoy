//! Shared pending decision. A missing backend requests the in-window UI.
//! A cancelled, lost or rejected prompt never authorizes a write.
use super::egui;
use std::{io, sync::mpsc};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum LayoutAnswer { Save, Discard, Cancel }

pub(crate) struct Prompt<T>(pub(crate) mpsc::Receiver<io::Result<T>>);
impl<T: Send + 'static> Prompt<T> {
    #[cfg(test)]
    pub(crate) fn answered(value: T) -> Self {
        let (sender, receiver) = mpsc::channel();
        sender.send(Ok(value)).ok().unwrap();
        Self(receiver)
    }
    pub(crate) fn poll(&self) -> Option<io::Result<T>> {
        match self.0.try_recv() {
            Ok(answer) => Some(answer),
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(io::ErrorKind::BrokenPipe.into())),
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }
}

#[cfg(windows)]
pub(super) use crate::os::prompts::layout;

#[cfg(not(windows))]
pub(super) fn layout(_: &egui::Context, _: isize, _: bool, _: [&str; 6]) -> io::Result<Prompt<LayoutAnswer>> {
    Err(io::ErrorKind::Unsupported.into())
}

pub(super) enum Confirmation {
    #[cfg(windows)]
    Native(Prompt<bool>),
    #[cfg(not(windows))]
    Inline,
}

pub(super) fn reset(_ctx: &egui::Context, _title: &str, _text: &str) -> io::Result<Confirmation> {
    #[cfg(windows)]
    {
        let owner = _ctx.data(|d| d.get_temp::<isize>(egui::Id::new("shell-owner")))
            .ok_or(io::ErrorKind::NotConnected)?;
        crate::os::prompts::confirm_reset(_ctx, owner, _title, _text).map(Confirmation::Native)
    }
    #[cfg(not(windows))]
    { Ok(Confirmation::Inline) }
}

impl Confirmation {
    pub(super) fn poll(&self, _inline: impl FnOnce() -> Option<bool>) -> Option<io::Result<bool>> {
        match self {
            #[cfg(windows)]
            Self::Native(question) => question.poll(),
            #[cfg(not(windows))]
            Self::Inline => _inline().map(Ok),
        }
    }
}
