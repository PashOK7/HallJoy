//! State of the one desktop input owner. Health of a specific keyboard,
//! MIDI port or virtual pad is independent of the lifetime of this owner.
use std::time::{Duration, Instant};

const DELAYS: [u64; 6] = [1, 2, 4, 8, 15, 30];

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    #[default]
    Active,
    Starting,
    Pausing,
    Paused,
    Resuming,
    Retrying,
    Manual,
    Restart,
}

impl Phase {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::Pausing => "Pausing…",
            Self::Paused => "Paused",
            Self::Starting | Self::Resuming => "Resuming…",
            Self::Retrying => "Retrying automatically",
            Self::Manual => "Input could not start",
            Self::Restart => "Restart required",
        }
    }

    pub(crate) fn actionable(self) -> bool {
        matches!(self, Self::Active | Self::Paused | Self::Retrying | Self::Manual)
    }
}

#[derive(Default)]
pub(super) struct Lifecycle {
    pub phase: Phase,
    next: Option<Instant>,
    retries: usize,
}

impl Lifecycle {
    pub fn request(&mut self, pause: bool) {
        self.next = None;
        self.retries = 0;
        self.phase = if pause { Phase::Pausing } else { Phase::Resuming };
    }

    // Only the supervisor can acknowledge an input transition. A Paused
    // acknowledgement means every reader from the old generation has exited.
    pub fn settled(&mut self, paused: bool, retiring: bool) -> bool {
        let phase = if retiring {
            if paused { Phase::Pausing } else { Phase::Resuming }
        } else if paused { Phase::Paused } else { Phase::Active };
        if self.phase == phase { return false; }
        self.phase = phase;
        if !retiring { self.next = None; self.retries = 0; }
        true
    }

    // Called after the failing generation has released its outputs and joined
    // its workers. Never start overlapping copies of the input service.
    pub fn failed(&mut self, now: Instant) -> Option<Duration> {
        let delay = DELAYS.get(self.retries).copied().map(Duration::from_secs);
        self.next = delay.map(|d| now + d);
        self.phase = if delay.is_some() { Phase::Retrying } else { Phase::Manual };
        delay
    }

    pub fn poll(&mut self, now: Instant, paused: bool) -> bool {
        if matches!(self.phase, Phase::Resuming | Phase::Pausing) { return true; }
        if !paused {
            self.request(false);
            return true;
        }
        if self.next.is_some_and(|deadline| now >= deadline) {
            self.next = None;
            self.retries += 1;
            self.phase = Phase::Resuming;
            return true;
        }
        false
    }

    pub fn wait(&self, now: Instant) -> Duration {
        // Console/signal shutdown does not have a thread handle to unpark.
        let limit = Duration::from_millis(250);
        self.next.map_or(limit, |deadline| deadline.saturating_duration_since(now).min(limit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_is_acknowledged_only_after_the_old_reader_stops() {
        let mut life = Lifecycle::default();
        life.request(true);
        assert!(!life.settled(true, true));
        assert_eq!(life.phase, Phase::Pausing);
        assert!(!life.phase.actionable());
        assert!(life.settled(true, false));
        assert!(life.phase.actionable());
        life.request(false);
        assert!(!life.settled(false, true));
        assert_eq!(life.phase, Phase::Resuming);
        assert!(life.settled(false, false));
        assert_eq!(life.phase, Phase::Active);
    }
    #[test]
    fn six_retries_use_monotonic_time_then_wait_for_explicit_resume() {
        let mut life = Lifecycle::default();
        let mut now = Instant::now();
        for delay in [1, 2, 4, 8, 15, 30] {
            let wait = Duration::from_secs(delay);
            assert_eq!(life.failed(now), Some(wait));
            assert!(life.phase.actionable());
            assert!(!life.poll(now + wait - Duration::from_millis(1), true));
            now += wait;
            assert!(life.poll(now, true));
            assert_eq!(life.phase, Phase::Resuming);
        }
        assert_eq!(life.failed(now), None);
        assert_eq!(life.phase, Phase::Manual);
        assert!(!life.poll(now + Duration::from_secs(999), true));
        life.request(false);
        assert!(life.poll(now, false));
        assert!(life.settled(false, false));
        assert_eq!(life.failed(now), Some(Duration::from_secs(1)));
    }
    #[test]
    fn explicit_requests_preempt_a_pending_retry_and_success_resets_the_budget() {
        let mut life = Lifecycle::default();
        let now = Instant::now();
        life.failed(now);
        life.request(true);
        assert!(life.poll(now, true));
        assert!(life.settled(true, false));
        assert!(!life.poll(now + Duration::from_secs(3), true));
        life.request(false);
        life.failed(now);
        assert!(life.poll(now + Duration::from_secs(1), true));
        assert!(life.settled(false, false));
        assert_eq!(life.failed(now), Some(Duration::from_secs(1)));
        assert!(life.poll(now, false));
    }
}
