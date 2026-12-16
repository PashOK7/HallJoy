//! Read-only Apex 4.16.8 session. A frame is atomic across all five banks.
use super::{
    KeyMap, PHYSICAL, Range, Report, ResultCode, SLOTS, halljoy_apex_legacy_depth,
    halljoy_apex_ranges,
};
use std::{io, time::Duration};

pub(crate) trait Port {
    fn exchange(&mut self, command: Report) -> io::Result<Option<Report>>;
    fn now(&self) -> Duration;
    fn wait(&self, delay: Duration);
    fn event(&self, _name: &'static std::ffi::CStr, _value: u64, _detail: u32) {}
    fn bind(&mut self, _ranges: &[Range; SLOTS]) -> bool {
        true
    }
    fn publish(&mut self, keys: &KeyMap, values: &[f32; SLOTS]) -> io::Result<bool>;
}
fn ranges(port: &mut impl Port, keys: &KeyMap) -> io::Result<Option<[Range; SLOTS]>> {
    let mut next = [Range::default(); SLOTS];
    for start in (0..PHYSICAL).step_by(12) {
        let count = (PHYSICAL - start).min(12);
        let mut command = [0; 65];
        command[1..3].copy_from_slice(&[0xda, count as u8]);
        for (i, key) in keys[start..start + count].iter().enumerate() {
            command[3 + i * 5] = *key as u8;
        }
        let result = port.exchange(command);
        if matches!(result, Ok(None)) {
            return Ok(None);
        }
        let valid = result.as_ref().is_ok_and(|r| {
            r.as_ref().is_some_and(|reply| {
                halljoy_apex_ranges(reply, start as u32, count as u32, false, keys, &mut next)
                    == ResultCode::Ok
            })
        });
        if !valid {
            port.event(
                c"apex.calibration_reply_rejected",
                start as u64,
                count as u32,
            );
            return Err(result.err().unwrap_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Apex calibration reply rejected",
                )
            }));
        }
    }
    if !next[14..40].iter().all(Range::calibrated) {
        port.event(c"apex.calibration_unusable", 0, 0);
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Apex alphanumeric calibration unavailable",
        ));
    }
    Ok(Some(next))
}

pub(crate) fn run(port: &mut impl Port, keys: &KeyMap) -> io::Result<()> {
    let mut version = [0; 65];
    version[1] = 0x90;
    port.event(c"apex.version_query", 0x90, 0);
    let Some(reply) = port.exchange(version)? else {
        return Ok(());
    };
    let firmware = u64::from_le_bytes(reply[1..9].try_into().unwrap());
    port.event(c"apex.firmware_ascii_le", firmware, 0);
    if reply[0] != 0 || &reply[1..8] != b"4.16.8\0" {
        port.event(c"apex.firmware_not_admitted", firmware, 0);
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "unreviewed Apex firmware",
        ));
    }
    let Some(mut calibration) = ranges(port, keys)? else {
        return Ok(());
    };
    if !port.bind(&calibration) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Apex map rejected",
        ));
    }
    let mut refresh = port.now() + Duration::from_secs(2);
    loop {
        if port.now() >= refresh {
            let Some(current) = ranges(port, keys)? else {
                return Ok(());
            };
            if calibration
                .iter()
                .zip(&current)
                .any(|(a, b)| a.calibrated() != b.calibrated())
            {
                port.event(c"apex.calibration_population_changed", 0, 0);
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Apex calibration population changed",
                ));
            }
            calibration = current;
            refresh = port.now() + Duration::from_secs(2);
        }
        // Exclude the read-only calibration refresh from the snapshot age.
        let started = port.now();
        let mut samples = [0; SLOTS];
        for bank in 1..=5 {
            let mut command = [0; 65];
            command[1..3].copy_from_slice(&[0xd7, bank as u8]);
            match port.exchange(command) {
                Ok(None) => return Ok(()),
                Ok(Some(r)) if halljoy_apex_legacy_depth(&r, bank, &mut samples) => {}
                result => {
                    port.event(c"apex.depth_reply_rejected", u64::from(bank), 0);
                    return Err(result.err().unwrap_or_else(|| {
                        io::Error::new(io::ErrorKind::InvalidData, "invalid Apex depth bank")
                    }));
                }
            }
            if port.now().saturating_sub(started) > Duration::from_millis(100) {
                port.event(c"apex.snapshot_expired", u64::from(bank), 0);
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Apex depth snapshot expired",
                ));
            }
        }
        let values = std::array::from_fn(|i| calibration[i].normalize(samples[i]));
        if !port.publish(keys, &values)? {
            return Ok(());
        }
        let delay = Duration::from_millis(1).saturating_sub(port.now().saturating_sub(started));
        if !delay.is_zero() {
            port.wait(delay);
        }
    }
}

type Context = *mut std::ffi::c_void;
#[repr(C)]
struct Host {
    ctx: Context,
    exchange: extern "C" fn(Context, *const u8, *mut u8) -> i32,
    clock: extern "C" fn() -> u64,
    wait: extern "C" fn(),
    event: extern "C" fn(*const std::ffi::c_char, u64, u32),
    bind: extern "C" fn(*const Range) -> bool,
    publish: extern "C" fn(Context, *const f32) -> bool,
}
impl Port for Host {
    fn exchange(&mut self, command: Report) -> io::Result<Option<Report>> {
        let mut reply = [0; 65];
        match (self.exchange)(self.ctx, command.as_ptr(), reply.as_mut_ptr()) {
            1 => Ok(Some(reply)),
            0 => Ok(None),
            _ => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }
    fn now(&self) -> Duration {
        Duration::from_millis((self.clock)())
    }
    fn wait(&self, _: Duration) {
        (self.wait)()
    }
    fn event(&self, name: &'static std::ffi::CStr, v: u64, d: u32) {
        (self.event)(name.as_ptr(), v, d)
    }
    fn bind(&mut self, ranges: &[Range; SLOTS]) -> bool {
        (self.bind)(ranges.as_ptr())
    }
    fn publish(&mut self, _: &KeyMap, values: &[f32; SLOTS]) -> io::Result<bool> {
        Ok((self.publish)(self.ctx, values.as_ptr()))
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_apex_legacy_run_v1(host: &mut Host, keys: &KeyMap) -> bool {
    run(host, keys).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Mock {
        t: Duration,
        expired: bool,
        changed: bool,
        pages: usize,
        banks: usize,
        frames: usize,
    }
    impl Port for Mock {
        fn now(&self) -> Duration {
            self.t
        }
        fn wait(&self, _: Duration) {}
        fn exchange(&mut self, cmd: Report) -> io::Result<Option<Report>> {
            let mut r = [0; 65];
            match cmd[1] {
                0x90 => r[1..8].copy_from_slice(b"4.16.8\0"),
                0xda => {
                    self.t += Duration::from_millis(25);
                    for i in 0..usize::from(cmd[2]) {
                        let at = 1 + 5 * i;
                        r[at] = cmd[3 + 5 * i];
                        if self.changed && self.pages == 6 && i == 0 {
                            continue;
                        }
                        r[at + 1..at + 3].copy_from_slice(&2000u16.to_le_bytes());
                        r[at + 3..at + 5].copy_from_slice(&1000u16.to_le_bytes());
                    }
                    self.pages += 1;
                }
                0xd7 => {
                    if self.frames == 2 {
                        return Ok(None);
                    }
                    assert_eq!(usize::from(cmd[2]), self.banks % 5 + 1);
                    self.banks += 1;
                    self.t += Duration::from_millis(if self.expired { 35 } else { 5 });
                    for sample in r[29..57].chunks_exact_mut(2) {
                        sample.copy_from_slice(&1500u16.to_le_bytes());
                    }
                }
                _ => panic!("unexpected request"),
            }
            Ok(Some(r))
        }
        fn publish(&mut self, _: &KeyMap, values: &[f32; SLOTS]) -> io::Result<bool> {
            assert_eq!(values[16], 0.5);
            self.frames += 1;
            if self.frames == 1 {
                self.t += Duration::from_secs(2);
            }
            Ok(true)
        }
    }
    #[test]
    fn slow_refresh_is_not_counted_as_frame_age() {
        let mut io = Mock::default();
        run(&mut io, &[4; SLOTS]).unwrap();
        assert_eq!((io.frames, io.pages, io.banks), (2, 12, 10));
    }
    #[test]
    fn expired_snapshot_and_population_change_never_publish_partial_data() {
        let mut io = Mock {
            expired: true,
            ..Default::default()
        };
        assert_eq!(
            run(&mut io, &[4; SLOTS]).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        assert_eq!((io.frames, io.banks), (0, 3));
        let mut io = Mock {
            changed: true,
            ..Default::default()
        };
        assert_eq!(
            run(&mut io, &[4; SLOTS]).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!((io.frames, io.banks), (1, 5));
    }
}
