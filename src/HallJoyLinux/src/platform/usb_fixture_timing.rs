//! Timing for the single, passive CritHit dummy gadget. Only compiled into
//! desktop tests. Measure guest clock intervals, never claim physical latency.
use super::usb_fixture_tests::travel;
use evdev::{AbsoluteAxisCode, EventType, SynchronizationCode, raw_stream::RawDevice};
use std::{
    fs::File,
    io,
    os::fd::AsRawFd,
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Instant,
};

static START: OnceLock<Instant> = OnceLock::new();
static READ: AtomicU64 = AtomicU64::new(0);
static SUBMIT: AtomicU64 = AtomicU64::new(0);

pub(super) fn received() {
    if let Some(start) = START.get() {
        READ.store(start.elapsed().as_nanos() as u64, Relaxed);
    }
}
pub(super) fn submitting() {
    if let Some(start) = START.get() {
        SUBMIT.store(start.elapsed().as_nanos() as u64, Relaxed);
    }
}

// Read raw evdev packets on a separate descriptor. A synchronized reader
// could hide SYN_DROPPED by reconstructing the final controller state.
fn observe(device: &mut RawDevice, count: usize, pressed: bool) -> io::Result<Instant> {
    let mut sample = 0;
    let mut axis = None;
    let mut fd = libc::pollfd {
        fd: device.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    loop {
        // SAFETY: fd is a single writable pollfd and device stays open.
        let result = unsafe { libc::poll(&mut fd, 1, 2000) };
        if result < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        assert!(
            result > 0 && fd.revents == libc::POLLIN,
            "lost transition {sample}/{count}"
        );
        let events = device.fetch_events()?;
        let observed = Instant::now();
        for event in events {
            match (event.event_type(), event.code()) {
                (EventType::ABSOLUTE, code) if code == AbsoluteAxisCode::ABS_X.0 => {
                    assert!(
                        axis.replace(event.value()).is_none(),
                        "multiple X values per frame"
                    );
                }
                (EventType::SYNCHRONIZATION, code) => {
                    assert_eq!(
                        code,
                        SynchronizationCode::SYN_REPORT.0,
                        "controller queue overflow"
                    );
                    assert_eq!(
                        axis.take(),
                        Some(if (sample % 2 == 0) == pressed {
                            16384
                        } else {
                            0
                        })
                    );
                    sample += 1;
                }
                _ => {}
            }
        }
        if sample >= count {
            assert_eq!(sample, count, "extra gamepad frames");
            assert!(axis.is_none());
            return Ok(observed);
        }
    }
}

fn distribution(name: &str, values: &mut [u64]) {
    values.sort_unstable();
    let percentile = |p: usize| values[(p * values.len()).div_ceil(100) - 1];
    println!(
        "GUEST_TIMING_NS {name} n={} p50={} p95={} p99={} max={}",
        values.len(),
        percentile(50),
        percentile(95),
        percentile(99),
        percentile(100)
    );
}

pub(super) fn run(gadget: &mut File) -> io::Result<()> {
    let (_, mut reader) = evdev::raw_stream::enumerate()
        .find(|(_, d)| d.name() == Some("HallJoy Virtual Gamepad"))
        .ok_or_else(|| io::Error::other("no independent evdev reader"))?;
    let start = *START.get_or_init(Instant::now);
    let mut mapping = [0; 256];
    let mut consumer = [0; 256];
    let mut round_trip = [0; 256];
    for i in 0..mapping.len() {
        let sent = start.elapsed().as_nanos() as u64;
        travel(gadget, 7, 180)?;
        let observed = observe(&mut reader, 1, true)?
            .duration_since(start)
            .as_nanos() as u64;
        let acquired = READ.load(Relaxed);
        let submitted = SUBMIT.load(Relaxed);
        assert!(sent <= acquired && acquired <= submitted && submitted <= observed);
        mapping[i] = submitted - acquired;
        consumer[i] = observed - acquired;
        round_trip[i] = observed - sent;
        travel(gadget, 7, 0)?;
        // The release for each measurement is also observed independently.
        observe(&mut reader, 1, false)?;
    }
    distribution("read_to_submit", &mut mapping);
    distribution("read_to_evdev", &mut consumer);
    distribution("gadget_to_evdev", &mut round_trip);
    // No acknowledgement between reports in this second pass.
    const BURST: usize = 128;
    std::thread::scope(|scope| {
        let sending = scope.spawn(|| {
            for i in 0..BURST {
                travel(gadget, 7, if i % 2 == 0 { 180 } else { 0 })?;
            }
            Ok::<_, io::Error>(())
        });
        observe(&mut reader, BURST, true)?;
        sending.join().unwrap()
    })?;
    println!("GUEST_TIMING_CHECK=PASS");
    Ok(())
}
