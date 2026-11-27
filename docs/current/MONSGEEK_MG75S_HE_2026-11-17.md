# MonsGeek MG75S HE — current-cache integration, 2026-11-17

Current status: **Supported for board 1674 on USB 3151:5009 with RF firmware 2.00**. The ANSI preset covers 83 keys. See the log30 gameplay result below.

The initial implementation below is historical. The log29/v4 section supersedes
its transport completion, metadata commands, USBversion and page-count details.

## Tester log and identity

The owner supplied the screenshot and the first support report from Karvin.
HallJoy1.6.16.0, UTC2026-11-17T11:22:01Z;165769 bytes, SHA-256
`0bc772928a8f3a433c41a89d5d3cfb754e8e0088ea16db5def2f44a30da59938`.
Only the MonsGeek keyboard enumerates on3151:5009, vendor feature collection
interface2 FFFF:0002/65bytes. No board/version or current-depth replies were
collected by that version. No backend or UAP source admits it.

Initial engine Resume failure detail8 is BackendInitIssue_VigemBusMissing, NOT
Win32 error8 and not evidence of a keyboard protocol failure. The dependency
prompt later times out/is busy. By uptime196937 the engine is Running and UAP is
ready, but still no analog source. The driver issue and missing keyboard backend
must be distinguished. No new engine/dependency workaround was added.

The official catalog calls board1674 `yc3121_mg75s_hes_dm_hall_8k`,
Common83_MG75S,3151:4035. That alone does not identify the tester's board. However,
the exact official1674 firmware contains BOTH USB descriptors:3151:4035 at USB
image offset0x8A34 and3151:5009 at0x8A48. The latter is a legitimate descriptor of
this firmware, not grounds to reject the user's retail model. Generic catalogs
also assign5009 to AGK75 board1846; board proof remains mandatory. The exact
retail1674 identity and RFversion of the tester are still pending.

## Acquired source and path selection

Official download entry: https://www.monsgeek.com/download/ . The manufacturer's
update API `https://api2.rongyuan.tech:3816/api/v2/get_fw_version`, POST dev_id1674,
returns v104_rfv200, package `fw_upgrade_file/1674_v104_rfv200`; reacquired metadata
on2026-11-17 agrees with the retained package. Board1846 returns Record not found.
The retained ZIP extracts normally with Python zipfile; its historical acquisition
error did not mean the RF image was unavailable. No firmware was executed on a
physical device or flashed. Vendor binaries/configurator code remain local.

- USB bridge firmwareFile.bin:35708 bytes,
  SHA256 `9159fb15fffbf0387671ba828a58a243194b69125700485e8eb7119387112c06`.
- RF/application firmwareRFFile.bin:289088 bytes,
  SHA256 `1a4ab7c21d7269ed5a9bdf81f3b25280e1ce91371d7ae0b88b2a719f0e81c525`.
- Manufacturer legacy web bundle main_0ed8aa02.js supplies board1674 class Pir,
  factory matrix bir, and83-key numeric geometry Qw. No vendor app code is
  published; the layout contains only functional geometry and HID assignments.
- Current web.monsgeek.com HTML is pinned privately; its referenced main bundle
  returned403/timeout. Do not present the older retained client as a fresh bundle.

Candidate inventory:

1. Monitor0x1B: rejected. Handler0x0101E9DC sets0x2143B. Exact scanner branches
   0x0101D5FE..D616 show monitor-on skips normal key processing. Its event only
   carries a scalar; no independent per-key identity is established.
2. Calibration0x1C/0x1E: rejected; changes mode and diverts ordinary processing.
   Their9C/9E getters return calibration bounds, not current travel.
3. RY5088 E5/FE: absent on this platform. Exact getter ignores subcommandFE.
   No RY5088 frame format or decoder is assumed merely from the vendor VID.
4. E5/subcommand7 current-cache window: selected. RF handler0x0101E6C4 copies
  64 bytes from0x214BF+page*64. Pages107/108/109 span the126-byte current-depth
   cache0x22F8C with13-byte prefix. Only these three fixed reviewed pages are
   issued. No address, arbitrary page or write is exposed to the UI.

## Executed behavior and limits

Own `tools/review_monsgeek_mg75s_firmware.py` pins the exact RF bytes and executes
unchanged getter, converted-depth stores and normal-processing branch in strict
Thumb replay. Code is read/execute, mapped RAM is0x20000..2FFFF; unmapped/protected
access fails. ADC hardware, RF/USB scheduling, boot and acquisition of real saved
calibration are not modeled. Source normalization receives explicitly synthetic
calibrated ADC values after the firmware hardware/filter stage.

The two store fragments0x0101D0B8..D104 and0x0101DBBA..DC0A update all126 positions
independently with monitor off;3276 fragment cases pass. Three getter pages return
independent values, repeat stable holds and reflect separate releases. Getter
execution changes only reply/stack scratch, not persistent or live configuration.
A242-step rise/fall through the source conversion with baseline400/maximum1000
produces all41 levels0..40 and returns to zero. The earlier exploratory
conversion.json deliberately used maximum600 with ADC up to1000; it demonstrates
overshoot and is NOT the production scale proof.

Restrictions/unknowns before tester delivery:

- Source depth is quantized to0.1mm units on a firmware4mm reference; this path
  does not invent higher sensor resolution. Source filtering/hysteresis remains.
- Firmware controls normalization; host calibration is not started. Actual
  calibration quality, shallow behavior and physical stroke need tester evidence.
- Pages are sequential, not an atomic full-matrix capture. All three must validate
  before publication; no partial new sweep is combined with an old one.
- Exact RFv2.00 is required because the RAM layout is firmware-specific. Other
  versions leave an explicit unsupported_cache_layout log and receive no cache
  queries. USB revision alone is metadata; both proven PIDs are admitted.
- Replay establishes MCU branches, not transport execution on the tester's USB
  bridge or physical multikey/typing/latency. Those remain a real test boundary.
- No monitor, calibration, flash/configuration write or digital-derived analog.
  Read-only operation has no owned device mode to restore on close or crash.

## Production integration and delivery contract

The ordinary snapshot backend first establishes exact board1674 twice, reads
RFversion with80, then uses the selected E5 pages only for RF0x0200. Foreign boards,
PID/collection/transport mismatch, unsupported RF memory layout, malformed physical
depth and cancellation are hard refusals with concrete stages. Profile/remap
metadata is optional; unbound, duplicate, unknown/nonphysical assignments and
layout-cache saturation do not veto physical sensor reads. Identity/layout refusals are
not repeatedly probed until topology changes; transient transport failures retry. No broad3151 vendor admission.

Each live sweep uses three Feature transactions and publishes four logical
32-position blocks from one validated sweep. Proven pending request echoes wait
GET-only; malformed non-echo/I/O failure retains cleanup. Existing150ms sample
freshness/real-stall warnings remain. Open log includes identity, actual RFversion,
precision, completion waits, page/travel/release aggregates and concrete failures;
continuous logging is optional, no raw HID/text dump was added.

Exact83-key ANSI preset and identity token MG75SHE-1674 are built in and verified
through the actual layout publication path. The14th tester family exercises the
production Run/Proof/Feature/Map/Publish/release/cleanup path on a private pipe:
17 benign scenarios and13 necessary negatives, including both USB descriptors,
optional metadata, simultaneous depths, independent releases, late replies,
stale recovery, wrong RFlayout and cancellation. Firmware replay and application
fixtures are separate evidence, neither claims a physical hardware PASS.

Status: Experimental; implemented, awaiting hardware testing. No Supported
promotion. Sheet and final ordinary build receipts follow below.
Tester uses one ordinary EXE normally and returns HallJoy.log through Open log,
with no scripts, flags, special hold sequence or minimum duration.

Private evidence, original log and rollback ZIP/SHA manifest:
`.local/research/mg75s-log-message28-20261117/`. The layout pipeline also made its
own guarded backup. Restore only reviewed paths after comparing later changes.
No GitHub publication and no physical firmware change were performed.


Final independent command review corrected the RFversion request to0x80 (128).
The manufacturer parent26f7a06d.js declares FEA_CMD_GET_RF_VERSION=128; the exact
RF dispatcher selects0x01022F70, which returns80 00 02. The replay now pins and
executes that handler as well, and the exact-image receipt requires the independent
literal128 fixture. Intermediate image4ef36af8 used an incorrect A5 query and is
superseded; it must not be delivered. That image was not issued as the final delivery in this chat.
The current-cache getter/path itself is unchanged.

A further option remains unresolved: the same RAM-window technique could expose
filtered ADC words and runtime calibration arrays at0x220C8/0x223BC/0x225B4.
Those bytes are not a proven higher-resolution calibrated depth API. A host
replacement would need the exact nonlinear conversion, filtering and calibration
state behavior; no linear ADC fallback or synthetic extra resolution was added.
The selected path uses the firmware's own calibrated depth and preserves this
alternative for future review rather than claiming all other reads are impossible.


The final host revision also recognizes the eight-byte pending command header
when a transport retains an old, valid-looking payload tail. This matters because
the13-byte prefix before the cache is metadata: checking only physical values
could otherwise accept an unprocessed page. The late-completion fixture now
returns that partial echo for3113,3131 and1674, proving GET-only waiting without
publishing the old tail. Completion mode echo_wait_v3 and header_echo=1 receipts
distinguish this revision. Nonphysical metadata poison remains allowed unless it
forms the actual pending command envelope; no metadata-zero requirement was added.


Behavior validation (firmware_behavior.py): LIMITED_ONLY, selected cache-window.
Restrictions: source quantization, shallow/deadband behavior and temporal filtering.
Unknowns: real packet loss/scheduling and configurator contention. The alternative
ADC window is retained as unresolved; the judgment does not infer an exhaustive
absence of higher-resolution possibilities. assessment.json pins both images,
functional mapping, actual replay and the corrected producer source.


## Verified final ordinary delivery

HallJoy1.6.19.0,12,048,896 bytes, SHA-256
`e638340db8edfb0bea036a854fd8aea4db5393dd257b649b39f1187c4c0e78c1`.
This exact final candidate passed all14 production-image tester families, including
MG75S17 positive/13 negative cases,83 physical channels, RFopcode128, pinned RFlayout,
partial-header waiting, simultaneous depths, release and cleanup. Both Akko
snapshot families independently retained17/13 with the partial-header case.
The ordinary wrapper passed full backend catalog, embedded dependencies/licenses,
gamepad-only image, profile transactions,285-yellow-layout coverage,94 Supported
layout requirements and18 startup-recovery scenarios; it installed the exact
verified EXE and restored the previously running window.

The native suite passed the new model/protocol/layout before the later backend-only
RFcommand/partial-header corrections; those corrections passed the final actual
Windows image scenarios and release gates. Reference source audits were recorded
when the pinned protocol/layout inputs changed. A new permanent two-test regression
compares host/fixture RFopcode against independently extracted manufacturer facts
and, when retained, the hash-pinned vendor producer. It passes without recompiling.
No passed compiler test was rerun merely to produce another receipt.

Fresh Sheet Main!C590, MonsGeek / MG75S HE, changed Not investigated ->
Implemented; awaiting hardware testing. Strict dropdown remains, B590:C590 base
and effective backgrounds/text colors are yellow/brown; neighbors and every other
fetched A:C row are unchanged. No insertion, note, dimension or validation edit.
Full285-yellow notice reconciliation and94 Supported-layout Sheet checks pass.
This is native API verification; the owner performs visual/hardware acceptance.

Receipts: result.json, final-source-hashes.json, firmware-final-rf80.json,
assessment.json, native.log, references.log, build-final.log and native Sheet
before/after target + full normalized rows in the private task directory;
`.local/tester-delivery/<full-final-image-sha256>.json` pins the delivered image.
The intermediate result/build logs are historical evidence, superseded here.
A real MG75S result is pending; this remains Experimental, not a physical PASS.
No firmware flash or GitHub publication was performed.


## Log29: cached replies and YC metadata correction (v4)

Karvin's next support report, UTC 2026-11-17T16:32:23Z:
519202 bytes, SHA256
`1c65afedac229dac83eb5919b0c2cdc7e4ec735c2709a5a66dcad94051ff7126`.
This identifies board1674 and RF0x0200 on3151:5009. It contains119 successful
opens,118 rejected protocol queries/cleanups,40 entries into polling and39 runtime
depth failures. One SET fails with Win32 31 (generic device failure). There is no
failed exclusive-open/busy evidence establishing an interfering application.

64 RFversion requests80 receive a previous8F identity reply. Depth page108 receives
old80 or84 headers20 times. The old echo-only test reports zero echoes and misses
this transport behavior. Small-looking cached bytes can satisfy the depth bounds;
the roughly1.1million logical updates therefore do not prove valid sampling speed
or sensor operation. Repeated travel snapshots include peaks20..43 as well as0/1;
the latter describe the final sessions, not the entire log. None of these aggregates
alone establishes correct physical depth while reply freshness is broken.

Independent legacy client inheritance Pir/f6t/cZt/Nze/ZA/_A/sA/Qj/Mj and exact RF
handlers establish two additional host errors:

- Current profile is85, returning payload1. RY5088's84/FF instead indexes an
  unrelated legacy report-rate table using255. It is read-only but wrong.
- Assignments are89(profile,page), with page in payload2. RY5088's8A command is
  the legacy key-enable getter. It must not be decoded as the assignment matrix.
- Legacy8F writes identity through payload6 and leaves payload7/8 untouched.
  The previous usb=112 field is not evidence of USBfirmware0.70. V4 records the
  HID bcdDevice attribute; RFversion remains a separate required proof.

V4 uses command80 as a read-only completion fence. The exact RFhandler0x01022F70
changes only payload1/2, preserving unused payload8..63. Each fence puts a fresh
64-bit nonce and an out-of-scale marker in that unused reply scratch. A response
must return the exact nonce/tail and RF0200 before the next opaque request is sent.
The marker cannot pass physical-depth bounds. A cache response with a coincidental
80 00 02 metadata prefix still works: its physical bytes replace the marker.
No keyboard state, calibration, monitor mode or persistent setting is written.

Every cache page and assignment page follows such a confirmed fence. Retained
previous buffers, old nonce replies and request echoes wait GET-only, without
sending another SET over the outstanding request. These waits run on the dedicated
cancellable worker after exact identity; engine-thread routing preparation remains
bounded and does not perform cache/RF waits. There is no minimum hold duration or
fixed delay that declares a reply ready. Existing150ms consumer freshness expires
old samples during a stall; this is a stale-output guard, not a completion timer.
Malformed completed optional metadata falls back to physical factory assignments.
Malformed physical depth, framing/I/O failure, wrong identity/RFlayout, ownership
collision and cancellation retain explicit failure/cleanup paths.

Runtime now reads only107/108: all83 physical keys are in slots0..89 and both pages
cover through114. A compile-time assertion prevents dropping a future physical
slot; page109 contained no physical key. Each sweep uses two fences and two page
reads, publishing four logical quarters only after both pages validate. This is
four ordered transactions rather than the old three uncorrelated reads; corrected
hardware throughput is unknown and is not inferred from fixture timing.

Ordinary Open log now includes mode=yc_nonce_fence_v4, fence/page counts, retained
reply reads, unmatched RF markers, pending command/header/age and counts of matching
nonce/tail bytes. This distinguishes a bridge that drops padding from a stale
control reply or a page that never completes. No keyboard text, raw payload dump,
forced logging, new tester script or digital-derived depth was added.

Exact firmware replay passes the new nonce-padding/identity-tail/profile/matrix
handler checks in addition to prior conversion, independent release and typing-mode
branches. It models synthetic RAM and handler execution; it does not execute real
USB/RF peripherals. Padding return through the tester's actual bridge, corrected
latency, physical typing/multikey/releases and radio scheduling still require the
new ordinary EXE result. The selected path remains LIMITED_ONLY for firmware
quantization/filtering; no higher-resolution ADC claim was added.

Production-image cases now include21 benign scenarios and15 justified negatives.
Every MG75S scenario returns a cached previous reply before completion. Dedicated
cases cover80ms initial retained identity,190ms old nonce and recovery, control-like
cache metadata,70ms legacy metadata, cancelling an unmatched nonce and cancelling
a retained control page. Existing physical remaps/all-unbound/duplicates, malformed
optional metadata, both USB descriptors, full-key multikey/independent releases and
cleanup remain. The fixture is an isolated transport model, not a hardware PASS.

Fresh native Sheet readback2026-11-17: Main!A590:C590 MonsGeek/MG75S HE remains
Implemented; awaiting hardware testing, with strict dropdown and yellow/brown base
and effective B:C colors. A589:C591 neighbors are unchanged; no Sheet write,
validation/format edit or note was necessary. README already lists this exact
Experimental model/RFscope. No Supported promotion and no GitHub publication.

New evidence/verified rollback backup: `.local/research/mg75s-log-message29-20261117/`.
`log-analysis.json` counts old failures; `firmware-fence-review.json`, independent
functional facts and `assessment.json` retain the revised source review.
Build/image verification and the final delivery hash are recorded below when complete.


### V4 delivery verified

Ordinary HallJoy1.6.19.0,12066304 bytes, SHA256
`83b886f685b5c9f25c937ffe9b56fe72bcfd7f80461061353afb318a5375d7b8`,
installed at build/bin/Release/x64/HallJoy.exe. Version remains1.6.19; use this
hash or completion mode to distinguish it from the earlier e638340d image.

The cached native suite passes (native-resume.log). Its first invocation stopped
at the tester contract because the two new cancellation cases lacked explanations;
that registration was corrected before resuming, without rerunning a prior PASS.
No pinned reference input changed, so no full private-reference re-record was run.
Three independent manufacturer-protocol fact tests pass. Exact RF replay adds4
nonce cases and72 legacy metadata cases; the behavior assessment stays LIMITED_ONLY.

One standard build_release.ps1 invocation passes all14 exact-image tester families,
including MG75S21/15 with83 channels and nonce/retained-reply/legacy-metadata/two-page
receipts. The other two snapshot families retain17/13. Full backend catalog,
gamepad-only image, diagnostics, embedded dependency/licenses, profile transactions,
285 yellow-layout entries,94 Supported-layout requirements and18 startup-recovery
scenarios pass. The wrapper installs the verified candidate and restores the old
application window. The shared90% compiler CPU budget remains in force.

The existing completion field completed_echo_queries counts queries completed after
any recognized pending buffer in YC v4, including retained replies; request_echoes
counts literal request headers. The new retained_reply_reads/nonce_mismatch_reads
counters separate these causes. This preserves the older completion record format.

Receipts: image-result.json, build.log, native-resume.log, sheet-readback.json,
firmware-fence-review.json and assessment.json in the new private task directory;
exact-image receipt .local/tester-delivery/<full-v4-sha256>.json. Hardware result
for this image is pending. Tester uses the ordinary EXE and Open log; no fixed test
duration. No firmware flash, visual acceptance claim or GitHub publication.

## Karvin's Rocket League retest, 2026-11-19

Karvin reports that the corrected build works and supplied message (30).txt
from Rocket League. The file header is HallJoy 1.6.19.0 at 2026-11-17T23:30:18Z,
SHA-256 47c28afcbaf11ea2d54085b48f25117143fedcae7feb4f8b2c3e33d57de3b84d.
All 14 retained snapshots show the native device connected on 3151:5009.
The keyboard reports board 1674 and RF 0x0200. The v4 nonce path validates
131255 wire pages. Final counts are 65626 complete sweeps, 262504 logical
page updates, zero rejected pages and zero backend failures. All 83 physical
channels were observed. All 37 exercised channels released, with 840 releases,
up to four simultaneous keys and zero active keys at the final snapshot.
The virtual pad trace spans LX -32768 through +32767 and both LT/RT 0 through
255. The reported raw peak was 53 depth units. The backend uses 10 units/mm and a nominal 4 mm output scale. This run does not calibrate physical switch travel. The longest recorded completion wait was 188 ms (six deferred queries).
These are functional observations; they do not measure end-to-end latency.

The Supported scope covers the USB identity in this report and RF v2.00.
Keep the existing firmware quantization and filtering, nonce correlation,
sample expiry, board/firmware gates and ANSI auto-layout. PID 4035 retains
its hardware-testing notice. Other boards sharing 5009 retain theirs too.

The previously compiled catalog contains 83 entries for MonsGeek MG75S HE
ANSI. Its Supported manifest entry passed the catalog and intended-status
checks before the Sheet write. On Main/sheetId 0, C590 changed from
"Implemented; awaiting hardware testing" to "Supported". Readback confirmed
the same strict dropdown, green base and effective backgrounds on B:C, and
unchanged neighboring rows. Fresh Sheet reconciliation passed for all 95
Supported models and all 284 yellow models. Evidence and pre-change rollback
files are in .local/research/mg75s-log30-supported-20261119/.

The cached native suite and ordinary release wrapper passed. The installed
local 1.6.19.0 EXE has SHA-256 `edd33ffa90e8e97425b396c17a43ebf11c50c293b1a6e44b1944e41787bdc024`.
All 15 exact-image families passed, together with production profile tests and
18 startup-recovery scenarios plus repeat. The new compiled catalog passed the
95-model check against the fresh Sheet. No GitHub publication was requested.
