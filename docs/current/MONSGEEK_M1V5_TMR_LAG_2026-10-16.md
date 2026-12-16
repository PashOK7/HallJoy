# MonsGeek M1 V5 TMR: wired lag report (2026-10-16)

## Report

Discord tester (iddqd), MonsGeek M1 V5 TMR, board 2949, wired 3151:5030, 2.4 GHz
receiver 3151:5038 also plugged in. Over 2.4 GHz the keyboard sends no analog
values (power saving, expected). The tester says that even wired it is "buggy
with ~200 ms latency sometimes". The number is the tester's impression, not a
measurement: the problem is an occasional noticeable lag, of any size.

## Log `HallJoy (4).log` (1.6.9.1)

- HallJoy ran about 4 minutes (first trace at uptime 138257 s, report at
  138497 s); the whole bound-key trace is in the log (W = HID 0x1A on LY+).
- About 55 W presses in two sessions (Raw Input keyboard handle changed once,
  device change at 138369.9 s, reconnect `rongyuan.connected 2949` 0.4 s later).
- Every press: the analog value starts rising 0-16 ms before Windows' key-down
  and returns to 0 together with Windows' key-up; the gamepad output follows the
  same tick. No stall, no missing release, no invalid packet in the second
  session (`failures=1` is the first session's end at the replug).
- Conclusion: the lag did not happen in this run, or it is outside HallJoy's
  input path. The log cannot say which, and it lost the first session's
  `rongyuan.session_end` and `keyboard.communication_warning=1`: the shared
  512-line history was filled by HID inventory and snapshot lines (about 70 per
  device change).

## Changes (local build, not released)

1. Reader scheduling. The RongYuan stream worker ran at normal priority while
   the realtime loop that consumes its values runs MMCSS "Games" + highest. A
   foreground game that keeps every core busy gets longer quanta than the
   background HallJoy thread, so reports could wait in the HID queue for several
   quanta: an intermittent lag that appears only in game. The worker now uses
   MMCSS "Games" + `THREAD_PRIORITY_HIGHEST` (reverted when the thread ends). It
   sleeps in the HID read almost all the time. Logged once per connection:
   `evidence.rongyuan reader board= pid= priority= mmcss=`.
2. Press timing (`rongyuan_press_timing.h`, unit-tested). Windows key events of
   the same keyboard (Raw Input device name matches the connected VID:PID) are
   compared with the stream, QueryPerformanceCounter clock. One line per
   finished press of a key bound to the gamepad:
   `evidence.rongyuan press hid os stream lead_ms down_wait_ms up_wait_ms samples
   max_gap_ms peak dur_ms backlog ui_ms slow [after_release_ms]`.
   - `down_wait_ms`: Windows had the key while the stream still read 0 (stream late).
   - `up_wait_ms`: stream reached 0 after Windows' key-up (release late).
   - `os=1 stream=0`: the stream never reported the press.
   - `backlog`: reports already queued when the reader got to them (reader late).
   - `ui_ms`: how long WM_INPUT waited in HallJoy's UI queue (Windows side late).
   A press is `slow=1` when either wait is at least 30 ms, the stream missed it,
   or the backlog reached 16; slow presses are kept whole (first 256), all
   presses follow the evidence head/tail rule. `press_summary` lines at 1, 2,
   4, 8 ... presses. Content-bounded, no time window; only bound keys.
3. Support log: periodic state (`hid.candidate`, `inventory.complete`,
   `snapshot.*`, `diagnostics.coverage`, `uap seq`, `input.config seq`,
   `native seq`) has its own 512-line window; events keep theirs. Both are written
   merged in arrival order; the header adds `bounded_state=512`. Test
   `state_window` in support_log_windows_test.

Checks: `run_native_backend_checks.py --require-compiler` PASS
(`RONGYUAN_STREAM=PASS ... press_timing`, `SUPPORT_LOG_WINDOWS=PASS ... state_window`),
`build_release.ps1` PASS. EXE SHA-256
55a977034b1368a26d2533d0f8d1611c1fda3e0d0d01e1cdd3407f8025483908 (local).

## Next

The tester plays as usual with this EXE and sends the log after a lag. The press
lines name the late side: keyboard stream (`down_wait_ms`/`os=1 stream=0`),
HallJoy reader (`backlog`), Windows/UI (`ui_ms`), or none of them (then the
lag is after HallJoy's gamepad output). No support status change.

## Log `HallJoy (13).log` (evidence build, wired 3151:5030 board 2949), 2026-10-22

Tester: "even in wired mode it's buggy with 200ms latency sometimes".

- 30 presses: `backlog=0`, `ui_ms=0` (one 15), `down_wait_ms=0`; the gamepad follows the stream in the same tick.
  `up_wait_ms` 30-121 ms on the early presses is the keyboard's Rapid Trigger (Windows key-up on the first lift
  while the key is still deep); this is normal RT behaviour, not a delay. The press lines cannot show a 200 ms event.
- Found: the Attack Shark backend (protocol 17, also VID 3151) re-probed this keyboard every ~11 s. Its child found
  the board owned by the RongYuan stream (`identity_stream_owned`) and waited for a device change, but it printed
  nothing while waiting, so the parent's 8 s no-output watchdog cancelled it (`shark.worker_exit value=4`) and the
  supervisor restarted it 3 s later: 9 probes in 90 s, each an exclusive open (sharing violation 32, held by HallJoy's
  own RongYuan reader), a shared open and 0x8F identity feature exchanges sent to the keyboard while it streamed.
  The sharing violation counted as a communication anomaly, so "Keyboard communication is unstable" toggled 6 times.
  The RongYuan backend itself had `failures=0` and no session end.
- Effect on the stream: only one probe (1036.906 s) overlapped a press; stream samples continued at the normal
  15-30 ms spacing through it. One overlap cannot rule out a stall on other probes; the probe is a plausible cause
  of an occasional lag (feature commands interleaved with the stream) and is removed regardless.

Fix (local): the waiting child sends a 1 s heartbeat (`waiting_for_device`, ignored by the parent log), so one probe
per device change; an exclusive-open sharing/lock violation is reported as an anomaly only if the pass does not end
with `identity_stream_owned`. Shark self-test covers both cases. Native checks EXIT=0, build_release EXIT=0,
EXE SHA256 `958fad4dff4bee203d07dc7048882170c8bfcb498f9b96b2ffa53ef5db1e988a` (local, not released; also contains
the red unsupported-keyboard banner). Backup `.local/backups/shark-stream-owned-wait-20261022/`.

## Supported (owner, 2026-10-22)

Owner: remove the yellow notice. Board 2949 (3151:5030) moved to `confirmed_devices` of the RongYuanStream
notice group (token 0xb51adb7f896f227f = layout "MonsGeek M1 V5 TMR ANSI", pid 20528); `supported_layouts.json`
entry with `shownAs` "M1 V5 HE / TMR" (the picker name of the shared preset); README Supported list and
SUPPORTED_HARDWARE updated. research_reference_checks --record PASS, native checks EXIT=0, build_release EXIT=0
(SUPPORT_NOTICE_CATALOG=PASS 286, SUPPORTED_LAYOUTS=PASS 75). Intended Sheet state checked with
check_supported_layouts / support_notice_catalog / unsupported_keyboard_catalog --sheet: PASS.
Sheet: Main!C579 MonsGeek / M1 V5 TMR "Implemented; awaiting hardware testing" -> "Supported" (value write), B579:C579
green pair as Womier SK75 TMR (format write), one revision-guarded batch. Readback A578:C580: value, ONE_OF_LIST and
colors as intended, neighbours unchanged. EXE SHA256 `f4ff31fc41e8964e939d1c8587130e628c93bf9f59387bcca48646da84a0a5e6`
(local, not released). Backup `.local/backups/m1v5tmr-supported-20261022/`.

## Wired UK ISO revision, board 2536 (2026-12-05)

Discord support report 1.6.19.1, UTC 2026-12-05T11:19:54Z, SHA-256
`1750acc029b064a278e5a599bfcf1513be25990b1d78e41646bb15dd13fbec79`.
The device appears as `3151:5030`, MonsGeek Keyboard. The paired wired
vendor interface returns board 2536 repeatedly on 0x8F. The stream
route logs `identity_pair_rejected` for that exact tuple. The initial
exclusive-open attempts also returned Windows error 32, but the wired
stream route read the ID via shared access. Later the snapshot route
read 2536 with Windows error 0 and rejected it as `foreign_board_or_pid`.
All complete snapshots show zero live analog sources.

The retained official MonsGeek web-driver registry (`index.13c08899.js`,
SHA-256 `e88543d0138780139c5c8dbadeac4f3f860d728a5b3d1c39dbb430d494ccb96a`)
identifies this exact tuple as M1 V5 TMR `Common82_M1_V5_UK`. Its RY5088
selector `a0c3a7d8.js` (SHA-256
`c721ddc06480359ef8bc31908b7a80e724b0883d51e646274ccf47628c1774e6`)
uses class d8 on parent k. The nominal matrix is 512 bytes, SHA-256
`a6d3d2d963e7b78f81d03cd8aca8093033387f6d86628e22a5755025f9d034bb`,
with the UK ISO HID assignments at slots 10 and 75 (100 and 50).
The official update API returned `Record not found` for 2536, while the
2949 control returned v411 metadata. An experimental implementation
requires a separate 2536 route and verified UK geometry. Current support
covers 2949, and this report does not determine the stock 2536 travel
range or validate analog reports.

### Experimental implementation and tester image

The exact wired tuple uses the existing RongYuan input stream and Rust
report parsing, depth normalization and analog publication. The 2536
vendor class uses the legacy RF/USB version-based scale, with a provisional
4 mm reference for its hot-swappable switches. HallJoy reports a connection and
auto-selects the `RY1B-2536` preset after a verified physical sample. Unsupported board
IDs, bad framing, unavailable or claimed HID paths, invalid scale,
subscription failure and cancellation prevent starting the stream.
Missing or malformed assignment metadata uses the exact factory slots.
The ordinary log records identity, scale, startup, first input, releases
and cleanup. The normal teardown sends the matching stream disable.

The 84-control UK ISO preset contains 83 keyboard positions and a
display-only rotary encoder. The distinct 2536 factory matrix supplies
physical assignments. Geometry uses the [official UK ISO VIA dimensions](https://cdn.shopify.com/s/files/1/0609/5428/0135/files/M1-V5-ISO-VIA.json?v=1729237333)
checked against the [M1 V5 TMR ISO product photo](https://monsgeek.eu/products/monsgeek-m1-v5-tmr-magnetic-keyboard),
including the stepped Enter, split left Shift and isolated arrows. The VIA
USB identity and mapping do not participate in detection. The global
layout generator still has the old unrelated Redragon K617/AULA W669
source-hash mismatch. The UK ISO generation reproduced the existing
aggregate from unchanged reviewed layout data and added only this preset.

The standard Rust build and its full tester delivery audit passed all 35
families. The compiled 2536 fixture checks seven positive and nine negative
cases, including compound ISO inputs, independent release and cleanup.
Working EXE SHA-256 `290176b0615abd1820949fadc0238e5452f8e4da279cb94d8f9c60d011cfd8a9`. Live Sheet Main!C588 reads
Supported with its dropdown and green colors for the existing verified
2949 route. The separate 2536 route keeps the experimental runtime notice.
The full live notice inventory audit passed. Firmware behavior, timing
and measurement on physical board 2536 remain to be verified.

### Initial wired ISO board 4211 investigation (2026-12-07)

Werewave reports board `ID4211_V501` on USB and plugin version 0.1.12 in the
December 7 support thread. The screenshot contains the start of the report.
The complete log for that report and the second user's full log were not
available in the checked workspace and downloads. The second user's USB
identity is unknown.

The tested 1.6.19.1 release lacked the exact `4211 / 38EE:0040` tuple. The presence of Supported ANSI board 2949 and
Experimental UK ISO board 2536 on `3151:5030` does not cover this board.
[Sharkfin documents the separate device ID](https://getsharkfin.com/boards/monsgeek-m1-v5-tmr-iso).
The [tester-linked Linux fork](https://github.com/PlayerintheBUG/monsgeek-m1v5-linux)
describes analog operation on this exact USB identity and v501 in its indexed
README. The GitHub page, direct source and tree API returned 404 when checked.

The retained official MonsGeek `index.13c08899.js` from the 2536 investigation
contains the exact `id:4211,vid:14574,pid:64` record with
`Common82_M1_V5_ISO`. Its RY5088 class selector in the pinned `a0c3a7d8.js`
selects `T8` inheriting the protocol implementation exported by
`26f7a06d.js` (SHA-256
`0812bc667ab566b19fadd528b0b4d45da2a1072f76682c6664a9384844a404c6`).
The parent uses the existing 0x1B stream toggle and reads the 0xE6 precision
enum, with firmware-version scaling when the feature list is unavailable.
The 512-byte factory matrix hash is
`a1ab290abdf405d2db185e33fd0ef6e286a8a7e520488b4b42c66cc6eb646f03`.
ISO usage 100 and usage 50 are at slots 10 and 75. Seven slots differ from
2536, including physical Windows and Alt placements. Use the exact 4211
matrix for analog, with the original ISO geometry reviewed separately.

The official updater metadata request returned `Record not found` for 4211
and v411 for the known 2949 control. A stock 4211 image was not obtained.
The official driver evidence is sufficient to pursue an exact Experimental
wired stream integration without a firmware image. Runtime admission,
auto-selection, analog proof and cleanup still need implementation and tests.

## USB coverage for the whole M1 V5 TMR family (2026-12-08)

Two retained [official MonsGeek configurator](https://app.monsgeek.com/index.html)
catalog snapshots list the same seven TMR revisions. Sharkfin's separate
[M1 V5 TMR](https://getsharkfin.com/boards/monsgeek-m1-v5-tmr) and
[M1 V5 TMR ISO](https://getsharkfin.com/boards/monsgeek-m1-v5-tmr-iso) pages
corroborate the exact IDs. The source hashes and factory arrays are pinned
in [the family catalog](../research/rongyuan-stream/monsgeek-m1-v5-tmr-family.json).
The current v4 desktop installer download timed out, so the inventory is
bounded to the catalogs verified here.

| Board | USB VID:PID | Physical layout |
| --- | --- | --- |
| 2247 | 3151:5030 | ANSI |
| 2536 | 3151:5030 | UK ISO |
| 2679 | 3151:5030 | ANSI |
| 2949 | 3151:5030 | ANSI |
| 4158 | 38EE:0001 | ISO |
| 4211 | 38EE:0040 | ISO |
| 4212 | 38EE:0040 | ANSI |

The shared Rust table resolves exact board/VID/PID combinations after the
`0x8F` reply. Vendor classes use the existing `0x1B` stream. Precision
comes from the feature enum, with firmware-version scaling when needed.
2536 retains its legacy version-based path. The default 100 units/mm rule
on the shared 38EE:0001 ID does not apply to 4158. The keyboard's live
assignments are used when available. The proven board's factory map
supplies analog keys if the firmware does not return the assignment pages.

The driver selects ANSI geometry for 4212 despite its internal name.
4158 and 4211 share the same ISO factory matrix and use the built-in UK ISO
geometry. Their modifier positions differ from 2536 in the stream, so
HallJoy uses each exact factory matrix. Windows and Linux select the
preset after receiving valid physical travel. The USB 2949 route remains
Supported in the retail row. The additional revisions are software-tested
with reconstructed HID packets. No new hardware run was performed.

Board 2819 is sold as M1 V5 HE and follows its existing route. The family
change applies to wired USB. The earlier 2949 report did not show analog
on its 2.4 GHz receiver, and the reviewed catalogs do not prove an
analog transport for the other wireless variants.

The ordinary Windows EXE passed all 36 tester contracts.
The M1 V5 TMR replay checked 49 positive and 64 negative cases across
all seven boards, including auto-selection, stream cleanup and exact
layout-dependent key positions. EXE SHA-256 `5377366686ba24eafbe68979b4dd744ca45bfd02db7a05b1c39b1764b98b14a7`.
The Linux desktop target passed compilation. Eleven RongYuan replay
tests passed in the Linux QEMU guest (`LINUX_M1V5_FAMILY_GUEST=PASS`).

## Official board 2949 firmware v411 (2026-12-09)

The [MonsGeek configurator](https://app.monsgeek.com/index.html) updater's
`get_fw_version` call returned v411 for board 2949, dated 2026-11-30.
The manufacturer package and extracted image are local under
`.local/research/monsgeek-m1v5-fw-20261209/`.
Image SHA-256 is
`6de83e5e479e1691a27926f895d1872653c9ae3f4d6732fe99c074ab29d299f5`.
The same endpoint returned `Record not found` for boards 2247, 2536, 2679,
4158, 4211 and 4212. That response leaves the latest version for each of
those boards unknown. The previously reported ISO ID4211_V501 is in the
current working build's catalog. The published v1.6.19.1 table has board
2949 and lacks 4211. The manufacturer's Windows driver version 500.3.11 is
listed separately in the [download center](https://monsgeek.eu/pages/download-center).

The v411 USB identity is still 3151:5030. Thumb replay of the exact official
v410 and v411 images established the same wired travel path. v411 identifies
board 2949 at the 0x8F handler 0x08013744. The 0xE6 dispatcher returned
`E6 AA 00 01` in both versions, with the same precision of 100 units/mm.
The final byte is the Gamepad capability read by the reviewed configurator.
Both images advertise it. The v411 0x1B handler at 0x08013682 toggles the
existing stream flag. The producer at 0x0800E2CE and report writer at
0x08012A24 queue the same `05 1B depthLE slot` payloads for two keys and
their separate releases. Disabling the stream stops publication. The local
`wired-stream-replay.json` records the synthetic post-conversion inputs and
exact packet payloads. The replay models wired-ready state and stops before
real USB transmission. The current Windows working image already passed the
seven-revision HallJoy test, and Linux uses the same Rust decoder.

The December 9 Discord report describes Gamepad availability in the vendor
driver over wired USB. It gives no board ID or firmware version. The v411
check establishes compatibility with HallJoy's wired analog path. Live
USB coexistence with the keyboard's own Gamepad output remains unverified.
