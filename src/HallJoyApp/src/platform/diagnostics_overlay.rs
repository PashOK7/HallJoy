//! Anonymous, bounded counters for the local Input Overlay. The mixer
//! neither samples clocks here nor waits for a diagnostic report.
use std::{io::Write, sync::atomic::{AtomicU64, Ordering::Relaxed}, time::Instant};
use halljoy_mapping::overlay_http::CLIENT_METRICS;

static BROWSER: [AtomicU64; CLIENT_METRICS] = [const { AtomicU64::new(0) }; CLIENT_METRICS];
static SERVER: [AtomicU64; 11] = [const { AtomicU64::new(0) }; 11];

pub(crate) fn client(values: [u64; CLIENT_METRICS]) {
    for (i, v) in values.into_iter().enumerate() {
        if matches!(i, 10 | 13 | 21 | 27 | 29) { BROWSER[i].fetch_max(v, Relaxed); }
        else { BROWSER[i].fetch_add(v, Relaxed); }
    }
}

pub(crate) fn server(sampled: Option<(Instant, Option<Instant>)>, build: Instant, send: Instant, ok: bool, bytes: usize) {
    let micros = |d: std::time::Duration| d.as_micros() as u64;
    let sent = micros(send.elapsed());
    SERVER[0].fetch_add(1, Relaxed);
    SERVER[1].fetch_add(bytes as u64, Relaxed);
    if !ok { SERVER[2].fetch_add(1, Relaxed); }
    SERVER[3].fetch_max(micros(send.duration_since(build)), Relaxed);
    SERVER[4].fetch_max(sent, Relaxed);
    if let Some((published, input)) = sampled {
        if ok && let Some(at) = input {
            SERVER[9].fetch_add(1, Relaxed);
            SERVER[10].fetch_max(micros(send.saturating_duration_since(at)) + sent, Relaxed);
        }
        let age = micros(send.saturating_duration_since(published));
        SERVER[5].fetch_add(1, Relaxed);
        SERVER[6].fetch_add(age, Relaxed);
        SERVER[7].fetch_max(age, Relaxed);
        if age >= 8_000 { SERVER[8].fetch_add(1, Relaxed); }
    }
}

pub(super) fn append(out: &mut Vec<u8>, time: u128) {
    let [requests, bytes, errors, build, send, changed, age, peak, late, sensors, sensor_peak] =
        SERVER.each_ref().map(|x| x.load(Relaxed));
    if requests == 0 { return; }
    writeln!(out,"uptime_ms={time} overlay.server requests={requests} payload_bytes={bytes} send_errors={errors} max_build_us={build} max_send_us={send} samples={changed} publish_to_send_us={age} max_publish_to_send_us={peak} late_8ms={late} sensor_samples={sensors} max_sensor_to_send_us={sensor_peak}").unwrap();
    let [frames, fetches, fetch, render, layout, hits, misses, labels, sprites, label_build,
         render_peak, samples, wait, wait_peak, delayed, failures, taps, draws, full, slow,
         first_wait, first_peak, coalesced, delta, absolute, stream_errors, timeouts,
         frame_gap, long_gaps, batch] =
        BROWSER.each_ref().map(|x| x.load(Relaxed));
    if frames == 0 { return; }
    // Fetch totals include intentional long-poll idle time.
    writeln!(out,"uptime_ms={time} overlay.browser frames={frames} fetches={fetches} fetch_with_idle_us={fetch} render_us={render} max_render_us={render_peak} render_over_8ms={slow} layout_us={layout} receive_to_paint_samples={samples} receive_to_paint_us={wait} max_receive_to_paint_us={wait_peak} wait_over_17ms={delayed} first_change_to_paint_us={first_wait} max_first_change_to_paint_us={first_peak} coalesced_updates={coalesced} errors={failures} short_taps={taps} key_draws={draws} full_frames={full} sprite_hits={hits} sprite_misses={misses} label_misses={labels} sprite_build_us={sprites} label_build_us={label_build}").unwrap();
    // Only gaps between consecutive, requested animation frames are counted.
    // These are browser callbacks, never an estimate of display scanout.
    writeln!(out,"uptime_ms={time} overlay.delivery delta_packets={delta} state_packets={absolute} stream_errors={stream_errors} stream_timeouts={timeouts} max_active_frame_gap_us={frame_gap} gaps_over_33ms={long_gaps} max_batch_packets={batch}").unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn log_keeps_browser_and_server_times_separate() {
        let mut values = [0; CLIENT_METRICS];
        values[0] = 2;
        values[10] = 321;
        values[21] = 20000;
        values[22] = 3;
        values[23] = 30;
        values[27] = 42000;
        values[29] = 12;
        client(values);
        let mut more = [0; CLIENT_METRICS];
        more[0] = 1;
        more[23] = 15;
        more[27] = 12000;
        more[29] = 6;
        client(more);
        let now = Instant::now();
        server(Some((now, Some(now))), now, now, true, 4);
        let mut report = vec![];
        append(&mut report, 10);
        let text = String::from_utf8(report).unwrap();
        assert!(text.contains("overlay.server requests="));
        assert!(text.contains(" max_sensor_to_send_us="));
        assert!(text.contains("overlay.browser frames="));
        assert!(text.contains("max_render_us=321 "));
        assert!(text.contains("max_first_change_to_paint_us=20000 coalesced_updates=3 "));
        assert!(text.contains("overlay.delivery delta_packets=45 "));
        assert!(text.contains("max_active_frame_gap_us=42000 "));
        assert!(text.contains("max_batch_packets=12"));
        assert!(!text.contains("hid="));
    }
}
