# MonsGeek FUN68 HE and AJAZZ AK980 MAX tester logs (2026-11-24)

Both reports are from HallJoy 1.6.16.0. The last native snapshot in each
report contains all 30 records. Neither report records a connected analogue
source.

## MonsGeek FUN68 HE

- HallJo11y.log, 2026-11-24T16:52:14Z, 78,877 bytes.
  SHA-256: `2035cf49449d60650b13ded0452433a6c048928ba5d31f440fd49be18896fb68`.
- The keyboard enumerates as `3151:5029` (Monsgeek Keyboard). HallJoy finds one
  eligible RongYuan pair with a 65-byte feature control collection `FFFF:0002`
  on MI_02 and a depth collection `FFFF:0001`.
- Opening the control collection exclusively returned Win32 32
  (`ERROR_SHARING_VIOLATION`). The stream backend opened it in shared mode and
  received board 3091 repeatedly on command `0x8F`. HallJoy then logged
  `rongyuan.identity_pair_rejected` followed by
  `rongyuan.admission_failed`, stage 2, Win32 13. The stream never started.
- The snapshot backend also reports Win32 32 and `access_busy=1`. Its native
  row shows PID `5030` in this report, while HID discovery reports the actual
  device as `5029`. The busy banner has a real sharing violation behind it.
  The report cannot identify the handle owner. The stream could talk to the
  device via a shared handle and failed the exact board/PID check.
- The retained [MonsGeek configurator bundle](https://app.monsgeek.com/js/index.13c08899.js)
  lists board 3091 as `ry5088_akko_fun68_8k_1m` and board 2811 as
  `ry5088_akko_fun68_8k_8k_3m`. Both are FUN68 and reference
  `Common68_K80X68`. HallJoy has the ANSI preset and the stream identity
  `RY1B-2811` for `3151:5030` in its current source. Board 3091 on
  `3151:5029` needs its own admission and layout identity. The common
  geometry and the board reply support testing this revision. The report
  contains no depth frames to validate its coordinate mapping or scaling.

## AJAZZ AK980 MAX

- HallJo22y.log, 2026-11-24T18:03:28Z, 109,682 bytes.
  SHA-256: `759d7e7afa9efe8fd2e5f031da260b77f935fbcf71f12501c39a0b617c6d7e40`.
- The keyboard enumerates as `0C45:8043` (AK980 MAX), with interfaces 00–03.
  The same report lists a separate `3151:402D` HID device named AJAZZ 2.4G 8K,
  including a mouse collection. Its PID does not identify the tested keyboard.
  HallJoy detects the keyboard in the HID inventory and reports no connected
  analogue source for it.
- The [AJAZZ driver index](https://www.a-jazz.com/en/h-col-160.html) links the
  original wired magnetic-switch AK980 MAX to the
  [DriveAll configurator](https://ajazz.driveall.cn/) and gives the V2 magnetic
  model a separate entry. The retained DriveAll bundle
  `.local/research/ajazz-ak680v2-20261017/layout-classic-0DHAQysC.js`
  contains the exact match `vendorId:3141, productId:32835, supplierName:ajazz,
  name:AK980 MAX, connectType:USB` with performance and advanced-key settings.
  Bundle SHA-256: `7edaa333a9272feebc8406c33ea07f43cb8051c8b30f7eda8693e9071142638d`.
  The configurator record identifies the wired magnetic revision and its
  device profile. Live per-key depth on the stock firmware is unverified.

## FUN68 HE 3091 implementation

The official RongYuan update API returned exact board 3091 v505. The raw
DEFLATE package is 53,963 bytes, SHA-256 `14fca6e7dfb33269bbadf6f294956113dd2371b30702f8e712f9823f32c316ef`.
The 131,120-byte image has SHA-256 `3e37a2c1d25881ad6c361c83116ce3962d4cef40ef6e7bdbfd46e0ba8c02feeb`.
The 512-byte factory assignment matrix at image offset `0x1DC50` matches
the official `a0c3a7d8.js` class `t8` byte for byte. Its SHA-256 is
`a5c213ee34e353509ca786d62ad32254b0e444fc97ba0478953905995f00e19d`.
All 68 independent keyboard slots match the existing ANSI preset's HID set,
including Fn at slot 65. The exact live identity reuses the same manufacturer
geometry as board 2811. Board 2811 retains its existing stream implementation.

Selected route is read-only `E5/FE` from the ordinary post-conversion depth
cache at `0x2000220C` on command RAM `0x20008A78`. The exact getter at
`0x0800635C` reads four pages of 32 little-endian values. The two stock producer
fragments at `0x0800E572–0x0800E5E4` and `0x0800ED6E–0x0800EDDC` were replayed
through that getter on the same RAM, with monitor off and on. The replay ran
2,448 producer iterations and read 144 getter pages. It observed all 68
channels held, individual releases with other keys still held, and zero on
release. It also observed the firmware's 19/20 raw-unit cutoff. The monitor
send at `0x08012544` was stubbed in the monitor-on scenarios. Image, command
response and result are local in `.local/research/fun68-ak980-20261124/`.

| Behavior | Evidence and remaining limits |
| --- | --- |
| Normal typing | The producer updates the cache with monitor off. Review stops before normal keyboard HID submission. Physical typing coexistence remains to verify. |
| Simultaneous input and release | All 68 physical channels were independent in exact-image replay. Separate pages are read in sequence. Their combined sample is not atomic. |
| Range, shallow input, filtering | The stock producer cuts off values below 20 raw units. HallJoy uses exact E6 precision when present, the existing legacy conversion when unavailable, and a nominal 4 mm hot-swap reference. Actual switch travel and scan/filter latency remain unmeasured. |
| Mapping | The exact v505 matrix agrees with the vendor class. Remaps, missing or malformed assignment metadata, duplicate and empty assignments, nonphysical slots and layout-cache capacity cannot veto reading the independently identified physical channels. |
| Freshness and packet loss | The transport rejects invalid or echoed pages, waits for the same outstanding command, and neutralizes stale input. Hardware timing and loss are not measured. |
| Persistent settings and cleanup | The selected commands read identity, assignments, precision and cache only. No monitor, calibration, persistent write or firmware update. Cleanup clears input and releases the handle. Recovery after a real crash or device removal remains a hardware check. |
| Configurator contention | Windows sharing violation is still a possible open failure. The opaque cache reply has no page identifier, so HallJoy requires the exclusive command handle. The report now identifies the actual attempted PID with the error. A valid shared identity read alone cannot guarantee safe page polling with a second writer. |

The `0x1B` monitor alternative is not needed and was not enabled. The cache
preserves stationary depth without inferring it from the last changed key.
Calibration and flash operations were excluded. Runtime checks exact
`3151:5029` and paired `8F` replies for board 3091, the vendor collection
and 65-byte framing, precision semantics, sound depth pages, exclusive I/O,
routing ownership and cancellation. The tester case covers the production path
from identity through polling, layout publication, hold, independent release
and cleanup. It also covers concrete refusals and metadata variations.

## AK980 MAX HE 8043 diagnostic

The [current AJAZZ DriveAll client](https://ajazz.driveall.cn/) loads
`layout-classic-CMxiG14P.js` (SHA-256 `6c02a3e2a333b70f0fe75ec5bfaa68dec2a242c1e6e801d1c545ff6f7759fa5a`)
and `main-NfCWyHho.css` (SHA-256 `a24afb0f472cf3a4dca2f66d5a403a6d5924f6cb23612e5291995a893f0e972e`).
The 101 positions and ANSI geometry in this exact wired profile give an
identity-only automatic preview. The built-in preset is usable manually as
well. The nominal max trigger travel in the official profile is 3.3 mm.
The driver index distinguishes 8043's wired magnetic model from the V2 model.

The official `update.json` was empty. The DriveAll firmware index returned
no data for exact `3141:32835` and `0C45:8043`, with and without the product
name. Other known Sonix images have different identities and cannot establish
the behavior of this device. These results establish that the checked public
update routes did not return a firmware image. They do not establish that no
other source or firmware revision exists.

The current client's `0x68` getter requests up to seven fixed positions per
packet and returns calibration status, ADC value and current stroke for each
8-byte slot. Its use in the newer calibration screen does not establish that
the command works in ordinary typing mode on 8043. `0x60` remains an unused
constant in this client. The `0x66` simulation event is a single-position
readout and is not enabled by this probe. Calibration/mode-changing commands
are not needed to test the candidate. Related 80B1/80BC devices returning
echo-only replies are a reason for a bounded probe, not a determination for 8043.

The ordinary EXE uses an exact USB name and vendor collection check, reads
device info `0x10` and requires a matching framed VID/PID. It then queries four
official positions on one `0x68` status request. It records information about
firmware/precision, wrong collection, failed open, wrong identity, timeout,
unexpected reply, unprocessed echo, and aggregate simultaneous and independent
release counts. The probe stops on failed proof or a missing/invalid response
and closes the handle without changing device settings. It does not publish
analog or claim gamepad support. ADC readings, report contents and current
stroke values are not written to the support log. Only aggregate counters
are forwarded. A fresh ordinary log is required to determine real availability
of the getter, range and filtering, and typing coexistence. The production
diagnostic path is tested with framed information/status, independent releases,
a request echo, foreign identity, offset mismatch and silence.

## Live Sheet reconciliation

On 2026-11-24, Main!C582 (MonsGeek FUN68 HE) retained `Implemented; awaiting
hardware testing` and its yellow format. Main!C21 (AJAZZ AK980 MAX HE) changed
from `Not investigated` to `Research incomplete`. Main!C22 (AJAZZ AK980 MAX V2)
was unchanged. Native readback confirms the dropdowns, surrounding rows,
base and effective yellow/gray fills. Sample fixtures and firmware replay
are not physical hardware tests.

## FUN68 follow-up from gbr, 21:49 MSK

The tester confirmed that a driver had been open in the
background when the earlier busy warning appeared. The new support report
`Hall22Joy.log` is 182,730 bytes, SHA-256 `31e37cfe840b91db0b5d97f94e1baf1c3703a81cc8f3b9417f25d0da3c5b2156`, UTC 2026-11-24T18:49:41Z.
It is still HallJoy 1.6.16.0. The log records one transient Win32 32 on open,
then repeated `identity_pair_rejected` for board 3091 on 3151:5029. The
snapshot backend has no recorded open failure in this report. The later
complete snapshots report no communication warning and no analog sources.
This isolates the known identity gap after the open conflict subsides.
It provides no physical result for the new integration. Retest the ordinary
EXE with the vendor driver closed.

## Verified tester EXE

Ordinary local HallJoy 1.6.19.0 is installed at
`build/bin/Release/x64/HallJoy.exe`, 12,188,672 bytes, SHA-256 `312c7678c26b5ea512b586a53c6b0f8f1f9c9cac43c8ffe62f027fe1006030e9`.
Native checks, all 21 exact-image tester checks, profile/layout transitions
and startup recovery passed. The FUN68 fixture verifies its 68 physical
channels, hold/release, benign remaps and the matching layout. The AK980
fixture verifies the diagnostic transaction, including independent stroke
and release accounting. The compiled catalog contains 68 FUN68 and 101
AK980 MAX layout positions. The auto-preview checks cover exact PID,
a neighboring PID and multiple candidates. The live Sheet reconciliation
passed `support_notice_catalog.py` and `check_supported_layouts.py` against
the same compiled catalog. The device tests in this build used isolated
transports. This was the checkpoint before the physical FUN68 report below.

## FUN68 hardware retest (2026-11-25)

The tester reports the 1.6.19.0 build is working. HallJdaoy.log contains 58,491
bytes and is dated 2026-11-24T19:03:19Z. SHA-256
35b7f095b150d125288b46da204e6640c02c8147831f529dbf093b96fe6b17d4.
The device proved board 3091, USB 3151:5029, reported USB version 0x0505,
and the read-only E5/FE snapshot route. The report records live layout
publication and 68 mapped and observed channels across all four pages.

The last snapshot records 9,602 valid page updates across 2,400 complete
sweeps with zero rejected pages, backend failures or active keys at the end.
Four keys show changing positive depth and all four release. Three channels
were active simultaneously. The peak of 719 raw depth units corresponds to
3.595 mm on the reported 200 units/mm scale. That is firmware-reported depth.
The virtual pad is present with empty bindings. This capture verifies keyboard
input and release. It contains no bound virtual gamepad movement.

Supported applies to wired ANSI board 3091 on 3151:5029 with the existing
MonsGeek FUN68 HE ANSI preset. The exact supported tuple suppresses the
testing notice only after the live snapshot route connects. The distinct 2811
stream route on 3151:5030 retains its trial notice. The AJAZZ 8043 diagnostic
still awaits a physical report.

On 2026-11-25, live Main!C582 changed from Implemented; awaiting hardware
testing to Supported after the compiled catalog and intended-status audit
passed. The live readback confirmed the existing dropdown, green base and
effective formats on B582:C582 (RGB 0.65882355/0.8666667/0.70980394), and
unchanged neighboring rows. The full bounded readback had exactly one changed
retail row. The supported layout audit passed for 98 models and the notice
catalog reconciled all 282 yellow rows. The retail entry does not split boards.
The protocol audit continues to cover the separate 2811 stream trial by its
own token, board and PID.

Pre-change sources and the ordinary executable are backed up in
.local/research/fun68-3091-supported-20261125/before.zip with a path-to-hash
manifest. The live Sheet snapshots and readback detail are in that directory.

Native checks and the ordinary Windows build passed, including the exact
3091 snapshot and 2811 stream notice distinction, automatic layout,
21 tester-delivery cases, production profile tests and startup recovery.
The new compiled catalog has the 68-key FUN68 HE ANSI preset and passed
the audit against the live Sheet readback. Installed HallJoy 1.6.19.0 is
12,190,720 bytes, SHA-256 acf931570e1a9655418df65efb95d237aa89a2d103aa6479c0fcf731255379c1.
