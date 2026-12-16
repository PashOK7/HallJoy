//! Coalescing discovery worker. No hardware handles cross this boundary.
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering::*},
    mpsc,
};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[derive(Default)]
struct Signal {
    stop: AtomicBool,
    pending: AtomicBool,
}
struct Worker {
    signal: Arc<Signal>,
    done: Option<mpsc::Receiver<()>>,
    handle: JoinHandle<()>,
}

impl Worker {
    fn new(mut scan: impl FnMut(&AtomicBool) -> bool + Send + 'static) -> std::io::Result<Self> {
        let signal = Arc::new(Signal::default());
        let flags = signal.clone();
        let (tx, done) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("halljoy-discovery".into())
            .spawn(move || {
                while !flags.stop.load(Acquire) {
                    if !flags.pending.swap(false, AcqRel) {
                        thread::park();
                    } else if !scan(&flags.stop) {
                        break;
                    }
                }
                let _ = tx.send(());
            })?;
        Ok(Self {
            signal,
            done: Some(done),
            handle,
        })
    }
    fn wake(&self) {
        if !self.signal.pending.swap(true, AcqRel) {
            self.handle.thread().unpark();
        }
    }
    fn cancel(&self) {
        self.signal.stop.store(true, Release);
        self.handle.thread().unpark();
    }
}

static SERVICE: Mutex<Option<Worker>> = Mutex::new(None);
// The C++ callback is an exception barrier. Its context remains live until a
// successful join, including when a slow system enumeration times out.
#[unsafe(no_mangle)]
extern "C" fn halljoy_discovery_start_v1(
    scan: extern "C" fn(*const AtomicBool, u32) -> u32,
) -> u32 {
    let mut slot = SERVICE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(worker) = slot.as_ref() {
        return (!worker.signal.stop.load(Acquire) && !worker.handle.is_finished()).into();
    }
    let mut first = true;
    let Ok(worker) = Worker::new(move |cancel| {
        let result = scan(cancel, first.into());
        first = false;
        result == 0
    }) else {
        return 0;
    };
    *slot = Some(worker);
    1
}
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_discovery_stopping_v1(cancel: *const AtomicBool) -> u32 {
    unsafe { cancel.as_ref() }
        .is_none_or(|stop| stop.load(Acquire))
        .into()
}
#[unsafe(no_mangle)]
extern "C" fn halljoy_discovery_wake_v1() {
    if let Some(worker) = SERVICE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        worker.wake();
    }
}
#[unsafe(no_mangle)]
extern "C" fn halljoy_discovery_stop_v1() -> u32 {
    // Do not block a device notification or a worker callback on the join.
    static STOP_LOCK: Mutex<()> = Mutex::new(());
    let _stop = STOP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let wait = {
        let mut slot = SERVICE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(worker) = slot.as_mut() else {
            return 1;
        };
        worker.cancel();
        let Some(done) = worker.done.take() else {
            return 0;
        };
        done
    };
    let result = wait.recv_timeout(Duration::from_secs(5));
    let mut slot = SERVICE.lock().unwrap_or_else(|e| e.into_inner());
    if matches!(result, Err(mpsc::RecvTimeoutError::Timeout)) {
        if let Some(worker) = slot.as_mut() {
            worker.done = Some(wait);
        }
        return 0;
    }
    if let Some(worker) = slot.take() {
        let _ = worker.handle.join();
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_worker_coalesces_notifications_and_does_not_reopen_on_stop() {
        let (sender, events) = mpsc::channel();
        let (go, wait) = mpsc::channel();
        let worker = Worker::new(move |_| {
            sender.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(3)).is_ok()
        })
        .unwrap();
        let limit = Duration::from_secs(2);
        worker.wake();
        events.recv_timeout(limit).unwrap();
        for _ in 0..100 {
            worker.wake();
        }
        go.send(()).unwrap();
        events.recv_timeout(limit).unwrap();
        worker.cancel();
        worker.wake();
        go.send(()).unwrap();
        worker.done.unwrap().recv_timeout(limit).unwrap();
        worker.handle.join().unwrap();
        assert!(events.try_recv().is_err());
    }
}
