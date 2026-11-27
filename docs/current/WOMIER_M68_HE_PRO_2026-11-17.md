# Womier M68 HE Pro feasibility check — 2026-11-17

Current status: Experimental. [Log65](#log65-and-follow-up-feedback-2026-11-20) confirms live depth on board 3719. The latest tester log confirms idle depth detection on firmware 5.02. Intermittent sticking is still reported. [Latest log review](KEYBOARD_TESTER_LOGS_2026-11-21.md#womier-m68-he-pro).

Owner asks whether Budjman's Womier M68 HE Pro can be supported. The request
contains the retail model name, not a device log or the user's board/version.
This task is a compatibility review; no new backend, admission or tester build.

## Conclusion

The known revision is ALREADY implemented as Experimental on the native RongYuan
stream backend, board3719 / USB3151:5029, product token RY1B-3719. Its factory
matrix contains67 keyboard positions. A new protocol implementation is not needed
for that established identity. It is present in current source and ordinary EXE:
1.6.19.0, SHA256 e638340db8edfb0bea036a854fd8aea4db5393dd257b649b39f1187c4c0e78c1;
both the UTF16 model name and profile token are present in the binary. That is
binary presence evidence, not a hardware functional test.

Existing implementation/review: RESEARCH_STREAM_INTEGRATION_2026-09-24.md,
second batch. Manufacturer record names ry5088_womier_m68_he_pro_1m_8k and
Common67_K2506MA; class6dfbd21e.js inherits the reviewed7a5b12c9.js stream base.
The subclass/factory profile is source-locked by admission_sources.json,
profiles.json and check_rongyuan_stream_profiles.py. The existing generic C++
regression traverses every compiled model, including3719, with independent
factory positions, multikey holds and releases. No new tests were needed here.

The route reads8F identity, resolves feature/input collections, reads optional
assignment metadata, enables1B/1 and disables1B/0 on cleanup. It consumes actual
per-slot travel deltas; calibration commands and digital-derived depth are not
used. Nominal4mm normalization and version-dependent precision are retained.
Actual firmware behavior, ordinary typing during stream mode, multikey/release
quality and the identity of this user's specimen are not newly established.
Do not claim that a shared parent or a generic test is a physical3719 PASS.

## Confirmed gap before a dedicated tester delivery

The exact built-in M68 HE Pro layout/automatic selection is MISSING. The Womier
layout catalog currently includes SK61 HE and SK75 TMR only; the retained M68 HE
Pro inventory explicitly defers its missing/ambiguous source SVG. Do not substitute
a different67-key model just because the counts match. Existing users can select
a generic/custom layout, but the owner's newer tester contract requires the exact
model/variant layout and executable automatic-selection proof before issuing its
first dedicated tester EXE. Add the exact ANSI67 preset and appropriate family
production-path receipt as part of that delivery, not as a new analog protocol.
Supported promotion is blocked by the missing built-in layout independently of
whether per-model hardware feedback is available. Status remains Experimental.

## Fresh manufacturer cross-check

- Product: https://womierkeyboard.com/products/womier-m68he-pro-60-mechanical-gaming-keyboard
  explicitly says wired, ANSI65%,67 keys plus one knob. Actuation precision in
  marketing is not proof of the analog-report resolution.
- Software: https://womierkeyboard.com/pages/softwares links M68 HE PRO to
  https://www.qmk.top/ . The plain M68 HE and M68 HE V2 have separate software;
  V2 is linked to womier.driveall.cn. Do not transfer this conclusion to those.
- Current qmk root HTML was acquired, SHA256
 1475ddc21440746413e67279752fb27d02c2c400595f4061ea62789160dd28f0.
  Its referenced index.Ba-4VG4I.js timed out; no fresh model list was inferred.
- Fresh update-service request for dev_id3719 returned Record not found.
  This neither proves no firmware exists elsewhere nor prevents the already
  implemented producer-backed stream path from being tested.

Read-only live Sheet check: Main/sheetId0,1306rows/26columns. Exact Womier /
M68 HE Pro is row792, Implemented; awaiting hardware testing. The strict dropdown
and yellow B792:C792 base/effective colors agree with the current runtime notice
and Experimental README. Adjacent M68 HE and M68 HE V2 are separate gray models.
No Sheet or support-status change was made; all-yellow reconciliation was not
repeated because neither status nor notice changed in this read-only review.

Private acquisitions and native Sheet readback:
.local/research/womier-m68he-pro-review-20261117/ . Documentation backup is there.
No keyboard command, firmware flash, compilation, publication or external message
was performed in this task. The next integration work is the missing exact layout;
this review does not deliver a new EXE or claim this user's keyboard was tested.

## Physical HID identity from the tester report, 2026-11-19

HallJoy (64).log, version 1.6.16.0, SHA-256
`a1e23f991f1db974cad5f27b47da61887832e923c0beafac186fd84d27d16968`.
All eight HID inventories include the product string `M68 HE PRO` on
`39AB:9016`, with interfaces 00, 01 and 02. The 17 retained snapshot headers
report zero analog sources. The RongYuan stream worker was running, with no
connection, mapped keys or travel updates. The report contains no board
identity reply, firmware version for this keyboard or evidence of stream start.

The versioned GearHub web registry at
`docs/research/epomaker-layouts/sources/index.ad43be22.js` explicitly lists
WOMIER board 3719, this product name, this USB pair and Common67_K2506MA.
The same registry assigns the pair to 40 distinct board IDs. The implemented
RongYuan stream profile for 3719 selects 3151:5029. The tester's USB pair
falls outside that route's discovery filter, before bindings or layout matter.
The log identifies the physical USB pair. Board 3719 remains a catalog match
pending on-device identity proof.

The existing Experimental route remains scoped to its reviewed ID. Follow up
on exact HID collection matching and read-only board identification for the
observed pair before enabling its analog stream. A dedicated tester build
also needs the model-specific built-in layout and automatic selection.

## Wired tester implementation, 2026-11-19

The model-specific layout and USB admission described above are now implemented.
GearHub registry index.ad43be22.js identifies board 3719 and the internal model
ry5088_womier_m68_he_pro_1m_8k on 39AB:9016. Its HID filter specifies interface
02, page FFFF, usage 2. The reviewed feature collection has a 65-byte Windows
feature report. Pair its input collection by USB device container, VID/PID and
unique 32-byte RID5 report. A missing or ambiguous input pair prevents reads.
The older 3151:5029 tuple remains available. For either tuple, require an 8F
board reply before optional metadata or subscription. Unknown boards cannot
enable the stream.

The registry links Common67_K2506MA to GearHub's ecd6705b.js geometry. Every
physical key including Fn matches the reviewed board's factory matrix. The
three encoder actions form a single display-only knob. The embedded preset
uses the verified session token RY1B-3719. A partial profile read falls back
to the complete factory assignments. Valid remaps and duplicate/unbound keys
preserve the physical sensor path. Layout cache exhaustion allows analog input
to continue. Open/claim collisions, unsupported scale, cancellation and failed
stream-enable retain separate stages. Unrecognized replies include the request
and reply envelope. Only the first valid physical-slot report, including zero,
marks the keyboard connected. Ordinary logs record peak simultaneous keys,
release milestones and stream shutdown. The existing version-dependent scale
and nominal 4 mm normalization are retained.

Factory timing, actual depth range and ordinary typing with the enabled stream
on the tester's specimen await a physical run. Keep Experimental pending that
result. The live Main!A792:C792 row for Womier/M68 HE Pro reads Implemented;
awaiting hardware testing, strict dropdown and yellow B:C backgrounds. The
neighboring plain M68 HE and M68 HE V2 have separate entries. All 285 yellow
models reconcile with the runtime notice catalog. No status edit was required.

Local evidence and rollback: .local/research/womier-m68-delivery-20261119/.
before.zip and before.sha256 cover the previous production EXE and source
baselines. Layout integration saved its changed outputs separately under
.local/backups/layout-integrate-73perzk0/. Restore only individual unchanged
targets after checking for subsequent edits.

Validation completed with the ordinary release wrapper and cached native suite.
Installed portable HallJoy.exe 1.6.19.0 is 12,086,784 bytes, SHA-256
`cb27bd6c8ccb519cd6413adf58d3ebeecabd2414657df3f8b32f40ea6bcb0d82`. Its content-addressed image receipt covers 15 families. The Womier
case passed 11 positive and 10 negative scenarios with a reconstructed USB
transport, including the canonical and log64 identities, shared-ID rejection,
live sample/zero proof, multikey, release, cleanup and the preset selector.
The compiled catalog and layout audit report complete coverage for board 3719.
The production profile suite and all 18 startup-recovery cases plus repeat passed.
The build wrapper restored the previous application window. The owner will send
the EXE to the tester. Physical feedback on this binary is pending.

## Log65 and follow-up feedback, 2026-11-20

Budjman's HallJoy (65).log is 242102 bytes, SHA-256
21399047d59f2529ff3b0a03c43bfd80543b7d7179b0ad5d334a51ed6a5aeec7.
Its 1.6.19.0 header is dated 2026-11-20T01:47:33Z. It contains one session
begin. It identifies 39AB:9016, board 3719, USB firmware 0x0502 and precision
200 units/mm. The third stream enable was followed by a 32-byte input and
connection confirmation. All 14 retained diagnostic snapshots show a connected
native stream with 67 mapped keys. The last has 7290 updates and zero failures.
The device recorded at least 64 releases and up to three simultaneously held
keys. The pad trace contains 190 distinct LX values spanning -32768 to 32767.
It includes periods without axis binds and later A/D and W/S assignments.
The retained bound Windows key events cover A/D only. LY is zero throughout.

Two earlier attempts enabled the stream, then stopped and sent successful
cleanup. Engine resume failed at step 3 with BackendInitIssue_Unknown
(0x80000000). The report does not identify the failing component.
Automatic retry reached Running before the first depth event.

One tracked 0.3 ms Windows key cycle had no correlated stream sample and occurred
0.4 ms after a preceding stream release. The largest measured difference between
Windows key-up and stream return to zero was 178.9 ms. Windows key-up and
physical rest occur at different points in the stroke. These observations do
not identify the cause of every perceived miss or measure end-to-end latency.

The tester reports intermittent input and an unsupported message after a later
close/reopen. The supplied session ends connected. The next diagnostic input is
Open log from that later state, to distinguish a failed restart, waiting for
first travel, an experimental-model notice, or a missing-source banner.
Status remains Experimental.

## Wired depth recovery after log65, 2026-11-20

The previous host checked E5 FE only after receiving a nonzero delta for an
unconfirmed slot. It had no way to request an idle page solely because the
first 1B event was lost. A confirmed held value could also remain published
if its only release delta went missing. At startup a subscribed board at rest
could show the generic missing-keyboard banner until the first movement.
These paths are reproducible in software. Log65 does not capture the later
reopen or prove which of these explains each report from the tester.

### Producer and firmware evidence

The [official software page](https://womierkeyboard.com/pages/softwares)
links the [Windows installer](https://drive.google.com/file/d/1tF9SJxRlWnWr2H16_-jwsOPh7v-Mg7IQ/view).
Inspected its NSIS and nested 7z contents without executing them. Installer
SHA-256 2a01ddb1f7a1d4c7d75703b07d188c85bece74913bab39e67494378e55116826.
The board class 6dfbd21e.js and parent 7a5b12c9.js match the reviewed local
files byte for byte. The parent implements a wired depth loop in
_getJiaoZhunXinXi. It reads four pages with _getMulitMagnetismCMD(254,4,1,1),
E5 FE 01 page, decodes unsigned little-endian 16-bit values and selects keys
from the factory matrix. The API used by this installer returned HTTP 500,
Record not found, for dev_id 3719. No exact 3719 firmware image was identified
in the installer or local corpus. No firmware update was performed.

For comparison, disassembly of the retained 2307 v306 firmware (SHA-256
9b5e50c59b6453c634ed7d2db69b2a3dec129f41f604ad5e760d9c5a0c3ddff8)
confirms page*64, table offset 0x10BC and 64-byte copies at image offset
0x68A8. This is family evidence only. The basis for the 3719 getter is its
own producer class, plus log65's verified board, precision and delta stream.
Typing during combined reads, USB timing, and the exact 5.02 device-side
filtering and drop behavior still require hardware evidence.

### Runtime and test scope

On board 3719 the input reader keeps the 1B interrupt subscription and a
separate worker repeatedly reads each populated E5 FE page at the existing
control-transfer pace. Windows typing events never supply analog values.
Even an idle page with a mapped, zero-depth sensor can establish live
input. A complete request header echoed back, an invalid shape and an
out-of-range value are rejected. At most one page per page index is queued.
A newer stream sample for the same slot supersedes the pending table
value. A table read failure leaves the stream available. If the table never
answers, three consecutive failures end the optional reads. A previously
working table retries with a stop-aware backoff. Session shutdown still
joins the table worker before disabling the subscription.

The waiting banner applies only after board proof and subscription. The
ordinary log includes the first successful table proof and aggregate
table presses/releases. Backend startup now samples native presence after
the optional UAP initialization completes. On failure it records whether
UAP or gamepad startup failed and its code. The earlier step-3 rollback
cannot be attributed to a particular output error from log65.

The registered exact-image Womier scenarios now also reconstruct board 3719
with USB 5.02, 200 units/mm, startup at rest, lost presses and releases,
competing newer deltas and a table that only echoes the request. These run
without opening a physical keyboard. The previous positive metadata and
identity/transport refusal cases still apply. Experimental status retained.
Live Sheet Main!A792:C792 verified 2026-11-20: Womier / M68 HE Pro /
Implemented; awaiting hardware testing. Strict validation and yellow base
and effective B:C colors verified. All 284 yellow entries match the runtime
notice catalog. Local evidence and pre-edit backups are under
.local/research/womier-depth-recovery-20261120/.

The ordinary x64 gamepad build 1.6.19.0 passed the cached native suite, the
15-family exact-image delivery check, the compiled layout and profile gates,
and 18 startup-recovery scenarios plus a repeated startup. Installed file:
build/bin/Release/x64/HallJoy.exe, SHA-256
`c56fbbfed773e99ea9f964188e58821f13c5d61c09d80408a1c29d86f8e07cc7`.
Womier has 13 positive and 10 negative cases. The 67-key ANSI preset and
automatic selection are present. The owner sends the standalone EXE. Ask the
tester to use it normally and reopen it once, then use Open log if input
drops or the waiting message persists. No physical retest was performed here.

## Release trace analysis, 2026-11-24

The latest matching tester report remains the 2026-11-20T20:07:10Z Womier
log recorded in [the five-log review](KEYBOARD_TESTER_LOGS_2026-11-21.md).
The later 2026-11-23 download identifies RongYuan board 2310 on 3151:502D,
outside the board 3719 Womier investigation.

Of the already retained Womier press records, 56 matched Windows key-up
to a later interrupt zero at least 120 ms apart. The pad ring contains
the relevant input and return-to-zero window for 41. Across these 41
windows the logged raw pad inputs matched the native inputs, and the
mapped value was zero when the native value reached zero. The three
longest overlapping intervals were 550.1, 521.9 and 501.2 ms. Each
shows descending native values. The pad trace showed zero 31, 16 and
16 ms after the respective press records, with the trace's 16 ms cap
and system clock resolution. This is a comparison of recorded values,
not an end-to-end game latency measurement. The 1,563.1 ms press record
predates the retained pad ring, so it could not be checked this way.

The earlier HallJoy build recorded interrupt samples in press timing,
while the E5 FE correction path updated the analog output without
feeding the same timing tracker. When a genuine table zero supplied
the release, a timing record could stay open. The new sample recording
path handles a published table correction and an interrupt the same
way. This changes diagnostic correlation. The separately existing
sequence check still prevents a table page from replacing a newer
interrupt sample.

For a gamepad-bound key with nonzero physical depth after the same
keyboard's Windows up event, the diagnostic logs a pending row at or
after 120 ms of observed disagreement. It records last interrupt depth
and age, published native depth, and the raw value and counts from
post-edge E5 FE reads. It counts superseded pages separately. A zero
closes the row with its source. A new key-down can end the interval.
The Raw Input event only starts a diagnostic observation. The actual
analog sample still comes from the keyboard. The 120 ms interval is a
logging threshold and does not alter the output curve, set a release
timeout, or identify physical switch rest. Only bound keys are logged.

The reconstructed production-path case exercises an older page, continued
nonzero table depth after Windows up, a page zero superseded by a new
interrupt and a genuine subsequent table zero closing press timing.
There is no identified firmware 5.02 binary to replay. Whether the
tester can reproduce a fully released key with both sources still
reporting nonzero remains a physical observation. The profile output
cap of 99.5% remains a separate setting.

The ordinary x64 HallJoy 1.6.19.0 build is installed at
`build/bin/Release/x64/HallJoy.exe`, 12100608 bytes, SHA-256
`01f3fd1802bb99142ce252d8898cafb44a760b0a7fd87e44550862c43c5fac3b`.
The native suite, production-image receipts for 15 families, profile
transaction tests and startup recovery (18 scenarios plus repeat) passed.
The Womier receipt covers 14 positive and 10 negative cases and the exact
67-key automatic ANSI preset. Hardware confirmation of the intermittent
sticking is still pending. During the next ordinary session, use Open log
when the issue occurs so the downstream pad trace is still present.
