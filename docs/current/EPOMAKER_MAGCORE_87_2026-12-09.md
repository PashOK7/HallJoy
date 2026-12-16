# EPOMAKER Magcore 87 USB analog support

## Device and sources

The HallJoy 1.6.19.1 report at 2026-12-09T07:14:28Z identifies EPOMAKER
Magcore 87 on USB 369B:00B0 and interfaces 00, 01 and 02. The final complete
snapshot, seq 44, has no analog source. Log SHA-256
`40bff5aed430a8f2da80e306557c5c6e60ce7316d2bb67a39909605d6751b7d6`.

- The [model page](https://epomaker.com/products/epomaker-magcore-87)
  documents Kailh Box Inductive switches and wired USB.
- The [current driver page](https://epomaker.com/blogs/software/epomaker-magcore-87-driver)
  points to the Sziton WebHID configurator. The reviewed public client matches
  PID 00B0 and its 88-position wired layout. Its calibration polling returns
  flags; the calibration path does not provide HallJoy's analog input.
- The [archived driver page](https://web.archive.org/web/20251018064517id_/https://epomaker.com/blogs/software/epomaker-magcore-87-driver)
  points to the [desktop driver v1.2 ZIP](https://web.archive.org/web/20260424201733if_/https://orders.epomaker.com/software/EPOMAKER_Magcore_87_Driver_v1.2.zip).
  ZIP SHA-256 `b5d486d459823232ab905e8f97fe3045c5f014b174678fc379f4c6a7ea0454be`.
  Unpacked as data without running the vendor programs. The stock
  `F.800E.HCI0205.KEYBOARD.V1.17_ota.bin` (94,164 bytes) has SHA-256
  `332fd9c7be1e259b9264cfe97261578e8e58ac5d8ae13e8a3d6876d7ecedece3`.
- The [OTA index](https://epomaker-magcore-87-keyboard-ota-cz.oss-cn-beijing.aliyuncs.com/epomaker-magcore-87-keyboard-ota.json)
  advertises firmware 1.28. Its firmware payload returned HTTP 403. The DFU
  package unpacks to an updater that fetches the image separately. The
  reporter's running firmware is unknown.

## Addressed travel protocol

Firmware 1.17's USB descriptor sets a 32-byte unnumbered vendor collection
FF60:0061 on interface 01, endpoints 81/02. The Windows HID API adds the leading
zero to both directions. The normal keyboard interface is separate.

The desktop driver's live meter requests `F4 03 FF FF FF` every 100 ms and
receives the maximum across the matrix. The same firmware also accepts the
addressed request `F4 03 00 row column FF`, zero-padded to the report size.
The addressed handler at `0x0800F2F6` checks the inductive sensor type and
reads one position from its ordinary sensor state. It echoes the address,
clears byte 5 and returns the 8-bit depth in byte 6, including zero on release.
When the sensor guard fails, it can echo the packet with byte 5 still set.
HallJoy checks the exact device and collection before sending, then requires
the address and cleared marker before accepting a sample.

The firmware replay covers 88 distinct positions within a 6 × 16 matrix using
independent SRAM depth values. Releasing A leaves D's value intact and releasing
D returns zero. The guard-mismatch replay leaves the sentinel unchanged. The
bounded replay starts at the command dispatcher and mocks USB and wake services.
It establishes the handler semantics, not the physical scan cadence or latency.

## HallJoy integration

Windows and Linux use the same Rust coordinate map, packet validation and
native 8-bit travel scale. HallJoy polls the 88 physical positions independently
and exposes them after a complete valid sweep. Loss of the session clears held
values. The built-in EPOMAKER Magcore 87 ANSI preset matches the physical factory
positions from desktop and web source maps, including the side navigation
cluster and top-row mute key. Automatic layout is tied to live depth proof.
The command neither starts a calibration stream nor changes persistent settings.
The routine Windows log records the probe outcome, the first complete sweep and its elapsed milliseconds (detail),
the observed maximum simultaneous positions, a first release and any transport
failure. It does not record users' key values.

The readable depth is one position per HID round trip. The original delivery
was experimental for wired USB 369B:00B0. See the hardware confirmation below.

## Compatibility Sheet and verification

On 2026-12-09 EPOMAKER Magcore 87 was inserted after HE108 at Main!A266:C266
with status Implemented; awaiting hardware testing. Independent native readback
confirmed the existing status dropdown, 32 px row height, matching yellow base
and effective B:C colors and unchanged neighboring model values. The native
structure audit passed for 153 brand blocks, the 289 yellow notice rows match
the runtime catalog, and the 102 Supported rows match the layout manifest.

The Rust portable transport replay passed across all 88 distinct query
addresses, including independent release and neutral publication on a lost
reply. The Linux desktop Cargo check passed for x86_64-unknown-linux-gnu.

The verified Windows image SHA-256 is ac863c337925dd414c686813a854e9679ee522d315ca28865527fbe061cffe88.
The exact image passed all 39 tester receipts. The Magcore case verified both
independent virtual stick axes, release, disconnect cleanup and automatic layout.
The working EXE was replaced through the regular build wrapper.

## Hardware confirmation

On 2026-12-09 at 14:44 local time, DarkRain confirmed in the Magcore 87
Discord thread that the test build worked and attached a gameplay screenshot.
HallJoy identified the connected EPOMAKER Magcore 87 and displayed its gamepad
bindings. The screenshot also shows that this was the build with the hardware
verification banner. The accompanying report header is HallJoy 1.6.19.1,
2026-12-09T11:42:18Z. The confirmation covers the wired ANSI 369B:00B0 route
identified in the earlier full report. The tester's firmware version and analog
update rate remain unknown. Windows was tested on hardware by the reporter.
Linux inherits the shared route and layout with software verification.

The confirmed wired ANSI device is Supported. HallJoy no longer displays the
hardware verification banner for its exact route. Identity, live depth proof
and automatic layout behavior retain the same requirements.

## Supported rollout

On 2026-12-09 Main!C266 changed from Implemented; awaiting hardware testing to
Supported. Independent native readback confirmed unchanged neighbors and dropdown
validation, and green base and effective backgrounds across B266:C266. The
full live roster matches 103 Supported layout entries and 288 yellow notices.
The built-in picker and 88-key layout were verified in the compiled catalog.

The local working Windows image SHA-256
`1e5c85102cb64952b1b8ab1c34c15a8525ae3979eacb8fbd052ba29f5d26199f`
passed all 39 tester receipts, including live-proof replay, release, disconnect,
exact automatic layout and no verification banner for this route. Isolated
profile transactions passed. The wider layout deduplication audit found an
existing identical geometry for Akko 5075 V3 HE ANSI and 5075 V5 HE ANSI.
The Magcore layout and live compatibility checks passed independently.
