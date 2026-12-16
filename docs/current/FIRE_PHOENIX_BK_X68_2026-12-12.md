# Fire Phoenix BK-X68 wired USB, 2026-12-12

**No firmware** (owner decision, 2026-12-12). The Windows and Linux test paths
remain available with the existing warning. Simultaneous input and release
are unreliable. No verified firmware image was found.

The initial support log
from HallJoy 1.6.19.1 identifies product `BK-X68`, USB `0C45:80CC`, interfaces
00 through 03, and no active analog source. It contains no report descriptors,
firmware version or sensor readings. Log SHA-256
`afe731a7db1cb184d495997c4ac0e2e788945d5ee11d516864969d12736c1900`.

## Evidence

The [vendor software page](https://firephoenixoficial.com.br/software)
links to [Fire Phoenix Setup 1.0.4](https://drive.google.com/file/d/1hHjN-OMnxCFzP-0p-XKM7ZaBFxUCI3H3/view).
Only static resources were read. The installer, application and product
picture stay in the local research folder. No vendor software was executed.

- Installer SHA-256 `db6bf0cd9b42393b0336cd7b6a33e90320c1b123130ddd8a5be6627d9d2ffc98`.
- `layout-default-BJWsFnL8.js`, SHA-256 `2e72e45852763246f1a0457d1e36d8d187496b10b31e17c84945eb98bd6bc1da`.
  USB definition Qo specifies vendor 3141, product 32972 and the exact name.
  Its keyList gives 68 positions across five rows. Physical Fn is slot 85.
  The right column has Insert, Delete, Page Up and Page Down. The vendor
  product image confirms the ANSI geometry and arrow cluster. See the
  [reviewed layout](../research/fire_phoenix_bk_x68_ansi.json).
- `index-CUk0f1Kj.js`, SHA-256 `e4dba798ab77624549842c046799c0929c100a2fd962d948f850f3dc02cf5b7a`.
  The info reader Ie, chunk reader w and builder P specify report ID zero,
  command 0x10, a 48-byte payload and the final-chunk flag. Simulation
  functions et and tt send commands 0x66 and 0x67 with the flag clear.
  Parser Me and the UI simulation callback give slot, hundredths of a
  millimetre of travel and tenths for full stroke. The vendor firmware
  index for supplier fire and this exact USB product returned no image.
  No firmware execution or physical keyboard test is claimed.

## Boundaries

USB ID alone would also match an Alumix 104 Arita WL catalog entry. Check
the exact product name, the bidirectional unnumbered 64-byte Sonix collection
FF68:0061 and the device information echo before stream start. The follow-up Windows report
confirms this collection on the wired device. Recheck the opened device.
No verified token or connected state before the first valid 55 FB sample.
An unrelated packet, including the start acknowledgement, cannot publish
travel. Keep firmware revision, calibration status and user assignments
outside admission. Bind the physical factory positions. Configuration edits
and calibration modes are excluded. The 0x68 batch getter appears in the
vendor's calibration flow and is excluded from gameplay.

Maintain depth per position until another valid sample for that position
or session teardown. Clear a released key independently. Attempt stream
stop even after an uncertain start. Close the vendor driver while using
HallJoy. Verify ordinary typing, the reported maximum stroke, shallow input,
simultaneous held keys, independent release and behaviour after reconnect on
a real board. A lost release in a delta stream can leave a retained value
until a new sample or session reset. No sequence or full-state recovery
mechanism has been verified for this model.
Device behaviour after abrupt process termination remains unknown.

The vendor lists BK-X68 ULTRA separately under product 32984. DarkSamurai
uses a different USB family. No radio, Bluetooth or sibling model is admitted.

## Catalog

Public Main A1:C1310 contained no Fire Phoenix BK-X68 row. The connector
returned HTTP 403 on the native metadata write needed for insertion.
The original yellow insertion request was superseded by the No firmware decision below.
A comparison of all 288 existing yellow rows also found the pre-existing
ATK RS6 V2 and GamaKay TK75 TMR discrepancies. No live cells were changed.
Recheck live structure, validation and base and effective colors when writable.

## Initial software verification before the hold fix

- Rust portable HID catalog library suite passed 303 tests with two ignored.
  Layout checks confirmed the 68-key preset and identity token `824F292E99556FA0`.
- Windows installed HallJoy.exe SHA-256 `319592e0eb69250ad4b17907193081c96eaad9ecbd8cc0a8c254a5f7eb4ad716`.
  All 44 tester delivery cases passed. The BK-X68 replay exercised two
  positive scenarios and eight refusals on reconstructed SDK frames.
- Linux x86_64 QEMU passed 63 tests and four isolated tests, including
  product collisions, HID collection selection and automatic layout.
  ELF SHA-256 `c12ac914516cd135edccc54bad0f604a565498cdaaa2e25915f2cd1bb450c968`.
  Archive SHA-256 `307b6ec375ae2fb1bfbeecc9d696d1d170333eae6420b76554b6d8d1c1571558`.
  The archived executable and README were byte-checked against the inputs.

## Wired Windows follow-up, 2026-12-12 18:06:26 UTC

Report SHA-256 `a04504f8a697c91ca0376ea8bd6be134dab569bad51ae8976395fba5d1ea41a1`.
The tester reports working input with a blinking depth indicator. This log
confirms the FF68:0061 collection with 65-byte Windows input and output buffers.
The information check and stream start succeeded. The final snapshot shows
68 mapped positions, 14,762 accepted reports, zero worker failures and generation
one. The first release was an explicit zero and the peak active count was two.
Four logged non-travel or invalid reports hit the reporting cap. The log does
not identify their type or total number. Experimental status remains pending
investigation of the blink.

The original Windows BK-X68 replay passed and its simulated 51 ms gap
returned the stick to neutral without a release report. Both platforms expired
individual positions after 50 ms. Snapshot 3 shows 219 ms since the last
accepted report across the device. It does not show whether any key was held
during that interval. No stick or trigger was bound in the captured trace.
The cause and impact on gamepad output are still open. To distinguish an
expiry from a zero sent by the keyboard, measure per-position refresh gaps,
expiry counts, explicit releases and returns to nonzero during a steady hold.
Keep the disconnect reset and immediate explicit releases in any fix.

## Review of hold semantics

The [HE80 policy](EPOMAKER_HE80_2026-12-04.md) assumes repeated held
reports to guard against a missing release. No evidence establishes a
maximum interval between reports for a held BK-X68 position. Inheriting
that 50 ms limit can synthesize a release. The original replay expected
this behaviour. Windows applied the limit both when publishing and when
reading. Linux applied it to the
position array before publishing.

The [diagnostics contract](../development/SUPPORT_DIAGNOSTICS_CONTRACT.md)
allows quiet change-driven streams. The single age observation measures
time since the last valid travel sample for any position. Input latency,
report period and timeout releases during the tester session remain unknown.
The [owner's analog rule](OWNER_CONTEXT.md) requires measured travel.
A quiet interval alone is insufficient evidence to replace a held depth
with zero.

## Hold correction for the wired BK-X68

The shared Rust transition function \`halljoy_bkx68_apply_v1\` accepts only
validated travel for a known factory position. The array starts empty for
each session. Only a change to that position updates its depth. Repeated
reports, transport timeouts, acknowledgements and unrelated or invalid frames
cannot release a key. The first valid zero still establishes live input.
There is no smoothing, digital fallback or timer-generated travel.

Windows requests online retention for both depth accessors. The BK-X68 read
wait is cancellable and has no periodic expiry wakeups after confirmation.
The session clears outputs before attempting the stop write. Linux updates
one mapped channel per change and clears the frame before stream cleanup.
The HE80 and MINI60 keep their existing separate refresh rules.

### Windows log interpretation

The ordinary support log records bounded aggregate milestones. No new raw
reports, key identities or travel values are recorded.

- \`bkx68.held_gap_ms\` reports a gap between consecutive positive readings of
  one position from 50 ms up, then at least double the last reported gap.
  This is diagnostic only. It never changes output.
- \`bkx68.device_releases\` counts positive-to-zero transitions from the
  keyboard. Detail is the time in ms since that position's last positive
  report. \`bkx68.zero_then_press_ms\` reports ms between such a zero and
  the next positive sample on that position, with restart count in detail.
  Both are sampled at powers of two. Genuine repeated taps also count.
- \`bkx68.rejected_kind\` is logged once per kind per session with the packet
  length in detail. Codes 0 through 3 indicate invalid framing, unrelated
  reports, unknown position and invalid travel or stroke respectively.
- \`bkx68.session_clear_held\` reports active positions cleared at session
  teardown and total device releases in detail.

The blink reported on the old build has no per-position capture. A software
replay verifies the timeout correction. A physical retest should compare
steady partial and full travel, holding one key while moving and releasing a
second, and unplugging while held. Check preview and a bound axis together.

### Verification of corrected builds

- Shared Rust suite passed 305 tests with two ignored. The 68 distinct slots
  agree with the vendor list and the built-in layout. Physical Fn at 85 maps
  the vendor's internal 175 to HallJoy Fn 1033.
- Windows installed EXE SHA-256 `277c5cf5874aa8ea02e5035e79b9e90f530de119c05b76cf48dc9c63c230d045`.
  All 44 delivery cases passed. BK-X68 has three reconstructed positive
  scenarios and eight refusals. Simulated 51 ms, 219 ms and 10 s gaps
  preserve held output. The controller replay verifies the axis after a
  quiet interval. The adapter replay checks both read interfaces, independent
  releases, invalid input, clearing before stop and reconnect.
- Linux QEMU passed 63 tests and four isolated tests. The portable Rust
  transport replay covers prolonged silence, a one-step change, independent
  release and unexpected EOF. The packaged ELF and README matched their
  source files. Archive SHA-256
  `6744de45385bcdc6ff8aafc4fb97169772a85f9578def26d4937a86c60157031`.
- Scope and status remain experimental wired USB. No live verification of
  this corrected image or radio transport is claimed.

## Wired multi-key retest, 2026-12-12 18:26:19 UTC

Windows report SHA-256
`ba9214210402120a33cd0a880beea07beb67fc2162f1ae1ae778d0ba029f9c88`.
The new hold diagnostics identify the build family with no 50 ms expiry.
The last snapshot shows 31,928 accepted updates, generation one and zero
worker errors. This does not establish delivery of every change.

- After the last WASD key-up at uptime 11273046 ms, the pad sample at
  11273109 still reads W 70.9%, A 73.2%, S 100%, D 0%, LX -24278 and
  LY -9681. No neutral sample appears before the next digital press at
  11277468. Five samples elsewhere show all four at 100%, cancelling
  both axes. Both axes can also be nonzero together.
- With A held from 11310156 to 11314093, Windows recorded two complete W
  presses, one D and two S. The pad trace at 11310203 and 11314125 has
  W 28.5%, S and D zero, LX -32768 and LY 7400 at both ends. No change
  was logged between them. The pad trace is sampled and contains no raw
  USB packets. Digital edges are timing evidence only.
- The active count reached nine. A 38,297 ms gap separates two positive
  samples for one retained slot without an accepted zero in between.
  This measures neither USB latency nor the duration of a physical hold.
  Rejection kind 3 confirms at least one invalid stroke or travel reading.
  Once-per-kind logging cannot establish its frequency or link it to a
  missed release.

The current state model assumes each release reaches the decoder. Removing
the timeout protected quiet holds but left stale depth possible indefinitely.
The trace cannot distinguish firmware omissions, transport loss and decoder
rejections. Do not infer analog depth from digital state or reinstate expiry.

### Next diagnostic

The vendor simulation UI in `layout-default-BJWsFnL8.js` displays the latest
single stroke. Its calibration V2 flow uses `getMagneticAxisStatus` only
with frameVersion 1 during calibration. In `index-CUk0f1Kj.js`, Qe requests
up to seven addressed slots via GET 0x68 with eight-byte records containing
status, ADC and travel. Normal typing support remains unknown.

First record frameVersion from the existing 0x10 response (Ie, payload
offset 38) and bounded per-bound-slot update, release and rejection counts.
For compatible firmware test read-only 0x68 outside calibration. Reject
request echoes and require independent travel and release on two keys
with normal typing preserved before considering gameplay use. Never enter
calibration for this test. [AJAZZ 80B1](AJAZZ_AK820MAX_SONIX_80B1_2026-10-08.md)
returned echoes, which does not establish BK-X68 behaviour.

Wired USB remains experimental. Main A1:C1310 still has no matching row.
The insertion above remains pending after HTTP 403. No Sheet edits,
runtime changes or new tester binaries in this review.

## Public firmware search, 2026-12-12

No verified BK-X68 firmware image located. Both [current downloads](https://firephoenixoficial.com.br/software)
and the [alternate page](https://firephoenixoficial.com.br/software-1)
link to the Setup 1.0.4 package above. No standalone keyboard image was found
in the installer, its app archive or the packaged Electron resources.

The [DriveAll firmware query](https://cp.driveall.cn/api/device/firmware/index?supplier_name=fire&connect_type=USB&vid=3141&pid=32972&product_name=BK-X68)
returned HTTP 200 with null data. Omitting the name, adding the product
and manufacturer, using hexadecimal IDs or searching BK X68, BK-X68-USB
and BK-K68 did not yield an image. The same service returned BOOM68-USB
1.10 as a positive control. [Red Square's list](https://app.red-square.org/update.json)
contains V1.24 for PID 32972, explicitly for Alumix 104 Arita WL.
Exclude it despite the PID match.

[Depthpad issue 1](https://github.com/VanshajR/depthpad/issues/1) has public
[USB](https://github.com/user-attachments/files/36265151/depthpad-report-0C45-80CC.json)
and [receiver](https://github.com/user-attachments/files/36265242/depthpad-report-0C45-FEFE.json)
reports. Device metadata lists KEYBOARD / BK-X68, 0C45:80CC, release 1.18
and 2.4G Dongle, 0C45:FEFE, release 1.47 respectively. These are USB
release fields. Neither proves the firmware version or radio compatibility.
Wireless catalogue lookup with these identities also returned no image.

Web searches including the release string, GitHub and Internet Archive item
search yielded no exact firmware download. The Wayback query for archived
DriveAll firmware files returned HTTP 503. Availability in historical
snapshots remains unknown. No firmware executed or device modified.

## Owner decision after the firmware search

Track Fire Phoenix / BK-X68 as **No firmware**. This describes the missing
image for research. The keyboard did send travel. The physical retest rules
out advertising it as a working experimental implementation. Retain the
existing runtime warning, layout and transport for diagnostics. No other
Fire Phoenix variants are covered.

Main (sheet 0, A1:C1310) still lacks the brand and model. The neighboring
drop-down lacks No firmware. The native structure request returned HTTP 403
on 2026-12-12. Row insertion, validation, color and structure checks remain
pending. The 288 yellow rows still differ for ATK RS6 V2 and GamaKay TK75 TMR.

## Sheet readback, 2026-12-14

Fire Phoenix BK-X68 inserted at Main!A305:C305. No firmware, red. The new status option is local to C305.
Strict validation, native structure, presentation, notice and Supported layout checks passed.
See [synchronization record](REDRAGON_OTIIM_K729_2026-12-14.md).
