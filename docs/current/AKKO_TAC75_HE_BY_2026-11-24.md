# Akko TAC75 HE BY revision — 2026-11-24

The current Experimental entry covers the RongYuan 2782, 3151:502D
revision. The tester reports the same retail model name on an Akko USB
keyboard using 38EE:0016, which is consistent with the later BY revision.
[Akko documents two versions and distributes a separate driver for the later one](https://akkogear.eu/pages/download-center).

## Tester evidence and current routing

The 1.6.16.0 support report from 2026-11-20 22:11:17 UTC (SHA-256
`b0b18a85c30cc16f5af1eeef55956a549e9a4a502374b6c4f079c547d2117367`)
contains four snapshots and no BY UUID or firmware version for this unit.
The native addressed backend sees FF60:0061, 64-byte input and output.
Snapshot 2 shows 1 accepted update and 8 failures before connection;
snapshot 3 shows 74/589 and snapshot 4 shows 104/830 with the communication
warning. These counters do not distinguish timed-out replies, invalid
records, or failed writes. No nonzero bound output is in the pad trace.
The newest separate download identifies RongYuan board 2310, so it supplies
no additional TAC75 evidence.

The 1.6.16 and current addressed implementations exclude 38EE:0016
from the BY UUID and calibrated profile path through their VID check.
The generic path proves a small live poll after reading assignment
metadata, then selects a live map or a historical 82-position fallback.
The logged count 82 is consistent with fallback but can also come from
a live map. The failure ratio is close to eight failures per accepted
update, consistent with the eight-miss reconnect threshold. The log
cannot establish the exact series of session restarts or the map branch.

## Vendor identity and geometry

The [official Akko page](https://en.akkogear.com/download/) links the
[BY/HubX configurator](https://demo.hubx.pro/keyboard/). Its brand module
brand-KwrS0CQ9.js explicitly lists 38EE:0016 for Akko. Unit-Dm3cQdHn.js
registers ATC75 layouts for UUIDs 11000000004D, 11000000004E and
110000000059. The 04E module imports the 04D layout. The 04D and 059
modules have identical positions and geometry. The brand USB filter
alone does not choose a UUID or retail model. Other Akko BY modules
share the driver.

The extracted ANSI keyboard has 83 unique physical IDs, 1-77 and 98-103.
The shared BY factory table gives 83 unique key usages including Fn.
The offline review layout passes the HallJoy geometry validator, with
runtime autoselection pending. The historical 82-ID fallback polls
0x5F (95), an address absent from this official matrix, and omits
0x49 (73) and 0x62 (98). The fallback exists in the release 1.6.16 tree
and in the current source.

## Handler replay and limits

Executed the retained BY read handlers from UUIDs 110000000006,
110000000013 and 110000000040 with the existing Unicorn replay's synthetic
RAM and stubbed samples. For each image all four or nine valid requested
IDs produced matching records. An absent ID in a four-ID request caused
only three sample reads and no matching four-ID record. For 110000000006
the absent ID exercised was exactly 0x5F. This confirms a mechanism by
which the generic reader discards a whole poll when its assumed key
table contains an absent address. It does not identify the cause of all
830 failures in the tester's report. Physical ADC, USB timing, typing,
range, coexistence with a configurator and shutdown were outside replay.

The firmware endpoint used by the official configurator returned empty
version lists for 04D, 04E and 059. The retained RongYuan 2782 firmware
belongs to the earlier branch and cannot establish BY firmware behavior.
The local machine had no live 38EE:0016 HID device available. Exact
on-device UUID, map, saved calibration and live depth reply structure
are unverified for the tester's unit.

## Admission boundary

The candidate route is the existing BY path. Identify the reviewed
FF60:0061 collection and read the device UUID. A verified ATC75 UUID can
select the exact 83-position factory layout. Proven live read replies and
a reviewed scale are needed before claiming analog input. Read live
assignments when available and keep their absence independent of
physical acquisition. Never copy the 2782 stream path or advertise the
generic 82-position result as device-specific support.

Live Sheet readback 2026-11-24 confirms Main!A45:C45 as Akko /
TAC75 HE / Implemented; awaiting hardware testing, with strict status
validation and yellow B:C both base and effective. All 283 yellow
entries reconcile with the runtime notice catalog. This research
does not change the support scope or publish a tester build.

Local evidence is in .local/research/akko-tac75-20261124. The
source-evidence.json records exact vendor hashes, map comparison, firmware
hashes, handler entry addresses and replay results. The offline layout,
unchanged Sheet readback and verified documentation backup are stored
beside it. Vendor assets remain local.

## BY tester implementation

The ordinary addressed backend detects 38EE:0016 on the existing FF60:0061
bidirectional collection. The model-specific path reads and validates the
0x82/01 UUID reply. The three official ATC75 UUIDs share an embedded,
automatically selected 83-key ANSI layout. USB VID/PID alone confers no
TAC75 identity. Wrong or absent UUID stops this path before calibration
or travel queries. Device claims and the current backend's stop and
reconnect behavior still apply. This addition does not alter the
3151:502D RongYuan stream route.

The path uses BY 0x94/05 to read saved endpoints in bounded batches.
Individual missing or invalid records prevent normalization only for the
affected positions. Their keys remain in the factory layout. A live
0x94/02 probe must return correlated records for real travel before
claiming the collection. An idle, physically released sensor is valid.
If no endpoints are usable, the diagnostic still attempts a live read
but stops before publishing unknown-scale data. There is no calibration
write and no learned idle baseline on this path. Missing or malformed
0x83/00 assignment metadata uses the corresponding factory assignments.
Duplicate, sparse and unbound assignments preserve physical acquisition.
Only calibrated channels go into the real-time polling plan.

HallJoy.log records the exact UUID and stage of admission, saved-channel
and assignment counts, first published sample, peak simultaneous keys,
release milestones and session cleanup. Incomplete exchanges record
requested command/subcommand and the last observed report/command/
subcommand/length. Existing same-interface ownership and busy-open
refusals have specific events. The periodic poll summary separates
accepted replies, timeouts, invalid replies and write failures. This
uses ordinary bounded support logging without raw HID packets.

The official newer firmware image is still unavailable. The production
path reuses the reviewed BY wire/normalization mechanisms, corroborated
by the sibling firmware replay and the official 83-position profile.
The reconstructed Windows image test covers UUID gating, ignored
assignment variation, partial saved calibration, zero at rest,
simultaneous real sensor readings, independent release and cleanup.
A physical run is still needed to confirm coverage, typing coexistence,
range, hold/release, disconnect and absence of the original polling
failure on this unit. The dedicated open-log test remains Experimental.

The Sheet readback after integration confirmed Main!A45:C45 and the
strict dropdown, with yellow base and effective B:C colors. The model
keeps its single Experimental entry in README and its existing Sheet
status. The same runtime notice applies to the BY layout token.

The native suite, regenerated private reference audit, release wrapper,
16-family exact-image receipts, profile transactions and 18 startup
recovery scenarios plus repeat passed. The ordinary installed
1.6.19.0 executable is 12123648 bytes, SHA-256
`7e5f75a0c34e6b3ee2a5531adb42270d2bbf3f8fc9616a938e40b9b0798e9651`.
The TAC75 receipt covers eight positive and six negative scenarios.
The owner can send the ordinary portable executable. The next report
comes from Open log after normal use, whether the issue recurs or not.

## Tester follow-up on 2026-11-25

The tester reported successful operation after trying the build posted on
2026-11-24. This is a positive retest report for the unit from the 38EE:0016
thread. The visible follow-up contains a text confirmation. A new support
report would establish the active route, analog range and release telemetry.
The positive retest and the existing exact UUID-gated implementation justify
Supported for the wired BY 38EE:0016 ANSI route. The tested build and the
current catalog resolve the three reviewed ATC75 UUIDs to the same built-in
83-key Akko TAC75 HE ANSI preset. The RongYuan 2782 variant on 3151:502D
retains its Experimental classification.

The promotion plan applied local catalog, README and notice changes with
hash verification and backups. The live Sheet retains one retail row.
Main!C45 changed from Implemented; awaiting hardware testing to Supported
on 2026-11-25. Readback verified the unchanged dropdown and nearby rows
and the green base and effective colors on B45:C45. The compiled catalog
reconciled 99 Supported models and the notice catalog reconciled 281
yellow rows with that fresh readback.

The native suite, all 21 exact-image cases, profile tests and startup
recovery passed. The TAC75 exact-image receipt covers eight positive and
six negative cases including 83 positions, automatic layout selection and
release. The installed ordinary HallJoy 1.6.19.0 executable has
12,190,720 bytes and SHA-256 9a194f98ac900c941b9447c813cd8dae2712fe31d04e653749fd5247e6768ba3. The notice tests preserve the
separate RongYuan path. The plan, Sheet snapshots and build evidence are
local in .local/tac75-supported-20261125/.
