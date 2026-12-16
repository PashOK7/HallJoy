# CritHit C-LAVA 81 PRO, USB 19F5:9054, issue 19

[Report](https://github.com/PashOK7/HallJoy/issues/19) on Windows 11 Pro,
wired, HallJoy 1.6.19.1. The issue contains excerpts only. It reports W up
to 813/800 in trace.pad followed by a host restart. The two numbers are
HallJoy trace values. They cannot establish the raw A0 bytes or show which
device caused each error. No live logs or hardware tests in this review.

## Separate release and working tree

The [release reader](https://github.com/PashOK7/HallJoy/blob/v1.6.19.1/third_party/UniversalAnalogPluginFixed/overlay/Soup/soup/AnalogueKeyboard.cpp)
at Git blob 5c140d51dc890bab86e3564eed2d981f4447040e accepts VID 19F5
on usage page 1, usage 0. getActiveKeysNuphy uses big-endian A0 bytes 4–5
for unlisted products such as 9054 and marks a value above 800 as a disconnect.
The [release host](https://github.com/PashOK7/HallJoy/blob/v1.6.19.1/src/HallJoyProject/HallJoy/analog_host_client.cpp)
uses 0xE0484944 after four consecutive plugin errors. This supports a
specific explanation for the reported symptom. It does not prove which
packets the tester received. Standby eligibility cannot select a decoder.
Before this change the native reader did not recognize PID 9054.

## Driver evidence

[Official downloads](https://crit-hit.ru/drivers_and_manual) link the
[PRO driver](https://disk.yandex.ru/d/mgYoqkknW1CKeA), version 1.0.0.5.
ZIP SHA-256 1709a5f5b71e5912887b81aea21f8f4f5b01f8ca023fffad13ab12224aa11ddd.
Local-only evidence in .local/research/crithit-20261216. Extracted offline
with innoextract. Neither installer nor application launched.

- DriverCrithit.exe SHA-256 0c68e204c51bcbfe38ecce87e38911dae619953f462724b591b6809eca5f1f2a.
  Type 101 associates Top75 and VID_19F5&PID_9054&MI_01 at file offsets
  0x2ED1E and 0x2EDAA. The package includes layouts/Top75.xml.
  The Top75 version lookup returned 404. Firmware version unknown.
- The driver's 0x2E05E..0x2E08D branch checks A0 at offset zero and calls
  the key translator at 0x278F0 with bytes 1–3. The UI computes
  min(40, floor(40 * BE16[6:8] / (BE16[14:16] - 5))) for positive denominator.
  This is display code. Do not quantize HallJoy input to 40 steps.
- Run python -B .local/research/crithit-20261216/check_travel.py from
  HallJoy-main. Unicorn executed only the pinned arithmetic instructions
  from file offset 0x2E0CF to 0x2E108 exclusive. Ten synthetic cases passed.
  At position 180 and stroke 365, changing bytes 4–5 from 650 through 800,
  801 and 910 leaves the driver output at 20. The legacy threshold predicate
  rejects the last two. At constant 900, position 0/90/180/359/360/365
  yields 0/10/20/39/40/40. The script compares a modeled legacy predicate,
  without running a full plugin, transport, restart or keyboard.

## Wired integration, 16 December

The Windows and Linux paths use the same Rust A0 decoder for 19F5:9054,
MI_01, generic desktop usage 0. No outgoing reports, flashing, calibration
or dependencies on the vendor application. Input must contain the stroke
field. Product string, revision, output size and the legacy value at bytes
4–5 do not gate support. The scale query returns a presence marker. There
is no constant raw range for this model. Depth uses the calibrated position
divided by stroke minus five, saturating at one. Reject short frames, absent
or invalid denominators and sentinel positions without terminating a healthy
stream. Real transport loss clears ownership and all active keys.

The official Top75 ANSI geometry is normalized in
docs/research/crithit_c_lava_81_pro_ansi.json. Selection uses identity
crithit-a0 / C-LAVA81-PRO-19F5-9054, token F961381747CA0BEA. The Windows
notice and automatic layout require a connected stream. Tests use synthetic
reports with and without Windows padding for all 81 physical keys, including
modifiers and Fn. They exercise both ends of travel, fractional values,
multiple active keys, release and teardown. No motion is inferred for
the volume encoder.

Run HallJoy.exe --halljoy-crithit-self-test to replay the Windows adapter
and the built-in layout selection without opening a device. The ordinary
support log includes crithit.caps.accept/reject, usage, first_travel,
multikey, release and invalid_frame events without raw payloads.
For the physical retest, close the configurator, connect via USB, bind W
and D, press W fully, hold it while cycling D and release each separately.
Check typing, stable full travel, independent releases, the selected layout
and the absence of host restarts. Collect HallJoy.log and firmware version
if available. Hardware confirmation is pending.

The static discovery audit now checks the Rust worker and ScanNativeDevices
callback, including the discovery gate before enumeration and reprobe,
replacing its obsolete reference to the removed DiscoveryThread.

## Delivery and validation

- Working Rust UI and MIDI build via tools/build_rust_mapping.ps1.
  Windows x64 SHA-256 `8bd0c31a147c71dbe30bb9661251809babf98372c56b630b28a4488d939fffd4`.
  Image receipt matches all 48 tester cases including crithit. Two positive
  scenarios and nine exclusions. The replay verifies full depth with 813 in
  the legacy field, a long hold, overlapping W/D, independent release, invalid
  delta isolation, teardown and exact automatic ANSI selection.
- Five Rust A0 and seven Linux descriptor tests passed on the host. The
  x86_64-unknown-linux-gnu target check and generated desktop preset check
  passed. No Linux hardware run. Windows support diagnostics passed.
- The separate gamepad-only release gate rejected a MIDI settings marker.
  That candidate was not installed. Use the working Rust build above.
  The broader native suite is not green. Updated the discovery check and
  the DrunkDeer log isolation audit to follow float depth publication. Both
  passed. Continuing static audits reached a pre-existing HEX80 check looking
  for a removed session.Request call. No HEX80 changes for this issue.
- Main!A191:C191 returned CritHit / C-LAVA 81 PRO / Implemented; awaiting
  hardware testing, yellow. All other row values and column widths preserved.
  Readback checked 680 models, 155 brand blocks, zero presentation issues,
  288 runtime notices and 108 Supported entries.
- Local evidence and Sheet snapshots under .local/research/crithit-20261216.
  Backups under .local/backups/crithit-20261216 and layout-integrate-c42h_8uv.
  For rollback verify after.json hashes before restoring matching files
  from their respective backups and removing only matching new files.
  No GitHub publication or tester messages.

## Wired in-game retest, 2026-12-16

The issue reporter confirmed play with keyboard and gamepad input together
on the test build. The screenshot contains selected diagnostics only. It
does not measure update rate or include the complete session log. Together
with the documented driver evidence, exact ANSI selection and the replay of
full travel, holds and independent releases, this supports the wired 19F5:9054
route. No claim about other models, wireless modes or a physical Linux run.

- nuphy.rust.prepare value=4 error=1460 is the initial read timeout in the
  shared adapter. With no valid travel in the 100 ms proof window the reader
  can stay open awaiting motion. It is not a measurement of key latency.
- logging.queue_dropped value=1 means the logger could not enqueue a record
  (busy lock or queue capacity). This is separate from overwriting old history.
  The counter alone does not establish a lost HID report.
- support.banner_shown incident_latched=1 records a notice in this session.
  A pending hardware notice qualifies. The flag alone cannot establish
  its cause or show an incident carried over from a previous build.

Main!C191 now reads Supported. The support promotion tool verified the
fresh Main sheet, adjacent rows, dropdown and colors after the change.
The compiled catalog passed the projected Sheet check for 109 Supported
models. The capture and backup are under .local/crithit170-*.

The [1.7.0 Windows candidate](RELEASE_1.7.0_PREPARATION_2026-12-16.md)
passed the tester delivery gate and compiled catalog check.
SHA-256 6982885a99ec49e8ed12daf599eedd7b8e485fb68dc699b72887a20b836524a0.
