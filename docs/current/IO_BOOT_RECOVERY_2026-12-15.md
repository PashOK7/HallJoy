# IO magnetic keyboard boot and stock recovery review, 2026-12-15

Follow-up to the [catalog and analog review](IO_CATALOG_FIRMWARE_2026-12-15.md).
The scope is the 12 stock USB images from the
[IO catalog](https://cp.driveall.cn/api/device/firmware/index?supplier_name=io&connect_type=USB).
No physical USB traffic, device programming, support changes or tester delivery.

## Which stock files can be identified

USB VID 0C45. Values below are 16-bit image sums, black then white, over
the zero-filled user region as little-endian words. All eight recent files
agree with their filename checksums. The four older names have no checksum.
Their sums are computed identifiers only. Local evidence includes SHA-256
and source URLs. Neither a sum nor a PID identifies a compatible board alone.

| Model | PID | Version | BL / WH |
|---|---|---|---|
| Type 68 Magnetic | 0256 | 1.51 | C13E / BD53 |
| Type 68 Magnetic | 0256 | 1.37 | 9D63 / 9978 |
| Type 68 Magnetic Pro Wireless | 80C9 | 1.27 | 0492 / 198E |
| Type 84 Magnetic | 80D6 | 1.20 | C325 / D03C |
| Type 84 Magnetic | 80D6 | 1.17 | 8ED7 / 9BEE |
| Type 84 Magnetic Pro Wireless | 80D6 | 1.27 | FD4A / CB71 |

Both 84 families use 80D6. Require the exact family, hardware revision
and color before selecting an image. Do not extrapolate to special editions,
other PIDs, or receivers. A listed older image does not prove downgrade
support. There is no verified on-board backup, dual bank or automatic
return to a known-good version. Reinstalling stock firmware may require
setting up profiles and calibration again.

## What was proven offline

Local folder `.local/research/io-recovery-20261215/`. Run
`python -B .local/research/io-recovery-20261215/rom.py` from HallJoy-main
with the prior review dependencies and pinned sibling io-20261215 inputs.
The saved handoff.json has 12 rows and SHA-256
`d2bab687ebd9b01e21b52c628090a60f3652a22549f9bc78f130cedf14d43a6a`.

All 12 stock applications reached 0x00200300 in the offline replay.
For each one, the replay initialized firmware RAM, registered the USB class,
simulated enumeration and endpoint reception, ran the HID setup and OUT
completion paths with the update request derived from the IO Hub client,
and observed the registered callback set the pending bit. Empty data and
the same request on a different interface left the bit clear. The event
consumer cleared the bit and executed the handoff. Two preparatory helpers
were stubbed. Re-entering with no event skipped the handoff. Execution
stopped at the ROM boundary. No bootloader code, flash operations, physical
reset, re-enumeration or successful restoration were emulated.

## Recovery paths and limits

The [IO Hub client](https://web.io.vision/assets/index-n9Uy7EMo.js)
identifies SN34F280, 516096 bytes and boot version 0x0820. The image
extent and branch destination independently agree with the
[SONiX SN34F280 series datasheet v1.7](https://www.sonix.com.tw/download/file?9eeed4bbf3e44e14913c77bc13ea0993=#page=76).
This strongly identifies the controller family. Exact chip markings and
board routing remain unverified.

- A responsive application can pass control to the loader. The HEX covers
  the 504 KiB user space with gaps and a four-byte tail at 0x7DFFC. The
  separate 8 KiB boot ROM at 0x00200000 is outside that payload.
- [Power-on reset, section 3.1.1](https://www.sonix.com.tw/download/file?9eeed4bbf3e44e14913c77bc13ea0993=#page=69)
  selects user code for boot byte 0x5A and the loader otherwise. The
  reviewed files do not establish when the ISP changes this byte. There
  is no evidence the four-byte tail is that byte. Interruption may leave
  a loader available. A valid boot byte can still start a broken app.
- The pin description documents P1.3 / BOOT sampled low at startup for
  forced entry. [JP11](https://www.sonix.com.tw/download/file?ae9fa091b77942bbba7c1ed5e0337721=#page=7)
  belongs to the development kit. No IO keyboard button, pad or key
  combination has been mapped to it. Do not guess test points.
- The stock long-press Fn + Delete mapping and the
  [settings reset API](https://docs.driveall.cn/keyboard/device-info.html)
  concern configuration. Neither establishes firmware rollback.

The [DriveAll IO client](https://io.driveall.cn/assets/layout-classic-1Khcy25-.js)
uses the HEX / SONiX ISP branch for these catalog rows. All have isHex true,
isJumpLink false and isBootUpdate false. The flag on the generic OTA path
does not rule out the observed handoff. IO Hub's own ISP flow checks loader
version, enables programming, erases, writes, verifies and restarts.
The own-path catalog filter accepts hexType / csType 0 / 0. Both 84 Pro
rows are 5 / 1 and need separate handling. Do not assume the same IO Hub
path can write every image.

IO Hub contains recovery translations including a support-issued link and
a loader selection prompt. The examined normal update caller supplies an
opened device without the optional recovery handler. No verified public
entry point for a separately enumerated loader was found. Client validation
does not establish that the ROM accepts a modified image.

Before a custom firmware trial, obtain IO's revision-specific forced-entry
instructions and the official recovery link or utility, identify the
standalone loader over USB, and demonstrate stock-to-stock recovery on a
spare matching board. Confirm normal typing and calibration after a cold
start. Preserve the standard update handoff in any later custom build.

### Public recovery entry and board-level follow-up

Rechecked the [current client](https://web.io.vision/assets/index-n9Uy7EMo.js),
[legacy client](https://old.io.vision/), linked IO support information,
public channel posts and Type 68/84 material. An additional image search was
rate-limited. No verifiable board photo identifying a BOOT contact or
manufacturer instructions for a forced key combination were located.
The four stock family identifiers searched were HK7101G, HK7101WG,
HK8713G and HK8713WG. No IO representative was contacted.

The main script and its linked JS dependencies gave 44 distinct filenames.
All 74 literal firmware.recovery.* occurrences were 37 translation keys
in two languages. In this build qe accepts only configurator and settings
as view names. The only direct qk call passes the regular device without
the optional recovery argument. The translations suggest a link issued
by support and selection of an already enumerated loader. They establish
neither an active public URL nor a way to force an unresponsive IO board
into that state. The old site serves the same DriveAll bundle names.
The public support contact in both io.vision and IO Hub is
[IO VK](https://vk.com/io_vk). No link was fabricated or tested on a device.

The [SONiX pin note](https://www.sonix.com.tw/download/file?9eeed4bbf3e44e14913c77bc13ea0993=#page=35)
describes the reset-time BOOT condition. After that point, all 12
applications have a GPIO initialization routine writing 0x0008 to
GPIO1_DIR (0x40038008). This configures P1.3 as a GPIO output per
[sections 5.6 and DIR3](https://www.sonix.com.tw/download/file?9eeed4bbf3e44e14913c77bc13ea0993=#page=151).
An enabled peripheral can override the direction. This check establishes
neither voltage nor wiring. Never assume a contact can safely be held
to ground through startup. Do not equate JP11 on the evaluation kit with
an IO keyboard pad or assume a Hall switch directly drives BOOT.

Local evidence under the same io-recovery-20261215 folder:

- hub-assets.json records script names, sizes, hashes and translation counts.
- gpio.py and gpio.json cover the 12 pinned application images. The replay
  starts at the port initialization routine with simulated GPIO memory,
  tests both initial DIR masks 0 and 0xFFFF, and stops before its first
  subroutine call. It does not execute reset, ROM or all subsequent setup.
  Among direct literal references to the pending byte, the matched bit-4
  set sequence occurs once per image in the USB callback. This is a bounded
  instruction-pattern check. Other code paths cannot be excluded.

The missing evidence is the official recovery link or utility and the
per-revision procedure for entering the loader without a running application.
If a service contact is needed, obtain a marked photograph for the exact
PCB and an explicit procedure from IO, including how to identify the USB
loader before any programming. No repeatable emergency recovery yet.

### Standalone installer feasibility, offline identity check

A single Rust executable could carry a vetted modified image and its
matching official recovery image. There is no deployable custom image
yet. The prior travel observer ran in a host emulator. It did not supply
a USB transmitter running on an IO keyboard.

Across all 66 unordered pairs of the 12 SHA-256 checked catalog HEX files,
22 pairs matched on the four USB identity bytes at 0x9004, six still
matched after adding the two version bytes at 0x9008. The catalog product
string occurs once in each corresponding application. Including that string
with ID and version separated these 12 files. This is a package check only.
A live device has not been shown to expose a unique hardware revision.
Do not infer board compatibility from an image name or bootloader version.

For a first bench build, bind one exact board to approved image hashes,
verify identity and version before erase, and refuse ambiguous selection.
Use offline fault tests at every phase. IO Hub's own qk path checks the
returned sum before FINISH. A matching sum cannot establish that the new
image starts or exposes USB. Require post-restart identity, typing, depth
and release checks. Test returning to stock independently from the main
application on a spare matching board before offering an installer. A
bundled factory file cannot restore a device that the PC can no longer reach.
