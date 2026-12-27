# Redragon Dharma K556RGB-M USB ABNT2, 2026-12-22

## Report and identification

HallJoy 1.7.0.0, 2026-12-21T13:37:02Z, 221454 bytes, SHA-256
`c2502273dc3fae0a8eda1e238dfa5bca60ec67b19b76bebcf0a6398a167a80da`.
The physical report identifies K556RGB-M on 2E3C:C365 interfaces 00, 01
and 02. Both interrupt attempts (shared and exclusive) returned firmware
identity and valid travel information. Both ended at `stage=map
result=assignments_unavailable` with profile 0. Control output did not
produce a valid range. The log does not include the firmware product text,
the range values or any analog samples from this keyboard.

[Redragon Brazil](https://novo.redragon.com.br/produto/dharma) identifies
the magnetic full-size ABNT2 model and the corresponding web configurator.
The archived iLLumiPC device catalog (SHA-256
`cbb14a026928614df583e14d522f9598a5368b51e385f017231a6d737a230c5c`)
associates the name and USB pair with `7555BRHEXYXCPARGB`.
[Redragon key map](https://30135.redragonzone.com/config/keys/7555BRHEXYXCPARGB.json)
and [iLLumiPC key map](https://www.illumipc.com/config/keys/7555BRHEXYXCPARGB.json)
returned identical bytes, SHA-256
`1b07faf4d9e973505b1a527ff65b3cb54785a6f79c0193e2fdcb8cdf3dadf0dc`.
The vendor files and original report stay local. Firmware was neither
obtained nor modified. No firmware execution or physical retest is claimed.

## Implementation and limits

The shared Rust table holds 106 unique physical slots in a 6 x 22 grid.
ABNT2 geometry uses HallJoy's Redragon absolute edge rounding (42/35)
and the two-part Enter contour. Main Enter is slot 80. International1
is 100, numpad Enter 109, Space 116, Fn 121 and numpad decimal 130.
The selector and the physical subscription mask derive from the same
Rust table. The migration reference data remains frozen.

The W669 host requires an unambiguous numbered 64-byte bidirectional
FF1B:0091 collection, handle ownership and unchanged attachment. An exact
0D product selects the table. If the reply is unavailable, the exact
K556RGB-M USB name can select it after range proof. An explicit different
firmware product takes precedence. No admission by VID/PID alone. The
mechanical K556RGB and the US K556BP-RGB-M do not inherit this map.

Dharma skips the optional 18/80 assignment request. Digital remaps,
duplicates and disabled keys cannot merge analog channels. The overlay and
bindings use physical positions even after a digital remap. A valid 21/04
travel reply supplies maximum and floor. Depth remains in native units
until conversion to the shared floating-point ratio. The existing 21/02
mask subscribes to physical events. The first valid mapped event selects
the preset in automatic mode. A zero event is valid. The driver attempts
21/03 cleanup after every enable attempt. There are no configuration or
calibration writes. A stopped stream neutralizes the host output separately
from device release evidence.

`trace.w669` records bounded admission stages, subscription, first sample,
chord, release and cleanup without key identifiers or raw payloads.
Use the normal HallJoy.exe and Open log. Physical rate, actual sensor range,
regional identity, remaps, normal typing during subscription, simultaneous
travel, loss, release and behavior during a crash or configurator contention
remain subject to hardware verification. No simulated depth is used in
live operation.

## Verification

Rollback archive `.local/backups/dharma-20261222/before.zip`, SHA-256
`cafa122e33dd3c6c9b7cacb3845c6bc999937980dcd18ca4a455908a8363e465`.
The archive manifest pins the original paths and hashes. Restore only
unchanged task outputs from these entries after checking the hashes. Null
entries identify new paths. The old research audit record is in the same
directory in `manifest-before.json`.

Windows x64 1.7.0.0, installed ordinary HallJoy.exe, SHA-256
`af0dc47b70578164a60ce096a384df22ce73e19851913367ffe9a8654634d1b8`.
`build_release.ps1 -RunNativeChecks` passed. Core 478 passed, 2 ignored.
Desktop 150 passed, 8 ignored. All 51 exact-image delivery cases passed.
Dharma exercised four acceptance scenarios and nine rejection scenarios,
subscription, first sample, multiple keys, release, cleanup and layout
selection without opening physical hardware. Independently compared the
EXE catalog with all 106 vendor positions for HID usage, scaled geometry,
Enter contour and overlap. Startup recovery and overlay checks passed.
The build helper recognizes the elevated Rust HallJoy main window by title
and checked binary path. The publisher restored the running window.

## Compatibility sync

On 2026-12-22, Main!B678:C678 changed from K556 HE / Not investigated
to K556RGB-M / Implemented; awaiting hardware testing. Readback confirmed
the dropdown, yellow RGB 255/230/163, borders and unchanged adjacent rows.
The live notice catalog passed for 287 models. The local hardware list and
README classify this USB ABNT2 model as Experimental. A real device test
and a fresh log are still needed to evaluate stream quality.

## First Windows retest, 2026-12-22

Report 62092 bytes, SHA-256
`965b066e4523c162824b5c845aced70f3a544187de9e6c0087dae28e6df15af1`.
The physical map bypassed the previous assignment failure. W669 on
2E3C:C365 interface 02 FF1B:0091 identified K556RGB-M, selected 106
channels with floor 10 and maximum 340, and subscribed at 46 ms.
The first mapped sample arrived at 120382 ms. That interval accounts
for the reported maximum gap of 120336 ms. There is no independent
time of first physical key movement, so startup latency is unknown.
The driver observed a return to zero active keys at 120633 ms and at
least two active keys at 133345 ms. The release preceded the chord.
Neither independent chord release nor simultaneous partial travel is proven.

At 249242 ms the device remained connected, generation 1, no route
failures. The report shows 1042 HID inputs and 1038 publications,
peak 155 Hz, last publication 26972 ms before capture. The counts
include different stages and cannot measure dropped travel events.
No stick or trigger assignments appeared in trace.bindings. The only
trace.pad frame was neutral. Keep Experimental pending confirmation
of the ABNT2 preview, ordinary typing, varying and steady partial travel,
independent release and prompt reaction to the first deliberate press.
No change to the application or its compatibility status.

## Owner decision, 2026-12-22

Promote the wired Redragon K556RGB-M (Dharma ABNT2) to Supported.
The working Rust implementation and the tester's confirmed W669 sample,
release and multikey evidence supersede the earlier trial status. Limit
this to the K556RGB-M ABNT2 preset on 2E3C:C365. K617 and K673WB remain
experimental. The recorded test does not measure continuous rate, first
press latency or gamepad output quality. Public 1.7.0 predates the fix.

## Verification, 2026-12-22

Main!C680 changed from the pending hardware test status to "Supported". Only the K556RGB-M row changed. Readback confirmed green
base and effective fills and the existing status dropdown. The structure
check covered 155 blocks, the notice audit covered 285 records and the
release catalog matched all 113 Supported models in the live snapshot.

The C++ reference simulator lacks Rust-native presets. Its transaction,
recovery and catalog audits still run. The profile gate now checks current
Supported coverage against the staged Rust image before installation.
A standalone run builds the Rust application unless given -RustImage or
-SkipBuild. The first native run timed out in the Windows MIDI reconnect
test. Two subsequent native runs passed with the same timeout.

The complete build_release.ps1 -RunNativeChecks run passed 629 Rust
tests (10 ignored), 52 image checks, 53 tester cases and startup recovery.
Local Windows HallJoy.exe SHA-256
`31927b3c94ab353a6d0d723440d2049646e649ab02fcbf69fb3adc93f6a8b2f2`
matches the tested candidate. Its catalog contains 106 Dharma entries.
The isolated Dharma replay passed four positive and nine negative cases,
including auto-selection, multikey, release and supported_no_notice=1.
The shared-ID Fizz ABNT2 and a wrong PID still trigger a warning.
No hardware was opened by the replay. No public binary was published.

Local evidence and backups are in `.local/backups/dharma-supported-20261222/`.
The pre-change archive before.zip has SHA-256
`1c956da68603020ba7c8f7b0d16ebf764318be8606427544f86a050b316655e3`.
The original profile gate scripts are in gate-before.zip.

## Status recheck, 2026-12-26

Both downloaded logs match the SHA-256 values above. The yellow notice
belongs to the 1.7.0.0 trial. The local 1.7.1.0 Windows image with hash
c6451dc7565936cd3015ff6aa7f1157d93e094bbef999e23fc3ca909a31dbed6
has a passing redragon-dharma-usb receipt with 106 physical channels,
layout_auto=1 and supported_no_notice=1. The K729 profile repair does
not apply to this W669 model. No new hardware run or status change.
