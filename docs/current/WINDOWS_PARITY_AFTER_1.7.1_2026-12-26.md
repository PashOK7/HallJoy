# Shared Rust desktop after 1.7.1 · 2026-12-26

This is local work on the 1.7.1.0 tree. The published release is unchanged.
The [original audit](WINDOWS_CPP_RUST_AUDIT_2026-12-25.md) and the
[pre-release checkpoint](WINDOWS_PARITY_FIXES_2026-12-25.md) describe older snapshots.

## Input Overlay

- HJ-70. On interruption, the browser requests a new snapshot immediately.
  Binary packets carry no revision, so reusing the cursor from before the stream
  could replay a tap already drawn. On failure of the snapshot, a lost session,
  pause or source loss, clear depths, peak holds, interpolation and one-frame
  taps while keeping the keyboard. Invalidate interpolation across scene IDs
  even for identical key geometry. Successful fallback uses compact long polling.
  Retry streaming after 1 s with exponential backoff up to 60 s on successive
  failures. Repeated state requests after a failure use the existing bounded
  retry cadence. Abortable browsers have deadlines for the headers, body and
  cookie refresh (1.2 s for state, 2.6 s for live). The stream watchdog still
  tolerates the server's 1 s idle heartbeat. A silent connection is detected
  at the watchdog deadline.
- HJ-68. Retain 64 reports instead of 16. At 1,000 changes/s the history can
  cover the 40 ms age bound including the neutral baseline. The mixer publishes
  exactly one report per change. The extra 48 arrays of 1,156 32-bit values
  cost about 217 KiB for the shared ring plus up to that much per tap reader.
  A lag of 64 revisions, a scene change, a missing sample or a first missed
  change older than 40 ms still discards the history. The page still expires
  peaks at 50 ms. Never replay a backlog to compensate for a slow renderer.
- HJ-61/69. The latest-change wait can conceal a much older change in the same
  paint. The browser now tracks both plus the count of merged changes.
  The deterministic case receives changes at 10 and 29 ms and draws at 30 ms.
  The newest wait is 1 ms and the first wait is 20 ms. The two waits overlap.
  Do not sum them or infer game latency. Only aggregate times and counts are
  reported. The old ten-counter C ABI and older clients remain valid.
- An already loaded Browser Source needs one refresh to pick up the new page.
  Subsequent reconnects use the same page. No OBS configuration was changed.

## UI and diagnostics

- HJ-39. The reference `premium_combo_core.cpp` focuses the control and resets
  type search on mouse down. The main and overlay model pickers keep their
  shared filter field. Opening starts an empty, focused query with fresh undo
  state. Later frames preserve the query and allow focus to move away.
- HJ-45. Gamepad Tester now shows the fixed A0 range from the decoder for
  NuPhy 800/1600, DrunkDeer 400 and Winmix 341 formats. Air75 HE, CritHit and
  Otiim use a report-specific maximum. Never display their legacy presence
  marker or nominal travel as a measured range. Unknown slot counts remain
  explicitly labelled as layout counts. No HID admission or write changed.
- HJ-77. Correct the earlier audit conclusion. In the archived
  `keyboard_subpages.cpp` lines 8917–8923 only HALLJOY_INPUT_PATH_DIAGNOSTIC
  uses “Automatic diagnostic logging”. The ordinary C++ and Rust builds both
  use “Enable logging”. No string change is required.
- HJ-55. Compare the monitor with `midi_tester.h` using silent synthetic frames.
  Check pressure, velocity, integer bar lengths, channel and note ordering,
  eight visible rows, total active voices, delayed acceptance and disconnection.
  The Rust monitor shows a dash for the old history-loss count. The current
  voice capacity counter is a different quantity.

## Reproduction and tests

- The original local candidate (`87d889a9…`) with its own embedded page
  timed out at the six-second offline-release assertion. The updated image
  (`ab4e4a23…`) passed with two streams and one session renewal. The test
  runs the actual page script with a mock canvas and starts the isolated
  executable twice. It uses no keyboard, game, live profile or OBS instance.
- Run `node tools/tests/overlay_reconnect.cjs` after building on Windows.
  It defaults to the verified release candidate. An explicit executable
  path can be supplied. The embedded page must match the source byte for byte.
- Run `node tools/tests/overlay_latency.cjs` for deterministic 30/60/144/240 Hz
  timing, corrupt packets, heartbeat, timeout, reconnection, smoothing,
  scene replacement, lost session, merged waits and repaint coverage.
- The serial Rust run passed 488 core tests (2 ignored) and 201 desktop tests
  (8 ignored). The added integration test `midi_monitor_parity` passed separately
  with the portable HID catalog on Windows. The standard core test invocation
  will include it on the next run. The native reference checks passed.

The standard Windows build with native checks installed the verified x64
candidate at `build/bin/Release/x64/HallJoy.exe` (19,429,888 bytes, SHA-256
`ab4e4a238ff440ff631274a33a774634de706c8c86dd7800a19e0d9704908732`).
Profile transactions, startup recovery, catalog and exact-image checks passed.
On this run, 24 synthetic Space edges per transport took a median 0.130 ms
(max 0.472 ms) on the stream and 0.156 ms (max 0.278 ms) on long poll,
from writing the test pipe to receiving data on loopback. These measurements
exclude the real keyboard, OBS rendering and game presentation.

## Remaining scope

No new physical or visual sign-off for game focus, resize with RTSS, or blur
(HJ-23–25). The in-app licenses view, inline editor prompts, narrow-key
minimum and exclusion of obsolete, destructive and simulator-only commands
remain as at the checkpoint (HJ-38/41/42/79). Some Gamepad Tester scales and
slot counts are unknown. Touch tooltips and real MIDI ports still need separate
coverage. HJ-58–62 and HJ-69 still lack synchronized measurements with a
physical K4 HE, game and OBS capture. Queue policy, mixer, smoothing preference
and virtual gamepad behavior were not changed by this patch.
