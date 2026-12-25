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

