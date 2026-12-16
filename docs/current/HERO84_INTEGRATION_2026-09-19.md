# HERO84 integration and layout/native-map audit

## Behavior

Exact interface and UUID 110000000005 proof followed by all 84 layer-0 assignments now publishes the HERO84 ANSI layout token. Existing multi-device ambiguity handling restores manual choice. A disconnected/incomplete session publishes no token.

Native publication retains separate factory and assigned channels from the same physical sensor samples. Successful automatic layout selection uses the assigned channels; manual selection, failed matching or multiple devices use factory channels. Unsupported macro/compound actions are unassigned in the automatic map, but their physical positions remain available in manual mode. No digital depth synthesis was added.

The previous parser accepted only a low-byte HID assignment, dropping factory Ctrl/Shift/Alt/Win masks and Fn. The new typed decoder handles one modifier bit at bits 16..23 and the exact vendor Fn1 action 0D000000. Other compound actions remain unassigned. Fn uses the ordinary physical sensor read at position 72, with the existing 94/02 command; no calibration mode or additional device-writing command was introduced. Normalization remains based on observed extrema, and the experimental warning remains. Real-device Fn validation is still pending.

The factory header contains all 84 position/HID pairs; the source extractor checks exact pair equality against the pinned manufacturer array, not just a key count. This protects the earlier position-53 correction.

## Review boundaries across other layouts

The complete 12-brand generated catalog (88 source variants) reproduces without drift: Keychron 34, Lemokey 2, DrunkDeer 7, Aula 5, Redragon 2, Razer 7, NuPhy 2, Wooting 18, IROK 2, MADLIONS 4, ATK 1, IPI 4 source variants. Built-in presets outside this generator remain covered by production catalog/profile and native protocol tests.

[Saved per-model audit](../research/layout-analog-map-audit-20260919.json). `tools/audit_layout_analog_maps.py` records per-model evidence and limitations rather than calling every geometry a proven analog implementation. IPI's eight native physical-ID sets match the complete layout HID multisets; HERO84 position/HID pairs and KP-TE153 assignments are source-checked. AULA W669/Redragon adapters check native factory matrices. The separate Hex80 audit checks all native slots and physical keys; DrunkDeer checks all seven maps through the actual patched Soup conversion.

Known retained limitation: MG75 Max/Pro layouts include Fn, while SparkLink's byte map does not publish its extended analog code. This is already recorded in the original layout reports. No unsupported Fn protocol was invented. Other brands with SDK/live-map or manual-only identities retain their documented limits; source geometry checks are not a universal hardware proof.

## Tests and delivery

Production-linked profile tests pass, including HERO84 alias release, stale neutral, Fn/modifiers, macro/manual recovery, mode switching, all 84 positions reaching the actual request planner, automatic remap geometry and multiple-device fallback. 47 layout tests pass. The full native suite exposed an outdated test expecting 17 mask words after Wooting split channels expanded the domain to 19; corrected the expectation and added a real bind/read/clear regression at the highest physical Fn code.

All static/portable tests passed across the completed main run and continuation. The continuation reran the isolated instance-guard test and all remaining tests; previously passed tests were not recompiled. The old instance-guard test had attempted to acquire the running app's real mutex. It now uses a run-specific suffix under HALLJOY_INSTANCE_GUARD_TEST, defined only for that test binary. Parent/child conflict and release are still tested through the real guard implementation; ordinary runtime naming is unchanged. No interactive HallJoy closure was required.

Ordinary Release build and four linked-image checks PASS. tools/build_release.ps1 atomically installed build/bin/Release/x64/HallJoy.exe and restored the previously running window. Existing compiler/PDB warnings remain; no build errors. Evidence: .local/hero84-integration-release.txt. SHA-256: 2c4307f953202675b42074c628eb8682f6ea679014a7feff067d97a35b968133. Evidence: .local/hero84-integration-profiles-final.txt, .local/hero84-integration-layouts.txt, .local/hero84-integration-native-final.txt, .local/hero84-integration-native-continuation.txt, .local/hero84-integration-map-audit.json. Backups: .local/backups/hero84-integration/ and the layout pipeline integration backup. No physical hardware or visual UI test was performed.

## Wired USB 0x0216 tester report (2026-12-05)

The Discord report from HallJoy 1.6.19.1, UTC 2026-12-05T11:59:35Z,
SHA-256 `c1f2eca843cfc48fee75931363fd135ace050d34bac58f985d090d9b25745257`,
identifies wired `372E:103E` with FF60:0061 and `bcdDevice=0x0216`.
The 94/02 backend logged `hero84.session_ready` for 84 mapped keys and
connected in all three post-startup snapshots. The last records 8,416
updates and zero failures or access-busy indications.

The bound-key trace confirms intermediate native depths for WASD, simultaneous
nonzero X and Y stick output, and a return to neutral after release. It records
HallJoy's local gamepad values. The user supplied a log without describing a
failure or reporting an in-game result. Unexercised keys, Fn, and the known
adaptive range limitations are outside this run's evidence. This verifies
physical operation of the existing Experimental wired path on the tested unit.

## Supported status (2026-12-05)

The owner promoted wired ANSI HERO84 HE on `372E:103E` with verified UUID
`110000000005`. The built-in `Aula HERO84 HE ANSI` preset selects
automatically after identity verification. The shared USB ID alone yields a
family candidate. The testing banner is suppressed after this exact model
connects. Other HERO models still get their testing notice, and genuine HID
contention still shows its warning. The analog protocol and adaptive range
are unchanged.

The compiled layout catalog and the live support sheet both passed validation.
Main!C145 now shows Supported with the green style and the original dropdown.
The working Rust EXE passed its build and linked support checks, including the
confirmed HERO84 route, a sibling with the same USB ID, and the busy state.
The portable keyboard-support status test also passed.

Working EXE SHA-256: `af99e0ae5c767e92992a48abf68fa6e6fd0b2b9a292e77326d4d7b25b3562a53`.
Local evidence: `.local/hero84-supported-20261205/`.
The verified source backups are under `promotion/backup/` there, with hashes in
`source-backup-sha256.txt`. To roll back, compare the current files against the
reviewed changes and restore the corresponding backups after verifying their
hashes.

## Follow-up from a second unit

A Discord screenshot shows the older HERO testing banner and trace entries with
left and right trigger output between 3 and 5 out of 255. The screenshot does
not establish which build produced the trace, whether its bound keys were
released, or how often the keyboard replied. The active Supported entry still
covers the exact wired HERO84 identity above. HallJoy has no separate HERO
polling-rate setting. Gamepad Tester reports the measured analog update rate.
The full 1.6.19.1 report, UTC 2026-12-06T12:10:36Z, SHA-256
`3f9987ebab43c8a4da4360f2353934edf0c87db0943ef60341d87bf55e5aa226`,
confirms `372E:103E`, USB revision `0x0222`, and 84 mapped positions.
Across 452.890 seconds of retained snapshots the native counter advances
from 540,856 to 767,249 (499.89 replies/s), with zero failures and no busy state.
This is the request rate for small batches. It does not report per-position Hz.

- At uptime 80277343 Windows reports Left and Up released. Left is still
  988/1000 native with LX=-32768 at 80277828. The first recorded neutral
  sample is at 80277859, 516 ms after the OS event. Up has already returned
  to zero in the preceding report. This happens before the curve starts
  producing a nonzero rest value.
- The released 1.6.19.1 request planner advances the first candidate by one
  of 255 indices, then reads up to four requested positions alongside five
  fixed movement positions. The keyboard preview subscribes to the whole
  layout. An offline replay of this planner and the 84-key matrix, with all
  positions requested, gives a maximum arrow-key gap of 251–252 requests
  (502–504 ms at the measured rate). Advancing past the final selected position
  reduces that replay gap to 20 requests (about 40 ms). With only four arrow
  positions requested all four are read every request. The support log
  lacks per-position packet times. The schedule accounts for the observed
  delay without needing a USB disconnect or a firmware timeout.
- From uptime 80457406 onward the trace repeatedly shows four native zeros
  mapping to 12/1000 after the global curve, producing LT=RT=3/255. The mode
  is Linear, input dead zone is zero, and no unique key curve is active. The
  code evaluates the curve at exactly zero input, using the start point or
  the first control point for a collapsed first segment. The log does not
  record those Y coordinates, so the exact profile setting is unknown.
  Equal residuals cancel on LX. They remain visible on separate triggers.
- After the last Down OS release the native trace repeatedly alternates
  0/1000 and 8/1000, the current floor of the adaptive normalizer. This
  changes filtered Down from 12 to 20/1000 and LT from 3 to 5/255. No raw ADC
  is retained, so the cause of the variation in sensor units is unknown.

## Release scheduling and rest output fix

The Windows poller now advances past the last position examined in a batch.
Active binding positions get up to five slots and rotate if the profile binds
more than five. At least four slots stay available to the preview and other
demanded keys. The four arrow bindings in the report fit in every request.
The packet size, HID interface and read commands are unchanged.

Windows with the Rust backend and Linux use the same Rust travel normalizer.
It enters at 12 permille and returns to neutral at 8 permille or below. The
reported 0/8 oscillation can no longer become a new press. Depth above the
low-end hysteresis keeps the existing observed-range scale.

Host curve evaluation returns zero for an exactly inactive input after
applying the direction. Positive travel still uses the configured anti-deadzone.
This covers global, per-key and per-binding curves. The shared firmware curve
source uses the same boundary. Existing keyboard firmware images are not part of
this change.

The ordinary HERO84 self-test exercises the complete preview sweep, four
priority arrows, more than five simultaneous binding priorities, independent
release and idle oscillation. The curve tests cover the reported 12-permille
offset, both curve modes, inherited settings and the inverted direction. These
are software checks. Physical behavior on the affected unit remains unverified.

Verified on 2026-12-06 using the normal Rust working build. The candidate and
installed EXE have SHA-256
`e87e10e8ddbaa9b13ee8f4ca0743af359e677ad318651e627355fd3991fbc705`.
The linked image checks include the HERO support self-test. The binding-curve
and onboard-curve tests passed against the production host code. In Alpine/QEMU,
181 Rust core tests and 26 Linux adapter checks passed as an unprivileged user.
The full standalone native runner stopped on the existing Block Bound Keys
source check for the removed `Config_BlockOptionsSpace` marker. The focused
curve tests ran separately. The support status is unchanged.

## Moving phantom travel on wired revision 0x0222 (2026-12-06)

WafflesAreEpik's report UTC 2026-12-06T14:13:31Z has SHA-256
`73ad5cc7ae57caf7d7d3ac2c788e7fb58d1841bbdc532fcc70d4cd5302f3722d`.
The accompanying recording shows travel on unbound keys including Insert,
Y, J, and right Ctrl. The recording shows the software preview without a
view of the keyboard. The report traces the four bound arrows only.

The HERO84 provider is the only connected analog source. It has 84 mapped
positions and the snapshots record approximately 500 valid replies per second
with no failures or access-busy indications. At uptime 88424859 Down
shows 897/1000 native and LT=229/255, 266 ms before its digital event.
At uptime 88425625 Left shows 909/1000 native and LX=-29822, 484 ms before
its digital event. The native samples already carry the motion.

In the 88425281–88425625 interval all ten distinct intermediate Left values
fit the old normalizer with a denominator of 33 ADC counts. In the
88424734–88425109 interval all eight intermediate Down values fit a
denominator of 39. These are the smallest matching constant denominators
and multiples also fit. The report does not include raw counts. The
decoder correlates each packet record with its requested physical position.
The effective-range behavior matches the earlier documented cold-start
limitation for this backend.

An offline replay of the actual normalization formula reproduces the effect.
A sensor first read at 10000 and then at 9967 is reported as 1000/1000.
With the observed range still 33, the next reading of 9970 is reported as
909/1000. The entry threshold from the earlier rest-output fix operates on
normalized travel, so it cannot suppress an already amplified sample. This
explains how a small change can appear almost fully pressed. The report
cannot distinguish sensor crosstalk, firmware variation or physical movement
as the origin of the change. It also has no unique build identifier for
local executables that share version 1.6.19.1.

To address the scale, the saved per-position calibration extrema are the
candidate reference. The archived V2.22 analysis distinguishes the read-only
`94 05` getter from calibration entry and exit. Before using it in the runtime,
verify correlation, scale agreement with normal `94 02` samples, and behavior
for absent or corrupt calibration. The transient minimum and scanner-lock
flag in `94 02` have different semantics. A larger normalized dead zone
would also swallow valid shallow travel.

## Fixed sensor range from saved calibration (2026-12-06)

The wired HERO84 HE uses the saved ADC endpoints for each physical position.
After matching its UUID and loading the assignment map, Windows and Linux
read the endpoints once per connection via `94 05`. Gameplay still polls
`94 02`. A position whose saved endpoints are unavailable stays neutral
while other positions continue. The HERO84 path keeps the earlier 8/12
permille hysteresis on the fixed scale. Other HERO models retain their
existing range policy. Calibration writes and mode changes remain outside
the runtime.

Replayed the read subcommand under Unicorn in the pinned V2.22 image, SHA-256
`750f1a9d78f6155e894611488967ce9de43992c34e0ddc131afb9a975bc2d47f`,
and V2.16, SHA-256
`dbef78cfa761835e4db8ffa4ba0da7ae8392d8f2f0c2149376b883a109ed6faf`.
The two-key fixture exercised the branch from `0801D5EC` to `0801DA4E`
on V2.22 and from `0801D588` to `0801D9FE` on V2.16. Both serialized
`position | released | bottom` as three big-endian fields per record.
Writes stayed in the reply-building stack and scratch fields. The
fixture used synthetic saved values with the firmware's real position
lookup and getter functions. It does not measure a particular unit's ADC.

The Windows support report records the number of usable ranges and an
aggregate envelope of the saved bottom values in `hero84.saved_scale`.
Its `detail` packs the minimum bottom into the upper 16 bits and the
maximum bottom into the lower 16 bits. Missing ranges and failed read
batches appear in `hero84.saved_scale_unavailable`. The available
tester log records maxima of 1000/1000 for Right, Down and Up and
999/1000 for Left while the respective digital input is down. Those
are converted values. The physical-stop ADC value is a per-position
measurement and is absent from this report. A physical retest can verify that
the affected unit returns plausible saved endpoints and reaches the expected
travel range.

Linked Windows working-image checks passed and the publisher installed the
MIDI-enabled Rust build. SHA-256
`3c38c4bd2c2f5e07c3a0f13842468d6e4328faf126e7feb9cab847d13c35bb2a`.
Linux x86-64 Release built successfully, SHA-256
`0fdd4cad586d7131c9cc2a70e4a518d58bc0b6fdb208f0067c736bc4d9ad3c06`.
The shared portable Rust suite passed 199 tests. The C++ framing test passed
and the firmware replay matched both two- and nine-position batches. These
checks cover partial travel, jitter at rest, missing endpoints and neutral
output after release. The affected unit still needs a hardware retest.

The subsequent native-depth Windows build retains the fixed HERO84 range.
The installed image SHA-256 is
`1ad5b9976d64586b570a1275b6c770c9f0d6d66b8739305a025e9ba4ad1f0c34`.
The byte-identical build candidate passed the linked HERO84 publication test.
The ordinary log records saved-range coverage and calculated per-binding
travel. Per-position sensor readings and saved endpoints are not recorded,
so the log alone cannot identify the origin of any remaining phantom travel.

The next Windows diagnostic build adds `evidence.hero84.travel` to the ordinary
HallJoy.log. It pairs each recorded physical position, including unbound positions,
with the decoded ADC count, saved endpoints and the calculated travel. Keep
HallJoy's keyboard preview visible, reproduce the phantom movement, then open the
log before restarting the app. A single report can compare the pressed position and
its neighbors in the same HID session.

The installed Windows build SHA-256 is
`fd08a1bb98068a75c1c5242eb9ebbd69f2c133ad5bd54b4e9651b79606262371`.
The linked support test checked the entries for an unbound position at rest,
pressed, released and with a discarded zero ADC sample. The built-in ANSI
preset is present and the byte-identical candidate passed all 36 registered
tester-delivery cases. Hardware verification on the affected unit is pending.

The [external protocol survey](../research/OPEN_KEYBOARD_PROTOCOLS_2026-12-06.md)
records a second implementation of `94 05` and a separate configurator travel
stream. Its `98 01` reports pair the firmware's computed travel and ADC and
provide a reference for comparing the readings in the phantom-motion log.
