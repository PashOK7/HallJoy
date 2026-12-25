//! One in-flight write and one replaceable snapshot per desktop session.
//! The caller owns the profile lock until the worker has drained.
use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

struct Snapshot {
    path: PathBuf,
    bytes: Vec<u8>,
    deadline: Instant,
}

#[derive(Default)]
struct State {
    writing: Option<PathBuf>,
    pending: Option<Snapshot>,
    failed: Option<(Snapshot, io::Error)>,
    flush: bool,
    stop: bool,
}

#[derive(Default)]
struct Queue {
    state: Mutex<State>,
    changed: Condvar,
}

pub struct Autosave {
    queue: Arc<Queue>,
    worker: Option<JoinHandle<()>>,
}

impl Autosave {
    pub fn start() -> io::Result<Self> {
        Self::spawn(|path, bytes| crate::profile_files::publish(path, bytes, true))
    }

    fn spawn(mut commit: impl FnMut(&Path, &[u8]) -> io::Result<()> + Send + 'static) -> io::Result<Self> {
        let queue = Arc::new(Queue::default());
        let shared = Arc::clone(&queue);
        let worker = thread::Builder::new().name("halljoy-autosave".into()).spawn(move || {
            let Queue { state, changed } = &*shared;
            let mut slot = state.lock().unwrap();
            loop {
                let Some(next) = &slot.pending else {
                    if slot.stop { break; }
                    slot.flush = false;
                    slot = changed.wait(slot).unwrap();
                    continue;
                };
                let wait = next.deadline.saturating_duration_since(Instant::now());
                if !slot.flush && !slot.stop && !wait.is_zero() {
                    slot = changed.wait_timeout(slot, wait).unwrap().0;
                    continue;
                }
                let job = slot.pending.take().unwrap();
                slot.writing = Some(job.path.clone());
                drop(slot);
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                    || commit(&job.path, &job.bytes)
                )).unwrap_or_else(|_| Err(io::Error::other("Profile writer failed")));
                slot = state.lock().unwrap();
                slot.writing = None;
                if slot.pending.is_none() {
                    slot.failed = result.err().map(|error| (job, error));
                }
                changed.notify_all();
            }
        })?;
        Ok(Self { queue, worker: Some(worker) })
    }

    /// Validate and apply the edit before making it visible to the writer.
    /// A failed application must never replace a previously queued edit.
    pub fn submit(&self, path: PathBuf, bytes: Vec<u8>, apply: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        let mut slot = self.queue.state.lock().unwrap();
        if slot.writing.as_ref().is_some_and(|p| p != &path)
            || slot.pending.as_ref().is_some_and(|job| job.path != path)
            || slot.failed.as_ref().is_some_and(|(job, _)| job.path != path)
        {
            return Err(io::Error::other("Finish saving the previous profile first"));
        }
        apply()?;
        let deadline = slot.pending.as_ref().map_or_else(
            || Instant::now() + Duration::from_millis(24), |job| job.deadline,
        );
        let notify = slot.pending.is_none();
        slot.failed = None;
        slot.pending = Some(Snapshot { path, bytes, deadline });
        if notify { self.queue.changed.notify_all(); }
        Ok(())
    }

    pub fn error(&self) -> Option<String> {
        let slot = self.queue.state.lock().unwrap();
        slot.failed.as_ref().map(|(_, error)| error.to_string())
    }

    pub fn retry(&self) {
        let mut slot = self.queue.state.lock().unwrap();
        if let Some((job, _)) = slot.failed.take() {
            slot.pending = Some(job);
            slot.flush = true;
            self.queue.changed.notify_all();
        }
    }

    pub fn flush(&self) -> io::Result<()> {
        let mut slot = self.queue.state.lock().unwrap();
        if slot.pending.is_some() {
            slot.flush = true;
            self.queue.changed.notify_all();
        }
        while slot.writing.is_some() || slot.pending.is_some() {
            slot = self.queue.changed.wait(slot).unwrap();
        }
        if let Some((_, error)) = &slot.failed {
            return Err(io::Error::new(error.kind(), error.to_string()));
        }
        Ok(())
    }
}

impl Drop for Autosave {
    fn drop(&mut self) {
        self.queue.state.lock().unwrap().stop = true;
        self.queue.changed.notify_all();
        if let Some(worker) = self.worker.take() { let _ = worker.join(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn slow_disk_never_blocks_edits_and_only_latest_pending_snapshot_is_published() {
        let (sent, received) = channel();
        let (resume, wait) = channel();
        let worker = Autosave::spawn(move |_, bytes| {
            sent.send(bytes[0]).unwrap();
            if bytes == [0] { wait.recv_timeout(Duration::from_secs(5)).unwrap(); }
            Ok(())
        }).unwrap();
        let path = PathBuf::from("settings.ini");
        worker.submit(path.clone(), vec![0], || Ok(())).unwrap();
        assert_eq!(received.recv_timeout(Duration::from_secs(3)).unwrap(), 0);
        for n in 1..=200 { worker.submit(path.clone(), vec![n], || Ok(())).unwrap(); }
        assert!(worker.submit(path.clone(), vec![201], || Err(io::Error::other("engine"))).is_err());
        assert!(worker.submit("other.ini".into(), vec![202], || panic!("wrong path")).is_err());
        resume.send(()).unwrap();
        worker.flush().unwrap();
        assert_eq!(received.try_recv().unwrap(), 200);
        assert!(received.try_recv().is_err());
        worker.submit("other.ini".into(), vec![203], || Ok(())).unwrap();
        drop(worker);
        assert_eq!(received.try_recv().unwrap(), 203);
    }

    #[test]
    fn a_failed_flush_is_sticky_and_retry_keeps_the_original_bytes() {
        let mut attempts = 0;
        let worker = Autosave::spawn(move |_, bytes| {
            attempts += 1;
            assert_eq!(bytes, b"preserve");
            if attempts == 1 { return Err(io::ErrorKind::PermissionDenied.into()); }
            Ok(())
        }).unwrap();
        worker.submit("settings.ini".into(), b"preserve".to_vec(), || Ok(())).unwrap();
        for _ in 0..2 {
            assert_eq!(worker.flush().unwrap_err().kind(), io::ErrorKind::PermissionDenied);
            assert!(worker.error().is_some());
        }
        worker.retry();
        worker.flush().unwrap();
        assert!(worker.error().is_none());
    }
}
