//! Native input composition and session recovery. A connected zero is a
//! legitimate release. No active source is represented by None.
use crate::Depths;
use std::ffi::{CStr, c_char};

#[inline]
fn combine(a: f32, b: f32) -> f32 {
    a.max(b).min(1.0)
}

pub fn merge_depths<'a>(inputs: impl IntoIterator<Item = &'a Depths>) -> Option<Depths> {
    let mut inputs = inputs.into_iter();
    let mut result = *inputs.next()?;
    for depth in &mut result {
        *depth = combine(0., *depth);
    }
    for input in inputs {
        for (maximum, &depth) in result.iter_mut().zip(input) {
            *maximum = combine(*maximum, depth);
        }
    }
    Some(result)
}

#[repr(C)]
struct Provider {
    id: *const c_char,
    protocol: u32,
    connected: extern "C" fn() -> bool,
    owns: extern "C" fn(u16) -> bool,
    depth: extern "C" fn(u16) -> f32,
}

#[repr(C)]
#[derive(Default, Debug, PartialEq)]
struct Sample {
    depth: f32,
    owned: u8,
    connected: u8,
    reserved: u16,
}

fn read(providers: &[Provider], hid: u16) -> Sample {
    let mut result = Sample::default();
    if hid != 0 {
        for p in providers {
            if !(p.connected)() {
                continue;
            }
            result.connected = 1;
            if (p.owns)(hid) {
                result.owned = 1;
                result.depth = combine(result.depth, (p.depth)(hid));
            }
        }
    }
    result
}

// The host validates every descriptor before constructing this immutable table.
// All callbacks and id storage remain valid for the lifetime of the process.
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_providers_valid_v1(data: *const Provider, len: usize) -> u32 {
    if data.is_null() || len == 0 || len > 255 {
        return 0;
    }
    let providers = unsafe { std::slice::from_raw_parts(data, len) };
    for (i, p) in providers.iter().enumerate() {
        if p.protocol == 0 || p.id.is_null() {
            return 0;
        }
        let name = unsafe { CStr::from_ptr(p.id) };
        if name.is_empty()
            || providers[..i]
                .iter()
                .any(|q| q.protocol == p.protocol || unsafe { CStr::from_ptr(q.id) } == name)
        {
            return 0;
        }
    }
    1
}
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_providers_read_v1(
    data: *const Provider,
    len: usize,
    hid: u16,
) -> Sample {
    if data.is_null() || len == 0 || len > 255 {
        return Sample::default();
    }
    read(unsafe { std::slice::from_raw_parts(data, len) }, hid)
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Recovery {
    pub delay_ms: u32,
    pub log: u32,
    pub release: u32,
    pub retry: u32,
}

/// A cancelled local session cannot publish again. An error on an established
/// transport is retriable even if its driver reports an aborted operation.
pub fn recover(
    stopping: bool,
    unproven: bool,
    progress: bool,
    changed: bool,
    delay_ms: u32,
) -> Recovery {
    let retry = !stopping && !unproven;
    Recovery {
        delay_ms: if retry { delay_ms } else { 0 },
        log: (!stopping && (progress || changed)).into(),
        release: (!stopping && unproven).into(),
        retry: retry.into(),
    }
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_hid_recovery_v1(
    flags: u32,
    error: u32,
    previous: u32,
    interval: u32,
) -> Recovery {
    let delay = crate::hid_session::halljoy_hid_retry_delay_v1(error, flags & 2, interval);
    recover(
        flags & 1 != 0,
        delay == u32::MAX,
        flags & 4 != 0,
        error != previous,
        delay,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    extern "C" fn yes() -> bool {
        true
    }
    extern "C" fn no() -> bool {
        false
    }
    extern "C" fn owns(key: u16) -> bool {
        key == 4
    }
    extern "C" fn soft(_: u16) -> f32 {
        0.2275
    }
    extern "C" fn hard(_: u16) -> f32 {
        0.8921
    }
    #[test]
    fn registry_matches_direct_sources_and_disconnect() {
        let mut p = [
            Provider {
                id: c"first".as_ptr(),
                protocol: 1,
                connected: yes,
                owns,
                depth: soft,
            },
            Provider {
                id: c"second".as_ptr(),
                protocol: 2,
                connected: yes,
                owns,
                depth: hard,
            },
        ];
        let valid = |p: &[Provider]| unsafe { halljoy_providers_valid_v1(p.as_ptr(), p.len()) };
        assert_eq!(valid(&p), 1);
        let mut frames = [[0.; crate::KEY_COUNT]; 2];
        frames[0][4] = soft(4);
        frames[1][4] = hard(4);
        assert_eq!(read(&p, 4).depth, merge_depths(&frames).unwrap()[4]);
        assert_eq!(read(&p, 5).owned, 0);
        p[1].connected = no;
        assert_eq!(read(&p, 4).depth, soft(4));
        p[0].connected = no;
        assert_eq!(read(&p, 4), Sample::default());
        p[1].id = p[0].id;
        assert_eq!(valid(&p), 0);
        p[1].id = c"third".as_ptr();
        p[1].protocol = 1;
        assert_eq!(valid(&p), 0);
        frames[0][4] = f32::NAN;
        assert_eq!(merge_depths(&frames).unwrap()[4], hard(4));
    }
    #[test]
    fn recovery_only_releases_provisional_claims() {
        assert_eq!(
            halljoy_hid_recovery_v1(0, 995, 995, 200),
            Recovery {
                delay_ms: 500,
                log: 0,
                release: 0,
                retry: 1
            }
        );
        assert_eq!(halljoy_hid_recovery_v1(4, 995, 995, 200).log, 1);
        assert_eq!(halljoy_hid_recovery_v1(2, 995, 0, 200).release, 1);
        assert_eq!(halljoy_hid_recovery_v1(3, 995, 0, 200).retry, 0);
        assert_eq!(halljoy_hid_recovery_v1(2, 1062, 0, 200).delay_ms, 200);
        assert_eq!(recover(false, false, true, false, 800).retry, 1);
    }
}
