# Redragon Otiim Magnetic K729RGB-M, 2026-12-14

## Wired USB support decision, 2026-12-17

The Windows 1.6.19.1 test report at 2026-12-17T08:41:55Z has 189575 bytes,
SHA-256 bf87c48597601fea0a444a5b84a3770ca3249a71721ba335796d3aece5207565.
Two local downloads are identical and count as one session. The tester
reported correct detection and key operation. In-game testing is pending.

All three inventories show one 19F5:FB3A K729RGB-M with the expected MI_01.
Stage 4 error 1460 occurred once during initial passive proof. The prepared
reader stayed open (proven_hid_stream.h). First travel arrived at 884515 ms,
4422 ms after session start. This is time until first observed input, not a
latency measurement. Subsequent snapshots show 87 mapped keys, generation 1,
275, 481, 538 and 538 updates, zero stream failures. Trace records show
variable depth on W, A, S, D and both stick axes returning to neutral.
No simultaneous nonzero X and Y in this trace. The report does not measure
all 87 keys individually, a chord, end-to-end delay or an in-game result.

Supported for the wired K729RGB-M. The physical report covers ANSI FB3A.
ABNT2 FB52 is covered by the matching firmware 103 descriptor, sensor map,
A0 writer and independent replay for its 89 keys. No physical ABNT2 run is
claimed. Both routes use the same read-only decoder and ship distinct presets.
Keep unrelated Redragon models and USB update identifiers outside this change.
The following sections preserve the original implementation history.

## Vendor settings follow-up, 2026-12-19, reviewed 2026-12-26

The same tester reported loss of detection after remapping in the vendor
utility and recovery after resetting its settings. The affected Windows
1.6.19.1 session at 2026-12-19T14:19:02Z is 41798 bytes, SHA-256
acee6fe87618d7ef4a721611e24cc37386d36cf777c56ffe0bcc6acd77bce5f4.

Both inventories found 19F5:FB3A and MI_01. HallJoy accepted the collection
and mapped 87 keys. Both December logs show the same initial stage 4 timeout.
Only the December 17 log records first travel. On December 19 the last
snapshot at +1016 ms shows present_not_connected, running, zero updates
and zero failures. The engine began stopping at +6891 ms and the session
ended at +7391 ms. The axis and trigger bindings were empty. This log
cannot establish that keys moved during capture or distinguish missing
travel packets from unrecognized traffic. The reset outcome is self-reported.

The 1.7.1 Rust reader still listens for passive A0 travel on this interface.
Its tests cover both layouts, simultaneous input and releases. Reproduction
with a changed hardware profile remains open. Compare a working profile
and a single vendor remap with the utility closed, reconnecting in each case.
Check the unchanged key and the remapped key separately and save Open log
before exiting. Preserve the original settings.

Main!A693:C693 retained Redragon / Otiim Magnetic K729RGB-M / Supported,
strict ONE_OF_LIST validation and green base and effective B/C colors
(#A8DDB5). That review did not change the Sheet or runtime. The report concerns ANSI only.

## Automatic profile repair in the local test build, 2026-12-26

The owner authorized only the travel-report flag on the K729RGB-M. Normal travel
is passive. The reader can restore a missing reporting flag automatically.
This does not update firmware. The original ANSI report does not
contain settings bytes. A cleared flag explains the symptoms but has not
been demonstrated on that unit.

### What the vendor files show

Offsets below refer to the driver and firmware hashes in Evidence. The
vendor service still offered ET-7452-UK 103. The K729RGB-M version file
advertised 100 but firmware-100.zip returned HTTP 404. ET-7452/version
also returned 404. The exact ANSI firmware remains unavailable.

- In Redragon Driver 1.0.0.3, RVAs 0x2DD85 and 0x2DDEF read and prepare
  profile settings. At 0x2E0EA–0x2E19F the driver derives bit 3 of byte 7
  from its travel test tab (index 7) or calibration state. It queues
  updates on tab transitions (0x40B40, 0x40C03) and displays A0 in that
  tab (0x35B09). Saving settings outside that view can clear this bit.
- In the ABNT2 v103 image the active 32-byte record is loaded at 0x3804.
  At file offset 0x491E the firmware checks RAM 0x200052AF for mask 08
  before scanning travel changes. The A0 path at 0x4982/0x470A uses the
  factory wire table. Remapping a digital key need not change its A0 code.
  Do not use A8/A9 calibration as a streaming shortcut. The path at
  0x5034 can skip normal processing until 0x5320.
- Command 04 at 0x1616 reads identity at 0x20000. The first six bytes in
  this image are F5 19 52 FB 03 01. The driver's slot lookup at 0x35063
  expects a first byte below 4. F5 cannot identify a profile. Do not
  fall back to slot zero. Command 05 at 0x15E8 reads 0x20100 + offset.
  Slots are 64 bytes apart. Only the first three slots are populated in
  this image. An empty fourth slot must fail validation.
- Command 06 at 0x15E2 calls 0xEB0. It accepts a bounded byte range,
  reloads the active record at 0xEFC and checks a boot flag in slot zero
  at 0xF3C. The flash routines at 0x919E, 0x934C and 0x9208–0x9268 can
  erase and rewrite a 256-byte page for one byte. Power loss during a
  write could affect other settings. Keep the keyboard connected.

### Automatic recovery contract, 2026-12-26

This supersedes the manual profile chooser in the earlier local build.
The owner wants no user intervention and allows only the analog flag.
There is no selection UI, profile change, reset, calibration or updater.

- The driver at 0x35063 asks for 16 bytes with 04. On the v103 image
  this also sets gp-0x6F8, scheduling a settings save at 0x9734–0x9754.
  The independent project's [current_profile](https://github.com/FelipeRDEV/redragon-magnetic-keyboard-driver-UI/blob/1a57efe79c2368b870e113263c9c95e2839e82b7/redragon_protocol.py)
  reports identity in place of a slot on FB52 1.07 and defaults to zero.
  HallJoy sends no 04 and never substitutes zero for invalid metadata.
- At 0x1E86–0x1EFC the firmware assigns both the RAM selection (gp-0x7AC)
  and its mirror (gp-0x6F4), queues persistence and prepares an A1 event.
  A1/A2 builders at 0x48A6 and 0x48E2 copy the mirror to bytes 2 and 10
  and clear bytes 11–14. Asynchronous events are separate from AA replies.
  The firmware can defer a four-byte save to 0x20CB0 until keys are quiet
  (0x9666, 0x973C–0x9754). The F1 reader at 0x1368–0x139E adds the
  16-bit offset to 0x208B0. The fixed 8-byte read at offset 0x0400 maps
  to file offset 0x1BCB0. The stock record is 00 04 AA BB A2 A2 A2 A2.
  A saved record may have a slot in 0–3, zeroes at 1 and 3, and a
  settings byte at 2. Require the four trailing A2 bytes in both cases.
- Boot initializes RAM to zero (0x3AE4) and loads the profile indexed by
  gp-0x7AC at 0x3804. A nonzero stored slot alone could be stale after
  power loss. Require a matching live notification for it. If HallJoy
  starts after such a selection, automatic recovery may remain pending
  until another notification. An observed different slot always vetoes
  the write. A pending change between the last check and the write cannot
  be excluded completely because there is no atomic compare-and-set.
- The passive reader always starts independently. A real A0 sample cancels
  pending work. An idle reader checks once after a 450 ms settling period.
  A profile notification or a 32-byte vendor save schedules a fresh check.
  A one-byte echo does not trigger a loop. The per-reader state coalesces
  changes, waits at least three seconds after a verified save and only
  backs off and retries transient failures before the write (four retries).
  Windows excludes other writers, Linux flock is advisory. No loop on an
  unknown selector or inactive profile. A verified flag is not input proof.
- Require an exact wired FB3A or FB52 on 19F5, MI_01, a dedicated
  unnumbered 64-byte 01:00 duplex interface and USB revision 0100–01FE
  for repair. Other versions keep normal passive input. Check framing,
  echoed offset and length, checksums, marker AA BB, normal byte 50 and
  the slot-zero boot guard. Read the selected 32-byte settings twice and
  the selector again. Skip an already enabled flag. Send one 06 of length
  one to 64 * slot + 7 with old | 08. Check ACK and read back 32 bytes.
  Missing or ambiguous confirmation blocks all saves on this reader.
  Open log records `otiim.repair` with structural evidence only.

Static inspection and offline fixtures do not establish physical firmware
behavior. In the pinned image a simulated change of each of the three
populated records changes 06 to 0E and flips one bit of the 256-byte page.
The fourth record is empty and rejected. The exact ANSI selector format,
firmware persistence, ordinary typing and simultaneous vendor access still
need hardware verification. The support status and layout scope are unchanged.

### Automatic recovery verification, 2026-12-26

Local Windows 1.7.1.0 SHA-256 c6451dc7565936cd3015ff6aa7f1157d93e094bbef999e23fc3ca909a31dbed6.
Native checks passed. 486 core and 198 Windows tests passed, with 2 and
8 ignored respectively. All 55 Rust image checks and 54 tester delivery
cases passed. The Otiim receipt includes automatic_layout=1, profile_flag=1,
multikey=1, release=1, cleanup=1 and hardware_opened=0. The selector
fixture covers 16 cases per slot per USB identity plus target refusals.
Verified 87 ANSI and 89 ABNT2 catalog entries. Manual prompts are absent
from the installed test image. No publication or hardware test.

### Earlier manual test build, superseded 2026-12-26

1.7.1.0 SHA-256 e2138e28845f6be7f42e7b91253ad472877551dc65f470f34dd907b4313cd9e7.
Native checks passed. Rust passed 486 core and 198 Windows tests with
2 and 8 ignored respectively. All 55 image checks passed. The 54-case
delivery report includes redragon-otiim, 4 input scenarios, 9 negatives,
automatic_layout=1, profile_flag=1 and hardware_opened=0. The profile
fixture exercises 12 cases per slot per USB identity plus target refusals.
The image catalog contains 87 ANSI and 89 ABNT2 positions. No physical
write, firmware update or release publication was performed.

## Promotion and build verification, 2026-12-17

After layout and detection checks, Main!B691:C691 retained Redragon
Otiim Magnetic K729RGB-M and changed the status from
`Implemented; awaiting hardware testing` to `Supported`. Readback verified
the status, green fill, validation and neighboring rows. Supported layout
audit covered 110 rows. The Otiim replay passed four positive and nine
negative cases. Production-linked profiles passed.

Windows 1.7.0.0, build_release.ps1 -RunNativeChecks, installed SHA-256
`f04414fbb7a5b838c9cd103061f5264c416dcd2559bc0301c675a132ba8b37cb`.
The build returned zero before the resource limit changes. A separate Windows
GDI exit crash during the Rust UI check is recorded in development/TESTING.md.

## Intake

1.6.16.0, UTC 2026-12-13T23:49:07Z, 210938 bytes, SHA-256
`7ad05f8d6aa0ee5ab0a95fb8596014a190d86b09727377c2463dd4d598bae77d`.
Both retained inventories (1831046 and 2037187 ms) show only an Xbox
360 controller 045E:028E and an unnamed 0000:0000. Neither identifies the
keyboard. No physical mouse is identified either. No reported inventory
error. The last 15 snapshots (43–57) have no analog provider. No bindings
were configured. This does not explain the missing HID identity or establish
whether Windows can see the physical device outside this session.

## Evidence

- [Russian product 73299](https://redragon.ru/catalog/keyboards/15431)
  links the [manual](https://img.redragon.ru/data/files/20260324/ce432785.pdf)
  titled K729RGB-M 7452 OTIIM Magnetic and the [US/BR driver](https://img.redragon.ru/data/files/20260324/1b51db0f.zip).
  ZIP SHA-256 d84a4de509abbea4c66c35714dd8e01d2f41af81db4c26bbbf447a2a8099566e.
  Local assets are under .local/research/redragon-otiim-20261214.
  The installer was unpacked offline, never executed.
- Redragon Driver.exe SHA-256
  915fdbba8b8c4ef4320e61017a83665f0a0456cf2e6cff323c6bf413fa7042ef.
  Offsets 0x1F6A4 and 0x47A1C distinguish normal USB 19F5:FB3A
  (101, ET-7452) and 19F5:FB52 (102, ET-7452-UK), MI_01. AF08/AF28
  are separate update paths. Do not send live input commands to them.
  The packaged config.xml defaults to 101. This does not identify a unit.
  K729RGB-M.xml has 87 key elements, ET-7452-UK.xml has 89. Repeated
  key_index values (including Fn and right Alt) cannot establish a unique
  sensor map. Confirm actual geometry and live codes before binding.
- Vendor update service firmware-upgrade/ET-7452-UK/version advertised
  103. Its firmware-103.bin SHA-256 is
  a0570650fd719533f9504c8d0b63c4f6353e8284ebc76e1bcdd78b2d643b10c0.
  Static descriptors include K729RGB-M, 19F5:FB52, MI_01 interrupt IN 82
  and OUT 04, 64 bytes each. The K729RGB-M branch advertised 100 but
  firmware-100.zip returned 404. No physical access, firmware update or
  firmware execution. Do not use the other branch to update a keyboard.
- [Independent K729RGB-M project](https://github.com/FelipeRDEV/redragon-magnetic-keyboard-driver-UI/tree/1a57efe79c2368b870e113263c9c95e2839e82b7)
  reports ABNT2, FB52 version 1.07 and asynchronous A0 travel in
  0.01 mm units. Distinguish those events from AA A0 settings responses.
  No conclusion about the tester's version or report stream follows.

## Wired implementation, 2026-12-14

Experimental in the local build. Manufacturer layout XML and product IDs
select two model-specific presets. The US version has 87 keys, ABNT2 has 89.
The ET-7452-UK factory wire table at file offset 0xb9f4 (96 triples, 89
nonempty) matches the ABNT2 preset exactly. The 52-unit pitch converts to
46 with a 4-unit gap. The wide Enter top and narrower stem leave room for
the adjacent key. The 0x1ff XML code maps to internal Fn 0x409. No right GUI.
No key_index, current profile, mutable legends or key assignment is required.

The shared Rust A0 decoder uses unnumbered 64-byte packets (Windows prefixes
one zero). USB MI_01, usage 0001:0000 and 64-byte IN and OUT describe the
collection at 0xafb8 in FB52 firmware 103. The adapter opens it read-only.
No feature requests, vendor commands, config changes or firmware writes.
A silent reader cannot establish a layout. Only a mapped A0 record establishes
input. AA A0 is a config response and A1 is status. Neither changes depth.
Normal 10 records carry HID in byte 3 or one modifier bit in byte 2.
F0 FF 01 is Fn. The extra ABNT2 codes are 64 and 87 hex.

The writer at 0x470a reads factory usage triples. At 0x479e, 0x488a and
0x489c firmware selects full, zero or intermediate travel for bytes 6–7.
It writes the switch stroke into bytes 14–15 at 0x4848. Both are big endian.
Example stroke table at 0xb074 includes 351 and 401. Divide by the per-report
stroke, preserving native precision. Reject a missing or out-of-range stroke
and positions above it. The change scan at 0x4982 compares each sensor with
its last value and can send one changed position per iteration. Each key
keeps its own state until release or teardown. No timeout or adaptive floor.
Real update rates, per-firmware release behavior and custom profile behavior
remain unmeasured. The FB3A stream is a family inference based on the paired
official driver and layouts. Only the FB52 firmware was available for review.

## Test and diagnostic evidence

Send the ordinary Windows EXE for a wired test. Close the vendor app, press
a key, check the selected preset and hold W halfway while varying D. Release
each separately. Save Open log even if the device remains undetected.
The log worker compares present USB parents with HID matches and MI_01,
including enumeration failures and the remote-session flag. The A0 adapter
records collection shape, preparation result, first sample and the first
invalid range or framing reason. No raw report, key identity, path or serial
is added. An empty USB count alone cannot identify the cause.

## Verification and delivery

- Windows x64, ordinary HallJoy.exe SHA-256
  40e45420c4064728b837ba1e576b2e07d70b9fad4b079e02c0ba80190eaec1f2.
  All 46 registered delivery cases passed. Replayed the installed EXE
  with --halljoy-otiim-self-test. Both presets match the full code sets,
  with four positive scenarios and nine refusal groups. Test data are
  reconstructed, not a capture of this user's keyboard.
- Shared Rust suite 355 passed, two ignored. Linux adapter replay 23
  passed and x86_64-unknown-linux-gnu tests type-checked. Both presets
  present in desktop_layouts.rs. No physical Windows or Linux run.
- Redragon pipeline and 24 layout tests passed. The non-Rust profile
  simulator required guarding the Gamma test like its Rust-only caller.
  The default 30 s limit expired. An isolated rerun with a longer wait
  passed profile transactions and the nine regression contracts.
  The general alias audit still fails on identical unmerged Akko 5075
  V3/V5 and HATOR Skyfall 80 Ultima Wireless/Ultra. Neither pair is
  Otiim. Recovery and the two coverage checks passed separately.
  Yellow audit lists both Otiim presets. All 289 rows audited, 90
  existing, 45 complete, 150 missing and 4 partial across the project.
- Readback of the live Main tab confirmed Redragon / Otiim Magnetic
  K729RGB-M was absent, inserted A685:C685, now A688:C688 after pending
  updates. Implemented; awaiting hardware testing, yellow, strict dropdown.
  The restored Sheet connection also allowed the previously authorized
  pending sync. ATK RS6 V2 added at 88, GamaKay TK75 TMR changed from
  yellow to Supported at 340, both green after compiled preset validation.
  Fire Phoenix BK-X68 added at 305, red No firmware with the option local
  to this cell. Both insert batches were backed up, re-read and audited.
  Final A1:C1314 native structure 154 blocks, presentation zero issues,
  289 notices and 106 Supported models matched. Existing validation,
  neighboring values, widths and heights were preserved. The single-row
  conditional rule at C148 followed its original row to C149.
  No changes to the previously approved support decisions.
- Local evidence and Sheet snapshots under .local/research/redragon-otiim-20261214,
  pre-edit files under .local/backups/redragon-otiim-20261214. To roll back,
  check current hashes against after.json before restoring only matching
  changed files from backup. Remove only matching newly added files,
  then regenerate layout and notice headers from restored inputs.
  No release published or messages sent.

