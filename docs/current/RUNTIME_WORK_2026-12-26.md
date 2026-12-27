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
