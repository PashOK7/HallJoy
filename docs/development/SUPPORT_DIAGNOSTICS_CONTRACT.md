# Support diagnostics contract (schema 2)

## Rust desktop and mobile clients, 2026-12-19

Linux, macOS and Android share the schema 2 report writer in
HallJoyLinux/src/platform/diagnostics.rs. The application stores HallJoy.log
in the settings directory. The background worker retains ten whole sweeps
of 44 route groups and records inventory availability and total count.
The Linux inventory includes at most 256 individual interfaces from sysfs.
The groups distinguish transport choices and are independent of Windows
provider inventory. They include quiet groups. Per-source input.publications
counts accepted updates, including the age of the last sample. A quiet
source can show zero current Hz.

Open log, an incident or continuous logging can publish a regular report.
In a quiet session with MIDI disabled, closing the app creates no report.
The input relay records no physical key events, key text or pointer motion.
The log contains no device paths, raw HID payloads or serial numbers.

The shared mapper supplies trace.bindings and trace.pad only for controller
bindings. Scope is the logical profile after layout assignment. Values in
permille describe the mapping input and filtered result in the report only.
The mapper preserves native precision. Onboard frames carry the firmware
output without a guessed key. The writer marks inverted, custom and summed
bindings with !, * and ~. The sample queue holds 320 records. It never waits
on the reader. A final release remains pending until the next sample, UI
snapshot, explicit log request or shutdown. The worker keeps at most 4000
lines including the binding tables and charges at most 4 MiB to this history.
Every retained set starts with its mapping. The report distinguishes queue
loss from normal history eviction.

Only an enabled MIDI session allocates its evidence queue. A note attack or
Note On/Off delivery may save a MIDI report even when continuous logging is
off. The worker coalesces these saves and flushes pending events on shutdown.
A MIDI-only save cannot publish the controller samples. Input evidence
contains the mapped key, timing, velocity calculation and up to four initial
and twelve recent motion points. Output evidence distinguishes a queued
message from the driver's result. The worker keeps 256 complete events and
reports contention, overwrites and eviction separately. This trace excludes
the port name, continuous controllers and unbound keys. The header advertises
each trace only when the corresponding records have been included.

## MIDI velocity investigation, 2026-11-15

The owner requested capture of occasional soft notes during rapid MIDI playing.
The scoped `evidence.midi.*` records include only MIDI-bound keys and their
travel/timing, calculated velocity, active sensitivity settings and MIDI output
results. A 256-record try-lock ring reports overwrite and contention loss.
The existing log worker formats records and Open log includes the latest data.
Revision 2 requests snapshots from captured MIDI note events and saves the final
MIDI batch at normal exit. This scoped persistence implements the owner's explicit
MIDI logging request and does not enable continuous logging for other input.
Enabled MIDI owns the capture. Disabled startup creates no trace allocation or
polling. Export retains already captured data after MIDI stops. The ordinary
privacy limits continue for all other inputs.
[Capture fields and software checks](../current/MIDI_VELOCITY_DIAGNOSTICS_2026-11-15.md).

## AULA HERO84 HE travel diagnostics

The regular support report on Windows and the portable Rust clients includes
`evidence.hero84.travel` for
UUID `110000000005`, including sampled positions without a binding. Each record
contains the session, sample uptime, factory position, decoded ADC count, saved
released and bottom counts, and the calculated output depth (0–1). An ADC count
of zero is marked `published=0`; that sample does not update depth. Missing saved
endpoints are reported as zero. The scanner flag is separate from the ADC count.

The first sample and changes in active, full-travel, zero-ADC or scanner state can
be recorded immediately. Other changed readings are sampled at most every 32 ms during travel
or 250 ms at rest per position. A 2,048-entry pending queue feeds the regular
bounded evidence history at snapshots, including **Open log**. Queue losses are
reported as `evidence.hero84.trace_loss`. No additional HID requests or full HID
reports are used. The record contains no typed text, remapped keys, serials or paths.

The Rust clients allocate this queue only on the first accepted HERO84
scan. The session value matches the HERO route generation. The collector
holds the most recent 2048 entries and reports contention, queue overwrite
and history eviction separately. The header indicates sensor data with
hero84_travel_trace=1. The privacy field discloses sensor positions even
when no gamepad or MIDI binding exists. A save requested by MIDI alone
excludes sensor values and the controller history.

## Tester admission evidence — owner decision 2026-11-08

[TESTER_BUILD_CONTRACT](TESTER_BUILD_CONTRACT.md) is mandatory. A known device
must not stop before analog because unproven metadata expectations differ.
Witmod revision2 records map_policy action=continue with physical channel count,
ignored nonphysical assignments and unknown assignment count. Raw assignment
values, key codes and paths are not logged. Hard refusals name stage/reason:
identity mismatch, transport failure, unsupported scale or routing collision.
Missing, conflicting or malformed assignment metadata records map_unavailable
with action=continue and assigned_aliases=unavailable; only the proven physical
matrix is used. Malformed metadata envelopes get bounded structural fields,
without payload dumps. proof_ready and subscribe distinguish successful
admission from stream start. First valid zero depth is accepted as live protocol
proof; quiet streams are not failed merely for being zero. Ordinary bounded
travel/refusal/cleanup evidence remains available with continuous logging off.


## ATTACK SHARK discovery revision 2 — 2026-10-31

Ordinary `evidence.shark.*` records reconstruct allowlisted numeric fields from
the worker; paths, serials and arbitrary worker text are excluded. Records use
the bounded evidence store (`keep=false`), without enabling continuous logging
or forcing a report for busy/limited support. Open log includes this evidence.
Unchanged inventories are suppressed. Metadata errors retry once per second,
with a filtered pipe heartbeat so the parent's 8-second watchdog does not restart
a healthy waiting worker. A successful scan is retained without a logging rescan.

- `discovery_revision revision=2` distinguishes this local build from older
  artifacts with the same application version.
- `collection`: ordinal (within this scan), decimal PID, numeric USB interface
  and HID collection (65535 if unavailable), stage, error, caps and rejection.
  Stages: 1 metadata open, 2 attributes, 3 preparsed data, 4 caps, 5 filtered,
  6 eligible. Error at stage 4 is HIDP/NTSTATUS; stages 1–3 use Win32.
  Rejections: 0 none, 1 receiver, 2 PID, 3 usage page, 4 usage, 5 feature length.
  No holder of a conflicting handle is inferred from these fields.
- `discovery`: phase 0 no eligible collection/wait for topology, 1 metadata retry,
  2 retry episode ended (inspect eligible count), 3 cancellation. Reason 1 busy
  (sharing/access denied), 2 other metadata error, 3 no eligible interface.
  Includes pass count, elapsed milliseconds, busy/error/collection/eligible counts;
  retries report at powers of two and at least every 30 seconds.
- `session_open`: final open result, first/final Win32 errors, access/share masks,
  PID/ordinal. A successful shared fallback still requires the full identity proof.
- `identity_attempt`, `identity_result`, `identity`: attempts, exact board/PID,
  USB/RF versions, accepted flag and units. Accepted here means identity policy;
  connection still requires a live valid travel read.
- `travel_started`: first valid decoded page. Zero is a valid page, not a fault.
  `travel`: per-page sample counts, number of slots ever positive, aggregate
  release transitions, varying-slot count, malformed/IO errors; at summaries/end.
  No per-key values are added by these records.

`engine.resume_step_failed` step 3 carries BackendInitIssue **data flags**, not
a Win32 error (8 = ViGEmBus missing). Other steps retain Win32 details.
Regression coverage executes extracted production discovery with mocked Windows
APIs and tests actual ordinary parser/file output in the candidate self-test.

## Source of truth

The compiled `native_analog_backends.def` manifest determines both lifecycle and
telemetry capacity via `native_analog_catalog_size.h`. There is no independent
16/32-entry limit. `CollectNativeAnalogTelemetry` is shared production code with
a direct executable regression test. Ordinary UI collection retains only active
entries; background diagnostic collection includes EVERY entry, even absent or
unavailable ones, and reads registry lifecycle state/generation/error/operation.
No collector issues USB transactions. Lifecycle reads happen only in background
diagnostics, not on the realtime or UI path.

`Backend_GetAnalogDiagnosticTelemetry` captures one bounded observation sweep.
Providers are read separately, not under a global lock: this is NOT an atomic
cross-device snapshot. Summary counts derive from that same sweep. UI search and
connection observations have `_cached` suffixes and never override fresh evidence.
`none_reported` means no provider reported connection; it is not proof that a
physical keyboard or a usable firmware protocol does not exist.

## Complete reports and unknowns

Every periodic snapshot (30 seconds, including bounded in-memory history when
logging is off) includes begin/end markers with a matching sequence, coverage
counts and one row per compiled backend. Triggered snapshots use the same format.
Inventory is Windows metadata only. Each row carries stable protocol ID, catalog
index, USB/report metadata, provider availability, observed connection, counters,
and separately available lifecycle evidence. No key values/text, serial numbers,
user device names, paths, or raw packets are serialized.
HID inventory rows (`hid.candidate`) also carry `name="..."`: the USB product
string reported by the bus (DEVPKEY_Device_BusReportedDeviceDesc of the HID node,
else of its parent USB node), i.e. the manufacturer's firmware string, read from
Windows metadata without opening the device (2026-10-02, owner request, so the
keyboard model in a tester log is not guessed from VID/PID). Empty when Windows
has none; control characters, quotes and backslashes become `_`; at most 48
characters. User-editable friendly names are still not read.

`unavailable`, `not_present`, `present_not_connected`, and `connected` are distinct.
Lifecycle `running` means worker startup succeeded, NOT analog reception.
`lifecycle=unavailable` remains explicit even if ordinary telemetry is available.
`complete` describes coverage/availability of telemetry; lifecycle availability
is a separate per-row field. Counters retain each provider's existing scope; do
not subtract across reconnects or assume every provider counts complete keyboard
frames. A zero counter/age must never alone establish failure. Long idle periods
are valid for change-driven streams; there is no generic silence timeout.

Queue/history/file bounds remain 512/512/4 MiB. Reports may be truncated by those
bounds or concurrent event bursts. The analyzer verifies begin/end, expected rows
and unique catalog indices rather than declaring missing rows absent. Queue loss
is explicit. Raw logs remain available even when automated interpretation fails.

## Typed event details

`SupportLog_Event(category, value)` is a structural event.
The optional third argument MUST be `SupportLog_Data(...)`, `SupportLog_Win32(...)`
or `SupportLog_Protocol(...)`. An untyped third integer is a compile error.
`detail_kind` identifies interpretation. Data details always emit `error=0`;
nonzero board/profile/count values are not errors. Win32/protocol codes are separate
domains. A backend may have a protocol-specific payload meaning documented locally;
never infer that a nonzero event value itself means failure. Existing multi-value
call sites were explicitly classified, not automatically treated as Win32 errors.

## Analysis and regression gates

Run `python tools/analyze_support_log.py <log>` for JSON evidence: latest snapshot,
structural/telemetry completeness, source-summary consistency, and queue loss.
Legacy schema1 logs are explicitly unverifiable for catalog coverage. The tool
never infers a faulty keyboard, closed configurator, or failed analog from silence.
Tester statements are separate evidence; preserve them even if telemetry differs.

`tools/build_release.ps1` requires `tools/check_support_diagnostics.py` before
compilation/publication. It compiles the production collector, real Win32 writer
(normal and diagnostic variants), and affected fake-HID sessions. C++20 g++/clang++
(or CXX override) is required locally; no GitHub Windows workflow is involved.
The normal native-backend runner includes these tests and analyzer fixtures too.

Regression cases: connected provider beyond index16, missing telemetry, overflow
mismatch, absent providers, unavailable lifecycle, idle event stream, duplicate
or truncated log rows, contradictory summary, and legacy zeros. Writer coverage
includes no forced file for limited/unstable warnings, mirror behavior, privacy,
write failures/recovery, bounded overflow and portable single destination.

## Adding a protocol

Add the descriptor to the manifest. Implement meaningful generic telemetry with
read-only atomics/snapshots, and never use UI refresh as a diagnostic data source.
Keep `present` separate from confirmed live analog; document what update counters
and age represent. Log protocol-specific admission failures using typed details.
Unknown cause must remain unknown, not an invented driver-conflict diagnosis.
Tests must cover admission, normal samples, malformed replies and disconnects.
Passing host tests does not prove hardware behavior or guarantee all future bugs
are impossible. New firmware-specific gaps require extending the backend evidence.

## One executable, one log — owner decision, 2026-09-27

Tester workflow must use ordinary HallJoy: one HallJoy.exe and the existing
HallJoy.log through Open log. Device-specific research diagnostics belong inside
HallJoy's bounded background lifecycle and shared log writer. Do not ask testers
to unpack a research archive, run scripts or command-line flags, or return a
separate firmware/research TXT/BIN export. Internal offline tools and private
agent artifacts are permitted but must not become user-facing prerequisites.

Use one logical log through its existing normal/portable storage and mirroring
policy; this does not remove the already authorized enabled-log mirror beside
the executable. Preserve privacy, size bounds, cancellation and no forced logging
for instability/limited banners. The single-log decision changes delivery and
integration, not the evidence needed for support or permission to log arbitrary
user memory. Any required research evidence must be scoped and reviewed.

The Alumix104 ZIP/CMD/separate-export approach is rejected. The implementation
now starts a bounded exact-device background reader in the engine lifecycle;
Pause/Exit cancels and joins it before provider release. No export CLI remains
(other than internal self-test). Reviewed command12 evidence goes only through
SupportLog_RedSquareResearch and the normal HallJoy.log writer. No arbitrary
RAM, input values, serials or paths may be passed to this scoped API.

The writer retains up to2300 research records separately from512 history lines
inside the same bounded4MiB log, so Open log snapshot resets preserve the capture.
A research record schedules a normal log flush without enabling general logging;
this does not change instability/limited-banner policy. Records are paced, queue
admission is checked, and missing data causes offline validation to reject the
capture. This is diagnostic evidence, not confirmation of analog support.
Neighbor68 establishes the code-window interpretation; actual104 memory mapping
remains unverified and must be checked before implementing its analog reader.

## Alumix104 live stream trial — owner revision, 2026-09-28

The temporary official66/67->55FB research worker has no overall capture timer,
ACK deadline or silence failure threshold. Its Russian window-title prompts
advance on parsed one-key depth/release and two distinct post-prompt indices;
typing remains a tester observation. Pause/Exit ends the trial and attempts OFF.
Finite per-operation waits and bounded final cleanup protect lifecycle shutdown;
they are not a duration limit on the experiment. Long idle streaks are recorded
at sparse milestones without declaring a silent device defective.

Research records include admission and mode-write outcomes, stage/checkpoint
counts, read errors, explicit missing-evidence fields, cleanup and final result,
even when the stream never starts or the tester stops early. The v3 research
marker replaces a prior trial's retained evidence during Open log snapshots.
Writer regression covers a zero-frame stall and snapshot retention. No raw
travel values, keyboard text, paths or serials enter the shared log. Aggregate
calibration/ADC changes and range anomalies help assess stream plausibility.

## Alumix104 log39 correction — 2026-09-28

The first readiness build compared raw `keyStroke` and `maxStroke` as if they
shared units; the pinned official UI uses `/100` and `/10` respectively. Its
reported near-full, shallow and range-anomaly counts are not valid coverage
decisions. The next build uses a tenfold scale factor and an exact synthetic
parser test. The physical log still establishes stream, index, ADC-change and
mode-cleanup evidence.

The user requires HallJoy itself to observe whether alphabetic keyboard events
arrive. The existing Windows Raw Input registration is used; the research
worker counts only physical HID-letter down/up transitions from the admitted
0C45:80AC keyboard, with device-name matching but no path or key identity in
the log. A post-analog letter down/up automatically completes the experiment,
sends OFF and presents the final log instruction in the Russian title. This
proves Raw Input delivery to HallJoy, not text rendering in another app. If
Raw Input is unavailable or no letter arrives, explicit counters and missing
evidence remain; Exit still attempts cleanup. No Notepad or Pause step is
required for a completed test.

Unrelated full-length reports are classified by structural category and logged
at cumulative power-of-two milestones to avoid one line per interleaved
report. The writer retains the first research marker plus the newest2299
records on long runs, so final OFF/quality/end records survive Open log
snapshots. The long-run writer regression exceeds the retention limit.

## Alumix104 correlated hold v4 — 2026-09-28

The v3 `two_indices_after_prompt` was insufficient for simultaneous-key
evidence. v4 joins the pinned exact-model HID-letter-to-sensor map with
target Raw Input held-state revisions in memory. The stage advances only
after two mapped positive sensor samples in one unchanged two-letter held
state. The log stores aggregate witness/positive/zero/missing counts only.
The final stage requires a full post-prompt down/up pair for the same
physical letter. The writer resets retained research evidence on a v4
start marker and retains the first marker and latest tail across long runs.
Asynchronous observations are corroboration, not a synchronized device
snapshot; no witness does not prove analog multi-key impossibility if the
digital interface is suppressed. Closing an incomplete run still records
its counters and attempts OFF. No experiment-wide timer was added.

## Alumix104 log40 and v5 release/range diagnostic — 2026-09-28

The physical v4 log showed the original held pair's release was ignored by
the final gate, which required a new letter down/up. v5 completes after
those same two letters are digitally released and each mapped sensor has
subsequently reported a positive-to-zero transition. The Russian title
separates held-pair release from waiting for sensor-zero evidence; no new
press is required. Removal of the Raw Input device is explicitly recorded
and cannot count as digital release. Incomplete stages still log and attempt
OFF on close, without an experiment-wide time limit.

The v4 aggregate `range_anomaly` combined zero declared maximum with travel
above the normalized maximum. v5 logs separate counts and cumulative coarse
excess-ratio bands, plus anonymous minimum/maximum sample and depth-change
counts for the witnessed pair. No exact key identities, text, raw reports or
individual travel measurements are serialized. The v5 research marker
replaces retained earlier trial evidence in the bounded normal HallJoy.log.

## Alumix104 native gamepad trial — 2026-09-28

The earlier stream-probe completion stages are superseded for tester handoff
by the exact104 native analog backend. Its session remains open while the
device supplies data and HallJoy is active; there is no test duration or
manual Pause requirement. The shared log carries bounded admission, ACK,
stream, quality, keyboard Raw Input, consumer and gamepad publication counters.
On stop or failure it records OFF cleanup and a summary even when no valid
sample was obtained. A temporary Russian title reports active analog or a
fault. Open log and the single ordinary HallJoy.exe remain the tester flow.
Gamepad publication counters are correlated by connected session, not a proof
of per-key causality or final ViGEm application. No forced continuous logging,
key names, keyboard text, serial/path or individual depth values are added.

## Alumix104 source-to-gamepad trace v2 — 2026-09-28

The exact104 temporary trial records a bounded common chronology in the
existing HallJoy.log. Each observed sensor receives an opaque session slot.
While recently active, 250 ms windows record source reports, repeated unchanged
positive reports, explicit zero reports, last-report age, Raw Input letter
activity as reference only, consumer reads and coarse depth bucket, calculated
gamepad candidate/pad mask and publication counts. Quiet windows use 1 s.
These windows pace observation; neither interval is a release timeout or a
test-completion deadline. The final summary includes each slot's positive and
zero totals, exact repeats, maximum inter-report gap after a positive sample,
positive-to-zero transitions, and its per-pad binding action mask. Action bits
0–3 mean axis minus, 4–7 axis plus, 8–9 triggers, and 10–24 buttons. Other
report headers are counted by family/opcode without payloads. The trace ends
with OFF cleanup even on interruption or zero useful samples.

An absent report for one slot is unknown, even while other slots update. The
current gameplay reader can retain the last positive value for 1000 ms; this
trace is intended to determine whether lag occurs at the source, retention,
binding, calculation or publication stage. Digital key-up never changes analog
depth. No raw report, exact key index, travel value, text, serial or path is
logged. The 2300-record/4 MiB existing bounds still apply; long captures may
lose early windows, while the retained start marker and latest final summary
survive. Passing synthetic/Win32 tests is not physical exact104 validation.

## Alumix104 unknown-frame and collection trace — 2026-09-28

Log44 physically returned only echoed 0x68 payloads in OFF and ON phases.
The next ordinary EXE therefore stops issuing 0x68 and inventories all seven
exact-product HID collection descriptors from metadata, then observes the
known 0x66/0x55FB session until HallJoy exits. The six previously rejected
collections are descriptor evidence, not assumed analog sources.

Non-0x55/non-0xAA reports on the admitted FF68:61 collection receive anonymous
session class IDs. The shared log contains aggregate counts, payload-change
counts, same-Raw-Input-state changes, two-letter-overlap counts, zero-body
counts, nonzero-byte maxima and changed-byte-position masks. Prefix values,
payload bytes, exact keys, keyboard text, serials and device paths are not
logged. Per-window counts join existing 250 ms active/1 s quiet source windows.
No digital transition supplies or zeroes analog. A varying packet is only an
investigation lead; it is not a decoded per-key measurement.

The new research start marker clears retained prior trial records. Collection
metadata is emitted after this marker, so Open log snapshots retain the
inventory. Final class/source counts and OFF cleanup are emitted even if no
class changes or no useful analog arrives. No overall test timer, calibration
commands, 0x68 replay or gamepad publication was added. The normal 2300-record
research tail and 4 MiB writer bounds continue to apply; queue loss remains
explicit. Production fake HID and Windows writer regressions passed. Physical
classification and typing coexistence remain unverified.

## Exact Alumix104 packet-capture exception — owner correction, 2026-09-28

The earlier aggregate-only unknown-frame trace (physical log46) hid the bytes
required to decode its single changing report class. The owner explicitly
challenged that trade-off. For this exact support investigation, the ordinary
HallJoy.log may contain up to 512 complete changed 65-byte vendor input
reports from the exact 0C45:80AC product's accepted FF68:61 collection.
Capture the first frame per class and every changed frame, including its report
ID and prefix, with monotonic log time, event ID, class report count, Raw Input
held-letter count/revision and the last selected 55FB sample/age. Do not
capture standard keyboard HID reports, text transcription, paths or serials.
The packet MAY encode key state; disclose that in the Russian title and mark
the log header `raw_hid_payload=1`. Record cap saturation, write failures and
normal cleanup explicitly. Retain the one EXE/one Open log workflow, 2300-line
research tail, 4 MiB file bound and all ordinary support. Digital state is
reference only and never computes analog. This exception supersedes the
no-payload rule above only for this exact diagnostic; it does not authorize
raw capture for other devices or routine HallJoy operation.

## Snapshot request versus displayed banner — 2026-09-28

An explicit `SupportLog_RequestSnapshot()` can be triggered by Open log or by
backend cleanup. It now emits `support.snapshot_requested source=api`.
`support.banner_shown incident_latched=1` is reserved for a pending
`SupportLog_ReportMissingSource()` transition. Older logs used the latter
line for both cases; do not infer a visible banner from that line alone.
Physical log47 contained this false attribution at shutdown. The corrected
writer test verifies that an explicit snapshot retains the request marker
without manufacturing a banner event, while a real missing-source report
still produces the banner marker.

## Failed start / Resume — 2026-10-05

A Resume that rolls back to Paused is an incident, not a user pause:
`engine.resume_failed` (Win32 detail = owner's last native error) goes through
`SupportLog_ReportFailure`, so the log is saved automatically.
`engine.resume_step_failed value=<step>` names the step (1 reset providers,
2 catalog, 3 backend init with the init-issue mask as detail, 4 dependency
guidance, 5 start generation, 6 restore UI input) and
`engine.resume_retry value=<attempt>` each automatic retry. Structural values
only; no keys, input values or paths. See
`docs/current/STARTUP_PAUSE_FIX_2026-10-05.md`.

## Resume shortcut — 2026-11-29

While pausing or paused, `engine.resume_key` records only the configured
Resume or shared toggle's main-key outcome: 1 capture, 2 already digitally
pressed, 3 unmatched, 4 matched, 5 modifier mismatch, 6 action unavailable
in the current phase, 7 still held in the analog path. Detail is 1 for
HallJoy foreground and 0 otherwise. Each outcome/foreground pair appears
at most once per Pause cycle. `engine.resume_shortcut_armed` records whether
a Resume binding was configured at Pause completion.

`engine.resume_raw_key` and `engine.resume_window_key` record the configured
key at Windows Raw Input and in the main message pump before the UI filter.
Value is 1 for down or 2 for up. Detail is the foreground flag. Raw Input
is observed during Pause only and is never forwarded to the shortcut
engine. A lower-level hook can consume the keyboard message legitimately,
so a successful hook match need not appear in the main message pump.
`engine.resume_hook_release` indicates the hook observed the configured
key's release. Raw Input registration and hook errors are also recorded.

Each snapshot's `input.config` identifies the focused Resume fallback with
`resume_probe=3`. The previous observation-only build reports `resume_probe=2`.
The aggregate `resume_input_mask` has bits for hook keyboard activity (0),
configured-key hook release (1), raw keyboard activity (2), a Raw Input
read failure (3), configured-key raw down/up in foreground (4/5), raw
down/up in background (6/7) and the configured-key window down/up (8/9).
General activity is only a flag, never an event stream. The log contains
no key identifiers, modifier values, window titles, or device handles.
`engine.resume_request` identifies the source (1 shortcut, 2 deferred
shortcut, 3 preview button, 4 toggle command, 5 retry, 6 focused window
fallback). Its detail is the
owner submission status. The ordinary logger also reports failed posting
and shortcut rejection due to a stale generation (1) or active capture (2).
`engine.resume_shortcut_ui_state` gives the engine phase when the UI
receives Resume but cannot submit it immediately. These events never
request automatic logging.

## JingTai/IROK admission failure — 2026-10-05

`mg75.admission_failed value=<packed>` (Win32 detail) records why the
`irok-mg75-pro` backend could not admit a present keyboard: phase, exchange
stage, frame reject cause, command and the first reply header bytes (length,
command echo, status) plus the report count. Header metadata only, never
travel values or key data; identical repeats are suppressed. Layout of the
value: `docs/current/WLMOUSE_YING75_2026-10-05.md`.
`mg75.shared_open value=1` (once per process): a WLMOUSE Ying75 session had to
open the vendor interface shared because another program held it; stage 5 of
`mg75.admission_failed` means a foreign reply was seen and the session stopped.

## W669 release evidence — 2026-10-05

`w669.travel_config` (once per session: range, unit, minimum actuation) and
`w669.release` (aggregate presses/releases, number of keys left with a
residual value and the largest such value in permille, floored-event count)
let a support log show whether a W669 keyboard reports release-to-zero. No
key identities or per-key values. Layout of the values:
`docs/current/REDRAGON_K686_2026-10-05.md`.

## Input configuration summary — 2026-10-06

Every snapshot adds `input.config seq=N` (after `uap`) with aggregate counts
of the active profile: `virtual`, `pads`, `global_invert`, `global_curve`,
`global_low/high/cap` (permille), `unique_keys`/`unique_inverted` (per-key
curves), `axis_directions`/`axis_inverted`/`axis_same_key`,
`triggers`/`triggers_inverted`, `button_keys`/`buttons_inverted`
(inverted = effective curve inverted: such a key outputs full value at rest).
No key codes, names or input values. Provider: `input_config_summary.cpp`,
registered after the startup profile loads.

## Input-chain trace — 2026-10-06 (owner decision)

Owner: aggregate-only logs could not explain a tester's "sticks reversed,
triggers always pressed" (Redragon K686), and anonymizing everything made the
log useless for that bug. The ordinary log now carries a bounded input-chain
trace (`input_trace.h`, header `bound_key_trace=1`), kept in its own window of
the newest 4000 lines so snapshots and trace never evict each other:

- `trace.bindings` — binding table per pad (HallJoy key codes in hex, `!` =
  effective curve inverted, `*` = own per-key curve), global invert, snappy and
  last-key flags; on change and every 10 s.
- `trace.pad` — gamepad output (sticks, triggers, buttons) with
  `key=raw/filtered[/nNATIVE]` permille of every axis/trigger key and of
  button keys while they carry a value; on change, at most every 16 ms per pad.
- `trace.src w669` — each W669 event of a bound key: row, column, travel,
  published permille, key code; `trace.session w669` — product, factory
  profile, range, floor, mapped keys.
- `trace.os_key` — Windows Raw Input down/up of a bound key (keyboard id
  hashed), the physical reference for the provider's key identity.

Only keys bound to the gamepad are traced, never other keys; event producers
share a 300 lines/s budget. Writing still follows the normal policy (banner,
Open log, logging enabled).

## Format capture store — 2026-10-06 (owner decision)

Owner: decoding an unknown protocol must not depend on time windows or on
instructions for the user; opening HallJoy, pressing any keys for 5-10 s and
sending the log must be enough. `SupportLog_Capture` stores records starting
with `capture.` immediately (own lock, own `uptime_ms`), outside the timed
queue and the trace window; the first 8000 records are kept, never evicted,
and every written report contains them (appended live in continuous mode).
Bounded by content only.

- `capture.logitech n=.. <hex>` / `capture.logitech repeat=N` — raw HID++
  reports of a Logitech 0x1B08 version without an established event layout
  (PRO X2 RAPID, version 2); nothing is published meanwhile; closed by
  `logitech.raw_capture` (records, detail 1 = store full). Since the same
  day version 2 is decoded and published; the capture (and `capture.key`)
  keeps running alongside until the store is full, to complete the key table.
- `capture.key hid=.. down=.. keyboard=..` — while a capture runs, the first
  two presses of every key (any keyboard, id hashed) as physical reference.

This includes Logitech key ids of pressed keys; it is needed to decode the
format (owner rule 2026-10-06). See `docs/current/LOGITECH_RAPID_2026-10-05.md`.

## Generic protocol events — 2026-10-07

- `ipi.generic_profile` value = BY UUID outside the catalog, detail =
  present IDs << 16 | calibrated IDs (generic BY discovery, read-only).
- `logitech.generic_analog` value = PID of a Logitech device outside the
  catalog that reported HID++ 0x1B08, detail = feature index << 8 | version;
  `logitech.generic_model` replaces `logitech.model` for such a session.
- The UI notice `GenericProtocol` is driven by telemetry `genericProtocol`.
See `docs/current/GENERIC_PROTOCOL_SUPPORT_2026-10-07.md`.

## Keydous NJ98-CP V4S receiver release trace — 2026-11-09

RF diagnostic revision 6 adds trace.keydous_rf.* to the existing
bound-key trace for the exact 3151:5038/3793 receiver session. Bound slots
show received/applied stream zeros, table zero acceptance and supersession,
late replies discarded by existing command cleanup, and physical/effective
publication. Four page rows describe send and response timestamps,
readiness, pending replies, failures and drains. These are scalar values
for bound channels only. No raw packet, text, path or serial is logged.

The existing log worker collects the records once per tick. Continuous
append includes these rows immediately in its normal batch, and Open log
retains them in its bounded 4000-row trace window. The callback never
forces a file. A production-image fake-radio test exercises multikey
input, genuine stream and table releases, hold, superseded zero, late
drain, malformed response and cleanup. The Win32 log test verifies
append, snapshot retention and disabled logging behavior.

## ARDOR Viper matrix trial — 2026-11-13

The exact GK8163HERGB worker reads raw 0x23 rows for all 82 physical positions;
stock depth events are unsubscribed and never publish output. Current aggregate
state is collected before each requested snapshot through the independent
SupportLog_SetDeviceEvidenceProvider, with no HID I/O or required test duration.

viper_current revision2 identifies raw output, frame/row coverage, changes,
rejected envelopes, sample/zero-transition/peak/current counts. viper_range
explicitly says calibrated=0 and model=factory150_observed_max. It records
convertible channels, reference increases/returns, channels reaching full output,
aggregate reference/observed extrema and invalid ADC samples. These per-field
atomic reads are not a transactional snapshot. A reference return is a measured
ADC relation, not proof of physical release; ordinary noise can create it.

Factory 150 comes from the exact 1.13.06 initializer; observed maxima are provisional
relative references, not read saved calibration or proof of a released startup.
For keys already bound to a gamepad, the existing bound-input trace exception
also includes trace.viper_matrix with raw ADC, scaled reference/lower value,
published permille and calibrated=0. This lets Open log distinguish a sensor
reading from range conversion and downstream pad filtering. Unbound keys have
no per-key trace; no text, path, serial or raw HID packet is included. These
cached per-field samples are explicitly non-transactional. No manual calibration
is required. The log cannot establish absolute travel accuracy or rule out a
different saved calibration from these aggregates alone. Tester behavior and
physical observations remain required. Continuous logging stays optional.

## Womier M68 HE Pro release comparison — 2026-11-24

For USB board 3719, the native reader correlates the keyboard's Windows
up event with the latest interrupt sample, accepted feature-table values
and the published physical depth for gamepad-bound keys. It saves
`evidence.womier.release` through the existing bounded evidence store.
A pending row at 120 ms of observed disagreement and its terminal row
include HID and physical slot, native permille, interrupt raw depth and
age, counts of post-edge table zero/nonzero replies and the superseded
count. An interrupt age of -1 denotes no interrupt for that slot. A
table age is not inferred from the timestamp of the log row. The
existing `trace.pad` carries the downstream mapped report. A Windows up
event alone never changes the analog or gamepad output. Unbound keys, raw
packets, text, device paths and serials are excluded. Logging remains
opt-in with the usual Open log workflow.

## Windows background input timings, 2026-12-25

The schema 2 report adds aggregate timing rows. No new key, axis or
per-frame history is retained. The usual report triggers still apply.

* Each input.mixer row belongs to the source whose transport rows follow.
  Generation numbers are local to a route. max_lock_us covers the wait for
  the common mixer. max_work_us covers the rest of the accepted callback
  through mixer unlock, including optional evidence work after pad enqueue.
  late_frames counts accepted callbacks taking at least 8 ms in total.
  input.transport max_gap_ms still measures intervals between observed
  reports. For request/reply sources the interval includes host delays.
* output.vigem covers all slots of the current isolated bus process. It is
  omitted if the process is absent or the registration lock is busy. pending
  and peak_pending count queue entries including control commands. The peak
  is sampled at the beginning of each UPDATE. max_queue_us measures age at
  the beginning of the delivery batch. max_delivery_us includes the consumer
  scan, driver call and scheduling delays in that interval. late_queue and
  late_delivery count batches at or above late_us. coalesced counts omitted
  intermediate reports. The counters restart with a new bus process.
* priority reports the readback of THREAD_PRIORITY_HIGHEST. high_qos means
  that Windows accepted the explicit execution speed policy. A zero can
  also mean the observation has no dedicated worker. Neither field measures
  CPU time. Separate maxima can occur at different times. Never add them
  together to estimate physical latency or the time a game sampled a stick.

## Windows virtual controller startup, 2026-12-26

`output.permissions vigem_present=1` means the bus interface was enumerated.
`output.vigem_attach` gives the last completed creation attempt for each
requested logical pad (1 through 4) in the process, even if its output
child has exited. This is historical evidence, not a live connected count.
It includes the last stage reached, success, Windows error (0 if unavailable)
and Rust error kind. The timestamp is report time. A later retry replaces
the previous result. No input, target serial, USB path or device name is
added. The writer takes a nonblocking snapshot.

The stages are ipc, enumerate, open, request, check_version, plug, wait_ready,
neutral and neutral_after_ready_87. The last stage identifies the compatibility
probe when WAIT_DEVICE_READY returned 87. Only success=1 shows a completed
attach, including acceptance of a neutral report. Failed probes preserve the
original error even if cleanup also fails. The output timing row remains
specific to the live child.

## Yellow notices and tester scene timing, 2026-12-27

Both review invitations and input/output warnings retain **Open log**
and offer **Save log as...**. Red and gray notices keep their old actions.
The two requests share the bounded report generator, current trace flush,
privacy rules, deadline and stale-reply handling. Save As returns an
in-memory snapshot to the application. It needs no successful write to the
usual path, does not redirect future writes and does not change logging.
Cancellation alone writes no report. Independent background logging, if
enabled, continues. A desktop save can replace only an explicitly selected
.log destination after the system picker handles confirmation. Adding a
suffix or using the manual path fallback always requires a new file.
Android uses the system document provider and keeps exports separate
from profile import and activation.

`tester.ui` is an aggregate over visible Gamepad Tester scenes containing
a changed keyboard-driven gamepad state. Only timestamps already available
to the mixer are collected. A pause, profile or mouse-only change without a
sensor timestamp discards pending timing. Intervals use monotonic microseconds.
`coalesced` counts additional changes covered by the same scene. Maximum
first and latest ages span sensor acquisition through CPU command generation.
The 4, 8 and 16 ms counters use the latest change. The two averages split
that interval at UI capture. No device ID, key code or value is recorded
by this measurement. No row is emitted until the first such draw. This
excludes GPU execution, swap, desktop composition and scanout.

## K4 onboard and Linux mouse routing

The bounded `hid.onboard` event records a session generation, result
(`cancel`, `handoff`, `error` or `restore_error`), stage and last command.
`last_control_status` belongs to the last HJO1 control transaction. Sparse
depth transfers have a different format. `commits` counts changed profiles
after activation and `empty` counts temporary zero-filled report mirrors
skipped while waiting for confirmation. `elapsed_ms` ends before STOP.
`restore_ms` and `restored` describe the separate return to keyboard mode.
Keep the stage and command from before cleanup. Never include a lease token,
profile bytes, HID payload, serial number or path. Switching to a desktop
profile that needs the mouse is a normal handoff.

On Linux, `output.permissions` includes `mouse_motion` with values
`inactive`, `unavailable`, `evdev`, `xinput2` or `evdev+xinput2`.
It records which input path is available when the report is prepared.
It does not prove that the mouse moved. `mouse_denied` can still be set
for button and wheel access when XInput 2 handles motion. The report
contains no mouse device names, event numbers or raw motion samples.
