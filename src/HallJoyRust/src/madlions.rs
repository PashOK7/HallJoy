//! MAD60HE/MAD68HE/MAD68R travel polling and maps from the pinned Soup reader.
//! Soup Copyright (c) 2021-2026 Calamity, Inc. (MIT, see THIRD_PARTY_NOTICES.md).

#[cfg(feature = "portable-hid-catalog")]
#[path = "madlions_session.rs"]
pub mod session;

const VENDOR: u16 = 0x373b;
const SLOTS: usize = 75;
const PER_CHUNK: usize = 4;
const CHUNKS: usize = SLOTS.div_ceil(PER_CHUNK);
const REQUEST_BYTES: usize = 33;
const MAX_REPLY_BYTES: usize = 4096;
const FULL_SCALE: u16 = 350;

#[rustfmt::skip]
const MAD60: [u16; 70] = [
    0x29, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2d, 0x2e, 0x2a,
    0x2b, 0x14, 0x1a, 0x08, 0x15, 0x17, 0x1c, 0x18, 0x0c, 0x12, 0x13, 0x2f, 0x30, 0x31,
    0x39, 0x04, 0x16, 0x07, 0x09, 0x0a, 0x0b, 0x0d, 0x0e, 0x0f, 0x33, 0x34, 0x00, 0x28,
    0xe1, 0x00, 0x1d, 0x1b, 0x06, 0x19, 0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0x00, 0xe5,
    0xe0, 0xe3, 0xe2, 0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0xe7, 0xe6, 0x00, 0xe4, 0x409,
];

#[rustfmt::skip]
const MAD68: [u16; 75] = [
    0x29, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2d, 0x2e, 0x2a, 0x49,
    0x2b, 0x14, 0x1a, 0x08, 0x15, 0x17, 0x1c, 0x18, 0x0c, 0x12, 0x13, 0x2f, 0x30, 0x31, 0x4c,
    0x39, 0x04, 0x16, 0x07, 0x09, 0x0a, 0x0b, 0x0d, 0x0e, 0x0f, 0x33, 0x34, 0x00, 0x28, 0x4b,
    0xe1, 0x00, 0x1d, 0x1b, 0x06, 0x19, 0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0xe5, 0x52, 0x4e,
    0xe0, 0xe3, 0xe2, 0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0xe6, 0x409, 0xe4, 0x50, 0x51, 0x4f,
];

fn matrix(vid: u16, pid: u16) -> &'static [u16] {
    match (vid, pid) {
        (VENDOR, 0x1053..=0x1056 | 0x105d) => &MAD60,
        (VENDOR, 0x1057..=0x105a | 0x105c | 0x10a7) => &MAD68,
        _ => &[],
    }
}

// The original DuckBread MAD68 HE includes both Lightless (1057) and RGB.
// Layout pipeline token = first 64 bits of SHA-256("madlions_mad68he_ansi").
const MAD68_HE_ANSI: u64 = 0xb8c1_2467_f6b6_82bc;

#[unsafe(no_mangle)]
extern "C" fn halljoy_madlions_layout_v1(vid: u16, pid: u16) -> u64 {
    match (vid, pid) {
        (VENDOR, 0x1057..=0x105a | 0x105c) => MAD68_HE_ANSI,
        _ => 0,
    }
}

#[repr(C)]
struct PollState {
    raw: [u16; SLOTS],
    failures: [u8; CHUNKS],
    sweep: u8,
}

impl PollState {
    fn plan(&mut self, layout: &[u16]) -> u32 {
        let groups = layout.len().div_ceil(16);
        if groups == 0 {
            return 0;
        }
        let group = usize::from(self.sweep) % groups;
        self.sweep = ((group + 1) % groups) as u8;
        let mut chunks = 0;
        for (i, slots) in layout.chunks(PER_CHUNK).enumerate() {
            let start = i * PER_CHUNK;
            if slots
                .iter()
                .enumerate()
                .any(|(slot, &hid)| hid != 0 && (i / 4 == group || self.raw[start + slot] != 0))
            {
                chunks |= 1 << i;
            }
        }
        chunks
    }

    fn apply_raw(
        &mut self,
        layout: &[u16],
        offset: usize,
        report: &[u8],
        samples: &mut [u16; PER_CHUNK],
    ) -> u8 {
        if offset >= layout.len() || offset % PER_CHUNK != 0 {
            return 0;
        }
        // Soup strips the optional Windows report ID 0 and checks the length;
        // the reply header and record metadata have no verified echo contract.
        let report = report.strip_prefix(&[0]).unwrap_or(report);
        let present = report.len() >= 27;
        let chunk = offset / PER_CHUNK;
        self.failures[chunk] = if present {
            0
        } else {
            self.failures[chunk].saturating_add(1)
        };
        *samples = [0; PER_CHUNK];
        for (i, &hid) in layout[offset..(offset + PER_CHUNK).min(layout.len())]
            .iter()
            .enumerate()
        {
            let pos = 10 + i * 5;
            let raw = if present && hid != 0 {
                u16::from_be_bytes([report[pos], report[pos + 1]]).min(FULL_SCALE)
            } else {
                0
            };
            self.raw[offset + i] = raw;
            samples[i] = raw;
        }
        if present {
            1
        } else if self.failures[chunk] < 8 {
            2
        } else {
            3
        }
    }

    fn apply(&mut self, layout: &[u16], offset: usize, report: &[u8], milli: &mut [u16; PER_CHUNK]) -> u8 {
        let mut raw = [0; PER_CHUNK];
        let status = self.apply_raw(layout, offset, report, &mut raw);
        if status != 0 {
            let full = u32::from(FULL_SCALE);
            *milli = raw.map(|value| ((u32::from(value) * 1000 + full / 2) / full) as u16);
        }
        status
    }

    fn apply_depth(&mut self, layout: &[u16], offset: usize, report: &[u8], output: &mut [f32; PER_CHUNK]) -> u8 {
        let mut raw = [0; PER_CHUNK];
        let status = self.apply_raw(layout, offset, report, &mut raw);
        if status != 0 {
            *output = raw.map(|value| f32::from(value) / f32::from(FULL_SCALE));
        }
        status
    }

}


// A round owns the schedule and commits chunks in increasing slot order.
// Hosts implement only the exchange and the publication of a completed chunk.
struct ChunkFailure<E> {
    offset: u8,
    transport: Option<E>,
    reconnect: bool,
}

impl PollState {
    fn round<E>(
        &mut self,
        layout: &[u16],
        bytes: &mut [u8; MAX_REPLY_BYTES],
        mut exchange: impl FnMut(u8, &mut [u8; MAX_REPLY_BYTES]) -> Option<Result<usize, E>>,
        mut publish: impl FnMut(u8, &[f32; PER_CHUNK], bool),
    ) -> Result<(), ChunkFailure<E>> {
        let mut plan = self.plan(layout);
        while plan != 0 {
            let offset = plan.trailing_zeros() as usize * PER_CHUNK;
            plan &= plan - 1;
            let Some(result) = exchange(offset as u8, bytes) else { break };
            let data = result.as_ref().ok().and_then(|&len| bytes.get(..len)).unwrap_or_default();
            let mut depths = [0.; PER_CHUNK];
            let status = self.apply_depth(layout, offset, data, &mut depths);
            publish(offset as u8, &depths, status == 1);
            if status != 1 {
                return Err(ChunkFailure {
                    offset: offset as u8,
                    transport: result.err(),
                    reconnect: status != 2,
                });
            }
        }
        Ok(())
    }
}

#[repr(C)]
struct RoundResult {
    error: u32,
    offset: u8,
    reconnect: u8,
    reserved: u16,
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_madlions_round_v1(
    pid: u16,
    state: &mut PollState,
    context: *mut std::ffi::c_void,
    read: extern "C" fn(*mut std::ffi::c_void, u8, *mut u8, &mut u32) -> u32,
    publish: extern "C" fn(*mut std::ffi::c_void, u8, &[f32; PER_CHUNK]),
) -> RoundResult {
    let mut buffer = [0; MAX_REPLY_BYTES];
    let mut result = RoundResult { error: 0, offset: 0, reconnect: 0, reserved: 0 };
    if let Err(failure) = state.round(
        matrix(VENDOR, pid),
        &mut buffer,
        |offset, reply| {
            let mut size = 0;
            let code = read(context, offset, reply.as_mut_ptr(), &mut size);
            Some(if code == 0 { Ok(size as usize) } else { Err(code) })
        },
        |offset, depths, _| publish(context, offset, depths),
    ) {
        result.error = failure.transport.unwrap_or(13); // ERROR_INVALID_DATA
        result.offset = failure.offset;
        result.reconnect = (failure.reconnect || matches!(result.error, 1167 | 6 | 995)) as u8;
    }
    result
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_madlions_slot_count_v1(vid: u16, pid: u16) -> u32 {
    matrix(vid, pid).len() as u32
}

#[unsafe(no_mangle)]
extern "C" fn halljoy_madlions_hid_v1(pid: u16, slot: u8) -> u16 {
    matrix(VENDOR, pid)
        .get(usize::from(slot))
        .copied()
        .unwrap_or(0)
}

fn request(offset: u8) -> [u8; REQUEST_BYTES] {
    let mut request = [0; REQUEST_BYTES];
    request[..9].copy_from_slice(&[0, 0x02, 0x96, 0x1c, 0, 0, 0, offset, 4]);
    request
}

/// # Safety
/// Output must point to a writable 33-byte array.
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_madlions_request_v1(
    pid: u16,
    offset: u8,
    output: *mut [u8; REQUEST_BYTES],
) -> u8 {
    if output.is_null() || usize::from(offset) >= matrix(VENDOR, pid).len() || offset % 4 != 0 {
        return 0;
    }
    // SAFETY: the caller provides the required array.
    unsafe { output.write(request(offset)) };
    1
}

/// # Safety
/// State must point to an initialized writable PollState unique to this stream.
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_madlions_plan_v1(pid: u16, state: *mut PollState) -> u32 {
    if state.is_null() {
        return 0;
    }
    // SAFETY: the caller supplies the initialized state.
    unsafe { (&mut *state).plan(matrix(VENDOR, pid)) }
}

/// # Safety
/// State, reply and output must be disjoint. A non-null reply must be readable
/// for size bytes. Output must point to an initialized writable four-key array.
#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_madlions_apply_v1(
    pid: u16,
    state: *mut PollState,
    offset: u8,
    reply: *const u8,
    size: u32,
    milli: *mut [u16; PER_CHUNK],
) -> u8 {
    if state.is_null() || milli.is_null() || size as usize > MAX_REPLY_BYTES {
        return 0;
    }
    // SAFETY: non-null pointers are disjoint and valid as required above.
    unsafe {
        let report = if reply.is_null() {
            &[]
        } else {
            core::slice::from_raw_parts(reply, size as usize)
        };
        (&mut *state).apply(matrix(VENDOR, pid), offset.into(), report, &mut *milli)
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn halljoy_madlions_apply_depth_v2(
    pid: u16, state: *mut PollState, offset: u8, reply: *const u8, size: u32,
    output: *mut [f32; PER_CHUNK],
) -> u8 {
    if state.is_null() || output.is_null() || size as usize > MAX_REPLY_BYTES { return 0; }
    unsafe {
        let data = if reply.is_null() { &[] } else { core::slice::from_raw_parts(reply, size as usize) };
        (&mut *state).apply_depth(matrix(VENDOR, pid), offset.into(), data, &mut *output)
    }
}

/// A physical edge may lead or follow the sensor report. These bounds only
/// associate the two observations, never turn a digital value into depth.
#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mad68pr_edge_matches(
    down: u8, threshold: u16, before: u16, current: u16,
) -> u8 {
    u8::from(if down != 0 {
        current >= 16.max(threshold / 4) || current >= 1600.min(before.saturating_add(8))
    } else {
        current <= 32.max(threshold / 2) || current.saturating_add(8) <= before
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mad68pr_post_sweep(before: u16, current: u16, threshold: u16) -> u8 {
    u8::from(
        (1..=1600).contains(&threshold)
            && before <= 1600
            && current <= 1600
            && before.abs_diff(current) >= 64
            && (before < threshold) != (current < threshold),
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn halljoy_mad68pr_depth(report: &[u8; 20], output: &mut [u16; 5]) -> u8 {
    let raw = u16::from_be_bytes([report[4], report[5]]);
    if report[0] != 0xa0 || raw > 1600 {
        return 0;
    }
    let milli = (u32::from(raw) * 1000 + 800) / 1600;
    *output = [
        raw,
        milli as u16,
        report[10].into(),
        u16::from_be_bytes([report[14], report[15]]),
        u16::from_be_bytes([report[18], report[19]]),
    ];
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn halljoy_mad68_dual_fragment(
    bytes: *const u8,
    size: usize,
    now: u64,
    pending: &mut u8,
    key: &mut u8,
    low: &mut u8,
    timestamp: &mut u64,
    output_key: &mut u8,
    raw: &mut u16,
) -> u8 {
    if bytes.is_null() || size != 3 {
        *pending = 0;
        return 0;
    }
    // Exactly one three-byte segment is submitted by the Windows adapter.
    let packet = unsafe { std::slice::from_raw_parts(bytes, 3) };
    if packet[0] != 7 || packet[2] & 0xc0 != 0x40 {
        *pending = 0;
        return 0;
    }
    if *pending == 0 || *key != packet[1] || now < *timestamp || now - *timestamp > 100 {
        *pending = 1;
        *key = packet[1];
        *low = packet[2] & 63;
        *timestamp = now;
        return 0;
    }
    *pending = 0;
    *output_key = *key;
    *raw = u16::from(*low) | (u16::from(packet[2] & 63) << 6);
    u8::from(*raw <= 3250)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mad68pr_report_and_dual_fragments_preserve_units() {
        let mut frame = [0; 20];
        frame[0] = 0xa0;
        frame[4..6].copy_from_slice(&800u16.to_be_bytes());
        frame[10] = 1;
        frame[14..16].copy_from_slice(&1000u16.to_be_bytes());
        let mut output = [0; 5];
        assert_eq!(halljoy_mad68pr_depth(&frame, &mut output), 1);
        assert_eq!(output, [800, 500, 1, 1000, 0]);
        frame[4] = 0xff;
        assert_eq!(halljoy_mad68pr_depth(&frame, &mut output), 0);

        let (mut pending, mut key, mut low, mut time, mut output_key, mut raw) = (0, 0, 0, 0, 0, 0);
        let mut feed = |packet: [u8; 3], now| unsafe {
            let result = halljoy_mad68_dual_fragment(
                packet.as_ptr(),
                packet.len(),
                now,
                &mut pending,
                &mut key,
                &mut low,
                &mut time,
                &mut output_key,
                &mut raw,
            );
            (result, output_key, raw)
        };
        assert_eq!(feed([7, 4, 0x60], 10).0, 0);
        assert_eq!(feed([7, 4, 0x48], 110), (1, 4, 544));
        assert_eq!(feed([7, 5, 0x40], 130).0, 0);
        assert_eq!(feed([7, 4, 0x40], 131).0, 0);
        assert_eq!(feed([7, 4, 0x40], 132), (1, 4, 0));
    }

    fn state() -> PollState {
        PollState {
            raw: [0; SLOTS],
            failures: [0; CHUNKS],
            sweep: 0,
        }
    }

    #[test]
    fn failed_chunk_releases_only_its_keys_and_cancellation_does_not_commit() {
        let map = matrix(VENDOR, 0x1053);
        let mut poll = state();
        let mut bytes = [0; MAX_REPLY_BYTES];
        let mut calls = Vec::new();
        let mut publications = Vec::new();
        let attempt = poll.round(map, &mut bytes, |offset, data| {
            calls.push(offset);
            data[12] = 175;
            Some(if offset == 4 { Err(121) } else { Ok(28) })
        }, |offset, depth, good| publications.push((offset, depth[0], good)));
        let failure = attempt.unwrap_err();
        assert_eq!(calls, [0, 4]);
        assert_eq!(publications, [(0, 0.5, true), (4, 0., false)]);
        assert_eq!(failure.transport, Some(121));
        assert!(!failure.reconnect);
        assert!(poll.round::<()>(map, &mut bytes, |_, _| None, |_, _, _| panic!()).is_ok());
        assert_eq!(poll.raw[0], 175);
    }

    #[test]
    fn rotates_all_chunks_and_keeps_shallow_active_keys_polled() {
        for pid in [0x1053, 0x1057, 0x1058, 0x10a7] {
            let map = matrix(VENDOR, pid);
            let mut state = state();
            let mut all = 0;
            for _ in 0..5 {
                all |= state.plan(map);
            }
            assert_eq!(all, (1 << map.len().div_ceil(4)) - 1);
            let mut reply = [0; 28];
            reply[12] = 1;
            assert_eq!(state.apply(map, 0, &reply, &mut [0; 4]), 1);
            assert_eq!(state.plan(map) & 1, 1);
            assert_eq!(state.plan(map) & 1, 1);
        }
    }

    #[test]
    fn late_chunk_failure_clears_its_keys_and_is_counted_separately() {
        let mut state = state();
        let mut reply = [0; 28];
        let mut milli = [0; 4];
        reply[11..13].copy_from_slice(&500u16.to_be_bytes());
        reply[16..18].copy_from_slice(&175u16.to_be_bytes());
        reply[21..23].copy_from_slice(&175u16.to_be_bytes());
        reply[26..28].copy_from_slice(&175u16.to_be_bytes());
        assert_eq!(state.apply(&MAD60, 68, &reply, &mut milli), 1);
        assert_eq!(milli, [1000, 500, 0, 0]);
        for attempt in 1..=8 {
            assert_eq!(state.apply(&MAD60, 0, &reply, &mut milli), 1);
            assert_eq!(
                state.apply(&MAD60, 68, &reply[..27], &mut milli),
                if attempt == 8 { 3 } else { 2 }
            );
            assert_eq!(milli, [0; 4]);
            assert_eq!(state.raw[0], FULL_SCALE);
        }
        assert_eq!(state.apply(&MAD60, 68, &reply, &mut milli), 1);
        assert_eq!(state.apply(&MAD60, 68, &[], &mut milli), 2);
        assert_eq!(state.apply(&MAD60, 72, &reply, &mut milli), 0);
    }
}
