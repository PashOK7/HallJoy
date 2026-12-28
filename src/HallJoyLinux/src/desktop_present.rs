//! X11 presentation policy. On a composited desktop the window manager
//! already presents on its own clock. Avoid waiting for a second refresh
//! inside the application's GL swap. A bare X server keeps its swap limit.
use std::time::{Duration, Instant};
use x11rb::protocol::xproto::ConnectionExt;

fn compositor() -> Option<bool> {
    let (connection, screen) = x11rb::connect(None).ok()?;
    let name = format!("_NET_WM_CM_S{screen}");
    let atom = connection.intern_atom(true, name.as_bytes()).ok()?.reply().ok()?.atom;
    if atom == x11rb::NONE { return Some(false); }
    let selection = connection.get_selection_owner(atom).ok()?.reply().ok()?;
    Some(selection.owner != x11rb::NONE)
}

#[derive(Default)]
pub(super) struct Presentation {
    composited_x11: bool,
    last: Option<Instant>,
}

impl Presentation {
    pub(super) fn detect() -> Self {
        Self {
            composited_x11: !crate::native_wayland() && compositor() == Some(true),
            last: None,
        }
    }

    pub(super) fn vsync(&self) -> bool {
        !crate::native_wayland() && !self.composited_x11
    }

    fn remaining(&self, now: Instant) -> Duration {
        // Bound bursts of back-to-back redraws (e.g. animations), never
        // schedule a frame or hold a lock here. A fresh event is immediate.
        const PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 360);
        self.last.map_or(Duration::ZERO, |last| PERIOD.saturating_sub(now.saturating_duration_since(last)))
    }

    pub(super) fn before_snapshot(&mut self, input: &mut eframe::egui::RawInput) {
        if !self.composited_x11 { return; }
        let now = Instant::now();
        let wait = self.remaining(now);
        self.last = Some(if wait.is_zero() {
            now
        } else {
            // raw_input_hook runs before the pass, including the snapshot.
            // HID, gamepad and overlay workers are completely independent.
            std::thread::sleep(wait);
            let start = Instant::now();
            if let Some(time) = &mut input.time { *time += (start - now).as_secs_f64(); }
            start
        });
    }
}

#[test]
fn burst_bound_never_defers_the_first_change_or_a_240_hz_stream() {
    let mut present = Presentation { composited_x11: true, last: None };
    let t = Instant::now();
    assert_eq!(present.remaining(t), Duration::ZERO);
    let at = |us| t + Duration::from_micros(us);
    present.last = Some(t);
    assert!(present.remaining(at(150)) < Duration::from_millis(3));
    assert!(present.remaining(at(150)) > Duration::from_millis(2));
    assert_eq!(present.remaining(at(4166)), Duration::ZERO);
    assert_eq!(present.remaining(at(5263)), Duration::ZERO);
    assert_eq!(present.remaining(at(50_000)), Duration::ZERO);
}
