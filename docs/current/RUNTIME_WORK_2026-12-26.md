# Runtime work after the Windows parity review

Baseline on 26 December 2026 is the verified Windows 1.7.1.0 image with
SHA-256 `98dbbbd1c7ce87594ea50af80b146c6baa0633959e6b687329488fcdf13200ef`.
The [previous Windows review](DEEP_WINDOWS_AUDIT_2026-12-26.md) is closed.
Record new findings separately, without treating earlier fixes as new work.

## Reproduction and rollback

- The local pre-edit archive `.local/backups/runtime-20261226/baseline.zip`
  contains 1,432 files and HASHES.json. Archive SHA-256
  `aa037aa55174ea2a40b49afb95a7ca8211c63a60256210f3bf9841dafd6dba44`.
  Verify the manifest and preserve newer changes before restoring individual
  paths. Restore the verified binary through the project publisher.
- The optional `measure_mixer_reports` release test runs the production
  input mixer with a synthetic keyboard, bindings and the normal trace
  recorder. Seven batches of 8,192 reports per case. It excludes device I/O,
  presentation and connection setup. Times are local CPU-work comparisons,
  not USB-to-game latency. Timings do not gate functional tests.

## Acquired report to gamepad

An identical report used to re-merge the complete keyboard, remap assignments
and re-evaluate every binding. A profile containing only axes also scanned the
button tables for all 15 buttons on every pad. Now the compiled profile keeps
a populated-button mask for each pad. The raw mapping ABI still accepts every
button. The shared input path compares every depth bit, including extended
keys. No tolerance, report throttling or extra waiting was added.

For unchanged published desktop input, only the mapping work can be skipped.
The transport, its timestamps, diagnostics and the final deferred trace sample
continue. Initial frames, changed positions, changed assignments, unplug,
pause/resume, MIDI and onboard output cannot use this shortcut. Existing
profile and mouse events still recompute their own output.

Local medians in nanoseconds per report for the optimized Windows test binary.
Run the optional release test with
`-- measure_mixer_reports --ignored --nocapture --test-threads=1`.
The original and changed profiles and test source were identical in both runs.
Logs are in `.local/runtime26-mixer-{before,after}.log`.

| Input | Baseline | Updated |
| --- | ---: | ---: |
| Idle report | 1,335 | 275 |
| Held, remapped | 2,107 | 177 |
| Changing axis | 1,389 | 988 |
| Changing axis, remapped | 1,850 | 1,508 |
| Four pads | 2,971 | 1,767 |
| Two keyboards | 1,570 | 1,291 |

Coverage includes every button, a high HID word, releases, remapping while
held, a small nonzero movement, extended HID 1155 and output reservation.

## Live assignments and independent output slots

- A repeated settings page used to replace the assignment Arc even when the
  assignments were identical. The UI treats a new Arc as a layout change and
  cancels the current drag, key or curve edit. This can happen when the
  SteelSeries Gen 3 reader confirms the initial factory labels. Keep the Arc
  when the entire map matches. Apply a changed map, layout or withdrawal
  with the sample that uses it. Refresh the blocking policy and notify the
  preview even when the held key depth did not move. A change to the advisory
  alone does not force a new binding table.
- The previous aggregate block mask included slots that were still being
  opened. An error on any one slot then disabled blocking on every gamepad.
  The Windows simulated output test first reproduced a mask of 3 instead of
  1 while the second controller was opening. See
  `.local/runtime26-filter-proof.log` for the expected failure.
- Compile keyboard, alias and mouse masks separately for each configured pad.
  Only connected slots contribute to the active mask. A shared key remains
  blocked while any of its destination pads is present. Notify readers after
  each successful attachment. MIDI availability remains independent and
  the native down/up routing is unchanged.
- `.local/runtime26-filter-live.log` has five passing checks covering all
  16 live-slot combinations, split Space, O3C aliases, mouse exemptions,
  MIDI bindings, creation backoff and failed attachment followed by recovery.
  The Windows tests use private simulated output and never open ViGEmBus.

## Local overlay connections

The nonblocking listener previously polled every 16 ms. A dropped client
could also terminate the listener on an aborted accept. Keep accepting a
burst while clients are ready, then wait on incoming connections and a
separate stop event. An interrupted or aborted accept does not drop the
remaining browser sources. On Windows, clear the inherited event association
before duplicating the socket and returning to blocking worker I/O, as
described in [WSAEventSelect](https://learn.microsoft.com/en-us/windows/win32/api/winsock2/nf-winsock2-wsaeventselect).
Drain the listener signal and event set together using
[WSAEnumNetworkEvents](https://learn.microsoft.com/en-us/windows/win32/api/winsock2/nf-winsock2-wsaenumnetworkevents).
The Unix adapter uses poll with a separate cancellation socket. No change
to the browser protocol, scene, frame rate or streaming timer.

Three targeted Windows checks passed in `.local/runtime26-overlay.log`,
including sequential connections, stopping before and during a wait and a
persistent connection with updated depths. The latency probe starts a private
local listener from the exact candidate image, performs two warm-ups and
measures 32 new HTTP connections from connect through the first response
bytes. This does not measure continuous input-to-OBS latency.

| First response, ms | Minimum | Median | Maximum |
| --- | ---: | ---: | ---: |
| Baseline | 29.848 | 30.805 | 31.438 |
| Updated | 0.223 | 0.244 | 11.898 |

The test process stopped in 2.821 and 2.711 ms respectively. Local logs
`.local/runtime26-connect-before.log` and `.local/runtime26-connect-after.log`
were taken with SHA-256 checks on each input file. A separate
`tools/tests/overlay_reconnect.cjs` run on the updated executable opened
two streams with one session renewal across a server restart.

## Delivery checks

- One local Windows Release build with `tools/build_release.ps1 -RunNativeChecks`.
  Native checks passed, 756 Rust tests passed (491 + 1 + 264), 11 ignored.
  57 delivery cases passed against the final image. Profile transactions,
  19 recovery cases with repeated startup, the overlay and the layout
  catalog passed. Evidence in `.local/runtime26-release.log`.
- Installed `build/bin/Release/x64/HallJoy.exe`, version 1.7.1.0, 19,577,344
  bytes, SHA-256 `d7a118bfbe14681ac82ffd3f61268d7a62be4a3126aced98fc311490b6d7e394`.
  The publisher restarted the previously running application. No release
  was published. No visual inspection, physical keyboard or OBS run.

- Linux x86-64 guest, no display, no external devices. Eight targeted checks
  passed on the shared mixer, assignment identity, policy and Unix listener.
  A ninth check passed against guest uinput for retry while keeping the other
  slot active. The Linux tests were adapted to read the first pad mask from
  the new plan and to use the existing MIDI session readout API. No ALSA
  runtime changes. The ALSA hardware fixture compiled but was not run.
  Evidence in `.local/runtime26-linux-check.log`. No Linux package produced.
- Work paused at the owner's request after this set. The earlier review
  remains closed.

## Input Overlay 2026-12-27

The owner requested a deeper optimization after using the browser on the
Linux Live desktop. See [the shared transport and renderer](../development/INPUT_OVERLAY_NOTES.md#shared-low-latency-path-2026-12-27)
for packet formats, cache limits, diagnostic counters and repeatable checks.
No profile migrations, changes to controller mapping, loss of smoothing
or per-platform renderers. Reload an existing browser source once after
upgrading HallJoy.

### Baseline and guardrails

- Local evidence directory `.local/backups/overlay-20261227/`. The previous
  Windows image is `d7a118bfbe14681ac82ffd3f61268d7a62be4a3126aced98fc311490b6d7e394`.
  It served the archived `before.html`. The 25 entries in `before.zip` were
  read back and checked against `before.json`. Archive SHA-256
  `b97037dea9faf2dd69d9d34801386ddbce9d76c1e04ad02f9bea34bfa36f83a9`.
  The two later borrow-only edits also have `desktop.before.rs` and
  `isolated.before.rs` with pre-edit hashes in `edits.jsonl`. Check for newer
  edits before restoring files. Rebuild and use the standard publisher.
- The block transfer microbenchmark used optimized Rust with the same
  input and report contents on both sides. One nonzero key took 1,136 ns
  before and 470 ns after for a store and read. The dense case went from
  1,003 to 852 ns (`bbfast-test.log`). These are isolated memory operations.
- The controlled client test checks a 100-key scene. A change at one corner
  redrew 9 keys. Other cases include packet fragmentation, invalid offsets
  and duplicate indices, batched updates, inactive state, a complete tap,
  snapshot handover, retry and smoothing after long idle. Rust tests
  compare full and sparse states for 600 steps, including inverted curves,
  and exercise each of the 1,156 report slots through ring reuse.

### Paired drawing work

Chrome 159.0.8154.113, headless, 1600 × 800 at scale 1, 103 keys. Each
case ran both pages with the same 80 inputs for warmup and 80 measured
frames in alternating page order. The page received identical full tables.
Smoothing was disabled only for this direct raster comparison. All other
effects kept the test host defaults. Each frame forces a single-pixel
readback to include pending work. `bench.cjs`, `finalcpu.log` and
`finalgpu.log` give the inputs and raw output. Mean times in milliseconds.

| Changing controls | Software before | Software after | Default before | Default after |
| --- | ---: | ---: | ---: | ---: |
| W | 14.05 | 5.21 | 3.23 | 2.10 |
| Space, variable depth | 32.94 | 14.63 | 4.33 | 4.32 |
| WASD | 27.03 | 11.99 | 4.16 | 3.30 |
| W, Space, Shift, Right, keypad Enter | 76.74 | 34.05 | 6.54 | 5.04 |
| Space, full press and release | 26.88 | 4.67 | 3.39 | 2.33 |

The software path can still exceed 16.7 ms, especially with many moving
keys. Default-browser variable Space had a higher forced-readback p95
(7.5 to 11.7 ms), despite similar means. This synchronization can stall
a graphics pipeline. Normal use never forces a readback. The atlas trades
memory and initial raster work for reuse. Estimated retained RGBA surfaces
in this run went from 18.09 to 23.88 MiB for W and from 3.97 to 21.33 MiB
for binary Space. The five-control run went from 112.53 to 53.08 MiB.
These figures do not represent total browser memory.

`pixels.cjs` compared 120 software frames with the previous page forced
to redraw everything. All eight default 1600 × 800 frames matched. At
1120 × 550 up to 15 pixels per default frame differed by under 2 levels
of 255 in premultiplied color or alpha. At 1.25 scale the largest
difference in any tested style was 12.05 levels and the largest per-frame
mean was 0.0035. Fractional atlas sampling accounts for small rounding
differences. See `finalpx.log`. Compare partial and full rendering of the
new page separately to detect residue on release.

### Continuous input

A separate run used locally generated loopback input in the same Chrome
build. The sender wrote 760 samples at a measured 190 Hz. This approximates
the sample rate in the K4 HE Linux report. It does not replay a user's input.
The old page used full packets and the new one used negotiated changes.
Default smoothing was active. No synchronous readback was used. Count
distinct W samples observed at the end of animation callbacks after the
first second. The mixed case varied W, Space, Shift and D simultaneously.
Intervals are wall time between those callbacks.

| Path | Updates/s before → after | Median gap, ms | p95 gap, ms |
| --- | ---: | ---: | ---: |
| Software W | 58.2 → 60.0 | 16.7 → 16.7 | 20.9 → 17.9 |
| Software mixed | 15.9 → 29.3 | 59.7 → 32.2 | 77.9 → 63.1 |
| Default mixed | 185.3 → 185.9 | 5.0 → 5.1 | 9.8 → 9.7 |

All cases reached the last sample and cleared on release. The default W
comparison is excluded because its baseline sender delivered 100 samples
in one batch. The remaining runs had batches of at most three. See
`cadence190.cjs` and `cadence190.log`. These counts measure work in the
page. They do not measure display refresh, OBS output or USB latency.
Even after the improvement, the software mixed case missed a 60 Hz
budget. Keep the visual effects and expose stalls via `overlay.delivery`.

### Remaining software raster cost

In a separate 54-frame controlled motion loop (`parts.log`) the four
moving inputs cost 20.95 ms per frame on average after warmup. Temporarily
omitting the changing portion of the glow brought it to 11.61 ms.
Omitting idle keys entirely yielded 12.98 ms, and suppressing rim
reflections alone gave 18.20 ms. These isolated experiments overlap.
Their differences cannot be added. The shipped path keeps every effect.

A test-only pass read all pixels of the atlas to trim the last transparent
margins. The mixed test went from 21.10 to 20.47 ms mean and 30.3 to
31.3 ms p95 (`bounds-compare.log`). That small gain did not justify
synchronizing the renderer and reading a full atlas at startup and on
resize. The shipped page does no pixel readback. Experiments replacing
the glow with scaled disc textures changed colors and were also discarded.

With the public Bloom switch in the same software browser, a separate
190 Hz mixed pass measured 29.8 updates/s with defaults and 60.1 with
only Bloom disabled. The corresponding p95 gap was 61.5 and 20.5 ms.
The generator delivered one tick at a time in each run. See
`bloomOption.log`. This is a choice for software-rendered sessions.
HallJoy does not lower visual settings automatically.

### Exact image and recovery checks

The Windows 1.7.1.0 release build is 19,626,496 bytes, SHA-256
`c1fc94de2f844741b6ea2811200cc42be43a4e7b0a8fbdd1b8a9dc3f302b002f`.
The Cargo image, staged candidate and atomically installed local image
matched. The standard build with `-RunNativeChecks` passed native checks,
764 Rust cases (11 ignored), 57 image checks, 57 tester-delivery cases,
layouts, notices, profile transactions and startup recovery.
The image includes the same renderer as the Linux builds.
See [Linux validation](LINUX_READINESS_2026-12-26.md#input-overlay-follow-up-2026-12-27).

- The real server passed 24 transitions per mode. Median time from the
  test pipe to the local reader was 0.159 ms for long polling, 0.120 ms
  for full streaming and 0.113 ms for changes. A single-key stream message
  went from 417 to 13 bytes. These small samples include process scheduling.
  Eight slow clients did not prevent eight parallel state responses.
- Losing the original baseline after 1,025 revisions caused an absolute
  refresh. With six additional unread streams, both readers matched all
  401 transitions and returned to zero. Median time to both readers was
  0.177 ms, p95 0.401 ms, maximum 1.115 ms. Shutdown with those eight
  readers took 111 ms (`pressure2.log`). The first lab script tried to
  reuse a separate idle control socket and saw a disconnect. The corrected
  test measured 6.19 s idle, past the 5 s keep-alive limit, and used a
  new control connection. The eight streams were kept open and the server
  timeout was unchanged.
- In separate runs the new page and the archived full-stream page each
  recovered without reloading after a server restart. Each test verified a
  held-key disconnect, neutral output, renewed session, second stream,
  press and release. See `reconnect.log` and `cached.log`. Reload once to
  activate the newer code in an existing browser source.
- `tools/tests/overlay_render.cjs --workload` verified the exact embedded
  script, a settled idle interval with zero animation callbacks, the
  browser's own extended metrics request (HTTP 204) and 64 transitions
  per browser mode. Partial and full rendering of the new page matched
  byte for byte in all 96 software frames, with clean releases across all
  four styles and three viewport/scale combinations. This is separate
  from comparing the new page with the original page. See `window-render.log`.

### End-to-end test pipe comparison

Same Chrome build and viewport, 8 warmup transitions then 64 alternating
Space states per run, default smoothing. Time from a signal inside the
browser via a Node binding, stdin and the actual server back to the
browser. All intervals are milliseconds. Submission stops at the end of
the animation callback. A separate software run includes a forced readback.
See `browser.cjs`, `oldbrowser.log` and `newbrowser.log`.

| End point | Mean before → after | p95 before → after | Max before → after |
| --- | ---: | ---: | ---: |
| Software submit | 13.91 → 10.52 | 22.4 → 17.9 | 35.1 → 24.0 |
| Software readback | 44.00 → 20.89 | 56.1 → 29.1 | 62.3 → 70.6 |
| Default submit | 4.82 → 5.05 | 7.0 → 7.4 | 7.7 → 11.9 |

The maximum in the software readback run rose even though the mean and
p95 improved. The slowest cycle spent 49.7 ms drawing and synchronizing.
Default submission was slightly slower in this pair. An independent
production image check measured 4.33 ms mean default submission and
22.93 ms mean software readback. Do not infer a general speedup with
hardware acceleration or a guarantee against frame drops. There was no
measurement of physical input, native Linux frame pacing, OBS capture
or display latency. No public release or USB update was made.

## 27 December · K4 field follow-up and yellow support actions

A Linux field report showed global Invert was persisted before removing one
stick direction. The remaining direction was at rest (raw 0, mapped 1000)
and removing both bindings returned the stick to zero. This is the expected
axis curve and opposite-direction behavior. The Rust key preview had lost
the C++ 1.7.0 post-curve blue fill, which hid the inversion. This evidence
does not identify the click or gesture that originally enabled it.

- The shared preview caches the active global or per-key response, including
  inversion and dead zones. The curve plot still sees raw input. Missing
  samples and non-keys stay dark. Digital markers are independent of depth.
  Keep action-specific responses out of the physical key preview.
- Restrict pointer activation of curve switches to the actual switch.
  A click on a nearby caption or a drag ending outside must not flip it.
  The caption remains available for context and accessibility.
- Yellow review notices, including the compact warning without a QR code,
  now offer **Save log as...** next to **Open log** in all nine locales.
  The new action exports a bounded snapshot from the support worker without
  enabling continuous logging, starting an editor or sending the report.
  Save cancellation has no export side effect. Existing background logging
  keeps its own policy. A typed fallback path cannot overwrite a file.
- The tester requests an immediate, coalesced repaint. The diagnostic
  `tester.ui` metrics cover sample-to-UI wait and preparation of the tester
  drawing commands, not scanout. They carry timing and counts only.

The local pre-change archive is
`.local/backups/20261227-linux-k4-ui/before.zip` (SHA-256
`551cc401e70ae226d4bfccab554e147528c45e24af00f6ccb788e51a066a28b6`).
Its adjacent digest ledger distinguishes new files from modified files.
Check current hashes against the last edit before restoring individual
paths. Do not copy field profiles or test logs into a distribution.
See the [Linux field notes](LINUX_READINESS_2026-12-26.md) for the USB,
receiver and screen timing evidence.

### Second-session build record · 27 December

Local 1.7.1.0, unchanged release number and hardware support scope.
The standard Windows release build with native checks passed the mapping
suite (494), desktop suite (278), profile transactions, startup recovery
(19 scenarios plus repeated startup), layout/catalog verification and
57 exact-image cases with MIDI. The overlay stream and delta probes also
passed. Those measure the local transport, not motion-to-photon timing.
The working EXE was atomically replaced and the previous window restored.
Its SHA-256 is `d26966248f617a333cfb8f791a31384c87f0df2fd4ddc9f497e71c8d5a1493a4`.

The application tests cover removal of one opposite stick binding with
global inversion enabled, a per-key override and dead zones, no sample,
independent digital markers, switch captions and drag-out, the yellow
notice actions with and without a QR code, translated widths, export
without continuous logging, a cancelled dialog and overwrite protection.
The Linux private-bus harness exercises the SaveFile request. Android and
macOS adapters were cross-checked at compile time only. Local evidence
is under `.local/usb27/second-session/` in `windows.log`, `mobile.log`,
`guestall.log` and `extras.log`. No release or remote publication.

## 27 December · typed notices and K4 handoff

The third Live session exposed two independent layers. A transport error
could reach the yellow banner as a formatted string from the worker.
A literal translation lookup returned that original string on a miss.
A valid English title or generic label could also be absent from the
shared catalog. The older log recorded a generic I/O kind and cannot
reconstruct the sentence shown on that machine.

- Runtime snapshots now carry a failure category, a static hint or the
  affected gamepad slot and OS number. Native strings stay out of the
  banner. The active UI language resolves all labels and arguments.
  Unknown or blank keys use the localized log instruction. Coverage
  includes waiting, activation, K4 controller access, support advisories,
  the Gamepad Tester and a deliberately unknown message in all nine
  locales. Both catalogs now have the same 878 rows.
- The ordinary K4 reader checks profile feasibility before announcing
  an upload and again when a new passive proof arrives. A software-only
  edit is an intentional handoff. The USB monitor distinguishes initial
  reporting, a newly committed profile and a normal neutral report.
  The Linux adapter keeps the verified input endpoint open. A diagnostic
  entry identifies the failing step and the outcome of restoring USB.
- Relative movement on a native X11 session can use XInput 2.1 when
  direct access to that particular mouse is denied. Movement still goes
  through the shared processing and gamepad code. There is no global
  grant for input devices and no new service. The settings file format,
  mapper, keyboard support levels and firmware are unchanged.

See [Linux verification](LINUX_READINESS_2026-12-26.md#third-session-regression-fixtures)
and [desktop notices](../development/INTERFACE_LANGUAGES.md#shared-desktop-notices).
The local source audit for RongYuan depends on `support_advisory.rs`.
Adding the coverage test changed that file's digest. The targeted
reference replay checked 281 revisions and 159 models. The only modified
record was the new source hash. The other 18 records matched.

### Local Windows and shared code verification

The regular `tools/build_release.ps1 -RunNativeChecks` completed after
refreshing that reference. The local 1.7.1.0 Windows executable has SHA-256
`6ae1f1c136c58d19d02b627c718430aaa0207f9de65a71af08043c40fe139715`.
The Rust suites passed 495 core tests, one MIDI integration test and
282 desktop tests. Eleven opt-in tests were ignored. The exact executable
passed the 57 tester cases, the catalog and overlay checks and 19 profile
recovery scenarios with a repeated startup. The diagnostics gate and
localization inventory passed (878 keys, zero pending). Compilation ran
under the shared 25% CPU and 6 GiB memory budget.

The Java check and locked offline Rust checks passed for Android and
macOS on arm64 and x86-64. These are build checks only. No package was
published and no physical keyboard firmware or profile was updated.
