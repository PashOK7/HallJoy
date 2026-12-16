use crate::midi_performance::{CLEANUP_CAPACITY, OutputLedger};
use std::ffi::c_void;

pub(crate) const MAX_QUEUE_AGE_MS: u64 = 50;
const RETRY_DELAY_MS: u64 = 1000;
pub(crate) const MAX_PRESSURE_BATCH: usize = 32;
pub fn same_pressure(first: u32, next: u32) -> bool {
    first & 0xf0 == 0xa0 && (first & 0xffff) == (next & 0xffff)
}

const BAD_DEVICE_ID: u32 = 2;
const INVALID_HANDLE: u32 = 5;

type Context = *mut c_void;
type Port = usize;

#[repr(C)]
#[derive(Default)]
struct WorkerStatus {
    epoch: u64,
    wake: i32,
    stopping: bool,
}

#[repr(C)]
#[derive(Default)]
struct QueueEvent {
    epoch: u64,
    queued_ms: u64,
    profile: *const c_void,
    message: u32,
}

#[repr(u32)]
#[derive(Clone, Copy)]
enum QueueOp {
    Next = 1,
    Prefetch,
    DiscardPrefetched,
}

#[derive(Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Disabled,
    Monitor,
    Port,
}

#[repr(u32)]
#[derive(Clone, Copy)]
enum State {
    Monitor = 1,
    Connected,
    MissingPort,
    Error,
    Disabled,
}

#[repr(u32)]
enum Metric {
    QueueAge = 1,
    MergedPressure,
}

#[repr(C)]
struct WorkerApi {
    status: extern "C" fn(Context, &mut WorkerStatus),
    clock: extern "C" fn(bool) -> u64,
    queue: extern "C" fn(Context, QueueOp, &mut QueueEvent) -> bool,
    profile_changed: extern "C" fn(Context) -> bool,
    select_profile: extern "C" fn(Context) -> u32,
    publish_route: extern "C" fn(Context, bool),
    invalidate: extern "C" fn(),
    expire: extern "C" fn(u64, u64),
    set_state: extern "C" fn(State, u32),
    open: extern "C" fn(Context, &mut Port) -> u32,
    send: extern "C" fn(Port, u32) -> u32,
    close: extern "C" fn(Port),
    sent: extern "C" fn(Context, u64, u32, u32),
    clear_delivered: extern "C" fn(),
    metric: extern "C" fn(Metric, u64),
    wait: extern "C" fn(i32) -> bool,
    failed: extern "C" fn(),
}

struct Worker<'a> {
    api: &'a WorkerApi,
    ctx: Context,
    mode: Mode,
    port: Port,
    seen_epoch: u64,
    next_retry: u64,
    ledger: OutputLedger,
}

impl Worker<'_> {
    fn status(&self) -> WorkerStatus {
        let mut state = WorkerStatus::default();
        (self.api.status)(self.ctx, &mut state);
        state
    }

    fn send(&mut self, message: u32) -> u32 {
        let error = (self.api.send)(self.port, message);
        (self.api.sent)(self.ctx, self.seen_epoch, message, error);
        if error == 0 {
            self.ledger.complete(message);
        }
        error
    }

    fn release(&mut self) -> u32 {
        let mut cleanup = [0; CLEANUP_CAPACITY];
        let count = self.ledger.clear(&mut cleanup);
        let mut last_error = 0;
        if self.port != 0 {
            for &message in &cleanup[..count] {
                let error = self.send(message);
                if error != 0 {
                    last_error = error;
                }
            }
        }
        (self.api.clear_delivered)();
        last_error
    }

    fn close(&mut self) {
        if self.port != 0 {
            (self.api.publish_route)(self.ctx, false);
        }
        self.release();
        if self.port != 0 {
            (self.api.close)(std::mem::take(&mut self.port));
        }
    }

    fn try_open(&mut self) -> bool {
        if self.port != 0 || self.mode != Mode::Port || (self.api.clock)(false) < self.next_retry {
            return false;
        }
        let mut port = 0;
        let error = (self.api.open)(self.ctx, &mut port);
        if error == 0 && port != 0 {
            self.port = port;
            // Do not play any attacks captured for the old output, or replay
            // an already-held input as a new press when the port returns.
            (self.api.invalidate)();
            (self.api.publish_route)(self.ctx, true);
            (self.api.set_state)(State::Connected, 0);
            return true;
        }

        let error = if error == 0 { INVALID_HANDLE } else { error };
        self.next_retry = (self.api.clock)(false).saturating_add(RETRY_DELAY_MS);
        let state = if error == BAD_DEVICE_ID {
            State::MissingPort
        } else {
            State::Error
        };
        (self.api.set_state)(state, error);
        false
    }

    fn recover(&mut self, error: u32) {
        self.close();
        (self.api.set_state)(State::Error, error);
        self.next_retry = (self.api.clock)(false).saturating_add(RETRY_DELAY_MS);
    }

    fn handle_event(&mut self, mut event: QueueEvent) {
        if event.epoch != self.status().epoch {
            return;
        }
        if (self.api.profile_changed)(self.ctx) {
            self.close();
            self.mode = match (self.api.select_profile)(self.ctx) {
                1 => Mode::Monitor,
                2 => Mode::Port,
                _ => Mode::Disabled,
            };
            self.next_retry = 0;
        }
        match self.mode {
            Mode::Disabled => {
                (self.api.set_state)(State::Disabled, 0);
                return;
            }
            Mode::Monitor => {
                (self.api.set_state)(State::Monitor, 0);
                return;
            }
            Mode::Port => {}
        }

        if self.try_open() || self.port == 0 || event.message == 0 {
            return;
        }
        if event.message & 0xf0 == 0xa0 {
            self.coalesce_pressure(&mut event);
        }

        let status = self.status();
        if status.stopping || event.epoch != status.epoch {
            return;
        }
        let age = (self.api.clock)(true).saturating_sub(event.queued_ms);
        (self.api.metric)(Metric::QueueAge, age);
        if age >= MAX_QUEUE_AGE_MS {
            (self.api.expire)(event.epoch, age);
            return;
        }

        if self.ledger.prepare(event.message) {
            let error = self.send(event.message);
            if error != 0 {
                self.recover(error);
                (self.api.invalidate)();
            }
        }
    }

    fn coalesce_pressure(&mut self, event: &mut QueueEvent) {
        let mut pending = QueueEvent::default();
        let mut merged = 0;
        for _ in 1..MAX_PRESSURE_BATCH {
            if !(self.api.queue)(self.ctx, QueueOp::Prefetch, &mut pending) {
                break;
            }
            // Leave the first different item in the host's prefetched slot.
            // That preserves the order of note edges, other notes and epochs.
            if pending.epoch != event.epoch
                || pending.profile != event.profile
                || !same_pressure(event.message, pending.message)
            {
                break;
            }
            event.message = pending.message;
            (self.api.queue)(self.ctx, QueueOp::DiscardPrefetched, &mut pending);
            merged += 1;
        }
        if merged != 0 {
            (self.api.metric)(Metric::MergedPressure, merged);
        }
    }

    fn run(&mut self) -> bool {
        self.seen_epoch = self.status().epoch;
        loop {
            let status = self.status();
            if status.stopping {
                return true;
            }
            if status.epoch != self.seen_epoch {
                let error = self.release();
                if error != 0 {
                    self.recover(error);
                }
                self.seen_epoch = status.epoch;
            }
            let mut event = QueueEvent::default();
            if (self.api.queue)(self.ctx, QueueOp::Next, &mut event) {
                self.handle_event(event);
                continue;
            }

            // Recover a disconnected destination even when the keyboard is idle.
            self.try_open();
            if !(self.api.wait)(status.wake) {
                return false;
            }
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_midi_run_worker_v1(ctx: Context, api: &WorkerApi) {
    let mut worker = Worker {
        api,
        ctx,
        mode: Mode::Disabled,
        port: 0,
        seen_epoch: 0,
        next_retry: 0,
        ledger: OutputLedger::default(),
    };
    if !worker.run() {
        (api.failed)();
    }
    worker.close();
}
