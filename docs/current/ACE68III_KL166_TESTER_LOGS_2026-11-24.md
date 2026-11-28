# MCHOSE Ace 68 III and JEDEL KL166 tester reports, 2026-11-24

Both reports are from HallJoy 1.6.16.0. The schema 2 analyzer verified the
latest snapshots with 30 of 30 providers, consistent source counts and no
observed queue loss. The original files are in Downloads.

## MCHOSE Ace 68 III

`message.txt` (122,785 bytes, UTC 2026-11-23 02:35:40).
SHA-256 `f6994bffcfcf9919f3aa0f04537cadd9ae9dad9cc33580e12e5a32e2c910ce6e`.
The tester reports that it did not work.

- Ace 68 -III and `3837:3003` match the existing MCHOSE ARM model.
  Firmware version 275 (BCD `0x0113`) is 1.13. HallJoy selected the
  65-byte HID collection, verified automatic enable and reported mode
  enabled on profile index 2.
- Seven connected snapshots (seq 2–8) report 67 mapped keys, zero accepted
  updates, zero provider failures and no valid sample age. The last snapshot
  is about 139 seconds after enable. Four gamepad axis bindings were set
  during the run. The only pad trace is neutral and precedes those bindings.
- The backend reports connected after verified mode enable, before its first
  decoded sample. The report cannot distinguish a silent stream from traffic
  ignored before decoding, or establish which presses occurred. It records
  successful enable and zero valid A0 samples.

See [ARM family implementation](MCHOSE_ARM_FAMILY_2026-10-02.md) for the
exact identity, built-in Ace 68 ANSI layout and 1.13 firmware evidence.

## JEDEL KL166

`HallJo12y.log` (49,410 bytes, UTC 2026-11-23 20:21:07).
SHA-256 `aa77ac873039d9a5605efbae0dcd999f18166e77d8db3938681d4be9ddcb8dce`.

- JEDEL KL166 is visible as `3151:502C`. Other metadata for the PID shows
  interface 2 with a control collection (`FFFF:0002`, 65-byte feature report)
  and interface 1 with a potential input collection (`FFFF:0001`).
- RongYuan found seven candidate collections, one control match, zero
  qualifying travel collections and zero pairs. The wired admission requires
  a 32-byte input report and a declared report ID 5 on `FFFF:0001`. The log
  does not include the input byte length or report IDs for that collection.
  Discovery stops before a board query or stream enable. The last snapshot
  reports zero analog sources.
- The OEM catalog has JEDEL board 2729 and Game Arena board 2790 on the
  same VID/PID. Profile selection still requires board identity.

See [the JEDEL catalog evidence](RONGYUAN_BATCH_7_2026-09-24.md) and
[the shared-PID entry](NEXT_PROTOCOL_REVIEW_2026-09-24.md).

Both models remain Experimental. The reports identify two different stages
for follow-up without establishing a new compatibility decision.

## Follow-up implementation

### Ace 68 III

The archived M HUB update for 1.13 has SHA-256
696a473926242d10ce0fdca0f1dd4df0d6f541e815e784db990f351f21039bb1.
Offline replay of the command 06 branch at 0x08012E32 with profile 2
showed that the firmware rereads the active settings from the profile
index held at 0x20003CBE. With both indexes set to 2, setting and clearing
the flag update the live gate at 0x2000772D. With different indexes, a
successful flash readback does not prove that the gate is on in RAM.
The report has no snapshot of the keyboard's live profile index. The
replay models the flash writer and stops at the timer wait. It does not
simulate USB timing, measure depths, or establish a profile mismatch on
the tester's keyboard.

The service at 0x0800E6A0 checks the RAM flag and uses the report builder
at 0x0800F10A. The builder writes the same A0 envelope and factory
descriptor on the command HID endpoint. Dispatcher activity resets
the firmware's initial stream counter. The earlier log establishes
neither continuous external configuration traffic nor a firmware defect.

The ordinary HallJoy stream reader now keeps one overlapped read posted
through quiet intervals. It cancels and drains that read before another
control command and before releasing the USB session. This removes
the old cancel and repost cycle caused by each 50 ms wait timeout.
Scoped Ace 68 III events record entry to the reader, the first ignored
frame class, aggregate received/accepted counts during quiet periods,
and the first valid sample. A zero sample is valid and still distinguishes
a working transport from an idle wait. Diagnostic additions contain no
raw USB reports or key values. This is a host-side improvement, with
the original zero-samples symptom still requiring a physical retest.

### JEDEL KL166

The exact OEM configuration associates 3151:502C and board 2729 with
Common68_K80AWQ68. The 68 ANSI positions match the factory HID set,
including Fn. The [normalized layout source](../research/jedel-kl166-source.json)
records the original catalog bundle and the manufacturer's product photos.
The photos confirm the physical positions. Labels follow the OEM factory
assignments where the illustrated keycap legends differ. The branded newer
web configurator linked by JEDEL uses another VID/PID family and was not
used as evidence for the reported board. JEDEL's separately distributed
[desktop configurator](https://www.jedelit.com/Download.aspx?ClassID=27)
does list the exact tuple. In index.a366e8da.js (SHA-256
59cce04e93a8bee1d90999941faeb0670a87297a9acaa475c5266cbc71770513),
the 512 factory-map bytes match the pinned OEM map exactly. Its editor
artwork adds a visual function-key row and omits two factory controls.
The HallJoy preset therefore uses the factory positions and standard
key widths verified against the product images.

The standard 32-byte, Report ID 5 descriptor match still has priority.
If it finds no travel collection, a control collection with the exact
JEDEL KL166 product name on MI_02 may pair with one FFFF:0001 MI_01
collection in the same USB container. Alternate framing is restricted
to the verified board 2729. It uses the Windows input length, bounded
from 5 to 65 bytes, and publishes only a live Report ID 5, command 1B
physical-slot sample within range. The reviewed OEM packet fields
occupy the first five bytes including the report ID. Other recognized
notifications carry no analog data. A different board on the shared PID,
including Game Arena 2790, cannot use this fallback. If assignment
metadata is unavailable, the exact factory map remains available.

The log now records the relevant collection capabilities, pairing choice,
stream start and first input. The new path covers the missing Report ID
declaration and alternate Windows report lengths without choosing a board
from PID alone. The tester's exact input length and first physical travel
are still unverified.

### Status

Fresh native Sheet read verified yellow and strict validation on JEDEL
Main!C425 and the MCHOSE Ace 68 family at Main!C539. Both models remain
Experimental. Keep the narrow board scope and existing README lists.

### Verified ordinary build

HallJoy 1.6.19.0 was built and installed through build_release.ps1.
SHA-256: 094891bd7548e1bbb3418439c9373d9f6d1a9b05c7fff25b4e717133ab08e892. The exact EXE passed all 19 registered tester
contracts. Ace 68 III and KL166 each passed three positive and five
negative scenarios. The independent pending-I/O test proved two timeouts
reuse the same read, then consume its completed report. The production-linked
profile test verified automatic selection, and the compiled catalog contains
68 distinct keys for each target preset. Native, support diagnostics and
startup-recovery checks passed. Both real keyboards were absent from the
local USB inventory. Physical travel and gamepad output on the tester units
remain subject to retest with this exact EXE.

## JEDEL follow-up received 2026-11-27

The report at 2026-11-26T20:52:37Z (92,785 bytes, SHA-256
`4a59af3a27c0784e05e708547728ff0e42b6162c6eba5f3ce7c4cf6563859e7d`) comes from HallJoy 1.6.16.0. Its `session.begin` also reports
1.6.16.0. Six completed snapshots show no analog sources. Windows
enumerates the expected JEDEL KL166 3151:502C interfaces. RongYuan
again finds seven candidate collections, one control match, zero
qualifying travel collections and zero pairs. The session never reaches
the board query or stream enable. This reproduces the old admission
behavior and leaves physical verification of the 1.6.19.0 path pending.

The current ordinary HallJoy 1.6.19.0 EXE is 12,284,416 bytes, SHA-256
`385a3be02ce5d754d674ee91dc781b621478de103b155ffb9dcb88b87476d05a`.
Its exact-image receipt retains the KL166 pairing and decoded travel,
independent release, cleanup and the built-in ANSI autoselection tests.
Ask for a fresh Open log report from the current EXE after closing the
installed copy and trying the keyboard over USB. Confirm 1.6.19.0 in
the report header. Status remains Experimental pending this retest.

The owner identified the attachment source as the local Downloads copy
`HallJoy (1).exe`. Its file and product versions are 1.6.19.0 and
its SHA-256 exactly matches the original verified 094891bd build above.
The fresh 1.6.16.0 report belongs to an older process. It cannot
establish whether the tester also launched the attached build.


## JEDEL 1.6.19.0 retest, 2026-11-28

The report at 2026-11-28T12:33:26Z comes from HallJoy 1.6.19.0.
Original report: jedel-tester-20261128-123326Z.log (167646 bytes,
SHA-256 d484167f3bf92c392bad41076a2c7831294f37e6162fdabe53263c067f7786e6).

The diagnostics added for this device are present. Windows reports
JEDEL KL166 3151:502C. HallJoy matches the named MI_02 FFFF:0002
control collection with a 65-byte feature report. The MI_01 FFFF:0001
collection declares report ID 5 and an input report length of 4 bytes.
The KL166 alternate matcher requires 5 to 65 bytes. Pair count is zero
and the backend never requests the board identity or enables a stream.
The last complete snapshot reports zero analog sources and covers all
30 providers, with no observed queue loss.

The existing parser consumes report ID, command, two depth bytes and
a separate slot byte. Merely accepting four bytes in discovery cannot
make that format decodable. This report does not contain samples or prove
what the four-byte collection carries. Establish the physical unit's
report format or another verified analog path before extending the
decoder. Hardware support remains Experimental.


Static recheck of the pinned JEDEL desktop bundle (the index.a366e8da.js
hash above) found a compatible four-byte interpretation in the OEM analog
test view. The WebHID wrapper prepends the report ID (offset 152342980).
The generic vendor decoder recognizes command 0x1B (offset 152239666).
The analog test view consumes bytes 2 and 3 as a single depth displayed
by the UI and never consumes a slot (offset 154236042). Its enable method
sends a boolean, with no slot requested (offset 152429319). This OEM code
explains how the four-byte format can carry a scalar measurement and why
it cannot be fed to the reviewed slot-based decoder. The tester's log
does not establish which reports are emitted after activation or whether
another command supplies independent depths or a slot selector.


## JEDEL KL166 firmware acquisition and report comparison, 2026-11-28

The April JEDEL download is an NSIS desktop configurator. Its nested app
archive has no keyboard firmware package. The August download contains a
DOCX launcher for the newer official web driver. The saved web bundle
(SHA-256 7a27fd693d6ca753749bf4b6c10fd8a97de26dfb5910fcd24d7a8ce8baffd591)
contains 105 explicit USB pairs, none with VID 3151. Neither download
yielded an image for the tester's 3151:502C interface.

The desktop bundle's actual updater queries /api/v2/get_fw_version with
dev_id. The vendor service answered HTTP 500 with Record not found for
JEDEL 2729, the similarly named SHOT209 board 2932 and the same-PID
Game Arena 2790. In the same run it returned HTTP 200 and a firmware path
for Attack Shark X65 HE 2268 v309. Direct GETs for the bounded KL166
filename candidates 2729_v100, 2729_v101 and 2729_v300 were HTTP 404.
The local corpus inventory, source records and device associations had
no image identified as 2729 or KL166. The results establish the limits
of these sources, not the absence of an unpublished or historic image.
The official download listing is https://www.jedelit.com/Download.aspx?ClassID=27.

The control X65 HE firmware was fetched from the returned path and raw
DEFLATE decoded by the format declared in the official configurator.
Package SHA-256 185034679bf6dbc141d106fddbe5b1c7fc414b3261d9429d71501e5724f75fe7.
Image SHA-256 503940d85d865339bf6250a3c1ad464303a760f3b6da6a6f43dd02fab833a2fa.
The X65 HE sender at 0x08010164 writes report ID 5, command 0x1B,
two depth bytes and a separate fifth slot byte. A Unicorn replay with
the USB state query mocked produced separate slots 30 and 43, a zero
depth for slot 30, and no output while unconfigured. This replay covers
only the final buffer builder and pending flag. Scan scheduling,
transport timing, physical release and simultaneous delivery were not
emulated. The image describes board 2268 and carries USB 3151:502D,
rather than the KL166's 3151:502C. The five-byte sender findings apply
to the control board.

The OEM's four-byte scalar view remains the only format explanation
matched to the KL166 descriptor so far. Its settings-column queries
fetch configured thresholds and modes, and do not establish a stream
or polling path for live depths on KL166. The known HallJoy snapshot
backend has no board-2729 entry. PadForge's list derives its RongYuan
catalog from HallJoy and records no hardware verification for this
route, so its model listing adds no independent KL166 evidence:
https://padforge.org/docs/reference/analog-keyboards-internals/.

No exact firmware was acquired. The tester's installed firmware
revision was not read in the report because discovery stopped before
the board query. An image for that revision or an exact-device capture
that establishes the payload and slot attribution is needed to advance
per-key support. Local evidence in .local/research/ace68iii-kl166-20261124
includes jedel-2729-firmware-lookup-20261128.json and
contrast-2268-sender-replay.json.


## Expanded KL166 firmware search, 2026-11-28

The newer official web driver has a separate OTA lookup from the
desktop driver's RongYuan catalog. Its live landing page still serves
index-9Ve2XvtH.js, and a fresh GET reproduced the saved bundle hash.
The code at byte 1797903 calls POST https://api.i-game.tech/api/device/upgrade.
The caller at byte 2889408 submits the connected USB PID, current
firmware version and type 1. Requests with the tester's PID 20524
(0x502C) and version strings 0.00, 1.00 and 3.00 all produced HTTP 200
with application status 2 (no upgrade data), no firmware URL. These
are catalog probes, not a reading of the firmware on the tester's
keyboard. The exact current device version remains unknown.

The old official catalog contains 20 distinct board IDs with the
3151:502C USB pair, including the two K80C Phantom X68 variants
3037/3038. The desktop updater returned Record not found for all 20.
The 2268 control package was still downloadable with the expected
SHA-256. A bounded direct check of 47 plain package names for board
2729 yielded no firmware payload. The first pass produced 20 HTTP 404
and 27 HTTP 400 replies, and the GET retry without a Range header turned
20 of those 27 into HTTP 404. Seven replies remained HTTP 400 and cannot
establish whether those candidate files exist.

Nerdy Nest's KL166 driver index links to the same I-Game site. The
Blisstyle listing advertises a download but returned HTTP 403 when
opening its exact product page. The Internet Archive CDX checks for
the official download listing, product page and web driver returned no
entries under the exact checked URLs. The public Sharkfin keymap and
matrix evidence files contain no KL166 or 2729 report. Its published
configurator support for this device does not supply an image.

The next discriminator is the exact installed firmware text and
configurator used by the owner of the 3151:502C unit. If a firmware
page offers an update, its metadata or download URL can identify an
image without flashing. No image for board 2729 was verified in this
pass. Raw lookup responses and candidate outcomes are stored under
.local/research/ace68iii-kl166-20261124 in the jedel-web-updater-queries,
jedel-502c-ota-same-pid, jedel-cdn-bounded-names and
jedel-cdn-plain-recheck receipts.

## JEDEL KL166 per-key depth query without a firmware image, 2026-11-28

The official desktop bundle registers JEDEL KL166 (board 2729, USB
3151:502C) as Yc3121_k80d_dm_v300 with the Common68_K80AWQ68 layout.
This class inherits its depth reader from CommonKBRY5088 through
CommonKbRy5088_Yc3121. The exact bundle is index.a366e8da.js under
.local/research/ace68iii-kl166-20261124/jedel-april-unpacked/bundled-oem/resources/app/dist,
SHA-256 59cce04e93a8bee1d90999941faeb0670a87297a9acaa475c5266cbc71770513.
Byte offsets for the board registration, matrix class, page getter and
calibration reader are 152221008, 152755017, 152416734 and 152429962,
respectively.

The OEM reader requests column FE of command E5, pages 0-3, via
Feature Report ID 0. The request prefixes including report ID and
checksum are `00 E5 FE 01 00 00 00 00 1B`,
`00 E5 FE 01 01 00 00 00 1A`, `00 E5 FE 01 02 00 00 00 19`, and
`00 E5 FE 01 03 00 00 00 18`. Each page carries 32 little-endian
travel values in 64 payload bytes. Positions come from the exact
board's factory matrix. The OEM reader itself requests depth only.
The surrounding calibration UI sends separate calibration commands
(1C and 1E) before polling. The old stream test stopped after inspecting
the four-byte input report, so it yielded no observation of E5 FE for
this device.

An offline check ran the extracted OEM feature request, checksum and
depth decoder with a mock HID transport. All four pages were requested
in order in each of seven frames. It recovered gradual movement,
overlapping holds and independent releases at slot 9 (A), 14 (W) and
77 (Left Arrow). A and W are on page 0 and Left Arrow is on page 2.

The next hardware diagnostic should first query 8F on the named MI_02
FFFF:0002 control collection and require board ID 2729. Query the
installed version and poll E5 FE in ordinary typing mode, without
starting calibration or sending writes to settings. The hardware
criterion is live intermediate values on multiple keys, including
overlapping holds across pages, independent returns to idle, and a
measured full-matrix update rate while regular typing still works.
Only data from this test can establish whether the board updates FE in
normal mode and whether the resulting rate and range can drive the
gamepad. Static or empty replies establish no usable depth path under
the tested conditions. No KL166 was connected to the lab PC, and no
runtime change or test build was made in this pass.
