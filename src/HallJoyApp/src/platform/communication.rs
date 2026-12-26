//! Observe established reader sessions at the existing discovery cadence.
//! A slow change-only keyboard and a key held still are both healthy.
//! No USB work, key data, or shared locks in this observer.
use super::{BTreeMap, BTreeSet, Duration, Instant, PathBuf, Relaxed, Session, io};

#[derive(Default)]
struct Link {
    live: bool,
    last_drop: Option<Instant>,
    healthy: Option<Instant>,
    warning: bool,
}

impl Link {
    fn connected(&mut self, now: Instant) {
        self.warning = self.visible(now);
        self.live = true;
        let since = *self.healthy.get_or_insert(now);
        if now.saturating_duration_since(since) >= Duration::from_secs(15) {
            self.warning = false;
            self.last_drop = None;
        }
    }

    fn dropped(&mut self, now: Instant) {
        if self.live {
            self.warning |= self.last_drop.is_some_and(|then|
                now.saturating_duration_since(then) <= Duration::from_secs(30));
            self.last_drop = Some(now);
        }
        self.live = false;
        self.healthy = None;
    }

    fn visible(&self, now: Instant) -> bool {
        self.warning || (!self.live && self.last_drop.is_some_and(|then|
            now.saturating_duration_since(then) >= Duration::from_millis(1500)))
    }
}

#[derive(Default)]
pub(super) struct Connections(BTreeMap<PathBuf, Link>);

impl Connections {
    pub(super) fn clear(&mut self) { self.0.clear(); }

    pub(super) fn remove(&mut self, port: &PathBuf) { self.0.remove(port); }

    pub(super) fn ended(&mut self, port: &PathBuf, proved: bool, result: &io::Result<()>, now: Instant) {
        // A device explicitly held by another process is different from
        // an unsupported first probe or a permission problem.
        let conflict = result.as_ref().is_err_and(super::host::conflict);
        if !proved && !conflict { return; }
        let link = self.0.entry(port.clone()).or_default();
        if proved {
            // A short-lived reader can start and end between two scans.
            link.connected(now);
            link.dropped(now);
        }
        if conflict || (proved && result.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::InvalidData)) {
            link.warning = true;
            link.healthy = None;
        }
    }

    pub(super) fn update(
        &mut self, present: &BTreeSet<PathBuf>, sessions: &BTreeMap<PathBuf, Session>, now: Instant,
    ) -> bool {
        // Explicit unplug, port replacement and epoch changes retire the
        // old identity. Never transfer its warning to the next keyboard.
        self.0.retain(|p, _| present.contains(p));
        let mut warning = false;
        for (port, link) in &mut self.0 {
            if let Some(session) = sessions.get(port)
                && !session.cancelled.load(Relaxed) && session.proved.load(Relaxed)
            {
                link.connected(now);
            }
            warning |= link.visible(now);
        }
        warning
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unchanged_depth_is_healthy_and_loss_requires_a_proved_reader() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut link = Link::default();
        link.dropped(start);
        assert!(!link.visible(at(3000)));
        link.connected(at(4000));
        assert!(!link.visible(at(64000)));
        link.dropped(at(64000));
        assert!(!link.visible(at(65499)));
        assert!(link.visible(at(65500)));
        link.connected(at(65600));
        assert!(link.visible(at(80599)));
        link.connected(at(80600));
        assert!(!link.visible(at(80600)));
        link.dropped(at(80601));
        assert!(!link.visible(at(80601)));
    }
    #[test]
    fn short_drops_are_per_attachment_and_removal_cannot_latch_a_banner() {
        let t = Instant::now();
        let a = PathBuf::from("a");
        let b = PathBuf::from("b");
        let mut monitor = Connections::default();
        let sessions = BTreeMap::new();
        let present = BTreeSet::from([a.clone(), b.clone()]);
        let fail = Err(io::Error::from(io::ErrorKind::PermissionDenied));
        monitor.ended(&a, false, &fail, t);
        monitor.ended(&b, false, &Err(io::ErrorKind::InvalidData.into()), t);
        assert!(!monitor.update(&present, &sessions, t + Duration::from_secs(5)));
        let next = t + Duration::from_secs(6);
        for id in [&a, &b] { monitor.ended(id, true, &fail, next); }
        assert!(!monitor.update(&present, &sessions, next));
        monitor.ended(&a, true, &fail, next);
        assert!(monitor.update(&present, &sessions, next));
        assert!(!monitor.update(&BTreeSet::from([b.clone()]), &sessions, next));
        monitor.clear();
        assert!(!monitor.update(&present, &sessions, next + Duration::from_secs(2)));
        monitor.ended(&a, true, &Err(io::ErrorKind::InvalidData.into()), next);
        assert!(monitor.update(&present, &sessions, next));
        monitor.remove(&a);
        monitor.ended(&b, false, &Err(io::Error::from_raw_os_error(32)), next);
        assert_eq!(monitor.update(&present, &sessions, next), cfg!(windows));
        #[cfg(unix)]
        {
            monitor.ended(&b, false, &Err(io::ErrorKind::ResourceBusy.into()), next);
            assert!(monitor.update(&present, &sessions, next));
        }
    }
}
