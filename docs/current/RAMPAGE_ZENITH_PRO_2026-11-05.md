# Rampage ZENITH PRO and analog pitch control

The manufacturer's V2 listing identifies an 82-key Hall Effect keyboard with
Gateron KS-20U Dual-Rail switches and 4.1 ± 0.2 mm stated mechanical travel.
Segment support lists the wired US version as SKU 42761, barcode 8680096149689.
Its batch 112025 download is `ZENITH_PRO_(_UPDATE_).zip`.
[Manufacturer product](https://www.rampage.com.tr/products/8000-hz-gateron-manyetik-anahtarli-rgb-gasket-oyuncu-klavyesi-siyah)
[Distributor product and batch driver](https://www.desteksegment.com/urun/rampage-zenith-pro-siyah-hot-swap-8000-hz-gasket-manyetik-rgb-rapid-trigger-gateron-switch-us-layout-english-dye-sub-pbt)

## Identity and the existing HallJoy path

Static extraction of the batch installer yielded `index.3ac9bc37.js` (SHA-256
`35b028ea3700334cb7eaf161d6cc5ce291483d6ca38172bd48b569254ab9317a`). Its only
ZENITHPROSoftware device is board 2310, 3151:502D, Common82_SG9000. Its exact
512-byte factory matrix equals the HallJoy profile. Space is standard HID
usage 44 in physical slot 41 (zero-based). This is strong evidence for the
batch driver association. Confirm the board ID on the actual unit before
extending the result to other batches. The older Rampage download includes both
2310 (4.1 mm configurator setting limit) and 2466 (3.6 mm) under the same model
name and USB pair. The configurator labels do not identify a retail unit's board
revision. In the older official driver, both model names dispatch to the same
`XEa` class at character 14,024,069 of `main_0e3bd636.js`. Its `MEa` factory
matrix equals the 512-byte HallJoy matrix for 2310. The shared class inherits
`jsa.getKeyPressTravelValues` at character 13,530,900, which reads four pages of
`E5 FE 01 page` and decodes little-endian 16-bit depth per slot. Its `MXe` base
also implements the `1B` stream toggle. The old configurator displays depth
from the page-read path. The shared toggle does not establish that every 2466
firmware emits the 32-byte report 5 shape used by HallJoy's stream backend.

A likely 2466 integration is an exact board profile on the same USB pair, the
shared factory map and an automatic-layout identity for the verified geometry.
Validate firmware units and effective depth range. The older driver advertises
a 3.6 mm limit for 2466. Confirm the live stream shape and releases before using
the stream path. If the unit exposes reliable depth only through E5, review the
existing snapshot path for this exact identity. The existing 2310 admission
continues to cover its own firmware and matrix.
[Official general downloads](https://www.rampage.com.tr/en/pages/download)

The published HallJoy v1.6.14 source contains the wired 2310 RongYuan profile and
its `RY1B-2310` automatic layout identity. The backend verifies the device's
board response, reads the active key assignments and enables the report 5 /
command 1B stream. It publishes per-key numeric travel, including Space, through
the ordinary bindings to a virtual Xbox controller axis. The factory preset is
`Rampage ZENITH PRO ANSI`, 82 keys. `layout_pipeline.py summary Rampage` passed.
[Release](https://github.com/PashOK7/HallJoy/releases/tag/v1.6.14)
[Admission evidence](RONGYUAN_BATCH_3_2026-09-24.md)

## Purchase and test scope

The matching board already has the requested software path. Exact physical
percentages still require testing. The current profile uses 4 mm provisional
normalization and the game can apply its own axis response. To assess pitch,
assign Space to one direction of a stick axis with a linear response and check
slow movement, hold and release in Gamepad Tester and then in the game. A 2005
title must accept and bind the virtual controller's analog axis. Windows can
expose XUSB controllers to DirectInput. The game title is needed to determine
its input behavior. No Rampage physical-depth or in-game test was located in the
project evidence or the reviewed tester log folders.
[Microsoft XInput and DirectInput comparison](https://learn.microsoft.com/en-us/windows/win32/xinput/xinput-and-directinput)

Live Main!C638 was read on 2026-11-05. Rampage / ZENITH PRO has the yellow
`Implemented; awaiting hardware testing` status and strict validation. The
existing catalog entry accurately covers board 2310. The prospective buyer's
message describes a purchase decision and a desired test, with no hardware
result. Vendor packages and hashes remain under
`.local/research/rampage-zenith-20261105/`. The installers and extracted code
were inspected as data.

## Tester confirmation — 2026-11-23

Owner reports that the tester says everything works perfectly. Reviewed HallJoy.log
from the Downloads folder: 342,339 bytes, SHA256
f9fec2570c31e5b403d9f20989a041d11872deba89525e5a763f75a052bd7cb0.
Report version 1.6.16.0, header UTC 2026-11-23T18:11:26Z; captured uptime span 380.438s.
This is a hardware report about ZENITH PRO board 2310, USB 3151:502D, firmware/USB 0307,
not the later local graph/profile build. The USB string is generic Gaming Keyboard;
identity comes from the explicit board response and existing exact profile.

All 13 complete retained snapshots show the RongYuan stream connected, 82 mapped
keys, failures=0 and UI communication warning=0. Updates rise from 75,281 to 197,517
between retained snapshots. The log includes 862 gamepad traces and a final neutral
report. 149 retained completed bound-key presses all have analog evidence; none
is Windows-only. Digital events are timing references, not analog sources.

Important qualification: three retained presses have late zero-depth timing
(43.3,73.6,41.9ms after the digital release). Each coincides with stream/table
reconciliation to zero. 42 reconciliation records are present. These indicate
that the stream alone sometimes retained a small positive depth and the existing
analog E5 table corrected it; no digital-zero workaround is inferred. A digital
release is not a physical full-travel release, especially with rapid trigger.
The log does not prove end-to-end latency, exact mechanical range or exhaustive
multikey behavior. max_gap_ms includes unchanged holds and must not be presented
as polling latency. No stuck final output or reconnect is recorded.

Startup has two Win32 sharing errors 32 from candidate opens; the active backend
then connects successfully and has no recorded read failures. A conflicting
process identity cannot be inferred. Absent backend lifecycle errors are not
failures of this connected keyboard. Truncated initial bounded history is not
an absent-input conclusion.

Decision: Supported for the implemented wired board 2310 path with built-in
Rampage ZENITH PRO ANSI (82 keys), corroborated by live depth/gamepad evidence
and positive tester feedback. Board 2466 and other revisions are not newly admitted
or hardware-confirmed; 4mm normalization remains provisional. Local source removes
the hardware-testing warning only for the exact 2310/502D layout token+PID. No
protocol, sensor normalization or analog calculation change is made.

Synchronization: README, hardware catalog, supported_layouts and runtime notices
updated. Live Main row 643 was re-found by brand+model, not assumed from the old
row 638 report. Intended transition: Implemented; awaiting hardware testing ->
Supported. Strict ONE_OF_LIST validation explicitly permits Supported. Only C643
value and B643:C643 base status colors are changed; no notes, row moves or sizing.
Sheet readback: Main!A642:C644 confirms only ZENITH PRO changed; KAISEL and the
blank neighbor remain unchanged. C643 retains strict ONE_OF_LIST/showCustomUi.
Both B643:C643 base and effective backgrounds are green
(0.65882355,0.8666667,0.70980394); text colors match the existing Supported rule.
All 673 populated model/status pairs were compared: exactly one status change.
Fresh whole-table checks: SUPPORTED_LAYOUTS PASS 96; yellow notices PASS 283.
No row insertion or structural modification, no notes and no manual visual run.

The changed notice JSON is a pinned reference: the initial native gate correctly
rejected its stale hash. Full private research --record replay passed all original
source audits before updating the reference manifest. No hash bypass.
Ordinary cached native suite PASS. Standard release wrapper PASS: 15 exact-image
tester families, embedded notices/resources, production profiles/layouts,
96 Supported-layout entries and 18 startup-recovery scenarios plus repeat.
The freshly built layout catalog also passes against the fresh full Sheet read.
EXE 1.6.19.0: build/bin/Release/x64/HallJoy.exe, 12,095,488 bytes, SHA256
b5c6a0620afd47b4f0b00c38c845965acd60ac4c64d5d2a5825938497240fb0d.
Publisher installed the verified candidate and restored the prior running window.
Profile evidence: HJProfileTest-a65367b9fb6f4189a4551f7db12d5246 under Windows Temp.
No GitHub publication.
Evidence/verified rollback: .local/research/rampage-log-20261123/.
