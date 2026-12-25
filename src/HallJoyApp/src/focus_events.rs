//! One foreground history for the desktop hosts. A title can change on every
//! game frame while the editor is hidden. Only the most recent state of a
//! window and the recent application picker need to survive until the next UI tick.
use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex, Weak};

pub(super) const RECENT: usize = 12;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Window {
    pub pid: u32,
    pub path: String,
    pub title: String,
}

#[derive(Default)]
struct Pending {
    changes: VecDeque<Window>,
    closed: bool,
}

pub(super) struct Sender {
    ctx: super::egui::Context,
    pending: Weak<Mutex<Pending>>,
    last: Option<Window>,
}
pub(super) struct Events(Arc<Mutex<Pending>>);

pub(super) fn channel(ctx: super::egui::Context) -> (Sender, Events) {
    let events = Events(Arc::default());
    let sender = Sender {
        ctx,
        pending: Arc::downgrade(&events.0),
        last: None,
    };
    (sender, events)
}

impl Sender {
    pub(super) fn observe(&mut self, window: &Window) -> io::Result<()> {
        let shared = self.pending.upgrade().ok_or(io::ErrorKind::BrokenPipe)?;
        if self.last.as_ref() == Some(window) {
            return Ok(());
        }
        let mut pending = shared.lock().unwrap_or_else(|e| e.into_inner());
        let changes = &mut pending.changes;
        let wake = changes.is_empty();
        if let Some(i) = changes.iter().position(|w| w.pid == window.pid) {
            changes.remove(i);
        }
        if changes.len() == RECENT {
            changes.pop_front();
        }
        changes.push_back(window.clone());
        drop(pending);
        self.last = Some(window.clone());
        if wake {
            self.ctx.request_repaint();
        }
        Ok(())
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        if let Some(shared) = self.pending.upgrade() {
            shared.lock().unwrap_or_else(|e| e.into_inner()).closed = true;
            self.ctx.request_repaint();
        }
    }
}

impl Events {
    pub(super) fn take(&self) -> Option<VecDeque<Window>> {
        let mut pending = self.0.lock().unwrap_or_else(|e| e.into_inner());
        (!pending.closed).then(|| std::mem::take(&mut pending.changes))
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn recv_timeout(
        &self,
        timeout: std::time::Duration,
    ) -> Result<Window, std::sync::mpsc::RecvTimeoutError> {
        use std::{
            sync::mpsc::RecvTimeoutError,
            time::{Duration, Instant},
        };
        let until = Instant::now() + timeout;
        loop {
            let mut pending = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(view) = pending.changes.pop_front() {
                return Ok(view);
            }
            if pending.closed {
                return Err(RecvTimeoutError::Disconnected);
            }
            drop(pending);
            if Instant::now() >= until {
                return Err(RecvTimeoutError::Timeout);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[test]
fn foreground_bursts_coalesce_and_disconnect_cannot_deliver_a_stale_game() {
    let (mut host, events) = channel(super::egui::Context::default());
    for i in 1..=4096 {
        host.observe(&Window {
            pid: 7,
            path: "race".into(),
            title: i.to_string(),
        })
        .unwrap();
    }
    let changes = events.take().unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].title, "4096");
    host.observe(&changes[0]).unwrap();
    assert!(events.take().unwrap().is_empty());
    for pid in 1..=100 {
        host.observe(&Window {
            pid,
            ..Window::default()
        })
        .unwrap();
    }
    host.observe(&Window {
        pid: 96,
        ..Window::default()
    })
    .unwrap();
    let changes = events.take().unwrap();
    assert_eq!(changes.len(), RECENT);
    assert_eq!(changes.back().unwrap().pid, 96);
    assert_eq!(changes.iter().filter(|w| w.pid == 96).count(), 1);
    host.observe(&Window::default()).unwrap();
    drop(host);
    assert!(events.take().is_none());

    let (mut host, events) = channel(super::egui::Context::default());
    drop(events);
    assert_eq!(
        host.observe(&Window::default()).unwrap_err().kind(),
        io::ErrorKind::BrokenPipe
    );
}
