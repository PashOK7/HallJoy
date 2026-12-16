//! Native backend generations. Never hold the registry lock across a driver call.
//! The host owns OS handles. A failed join permanently excludes that worker.
use std::sync::Mutex;

const STOPPED: u8 = 0;
const STARTING: u8 = 1;
const RUNNING: u8 = 2;
const STOP_REQUESTED: u8 = 3;
const JOINED: u8 = 4;
const POISONED: u8 = 6;

const BEGIN: u8 = 1;
const CONFIRM: u8 = 2;
const FAIL: u8 = 3;
const STOP: u8 = 4;
const JOIN: u8 = 5;

const INVALID_GENERATION: u8 = 1;
const STALE: u8 = 2;
const EXHAUSTED: u8 = 3;
const INVALID_TRANSITION: u8 = 4;
const START_FAILED: u8 = 5;
const TIMEOUT: u8 = 7;
const WRONG_THREAD: u8 = 9;
const CONTRACT: u8 = 10;

// Named values mirror the Windows adapter's WorkerState, StartStatus and StopStatus.
mod start {
    pub const NEW: u8 = 0;
    pub const LIVE: u8 = 1;
    pub const PENDING: u8 = 2;
    pub const ACTIVE: u8 = 3;
    pub const FAILED: u8 = 4;
    pub const REJECT: u8 = 5;
}
mod stop {
    pub const REQUEST: u8 = 0;
    pub const JOINED: u8 = 1;
    pub const IDLE: u8 = 2;
    pub const TIMEOUT: u8 = 3;
    pub const POISONED: u8 = 5;
    pub const REJECT: u8 = 6;
}

#[repr(C)]
#[derive(Default, Copy, Clone, Debug, PartialEq)]
struct Fault {
    supplied: u64,
    active: u64,
    native: u32,
    code: u8,
    op: u8,
    from: u8,
    requested: u8,
}
#[repr(C)]
#[derive(Default, Copy, Clone, Debug)]
struct Decision {
    fault: Fault,
    owner: u64,
    generation: u64,
    state: u8,
    status: u8,
    invoke: u8,
    reserved: [u8; 5],
}
#[derive(Default, Clone, Copy)]
struct Worker {
    generation: u64,
    state: u8,
    fault: Fault,
    owner_fault: Fault,
}
#[derive(Default)]
struct Registry {
    owner: u64,
    workers: Vec<Worker>,
}
#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Call {
    owner: u64,
    generation: u64,
    returned: u64,
    native: u32,
    op: u8,
    status: u8,
    state: u8,
    error: u8,
}
impl Registry {
    fn apply(&mut self, index: usize, call: Call) -> Decision {
        let Call {
            owner,
            generation,
            returned,
            native,
            op,
            status,
            state,
            error,
        } = call;
        let rejected = if op >= STOP {
            stop::REJECT
        } else {
            start::REJECT
        };
        let reject = Decision {
            status: rejected,
            ..Decision::default()
        };
        if index >= 255 || op > JOIN || (op != 0 && owner == 0) {
            return reject;
        }
        if self.workers.len() <= index {
            self.workers.resize(index + 1, Worker::default());
        }
        let w = &mut self.workers[index];
        let before = w.state;
        let active = w.generation;
        let fault = |code, op, requested, supplied, native| Fault {
            code,
            op,
            requested,
            from: before,
            supplied,
            active,
            native,
        };
        if op == 0 {
            return Decision {
                owner: self.owner,
                generation: active,
                state: before,
                fault: if w.owner_fault.code != 0 {
                    w.owner_fault
                } else {
                    w.fault
                },
                ..reject
            };
        }
        if self.owner == 0 {
            self.owner = owner;
        }
        if self.owner != owner {
            w.owner_fault = fault(
                WRONG_THREAD,
                if op == FAIL { CONFIRM } else { op },
                before,
                active,
                0,
            );
            return reject;
        }
        w.owner_fault = Fault::default();
        let mut failure = Fault::default();
        let mut invoke = false;
        let result = match op {
            BEGIN => match before {
                STARTING => start::PENDING,
                RUNNING => start::ACTIVE,
                STOPPED | JOINED if active < u64::MAX => {
                    w.generation += 1;
                    w.state = STARTING;
                    w.fault = Fault::default();
                    invoke = true;
                    start::NEW
                }
                _ => {
                    failure = fault(
                        if matches!(before, STOPPED | JOINED) {
                            EXHAUSTED
                        } else {
                            INVALID_TRANSITION
                        },
                        op,
                        STARTING,
                        active,
                        0,
                    );
                    rejected
                }
            },
            CONFIRM | FAIL => {
                let target = if op == CONFIRM { RUNNING } else { STOPPED };
                if generation == 0 || generation != active {
                    failure = fault(
                        if generation == 0 {
                            INVALID_GENERATION
                        } else {
                            STALE
                        },
                        op,
                        target,
                        generation,
                        0,
                    );
                    rejected
                } else if before == RUNNING && op == CONFIRM {
                    start::ACTIVE
                } else if before != STARTING {
                    failure = fault(INVALID_TRANSITION, op, target, generation, native);
                    rejected
                } else if op == CONFIRM {
                    w.state = RUNNING;
                    start::LIVE
                } else {
                    w.state = STOPPED;
                    failure = fault(START_FAILED, op, STOPPED, generation, native);
                    w.fault = failure;
                    start::FAILED
                }
            }
            STOP => match before {
                STOPPED | JOINED => stop::IDLE,
                POISONED => {
                    failure = w.fault;
                    stop::POISONED
                }
                _ => {
                    invoke = before != STOP_REQUESTED;
                    w.state = STOP_REQUESTED;
                    stop::REQUEST
                }
            },
            JOIN => {
                let mismatch = active != generation || returned != generation;
                let ok = !mismatch && status == stop::JOINED && matches!(state, STOPPED | JOINED);
                if active == 0 {
                    failure = fault(
                        INVALID_GENERATION,
                        op,
                        if ok { JOINED } else { POISONED },
                        active,
                        0,
                    );
                    rejected
                } else if before == POISONED {
                    failure = w.fault;
                    stop::POISONED
                } else if ok && matches!(before, STOP_REQUESTED | JOINED) {
                    w.state = JOINED;
                    stop::JOINED
                } else if ok && before == STOPPED {
                    stop::IDLE
                } else if ok || matches!(before, STOPPED | JOINED) {
                    failure = fault(
                        INVALID_TRANSITION,
                        op,
                        if ok { JOINED } else { POISONED },
                        active,
                        if mismatch || ok { 0 } else { native },
                    );
                    rejected
                } else {
                    let reason = if mismatch {
                        CONTRACT
                    } else if status == stop::TIMEOUT {
                        TIMEOUT
                    } else if error == 0 {
                        CONTRACT
                    } else {
                        error
                    };
                    w.state = POISONED;
                    failure = fault(
                        reason,
                        op,
                        POISONED,
                        active,
                        if mismatch { 0 } else { native },
                    );
                    w.fault = failure;
                    if reason == TIMEOUT {
                        stop::TIMEOUT
                    } else {
                        stop::POISONED
                    }
                }
            }
            _ => return reject,
        };
        Decision {
            owner: self.owner,
            generation: w.generation,
            state: w.state,
            fault: failure,
            status: result,
            invoke: invoke.into(),
            reserved: [0; 5],
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_backend_step_v1(index: usize, call: Call) -> Decision {
    static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
        owner: 0,
        workers: Vec::new(),
    });
    REGISTRY
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .apply(index, call)
}

// The window queues Pause asynchronously. Resume may arrive on either side
// of its completion notification. Only the exact generation we requested
// belongs to this suspension. A manual pause or a failed pause is terminal.
#[derive(Default)]
struct PowerCycle {
    expected: Option<u64>,
    awake: bool,
}
impl PowerCycle {
    fn step(&mut self, event: u8, generation: u64, paused: bool) -> bool {
        match event {
            1 => {
                self.expected = generation.checked_add(1);
                self.awake = false;
            }
            2 => self.awake = true,
            3 => {}
            _ => self.expected = None,
        }
        let Some(expected) = self.expected else { return false };
        if generation > expected {
            self.expected = None;
        } else if self.awake && paused && generation == expected {
            self.expected = None;
            return true;
        }
        false
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_backend_power_v1(event: u8, generation: u64, paused: bool) -> bool {
    static POWER: Mutex<PowerCycle> = Mutex::new(PowerCycle {
        expected: None,
        awake: false,
    });
    POWER.lock().unwrap_or_else(|e| e.into_inner()).step(event, generation, paused)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wake_resumes_only_its_own_completed_pause_once_in_either_order() {
        let mut cycle = PowerCycle::default();
        assert!(!cycle.step(2, 4, true));
        assert!(!cycle.step(1, 5, false));
        assert!(!cycle.step(2, 5, false));
        assert!(cycle.step(3, 6, true));
        assert!(!cycle.step(2, 6, true));
        assert!(!cycle.step(1, 7, false));
        assert!(!cycle.step(3, 8, true));
        assert!(cycle.step(2, 8, true));
        assert!(!cycle.step(1, 9, false));
        assert!(!cycle.step(2, 12, true));
        assert!(!cycle.step(1, 13, false));
        assert!(!cycle.step(0, 13, false));
        assert!(!cycle.step(2, 14, true));
    }

    fn step(op: u8, token: u64) -> Call {
        Call {
            op,
            owner: 9,
            generation: token,
            ..Call::default()
        }
    }
    #[test]
    fn registry_generation_owner_delayed_first_frame_and_reconnect() {
        assert_eq!(std::mem::size_of::<Call>(), 32);
        assert_eq!(std::mem::size_of::<Decision>(), 48);
        let mut r = Registry::default();
        let a = r.apply(0, step(BEGIN, 0));
        assert_eq!((a.invoke, a.generation), (1, 1));
        assert_eq!(r.apply(0, step(BEGIN, 0)).invoke, 0);
        assert_eq!(r.apply(1, step(BEGIN, 0)).invoke, 1);
        assert_eq!(r.apply(1, step(FAIL, 1)).status, start::FAILED);
        assert_eq!(r.apply(1, step(BEGIN, 0)).generation, 2);
        assert_eq!(r.apply(1, step(CONFIRM, 1)).fault.code, STALE);
        assert_eq!(r.apply(1, step(CONFIRM, 2)).status, start::LIVE);
        assert_eq!(
            r.apply(
                0,
                Call {
                    owner: 7,
                    ..step(STOP, 1)
                }
            )
            .invoke,
            0
        );
        assert_eq!(r.apply(0, Call::default()).fault.code, WRONG_THREAD);
        assert_eq!(r.apply(0, step(STOP, 1)).invoke, 1);
        assert_eq!(r.apply(0, step(STOP, 1)).invoke, 0);
        assert_eq!(r.apply(0, step(CONFIRM, 1)).status, start::REJECT);
        assert_eq!(r.apply(0, step(BEGIN, 0)).invoke, 0);
        assert_eq!(
            r.apply(
                0,
                Call {
                    returned: 1,
                    state: JOINED,
                    status: stop::JOINED,
                    ..step(JOIN, 1)
                }
            )
            .state,
            JOINED
        );
        assert_eq!(r.apply(0, step(STOP, 1)).status, stop::IDLE);
        assert_eq!(r.apply(0, step(BEGIN, 0)).generation, 2);
        assert_eq!(r.apply(1, Call::default()).state, RUNNING);
    }
    #[test]
    fn timed_out_and_foreign_handles_are_never_reused() {
        for (returned, reason) in [(1, TIMEOUT), (2, CONTRACT)] {
            let mut r = Registry::default();
            r.apply(0, step(BEGIN, 0));
            r.apply(0, step(CONFIRM, 1));
            r.apply(0, step(STOP, 1));
            let bad = r.apply(
                0,
                Call {
                    returned,
                    status: stop::TIMEOUT,
                    native: 91,
                    ..step(JOIN, 1)
                },
            );
            assert_eq!(bad.fault.code, reason);
            assert_eq!(r.apply(0, step(BEGIN, 0)).invoke, 0);
            assert_eq!(r.apply(0, step(STOP, 1)).status, stop::POISONED);
            assert_eq!(r.apply(0, Call::default()).fault, bad.fault);
        }
    }
}
