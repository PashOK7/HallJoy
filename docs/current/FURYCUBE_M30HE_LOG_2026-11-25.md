# FuryCube M30HE USB firmware and tester report (2026-11-25)

HallJoy 1.6.15.0 support report from 2026-11-24T22:28:12Z, 109,774 bytes,
SHA-256 e114544aa28111acc88be226cd7f0b2960440eb33d8fa58f73f09b8cacd98c4b.
The HID inventory lists M30 HE at 19F5:FB28 on interfaces 00–02.
The 0C45:652F candidate has the separate generic name USB DEVICE.

All eight snapshots have complete native coverage. Seven report one SDK
source and zero native sources. The final snapshot has full_buffer_result=0
and analog_error=-1996, defined as InvalidArgument in the SDK header.
The only pad trace is neutral. The report identifies the physical keyboard
and an SDK connection indication. It contains no decoded M30 HE depth or
firmware version. The matching product is separate from the M35HE `372E` path.

FuryCube lists the M30HE on its driver download page. The web configurator's
page bundle includes 19F5:FB28 with usage page 0001, usage 0000.
Bundle SHA-256 6221cddfb2ebc7d3ab7ef0c9faf4ca0273729141b69081aa99bef0a1df9a02af.
[Official drivers](https://www.furycube.com/pages/m30) · [Web configurator](https://driver.furycube.com/)

## Exact vendor inputs

- Firmware for M30HE from the manufacturer's [firmware page](https://www.furycube.com/pages/m68he-m30he-%ED%8E%8C%EC%9B%A8%EC%96%B4-%EC%97%85%EA%B7%B8%EB%A0%88%EC%9D%B4%EB%93%9C-%EA%B0%80%EC%9D%B4%EB%93%9C). Updater SHA-256 `3e0d910f0b788b79773d49109b7592a0a783e808ab8588fa6b25ed68dae22f1b`. Resource `BIN/134/2052`, at file offset `0x241BF8`, 155,824 bytes, SHA-256 `70ebab08348076c85bcc20783eb6da026a693e0660d4c0f0a7ebf207ab297ab1`. Unencrypted RISC-V app with linked base `0x5000`, exact USB device descriptor at resource offset `0xAED0`, string `M30 HE`, BCD `0x0111`. The `03` handler reports `0x0111` and build stamp `Nov 24 2025,11:42:21`. The updater was read offline as data.
- USB configuration at resource offset `0xC60C` and HID report descriptor at `0xAE70` give interface 1, unnumbered 64-byte IN `0x82` and OUT `0x04`, usage `0001:0000` (65-byte Windows buffers). The keyboard interfaces have separate endpoints. `19F5:FF8B` is the updater identity, and `0C45:652F` is unrelated.
- The official web bundle binds `19F5:FB28` to type 102 and `K10.json` in [chunk 762](https://driver.furycube.com/_next/static/chunks/762.01bbbe93a7c98184.js), SHA-256 `b0f948ef0110bab3da5be8ddbec68ae70a76852e70b632c31bb681e94f4dd1e5`. The exact geometry has 29 positions, including Fn. Firmware factory descriptors at `0xB8A0` give the same keys, including legacy modifier pairs and Fn `F0 FF 01`. The static JSON's generic internal name is `Muse65`. The parent bundle's exact USB lookup selects the geometry.
- The [official Windows driver](https://drive.google.com/file/d/1e_nlziuYbgbguNvQMCPdCrugQnEYXmvs/view) installer SHA-256 is `94333488eac8b71c27543a980c19490993cd7db4737fd1827ae4c9aee3c2c056`. Offline extraction gives identical `layouts/M30.xml` and `layouts/M30_2.xml` (SHA-256 `b59314e0894452c6871a44060020807ad346f5572faca91742b2545e78eb4ccd`). Both contain the same 29 key positions as the web map and provide pixel geometry. XML Fn code `0x01FF` and web Fn code `255` are UI identifiers for the same position.

## Behavior established on v1.11

Offsets in this section are relative to the firmware resource. The normal `55`
command dispatcher at `0x1278` uses the table at `0xA9C0`. It routes 28 of 243
indexed opcodes and sends the rest to the default reply. The web configurator's
`55 A0` query reads stored trigger settings at `0x14D4`. Live depth is unsolicited
`A0` on endpoint 2, produced separately by `0x4A4A` and scheduled at `0x2A30`.
The report has the factory descriptor at bytes 1–3 and big-endian depth at bytes
6–7. Bytes 14–15 carry descriptor/raw measurement data. The Jet 75 maximum field
assumption would mis-scale these packets. The switch limit comes from the table
at linked address `0xFF28`. For its default switch, the replay emits zero up to
9, a depth of 10 for the next step, and 375 at an input depth of 370.

The normal change-only service at `0x4C08` runs when active profile byte 7 bit 3
is set. It walks the sensor cache and queues one changed key per pass. It waits
while a report is pending. Replay queued W at 127 and A at 210 with both held,
then queued zero for each independently. The scheduler at `0x2946` services
ordinary keyboard reports separately before vendor reports, which establishes
distinct firmware paths. Physical typing coexistence, sustained simultaneous
motion, measured resolution, timing, and recovery after host packet loss still
need hardware evidence. A missing delta may leave the host's last depth active.

## Activation review and delivery decision

| Candidate | Finding |
| --- | --- |
| Profile write `55 06` | Enables the normal service. Handler `0xEAA` first stores at `0x200033DC + offset_low`, then calls the flash writer and reloads 32 active settings bytes. Replay enables and clears the flag on each of the first three profiles. For profile indices 1 and 2 the initial store lands at `0x20003423` or `0x20003463`, beyond the active settings record and inside the buffer at `0x200033FC` passed to SPI DMA by `0x9BDC`/`0x998A`. Later valid flash readback cannot detect that side effect. A single-byte change also erases and programs a 256-byte settings page (`0x922C`–`0x928C`). |
| Calibration `55 A8` followed by `55 A9` | Starts a different path and mutates calibration reference state at `0x4CC4`. The calibration flag skips normal key action processing at `0x52FC`. Replay confirms that A9 clears the calibration flags and leaves the analog gate set in RAM. The pair lacks an observed cleanup that restores the previous state. |
| Profile index 0 only | Both directions in the replay stay inside the settings record, at `0x200033E3`. This is a candidate for a separately scoped trial. Activation on the tester's exact firmware, flash interruption, cleanup across profile changes, and normal hardware input remain unverified. Boot masks off the active RAM flag at `0x38C6`; this does not undo a flash write. |
| Passive read / existing SDK | The observer can decode a compatible live report if the device is already streaming. The stock default flag is clear, and the tester log contains no working sample. The reviewed normal command table did not expose an alternative read-only live snapshot. |

The initial review recorded **Research incomplete**. The implementation below
selects the profile-index-0 route for a controlled hardware trial. A model-wide
automatic enable would write to the SPI buffer on other profiles. This result
is specific to M30HE and the identified firmware build.

## Experimental implementation for stock v1.11

HallJoy claims only the exact `19F5:FB28` interface 1 control collection, with
usage `0001:0000` and 65-byte Windows IN/OUT buffers. The native code reuses the
Jet 75 family's HID transport with a separate M30 reader, scale table and writer
policy. It validates the checksummed `03` build response, reads the direct
profile index and checks the settings marker and reset flag before enabling.
The only write it can issue is `55 06`, offset 7, size 1, changing the debug bit
in the first onboard profile. Readback verifies the complete 256-byte settings
page. HallJoy restores its own bit on pause or exit and tries once on reconnect
to the same interface if the previous cleanup lost the handle. A pre-existing
flag is left intact. A crash or interrupted flash operation can prevent cleanup.

The extended offline replay executes the firmware's full settings-page merge
and the active-profile reload with modeled flash erase/program operations.
It enabled from profile index 0 and restored while profile index 1 was active.
The whole original flash page, active profile 1 RAM and adjacent DMA bytes
matched the expected values after cleanup. The exact control response and
default trigger records from the vendor image also matched. The reviewed
delivery path is `normal-a0-profile0`, `LIMITED_ONLY` in the local
`assessment-delivery.json`. Hardware delivery, packet timing and flash-controller
failure are outside this replay.

HallJoy reads the normal `A0` deltas, preserves each key's value until its own
next delta, and normalizes to the reviewed per-slot switch limit from `55 A0`
trigger metadata. Missing switch metadata falls back to the stock 3.75 mm
reference. The built-in `FuryCube M30HE Keypad` preset uses the official 29-key
geometry including Fn. Its exact token is published after the first valid live
report. HallJoy.log records firmware, profile, activation, range metadata,
first sample, simultaneous keys, release and cleanup. The tester selects the
first onboard profile, uses HallJoy normally, and sends the ordinary Open log
result. The production EXE runs 4 positive and 12 negative isolated scenarios
under `--halljoy-furycube-m30he-self-test` for automated verification.
The native production worker test drives `Run` through fake Windows HID I/O.
It passes mixed switch scaling, early interleaved A0, independent multi-key
release, profile-change cleanup, disconnect/reconnect recovery and refusal of
unreviewed firmware or a different profile. The fixture reconstructs frames
from the reviewed stock image. It records no physical hardware test.

## Reproduction and status

```powershell
python tools/review_furycube_m30he_firmware.py .local/research/furycube-m30he-20261125/vendor-m30he-v111.exe
```

The replay pins the updater, extracts the resource and uses LLVM 21.1.8 and
Unicorn 2.1.4. It executes the USB command dispatcher and the analog queue
builder from the ROM against synthetic RAM and depths. It models successful
flash-controller operations in the delivery replay and byte copies in the
nonzero-profile probes. It steps over private WCH CSR writes, makes the timer
due, and models endpoint acceptance. ADCs, DMA output, flash erase failures
and physical USB delivery are outside the model. Vendor inputs stay local.
The historical `assessment.json` retains the initial `NO_SELECTED_PATH` result.
Verify the delivery review with
`python tools/firmware_behavior.py .local/research/furycube-m30he-20261125/assessment-delivery.json`.

On 2026-11-25, `Main!C324` changed from `Not investigated` to `Research incomplete`.
Native readback verified the exact model, dropdown validation and gray base and
effective colors for `B324:C324`. The neighboring rows matched the prior read.

The verified local HallJoy 1.6.19.0 tester build is
`build/bin/Release/x64/HallJoy.exe`, 12,210,688 bytes, SHA-256
`f34b258759c77d163c448dc7a26524e34e53510ed70ec2f44e7d88ce23ea2209`.
The standard release build, native checks, profile/layout gate and all 22
production-image tester contracts passed. The installed EXE matches the candidate
receipt. M30's receipt includes 29 channels, autoselection token, sample,
simultaneous input, release and cleanup. Its hardware-opened count is zero.

The same day `Main!C324` changed from `Research incomplete` to
`Implemented; awaiting hardware testing`. Native readback verified yellow base
and effective colors on `B324:C324`, dropdown validation, and unchanged neighbors.
The fresh 282-row yellow snapshot matches the runtime notice catalog. The first
physical run should verify ordinary typing, full travel on different switch
types, simultaneous keys, release and normal cleanup through the ordinary log.

## First physical reply: exclusive control interface in use

The follow-up HallJoy 1.6.19.0 report has UTC 2026-11-25T18:56:02Z,
57,229 bytes, SHA-256
e5d8a2d0117d56e7aa5902cd13bf0e81cf33df4915ee5f7fa1426340e8b1e8e5.
The exact 19F5:FB28 collection was admitted at uptime 1669015 with
usage 0001:0000 and 65-byte IN/OUT. Every one of 12 attempts over roughly
55 seconds failed with Win32 32 (ERROR_SHARING_VIOLATION), before the firmware
query or any settings transaction. All three snapshots are complete and no
live sample was decoded. The report does not name the holder. The reviewed
control path is reserved before HallJoy's UAP child launches, and the
DrunkDeer side probe admits a different exact PID list.

The existing test EXE retries every five seconds. With the FuryCube
configurator closed (including its browser tab or tray process), the tester
can retry with that same EXE, then return the ordinary Open log report.
If sharing persists, a reconnect with the configurator closed gives a
fresh USB session. This report leaves the experimental firmware and
first-profile scope as recorded above.

The follow-up host change reports a present M30HE with a sharing/lock
violation through the standard busy banner and diagnostic accessBusy field.
Attempts remain exclusive and retry automatically. Other open errors still
use the communication warning. The production-session emulator replays
Win32 32 and 33, verifies no command is sent while blocked, distinguishes
access denied, and confirms the next successful open runs the existing
travel and cleanup path.

The installed follow-up HallJoy.exe 1.6.19.0 matches the exact-image receipt,
SHA-256 28a31569a15f0578db9d7034240ffc3ac6189b2c5c5ce144ec2baef104f5ff2d.
Native tests, all 23 linked-image tester contracts, and profile/layout and
startup-recovery gates passed. The next hardware check still needs a free
control interface.

## Second hardware report, 2026-11-26

UTC 2026-11-25T21:41:43Z, 51,700 bytes, SHA-256
b9072901e816b9f1c6440abe296d2db3a27f11f68e754b580039d6a21e81e514.
After the tester restarted Windows, HallJoy opened 19F5:FB28 and positively
matched the 0111 build stamp. It read two profile indices of zero around the
settings read and returned invalid_settings. There was no flag write, A0
subscription, live sample or open error. Three snapshots, no queue loss.

The host used one result for two distinct markers. Firmware opcode 04
(1226) reads the four-byte base record at 213C0. The boot routine at
3752-3784 uses only its first byte as the profile index and bounds it.
The AA BB check at 382A-3832 is on the separate settings record reloaded
at 3784-3790, which opcode 05 exposes. The previous host condition required
the settings marker in both records. The tester log did not preserve which
comparison failed.

Admission now compares the profile index only across base reads. Exact
firmware, exclusive ownership, profile zero, the actual settings marker, reset
protection, one-bit write and complete readback/restore remain required.
Ordinary evidence records the base-marker match and settings-marker match
separately. Stock dispatcher replay with default, zero and FF trailing base
metadata reproduced the one-byte update and full restoration with modeled
flash. Production fixtures include an alternate base and still refuse an
invalid settings record. Retest of the original physical configuration is
pending. Main!C324 remains Implemented; awaiting hardware testing with yellow
base/effective fill and strict validation.

Verified ordinary HallJoy 1.6.19.0 for this retest, SHA-256
1e09e9377974b4f39196116b93b7d723bdfabb62a18aaeb987cb4e60a6571cd0.
Native, exact-image tester, profile, layout and recovery gates passed.
