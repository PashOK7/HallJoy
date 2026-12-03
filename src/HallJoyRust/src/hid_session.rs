use core::ffi::c_void;

const INFINITE: u32 = u32::MAX;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Event {
    Ignore,
    Invalid,
    Travel,
    Control,
    Timeout,
    IoError(u32),
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Sample,
    Timeout,
    Stopped,
    Invalid,
    IoError(u32),
}

fn read_until_sample(
    deadline: u64,
    accept_control: bool,
    mut now: impl FnMut() -> u64,
    mut stopped: impl FnMut() -> bool,
    mut read: impl FnMut(u32) -> Event,
) -> Outcome {
    loop {
        if stopped() {
            return Outcome::Stopped;
        }
        let timeout = if deadline == 0 {
            INFINITE
        } else {
            let remaining = deadline.saturating_sub(now());
            if remaining == 0 {
                return Outcome::Timeout;
            }
            remaining.min(u64::from(INFINITE - 1)) as u32
        };
        let outcome = match read(timeout) {
            Event::Travel => Outcome::Sample,
            Event::Control if accept_control => Outcome::Sample,
            Event::Invalid => Outcome::Invalid,
            Event::Timeout => Outcome::Timeout,
            Event::IoError(error) => Outcome::IoError(error),
            Event::Ignore | Event::Control => continue,
        };
        // A completed read can arrive alongside the local shutdown signal.
        if stopped() {
            return Outcome::Stopped;
        }
        return outcome;
    }
}

#[repr(C)]
pub struct Port {
    context: *mut c_void,
    now: extern "C" fn(*mut c_void) -> u64,
    stopped: extern "C" fn(*mut c_void) -> u32,
    read: extern "C" fn(*mut c_void, u32, &mut u32) -> u32,
}

/// Callbacks run synchronously. The port, its context and all I/O buffers stay
/// owned by the platform adapter. Callbacks must not unwind across this ABI.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_hid_read_sample_v1(
    port: &Port,
    deadline: u64,
    accept_control: u32,
    native_error: &mut u32,
) -> u32 {
    *native_error = 0;
    let outcome = read_until_sample(
        deadline,
        accept_control != 0,
        || (port.now)(port.context),
        || (port.stopped)(port.context) != 0,
        |timeout| {
            let mut error = 0;
            match (port.read)(port.context, timeout, &mut error) {
                0 => Event::Ignore,
                2 => Event::Travel,
                3 => Event::Control,
                4 => Event::Timeout,
                5 => Event::IoError(error),
                _ => Event::Invalid,
            }
        },
    );
    match outcome {
        Outcome::Sample => 0,
        Outcome::Timeout => 1,
        Outcome::Stopped => 2,
        Outcome::Invalid => 3,
        Outcome::IoError(error) => {
            *native_error = error;
            4
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    #[test]
    fn proof_ignores_control_without_resetting_deadline() {
        let clock = Cell::new(100);
        let mut reports = [
            (30, Event::Control),
            (20, Event::Ignore),
            (10, Event::Travel),
        ]
        .into_iter();
        let sample = read_until_sample(
            130,
            false,
            || clock.get(),
            || false,
            |timeout| {
                let (expected, event) = reports.next().unwrap();
                assert_eq!(timeout, expected);
                clock.set(clock.get() + 10);
                event
            },
        );
        assert_eq!(sample, Outcome::Sample);
        assert!(reports.next().is_none());
        assert_eq!(
            read_until_sample(100, false, || 100, || false, |_| unreachable!()),
            Outcome::Timeout
        );
    }

    #[test]
    fn shutdown_wins_over_completion_and_remote_abort_is_an_io_result() {
        let stop = Cell::new(false);
        let sample = read_until_sample(
            0,
            true,
            || unreachable!(),
            || stop.get(),
            |timeout| {
                assert_eq!(timeout, INFINITE);
                stop.set(true);
                Event::Travel
            },
        );
        assert_eq!(sample, Outcome::Stopped);
        assert_eq!(
            read_until_sample(0, false, || 0, || false, |_| Event::IoError(995)),
            Outcome::IoError(995)
        );
        assert_eq!(
            read_until_sample(0, true, || 0, || false, |_| Event::Control),
            Outcome::Sample
        );
        assert_eq!(
            read_until_sample(0, true, || 0, || false, |_| Event::Invalid),
            Outcome::Invalid
        );
    }
}

// Retry a lost, proven session on the same path. A passive session that has
// never received a sample releases its provisional claim on a transport error.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_hid_retry_delay_v1(
    error: u32,
    release_unproven: u32,
    prerequisite_retry_ms: u32,
) -> u32 {
    const SERVICE_NOT_ACTIVE: u32 = 1062;
    const TRANSPORT_RETRY_MS: u32 = 500;
    if error == SERVICE_NOT_ACTIVE {
        prerequisite_retry_ms
    } else if release_unproven != 0 {
        INFINITE
    } else {
        TRANSPORT_RETRY_MS
    }
}

#[cfg(test)]
#[test]
fn retry_preserves_proof_and_only_local_stop_ends_confirmed_sessions() {
    const DRIVER_ABORTED: u32 = 995;
    const UNPLUGGED: u32 = 1167;
    const SERVICE_NOT_ACTIVE: u32 = 1062;
    assert_eq!(halljoy_hid_retry_delay_v1(UNPLUGGED, 1, 200), INFINITE);
    assert_eq!(halljoy_hid_retry_delay_v1(UNPLUGGED, 0, 200), 500);
    assert_eq!(halljoy_hid_retry_delay_v1(DRIVER_ABORTED, 0, 200), 500);
    assert_eq!(halljoy_hid_retry_delay_v1(SERVICE_NOT_ACTIVE, 1, 200), 200);
}
