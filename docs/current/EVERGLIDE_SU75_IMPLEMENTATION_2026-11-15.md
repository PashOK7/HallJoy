# SU75 revision layouts and physical input (2026-11-15)

Follow-up to [the exact firmware review](EVERGLIDE_SU75_REVISIONS_2026-11-14.md).
The previous report describes the pre-change executable. This continuation adds
revision-specific automatic layouts and cached diagnostic evidence to the ordinary
SparkLink backend; it does not change USB admission or promote V2 to Supported.

## Identity and layout

- V1:1CA6:3002 + device-info board00300002 -> existing SU75 Pro ANSI preset.
- Seller's pictured V2 / SU75 Ultra:1CA6:3007 + board00300007 -> dedicated
  `Everglide SU75 Pro V2 (SU75 Ultra) ANSI`,81 keys. Both source presets share
  one visible menu entry via the existing same-brand alias mechanism. Old names
  remain valid; customized legacy layouts remain separate.
- The token is exposed only after a successful live travel read. Unexpected board
  metadata removes autoselection only; existing safe protocol admission continues.
- Factory126-slot matrices were located independently in all nine acquired images
  (six XS117, three XS125); every matrix matches byte-for-byte. Public derived
  mapping/provenance: `docs/research/everglide-layout-sources/su75-revision-identities.json`.
  Vendor code/images stay private. No guessed regional variant is introduced.

## Physical channels, assignments and release

For these two proved board identities, retain the81 physical readings separately
from live key assignments. Manual layout uses factory positions; Automatic uses
current assignments and the shared native-layout remap snapshot. Disabled,
unknown, duplicated and extra nonphysical assignment entries cannot veto a sensor
read. A failed assignment row is recorded and falls back to established factory
positions for that row, rather than refusing the independent travel getter.

The six physical rows remain eligible even with all assignments disabled. Each
successful row copies all21 slots, including zero releases. No digital-key release
inference, calibration write, new delay, rate cap or guessed expiration was added.
Existing row freshness/transport handling remains unchanged. Other SparkLink
models retain their existing paths.

## Evidence in ordinary Open log

A dedicated support-log provider reads cached identity, board, app/PCB versions,
row count, missing-assignment mask, successful/failed query counters, physical
sample count and release-event count. It opens no device and requests no new
measurement. Evidence uses the bounded stream store; identity also enters the
structural event history. No serials, raw keyboard packets or new forced logging.

## Tester contract and validation boundaries

Registered family `spark-su75`:20 positive cases (two revisions x factory,
all-unbound, aliases, unknown assignments, remap, missing assignment row,
nonphysical extra entries, sparse assignments, changed firmware metadata,
and unknown board metadata preserving analog). Six negatives: foreign VID,
wrong page/usage, non-keyboard type, wrong-row travel echo and failed transport.

The isolated exact-image test hooks Win32 read/write only and executes the
production packet framing, device info, layout discovery, zero-depth proof,
row decode, multikey commit, ownership/value getters, V2 snapshot publication,
telemetry token gate and common release cleanup. Fixtures are reconstructed
from the reviewed factory map and protocol, not captured hardware packets.
No HID is enumerated/opened by this test. OS enumeration, real USB ownership,
thread scheduling and sensor-to-ADC behavior are outside this isolated case;
existing native routing/lifecycle gates cover their software contracts.

Pre-analog conditions retained: exact official identity and FFB0:1 collection
before commands; usable writable handle; keyboard-type info response; valid
reply framing/row bounds; live travel reply for generic admission; uncancelled
service and successfully allocated event/worker. Wrong identity/collection,
failed transport, malformed framing, cancellation and resource/ownership errors
remain hard refusals, with existing lifecycle/stability reasons and added
structural protocol/travel failures. Firmware/PCB version, assignments, aliases,
counts and layout display never become additional analog gates.

V1 remains Supported. V2 retains existing generic protocol-match yellow behavior;
no named Sheet model/status change is part of this layout/input refinement.
Hardware range, typing coexistence and USB contention retain the bounds of the
firmware review; software PASS is not a physical test.

## Completed ordinary image

Installed `build/bin/Release/x64/HallJoy.exe`, version1.6.15.0,11879936 bytes.
SHA256 `6a12acddb9c57adbfc4c996c44be3e9390923294d771b5f8f1c4e1a22adfdb17`.
No GitHub release or firmware update was performed.

- Exact-image tester gate:10 registered families PASS; SU75:20 positive /6 negative
  cases,81 physical channels, no hardware opened.
- All eight normal candidate checks PASS on this final image, including Shark.
- Support-log Windows gate PASS, including the independent cached Spark provider
  in an ordinary requested snapshot. The finite test provider uses the kept store;
  the production Spark provider uses the bounded stream store.
- Full production profile/layout suite PASS; both SU75 selectors exercise the
  common automatic consumer, reconnect and Manual restore. Same-brand alias audit
  PASS;285 yellow-layout rows checked;92 Supported layouts present.
- Startup recovery PASS,18 scenarios plus repeated startup; embedded resources
  and license provenance PASS. Runtime factory literals independently match all126
  reviewed slots /81 physical keys across the nine acquired images.
- Full private research references re-recorded after the generator/catalog changes;
  final input-hash validation PASS. Native static/portable suite completed with
  one assertion in the unchanged process-supervision timing test; isolated recheck
  of its identical cached binary PASS. All other native checks passed. No assertion
  or timing threshold was weakened. Early compile/test-fixture failures and the
  duplicate-geometry audit were corrected before delivery; the final image's gates
  all passed. An earlier candidate's Shark20 also passed an isolated same-hash
  recheck; the final image passed it on its first attempt.

Logs, source hashes and machine-readable receipt:
`.local/research/everglide-su75-revisions-20261114/implementation-receipt.json`,
`finalize-merged-layout.log`, `native-checks-20261115-final.log`,
`process-supervisor-direct.log`, and `.local/tester-delivery/<EXE-SHA256>.json`.
The normal release wrapper was used for admission/build checks; after the catalog
alias failure, the unchanged remaining gates were continued with the same compiler
flags and exact-image/source hash checks before the ordinary atomic installation.
Backup: `.local/backups/everglide-su75-integration-20261115/`; generated layout
outputs additionally backed up by `layout_pipeline.py integrate`.

## Tester follow-up (2026-12-06)

The tester identified the keyboard as SU75 Pro V2. The Windows support report
from HallJoy 1.6.15.0 identifies it as SU75 Ultra (`1CA6:3007`), with one native
SparkLink source (`FFB0:0001`). The last snapshot reports 116,540 updates and zero
transport failures. Its bound-key trace has independent W/A/S/D depths and
releases, up to three active keys at once, full signed travel on both left-stick
axes, and a final neutral frame.

The tester reports success with the factory keyboard preset (2 mm actuation,
Rapid Trigger and SOCD off) and failure with a custom preset that uses 0.2 mm
actuation and SOCD. The report contains functional output and does not record
the active keyboard preset or capture a separate failing session. The three
configuration differences are not isolated. V2 remains Experimental pending
evidence for the failing preset. Use the same keys and HallJoy version when
comparing the factory and custom presets and record a log while the issue is
present. If it reproduces, vary actuation and SOCD separately.

Local source: support report UTC `2026-12-06T01:46:01Z`, 207,728 bytes,
SHA-256 `3a312e6b7b738e40c085bd20ea9a0bef007e8d5bfa178516b2ec3b353d75cc8a`. The attachment stays local.

## Preset and SOCD firmware replay (2026-12-06)

The saved V2 configurator treats actuation/Rapid Trigger, SOCD and base
assignments as separate settings. `setPerformance` uses `04/02` and stores
actuation in micrometres. `setHigherKeySOCD` sends paired `06/02` records in
opposite directions. Applying an entire preset through `setKeyboards` can
also write base assignments through `03/04`.

Exact offline replay across XS125 firmware `0.0.4.0`, `0.0.5.0` and
`0.0.6.0` passed 60 settings combinations and 420 four-key depth vectors.
The settings handlers accepted the reconstructed 2 mm and 0.2 mm cases
including Rapid Trigger and every SOCD mode. For the same computed sensor
depths, each firmware returned the same independent W/A/S/D depths through
`04/03/01` and preserved the base assignments through `03/01`. The real
post-conversion branch wrote zero below 101 um; at 101 um and above it saved
the computed depth. A separate `03/04` W-to-E remap changed the assignment
without changing the physical depth. The fixture executes the settings
handlers and the actual depth-store branch with synthetic computed depths.
ADC conversion, later digital arbitration, USB, and persistent preset reload
are outside this replay.

HallJoy reads the depth matrix, applies its own curve, then resolves
opposite directions on the virtual stick. With Snap Stick and Last Key
Priority off, it subtracts the two processed depths, so an equal-depth
pair is neutral regardless of the keyboard's SOCD setting. The working
report has both options off and a low deadzone of 8%. At the initial
SparkLink scale of 3500 um, 0.2 mm is about 5.7% and the 8% curve starts
at about 0.28 mm. This explains a shallow press or a neutral opposing
pair, with a complete lack of output on deep single-key presses still
unreproduced. HallJoy caches the active base map at connection, so a full
preset change that includes remaps may also leave the running session's
assignments stale until it reconnects. That branch is conditional on the
user's actual preset changes.

Private replay input and results are in
`.local/research/everglide-su75-revisions-20261114/`.
Result SHA-256 `4d12b2c9d971cddeaa475fc861f57f76afee488b06e06330d90de04eb1f6957e`.

## Rapid Trigger follow-up on HallJoy 1.6.19.1

The tester reports success with SOCD alone and a failure after enabling
Rapid Trigger. The attached report at UTC `2026-12-06T12:35:03Z`,
203,381 bytes, SHA-256
`c03d9cf9dd0d8901271f4b2b00c1ee52b40a9add2989d285d7e816419abe7b5a`,
identifies wired `1CA6:3007`, board `00300007`, app `0.0.6.0`
and PCB `0.1.1.0`. The current preset and Rapid Trigger flag are absent
from the report. The attachment stays local.

The report confirms all six travel rows and the exact layout token.
SparkLink remains connected, with 85,040 successful row replies, zero
failures, zero busy states and 63 physical release observations at the
last snapshot. The 736 pad trace entries include independent W/A/S/D
depths, up to three active keys and a final neutral frame. A, W and S peak
at 912 permille and D at 910. Neither the global low deadzone (zero in this
run) nor the curve suppresses these samples. Native, raw and filtered
values are equal throughout the retained trace.

The expected stick outputs computed from W/S and A/D match every logged
report to within one XInput unit. The nearest-neutral A/D pair with S held
has A=909 and D=906 permille, yielding LX=-98, while LY=-29,819. This shows
HallJoy's independent stick-direction mixing with Last Key Priority and
Snap Stick off. It does not show what a game or downstream controller
consumer receives. The same decoded depth path remains active.

The previous offline firmware replay already includes app `0.0.6.0`.
It establishes the independence of the settings and depth getter for
synthetic inputs. This real report shows functioning HallJoy output
during the recorded inputs but cannot locate the tester's failure in
time or determine the active mode for those frames. A same-profile
comparison toggling only Rapid Trigger in Gamepad Tester, paired with the
specific affected game if the tester still shows movement, separates a
HID/depth issue from downstream handling. There is no confirmed code fix
or support-status change from this report.

## XS125 0.0.6.0 digital Rapid Trigger decision

The pinned vendor SDK distinguishes Normal (0), RT (1), and IntervalRT (2).
It encodes the per-key mode, initial actuation, RT press/release deltas,
dead zones and optional axis settings in the `04/02` performance request.
In the exact image, the handler at `0x08019270` stores the mode at
layout-record offset `0x10`. When the mode changes, it clears the RT
armed bit in the per-key scan state. SOCD uses the separate `06/02`
handler. The live travel getter at `0x08018F38` copies the physical
depth field without consulting the digital-down bit.

The new offline replay runs the post-conversion threshold/store at
`0x0801B730`, then the digital decision from `0x0801B80A` to
`0x0801BA3A`, with synthetic converted depths and correlated ADC state.
The depth store runs before the digital branch and the threshold of
101 um is identical in each run. After initial actuation, the digital
RT branch uses stored extrema and direction-specific deltas. For one
waveform with 200 um deltas, movement from 2.50 mm to 2.29 mm makes the
RT candidate release. Further lift to 2.15 mm and pressing to 2.40 mm
makes it re-press. With Normal the digital candidate stays down on that
segment. Both paths return the same depth values through `04/03/01`.
At the firmware digital branch boundary this passes for 24 combinations
and 624 samples, including both actuation values (0.2 and 2 mm), the three
modes, the modeled RT-enable bit and paired SOCD configuration. The replay
stops before digital HID event classification, later SOCD arbitration and
USB submission. It does not emulate ADC conversion or boot.

The existing physical report provides a separate example at uptime
4301359–4301375. Windows records release of A while the next HallJoy sample
still contains A=655 permille and LX=-21463. The reported preset and RT
mode for this interval remain unknown. The trace shows the local XUSB
report before the virtual-controller send. A digital release and a nonzero
stick can therefore coexist. A game that switches between keyboard and
controller or prioritizes one action source can make the analog steering
appear lost when both paths arrive. Small analog signals can also lie
within the game's own stick dead zone. That does not explain a full-size
signal being ignored at the same instant.
[Mixed input behavior](https://wooting.io/ja/post/how-can-game-developers-support-analog-keyboards).
[XInput dead zones](https://learn.microsoft.com/en-us/windows/win32/xinput/getting-started-with-xinput).

Private evidence in the same research directory:
`replay_rapid_trigger_digital.py`, `rapid-trigger-digital-replay.json`
(SHA-256 `1cad40df75531c2214e888e3b8f99be9e11f5d712a2145338877a79c738486f7`).
No new tester log or HallJoy build was needed for this analysis.

## Rapid Trigger diagnostic build, 2026-12-06

Ordinary Open log now includes three additional bounded timelines for the
exact wired `1CA6:3007` / `00300007` board with app `00000600` (0.0.6.0).
The evidence does not require continuous logging. Keyboard logs contain
only the existing traces of bound keys and additional depth for bound movement positions.

- `evidence.su75.performance` reports the settings stored for the physical
  W/A/S/D positions. Mode 0 is Normal, 1 is Rapid Trigger and 2 is Interval
  Rapid Trigger. Values use micrometres. This firmware's `04/01` handler
  duplicates the actuation point in the normal-release field, so the log
  labels it as a reply field. It does not imply the distinct release
  setting was measured. Per-key mode does not describe SOCD or other keys.
- `evidence.su75.depth` reports normalized physical depth for those four
  positions when assigned to a gamepad binding, plus ordinary route
  success/failure counters. A missing, stale or unbound position reads -1. Existing
  `trace.os_key` and `trace.pad` cover digital events on bound keys, analog
  curve output and the locally calculated controller values.
- `trace.su75.publish` gives the queue result (0 accepted, 1 inactive,
  2 invalid payload, 3 contended, 4 wake failed, 5 session unavailable),
  report sequence, checksum, first pad's left stick and Block Bound Keys.
  `evidence.su75.output` gives the sequence and checksum of the latest
  snapshot applied after a successful ViGEm update. Compare sequence and
  checksum when both records observed the same report. Since output keeps
  the newest snapshot, skipped intermediate sequences are expected.

The existing Windows worker sends only the verified read command
`04/01,row,column`, once per 500 ms after successful travel reads, with a
12 ms I/O budget and no fallback transport. Unavailable or malformed
settings replies back off for four seconds without contributing to the
ordinary travel failure streak. Output and depth are sampled every 200 ms
on that worker. The Rust decoder checks marker, position and mode. An
offline replay of the exact XS125 image verified the production handler
at `0x08018E84` for all 12 movement-position/mode combinations, including
the duplicate normal-release field and byte-identical matrix state
before and after the read. The EXE fixture covers alternate IDs, modes,
malformed or missing replies and continued travel polling.

For reproduction, keep the same HallJoy bindings, keyboard preset and
game, try the same movement with Rapid Trigger off and on, then open
the log as soon as the symptom occurs before restarting. Successful
ViGEm application alone does not establish that the game used the report.
