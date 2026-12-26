//! Wired ATK RS6 V2 and RS8 Air, after the normal scale and matrix proof.
//! A transaction carries up to four consecutive physical positions, never arbitrary HIDs.
use crate::hex80::{Reading, halljoy_hex80_chunk};
use std::io;
use std::time::Duration;

const MAX_GROUPS: usize = 26;
const WAIT: Duration = Duration::from_millis(30);

const TRIAL: usize = 3;

pub(crate) trait Link<const N: usize> {
    fn now(&self) -> Duration;
    fn cancelled(&self) -> bool;
    fn priorities(&mut self, keys: &mut [u8; N]);
    fn send(&mut self, offset: u8) -> io::Result<()>;
    fn receive(&mut self, wait: Duration, packet: &mut [u8; 4096]) -> io::Result<usize>;
    fn publish(
        &mut self,
        offset: u8,
        data: &[Reading; 4],
        elapsed: Duration,
        sweep: bool,
    ) -> io::Result<()>;
    fn event(&mut self, code: u32, value: u32);
}

// Event values are aggregate only. No HIDs, positions or analog readings.
const SERIAL_US: u32 = 1;
const PAIRED_US: u32 = 2;
const WIDTH: u32 = 3;
const FAILURE: u32 = 4;
const REPEATS: u32 = 5;
const PERIOD_US: u32 = 6;
const MAX_GAP_US: u32 = 7;

#[derive(Default)]
struct Schedule {
    cursor: usize,
}

impl Schedule {
    // All digital bindings keep a slot per batch. Spend at most half
    // of the unbound slots on extra reads of complete axis/trigger groups.
    // The background cursor survives both batch boundaries and profile edits.
    fn plan<const GROUPS: usize>(&mut self, keys: &[u8]) -> ([u8; GROUPS], usize) {
        let classes: [u8; GROUPS] =
            std::array::from_fn(|i| *keys[i * 4..keys.len().min(i * 4 + 4)].iter().max().unwrap());
        let hot = classes.iter().filter(|&&c| c == 2).count();
        let spare = classes.iter().filter(|&&c| c == 0).count();
        let repeats = if hot == 0 { 1 } else { 1 + spare / (2 * hot) };
        if repeats == 1 {
            return (std::array::from_fn(|i| (i * 4) as u8), 1);
        }
        let mut result = [u8::MAX; GROUPS];
        for round in 0..repeats {
            let mut index = round * GROUPS / repeats;
            for (group, &class) in classes.iter().enumerate() {
                if class == 2 {
                    result[index] = (group * 4) as u8;
                    index += 1;
                }
            }
        }
        let mut buttons = classes.iter().enumerate().filter(|&(_, c)| *c == 1);
        for slot in &mut result {
            if *slot != u8::MAX {
                continue;
            }
            if let Some((group, _)) = buttons.next() {
                *slot = (group * 4) as u8;
            } else {
                while classes[self.cursor] != 0 {
                    self.cursor = (self.cursor + 1) % GROUPS;
                }
                *slot = (self.cursor * 4) as u8;
                self.cursor = (self.cursor + 1) % GROUPS;
            }
        }
        (result, repeats)
    }
}

#[derive(Clone, Copy)]
struct Pending {
    offset: u8,
    start: Duration,
}

fn micros(d: Duration) -> u32 {
    d.as_micros().min(u32::MAX as u128) as u32
}

#[derive(Default)]
struct Progress {
    seen: u32,
    failures: usize,
    resume: usize,
    tracked: u32,
    last: [Option<Duration>; MAX_GROUPS],
    sum: Duration,
    maximum: Duration,
    intervals: u32,
}

impl Progress {
    fn track(&mut self, keys: &[u8]) {
        let mut mask = 0;
        for (i, group) in keys.chunks(4).enumerate() {
            if group.contains(&2) {
                mask |= 1 << i;
            }
        }
        if mask == 0 {
            mask = (1 << keys.len().div_ceil(4)) - 1;
        }
        if mask != self.tracked {
            self.last.fill(None);
            self.tracked = mask;
            self.sum = Duration::ZERO;
            self.maximum = Duration::ZERO;
            self.intervals = 0;
        }
    }

    fn sample(&mut self, group: usize, now: Duration) {
        if self.tracked & (1 << group) == 0 {
            return;
        }
        if let Some(old) = self.last[group].replace(now) {
            let interval = now.saturating_sub(old);
            self.sum += interval;
            self.maximum = self.maximum.max(interval);
            self.intervals += 1;
        }
    }

    fn report<const N: usize>(&mut self, io: &mut impl Link<N>) {
        if self.intervals != 0 {
            io.event(PERIOD_US, micros(self.sum / self.intervals));
            io.event(MAX_GAP_US, micros(self.maximum));
            self.sum = Duration::ZERO;
            self.maximum = Duration::ZERO;
            self.intervals = 0;
        }
    }
}

// End each batch with no outstanding requests. A late reply cannot be
// distinguished from a new read of the same address by a sequence number.
fn batch<const N: usize, const GROUPS: usize>(
    io: &mut impl Link<N>,
    plan: &[u8; GROUPS],
    width: usize,
    maximum: u16,
    zone: u16,
    progress: &mut Progress,
) -> io::Result<()> {
    let mut pending = [None::<Pending>; 2];
    let mut next = 0;
    let mut packet = [0u8; 4096];
    while next < GROUPS || pending.iter().any(Option::is_some) {
        if io.cancelled() {
            return Ok(());
        }
        if next < GROUPS
            && !pending.iter().flatten().any(|p| p.offset == plan[next])
            && let Some(place) = pending[..width].iter_mut().find(|p| p.is_none())
        {
            let offset = plan[next];
            *place = Some(Pending {
                offset,
                start: io.now(),
            });
            progress.resume = (usize::from(offset) / 4 + 1) % GROUPS;
            io.send(offset)?;
            next += 1;
            continue;
        }
        let deadline = pending
            .iter()
            .flatten()
            .map(|p| p.start + WAIT)
            .min()
            .unwrap();
        let remaining = deadline.saturating_sub(io.now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let n = io.receive(remaining, &mut packet)?;
        if io.cancelled() {
            return Ok(());
        }
        let now = io.now();
        if n == 0 || now > deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if n < 8 || n > packet.len() || !packet.starts_with(&[2, 0x96, 0x1c]) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let Some(place) = pending
            .iter_mut()
            .find(|entry| entry.is_some_and(|p| p.offset == packet[6]))
        else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        let request = place.take().unwrap();
        let count = (N - usize::from(request.offset)).min(4) as u8;
        // ATK Hub requests four even at offset 100. Accept either a
        // complete four-record packet or an explicitly shortened final
        // block. Validate framing before excluding unused padding, whose
        // values are undefined and must never reject the two real keys.
        if count < 4 && packet[7] == 4 {
            if n < 28 { return Err(io::ErrorKind::InvalidData.into()); }
            packet[7] = count;
        }
        let mut values = [Reading::default(); 4];
        // SAFETY: n is bounded above by the live array length.
        if !unsafe {
            halljoy_hex80_chunk(
                packet.as_ptr(),
                n,
                request.offset.into(),
                count,
                maximum,
                zone,
                &mut values,
            )
        } {
            return Err(io::ErrorKind::InvalidData.into());
        }
        progress.failures = 0;
        progress.sample(usize::from(request.offset) / 4, now);
        progress.seen |= 1 << (request.offset / 4);
        io.publish(
            request.offset,
            &values,
            now.saturating_sub(request.start),
            progress.seen == (1 << GROUPS) - 1,
        )?;
        if progress.seen == (1 << GROUPS) - 1 {
            progress.seen = 0;
        }
    }
    Ok(())
}

pub(crate) fn run(io: &mut impl Link<80>, maximum: u16, zone: u16) -> io::Result<()> {
    poll::<80, 20>(io, maximum, zone)
}

#[cfg(feature = "portable-hid-catalog")]
pub(crate) fn run_rs8(io: &mut impl Link<102>, maximum: u16, zone: u16) -> io::Result<()> {
    poll::<102, 26>(io, maximum, zone)
}

fn poll<const N: usize, const GROUPS: usize>(
    io: &mut impl Link<N>, maximum: u16, zone: u16,
) -> io::Result<()> {
    const { assert!(GROUPS == N.div_ceil(4) && GROUPS <= MAX_GROUPS); }
    let mut schedule = Schedule::default();
    let mut progress = Progress::default();
    let mut width = 1usize;
    let mut serial = [0u32; TRIAL];
    let mut paired = [0u32; TRIAL];
    let mut phase = 0;
    let mut previous = 0;
    let mut rounds = 0u32;
    let mut keys = [0; N];
    let mut next_log = Duration::ZERO;
    while !io.cancelled() {
        if phase == TRIAL * 2 {
            io.priorities(&mut keys);
        }
        let (mut plan, repeats) = schedule.plan::<GROUPS>(&keys);
        if progress.failures > 0 {
            // Recover on a uniform pass starting after the last attempted address.
            // A persistently bad group must not starve the rest of the matrix.
            plan = std::array::from_fn(|i| (((i + progress.resume) % GROUPS) * 4) as u8);
        }
        if phase == TRIAL * 2 {
            progress.track(&keys);
        }
        if phase == TRIAL * 2 && previous != repeats {
            io.event(REPEATS, repeats as u32);
            previous = repeats;
            rounds = 0;
        }
        let start = io.now();
        let result = batch(io, &plan, width, maximum, zone, &mut progress);
        if io.cancelled() {
            return Ok(());
        }
        if let Err(error) = result {
            if !matches!(
                error.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::InvalidData | io::ErrorKind::WouldBlock
            ) {
                return Err(error);
            }
            progress.failures += 1;
            io.event(FAILURE, width as u32);
            if progress.failures >= 8 {
                return Err(error);
            }
            // Drop both requests, even if one reply is already buffered.
            // No re-probe or repeated trial during this connection.
            if width == 2 || phase < TRIAL * 2 {
                io.event(WIDTH, 1);
            }
            width = 1;
            phase = TRIAL * 2;
            progress.seen = 0;
            let until = io.now() + WAIT;
            let mut packet = [0; 4096];
            for received in 0..32 {
                if io.cancelled() {
                    return Ok(());
                }
                let remaining = until.saturating_sub(io.now());
                if remaining.is_zero() || io.receive(remaining, &mut packet)? == 0 {
                    break;
                }
                if received == 31 {
                    return Err(error);
                }
            }
            continue;
        }
        let elapsed = io.now().saturating_sub(start);
        if phase < TRIAL * 2 {
            if phase < TRIAL {
                serial[phase] = micros(elapsed);
            } else {
                paired[phase - TRIAL] = micros(elapsed);
            }
            phase += 1;
            if phase == TRIAL {
                serial.sort_unstable();
                io.event(SERIAL_US, serial[1]);
                width = 2;
            } else if phase == TRIAL * 2 {
                paired.sort_unstable();
                io.event(PAIRED_US, paired[1]);
                // Reject noise-level gains or a worse slowest sweep.
                if paired[1] as u64 * 100 >= serial[1] as u64 * 95 || paired[2] > serial[2] {
                    width = 1;
                }
                io.event(WIDTH, width as u32);
            }
        } else {
            rounds += 1;
            if rounds >= 10 && io.now() >= next_log {
                next_log = io.now() + Duration::from_secs(5);
                progress.report(io);
                rounds = 0;
            }
        }
    }
    Ok(())
}

#[cfg(feature = "portable-hid-catalog")]
pub(crate) fn event_label(code: u32) -> Option<&'static str> {
    match code {
        SERIAL_US => Some("serial_us"),
        PAIRED_US => Some("paired_us"),
        WIDTH => Some("window"),
        FAILURE => Some("failure_window"),
        REPEATS => Some("repeats"),
        PERIOD_US => Some("period_us"),
        MAX_GAP_US => Some("max_gap_us"),
        _ => None,
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::ffi::c_void;

    // Synchronous callbacks. The worker and its context outlive this call.
    #[repr(C)]
    pub struct Host {
        context: *mut c_void,
        now: extern "C" fn() -> u64,
        cancelled: extern "C" fn(*mut c_void) -> bool,
        priorities: extern "C" fn(*mut c_void, &mut [u8; 80]),
        send: extern "C" fn(*mut c_void, u8) -> bool,
        receive: extern "C" fn(*mut c_void, u32, &mut [u8; 4096]) -> usize,
        publish: extern "C" fn(*mut c_void, u8, &[Reading; 4], u32, bool),
        event: extern "C" fn(u32, u32),
    }

    impl Link<80> for Host {
        fn now(&self) -> Duration {
            Duration::from_micros((self.now)())
        }
        fn cancelled(&self) -> bool {
            (self.cancelled)(self.context)
        }
        fn priorities(&mut self, keys: &mut [u8; 80]) {
            (self.priorities)(self.context, keys);
        }
        fn send(&mut self, offset: u8) -> io::Result<()> {
            if (self.send)(self.context, offset) {
                Ok(())
            } else {
                Err(io::ErrorKind::TimedOut.into())
            }
        }
        fn receive(&mut self, wait: Duration, packet: &mut [u8; 4096]) -> io::Result<usize> {
            Ok((self.receive)(
                self.context,
                micros(wait).div_ceil(1000).max(1),
                packet,
            ))
        }
        fn publish(
            &mut self,
            offset: u8,
            data: &[Reading; 4],
            elapsed: Duration,
            sweep: bool,
        ) -> io::Result<()> {
            (self.publish)(self.context, offset, data, micros(elapsed), sweep);
            Ok(())
        }
        fn event(&mut self, code: u32, value: u32) {
            (self.event)(code, value);
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn halljoy_rs6_poll_v1(host: &mut Host, maximum: u16, zone: u16) -> bool {
        run(host, maximum, zone).is_ok()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[test]
    fn tester_profile_and_background_wrap() {
        let mut keys = [0; 80];
        for i in [18, 33, 34, 35] {
            keys[i] = 2;
        }
        keys[0] = 1;
        let mut schedule = Schedule::default();
        let mut ages = [0; 20];
        let mut counts = [0; 20];
        for i in 0..17 {
            let (plan, r) = schedule.plan::<20>(&keys);
            assert_eq!(r, 5);
            for (j, &off) in plan.iter().enumerate() {
                if j % 4 < 2 {
                    assert_eq!(off, [16, 32][j % 4]);
                }
                let g = off as usize / 4;
                let tick = 20 * i + j;
                assert!(tick - ages[g] <= 39);
                ages[g] = tick;
                counts[g] += 1;
            }
        }
        for (g, count) in counts.into_iter().enumerate() {
            assert_eq!(
                count,
                match g {
                    4 | 8 => 85,
                    0 => 17,
                    _ => 9,
                }
            );
        }
        keys.fill(2);
        assert_eq!(schedule.plan::<20>(&keys).0, std::array::from_fn(|i| 4 * i as u8));
        keys.fill(0);
        keys[79] = 2;
        assert_eq!(schedule.plan::<20>(&keys).0[0], 76);
    }

    #[test]
    fn every_binding_density_covers_all_groups() {
        for axes in 0..=20 {
            for buttons in 0..=20 - axes {
                let mut keys = [0; 80];
                for g in 0..axes {
                    keys[g * 4 + 1] = 2;
                }
                for g in axes..axes + buttons {
                    keys[g * 4 + 2] = 1;
                }
                let mut s = Schedule::default();
                let mut seen = 0;
                for _ in 0..2 {
                    let (plan, _) = s.plan::<20>(&keys);
                    for offset in plan {
                        assert!(offset < 80 && offset % 4 == 0);
                        seen |= 1 << (offset / 4);
                    }
                    for g in 0..axes + buttons {
                        assert!(plan.contains(&(g as u8 * 4)));
                    }
                }
                assert_eq!(seen, (1 << 20) - 1);
            }
        }
    }

    #[test]
    fn rs8_tail_and_full_matrix_coverage() {
        for axes in 0..=26 {
            for buttons in 0..=26 - axes {
                let mut keys = [0; 102];
                for g in 0..axes + buttons {
                    keys[101 - g * 4] = if g < axes { 2 } else { 1 };
                }
                let mut schedule = Schedule::default();
                let mut seen = 0u32;
                for _ in 0..2 {
                    let (plan, repeats) = schedule.plan::<26>(&keys);
                    for offset in plan {
                        assert!(offset <= 100 && offset % 4 == 0);
                        seen |= 1 << (offset / 4);
                    }
                    for g in 0..axes + buttons {
                        assert_eq!(plan.iter().filter(|&&off| off == 100 - 4 * g as u8).count(),
                            if g < axes { repeats } else { 1 });
                    }
                }
                assert_eq!(seen, (1 << 26) - 1);
            }
        }
    }

    #[derive(Default)]
    struct Fake {
        clock: Duration,
        queue: VecDeque<(u8, Duration)>,
        events: Vec<(u32, u32)>,
        sent: usize,
        published: usize,
        peak: usize,
        stop_at: usize,
        slow: bool,
        wrong: bool,
        silent: bool,
    }
    impl Link<80> for Fake {
        fn now(&self) -> Duration {
            self.clock
        }
        fn cancelled(&self) -> bool {
            self.stop_at > 0 && self.published >= self.stop_at
        }
        fn priorities(&mut self, keys: &mut [u8; 80]) {
            keys[18] = 2;
            keys[33] = 2;
        }
        fn send(&mut self, offset: u8) -> io::Result<()> {
            assert!(!self.queue.iter().any(|&(o, _)| o == offset));
            self.sent += 1;
            self.queue.push_back((offset, self.clock));
            self.peak = self.peak.max(self.queue.len());
            assert!(self.peak <= 2);
            Ok(())
        }
        fn receive(&mut self, wait: Duration, p: &mut [u8; 4096]) -> io::Result<usize> {
            if self.silent {
                self.queue.clear();
            }
            if let Some((o, time)) = if self.sent == 62 && self.queue.len() == 2 {
                self.queue.pop_back()
            } else {
                self.queue.pop_front()
            } {
                self.clock = if self.slow {
                    self.clock + Duration::from_millis(2)
                } else {
                    self.clock.max(time + Duration::from_millis(2))
                };
                p[..8].copy_from_slice(&[2, 0x96, 0x1c, 0, 0, 0, o, 4]);
                p[11] = o;
                if self.wrong && self.sent == 62 {
                    p[6] = 72;
                }
                Ok(28)
            } else {
                self.clock += wait;
                Ok(0)
            }
        }
        fn publish(
            &mut self,
            offset: u8,
            data: &[Reading; 4],
            _: Duration,
            _: bool,
        ) -> io::Result<()> {
            assert_eq!(data[0].travel, offset as u16);
            self.published += 1;
            Ok(())
        }
        fn event(&mut self, code: u32, value: u32) {
            self.events.push((code, value));
        }
    }

    #[test]
    fn compare_both_modes_reorder_and_fall_back() {
        for (slow, wrong, width) in [(false, false, 2), (true, false, 1), (false, true, 1)] {
            let mut io = Fake {
                stop_at: 341,
                slow,
                wrong,
                ..Default::default()
            };
            run(&mut io, 3300, 8).unwrap();
            assert_eq!(io.peak, 2);
            assert!(io.events.contains(&(WIDTH, width)));
            assert!(io.events.contains(&(SERIAL_US, 40000)));
            assert_eq!(io.events.contains(&(FAILURE, 2)), wrong);
            assert!(io.events.contains(&(REPEATS, 5)));
            if wrong {
                assert_eq!(io.sent, 343);
            }
            if !slow && !wrong {
                assert!(io.events.contains(&(PERIOD_US, 4000)));
            }
        }
    }
    #[test]
    fn silence_terminates_without_inventing_input() {
        let mut io = Fake {
            silent: true,
            ..Default::default()
        };
        assert!(run(&mut io, 3300, 8).is_err());
        assert_eq!((io.sent, io.published), (8, 0));
    }
}
