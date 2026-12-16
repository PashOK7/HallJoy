# NuPhy HE stock analog cadence, 2026-12-08

## User evidence

The Discord report concerns one Air75 HE unit. It reports roughly 30 ms
between the two travel updates in a two-key chord, about 300 ms from first
to last update for ten held keys, and 162 analog misses out of 270 digital
presses (60%) in 27 short ten-key chords. An additional Field75 HE video
is a qualitative report. No original timing capture, exact firmware
version or device log accompanied the screenshots. These numbers measure
arrival spacing or misses, with no end-to-end single-key latency result.

## Stock firmware comparison

Local research packages are under `.local/research/nuphy-air75he-20261208/`.
The packages came from the [Air75 HE](https://github.com/LOVECHEN/nuphy-firmware/releases/tag/official-air75-he),
[Air60 HE](https://github.com/LOVECHEN/nuphy-firmware/releases/tag/official-air60-he)
and [Field75 HE](https://github.com/LOVECHEN/nuphy-firmware/releases/tag/official-field75-he)
mirrors of NuPhyIO packages. Archive SHA-256 values were checked against
GitHub's asset digests. Capstone Thumb disassembly used the Cortex-M vector
table and reset stub to establish base `0x08005000` for the tested Air images.

| Image | BIN SHA-256 | Minimum A0 interval check | One-key A0 producer |
| --- | --- | --- | --- |
| Air75 HE v110 | `c23f04663a973ef5accf6866f80181d7af992e88c93ea7c2fa0ee213228c06e8` | `0800D69E`, 30 ticks, helper `0800901C` | `0800EE94` |
| Air75 HE v113 | `6bd268e35af65527e3cc1cbe3e677927ac8f8b35120f970c66c9c297e4aca4b9` | `0800F1A2`, 30 ticks, helper `08009094` | `080109B4` |
| Air60 HE v120 | `072d9ed2d15f169d5baac1f339feb57b84019e492a3c35d963c836104910a78b` | `0800D902`, 20 ticks, helper `080090C4` | `0800EF04` |

The Air75 sender advances one position during the initial scan or emits
the first changed position, then returns. It uses a single pending report
flag. A key movement can end before the scheduler samples that position
again. The elapsed-time helpers use a 16-bit counter advanced by IRQ 54
at `08008F9C` (v110), `08009014` (v113), and `08009030` (Air60).
The Air60 v120 timer setup at `08005AD0` uses the same prescaler (215)
and autoreload (999) as Air75 v113 at `08005B04`. At the cadence observed
on Air75 this predicts about 30 ms/report on Air75 and about 20 ms/report
on Air60. Air60's wall-clock cadence was not measured here.

NuPhy's [firmware announcement](https://www.reddit.com/r/NuPhy/comments/1yfrsvz/xbox_controller_emulation_is_now_available_for/)
lists hardware XInput for Air75 HE v1.1.3 and Field75 HE V2 v1.1.2.
Air75 v113 retains the A0 timer gate. Any faster onboard gamepad reports
are a separate path from exposing arbitrary per-key depth to HallJoy or
MIDI. Field75 HE v211 and Field75 HE V2 v112 were acquired for comparison.
Their A0 cadence is not established by this static Air-family check.

## One or two keys

A bounded Unicorn replay executed the firmware scheduling and elapsed-tick
functions of Air75 HE v113 (entry `0800F188`) and Air60 HE v120 (entry
`0800D8DC`). The session begins after its initial scan with debug reporting
enabled. Synthetic depth values are injected for physical positions 2 and
5. The A0 writer is intercepted with a USB-ready assumption and timer
ticks are supplied by the test. This measures scheduler decisions only.
Sensor filtering, USB transfers and virtual controller output are outside
the replay. The local script is `replay-small-chords.py` beside the packages.

| Input after a scheduling opportunity at tick zero | Air75 HE v113 | Air60 HE v120 |
| --- | --- | --- |
| One held press, released just after the first eligible update | Press at tick 30, release at 60 | Press at tick 20, release at 40 |
| Two held presses starting together | First at tick 30, second at 60 | First at tick 20, second at 40 |
| One short tap wholly between updates | No event | No event |
| Two short taps that release before the second update | Only the first press and its release | Only the first press and its release |
| Earlier physical position changes every update while the later key is held | Later key is reached on the second update | Earlier position receives all four observed updates |

Air75 advances its search from the previously reported position. Air60
v120 restarts at a fixed physical index on every changed-key scan, so
repeated changes can postpone another key even in a two-key combination.
With just one key, a change can wait for the next eligible update. These
effects apply to analog travel. The reported roughly 30 ms between two
Air75 updates is separate from digital key-down timing. The short-tap
replay shows how a press can disappear, with no measured miss rate for
one- or two-key play.

## HallJoy decoding and measurement

Windows reads and publishes the A0 event as it arrives without an
intentional delay per key in the [HID loop](../../src/HallJoyProject/HallJoy/proven_hid_stream.h).
The shared [NuPhy Rust decoder](../../src/HallJoyRust/src/nuphy.rs) was
updated for wired Air75 HE 19F5:6120. Windows and Linux now use the
calibrated depth in bytes 6–7 and the nonzero full-travel value in
bytes 14–15. The fallback is the reviewed 330-count scale when the
maximum is absent or zero. The decoder publishes zero on a true release.
Air60 HE 19F5:FEE0 keeps its existing field and scale. The wire scheduler
is independent of the depth decoder.

Parsed 99 complete A0 reports from the
[public Air75 HE capture](https://github.com/AnalogSense/universal-analog-plugin/issues/31#issuecomment-4100284940).
Each report has 330 in bytes 14–15. The calibrated travel field at 6–7
runs from 0 to 330, and the compatibility field at 4–5 from 7 to 1600.
The capture's release carries travel 0 and compatibility value 7.
Both fields reach their respective full scale in the same captured frame,
so this capture alone does not reproduce the reported early saturation.
[PadForge's field analysis](https://github.com/hifihedgehog/PadForge/blob/v6.1.0/PadForge.Engine/Common/AnalogKeyboard/Routes/NuPhyRoutes.cs)
agrees on the calibrated travel field. The Rust and Windows production
checks cover full travel, per-report scaling and release with nonzero
legacy travel. The Windows test also exercises release while another key
remains active.

To separate slow production from host-side losses, the useful hardware
comparison is an independent timestamped A0 chord capture with firmware
and USB identity, matched against digital down/up counts, followed by
HallJoy or virtual-output timing on the same chord. Repeat a held and a
short chord. A MIDI test may measure note timing separately. A common A0
packet type alone does not establish a common limit across NuPhy,
MADLIONS or Freewolf.

The Windows working build passed the linked NuPhy publication test and
was installed at `build/bin/Release/x64/HallJoy.exe` (SHA-256 `7780bf6e42534cf2938a9a07310cb72f66cdf39220772f27c3cc43416be397e0`).
The three focused Rust tests and a Linux-target input backend compile
check passed. No physical timing test or firmware flash was performed.
The support classifications remain as recorded before this fix.

## Custom firmware and recovery

The Air75 HE v110/v113 and Air60 HE v120 packages contain Cortex-M
application images based at `0x08005000`. This indicates an application
region separate from the start of flash. It does not establish that a
modified image is accepted by the updater or that USB recovery survives
a failed flash. NuPhy directs both HE models to
[NuPhyIO](https://nuphy.com/pages/firmware). The
[mirrored Air75 HE v107 changelog](https://github.com/LOVECHEN/nuphy-firmware/releases/tag/official-air75-he)
describes holding Esc at power-on with the configurator open to trigger
official recovery.

The saved [Air75 HE community firmware discussion](https://www.reddit.com/r/NuPhy/comments/1y95vqb/i_made_an_opensource_firmware_for_the_air75_he/)
includes the author's follow-up about short gamepad testing, rollback
from the Firmware tab, and recovery of an early build through board
pads. The [web configurator](https://75he.androetto.dev/) was subsequently
available and its frontend links to
[androettop/open-air75he](https://github.com/androettop/open-air75he).
The GPL-3.0-or-later Rust project has a
[v1.8.0 binary release](https://github.com/androettop/open-air75he/releases/tag/v1.8.0)
and documents browser installation and rollback on Air75 HE.
The custom application's Esc safe mode disables gamepad, macros and
routines, while the
[recovery guide](https://github.com/androettop/open-air75he/blob/v1.8.0/docs/RECOVERY.md)
documents separate bootloader recovery.

The released firmware offers onboard HID/XInput and
[GET_DEPTH](https://github.com/androettop/open-air75he/blob/v1.8.0/docs/CONFIG_PROTOCOL.md)
for polling up to 30 calibrated key depths per reply, expressed in
thousandths of full travel. Its report protocol differs from stock A0.
Installation, rollback, and analog cadence have not been tested on hardware
here. This firmware targets Air75 HE only.

The stock scheduler is a candidate for a build-specific timing change.
Lowering the interval still leaves one pending report slot. A higher
rate or a batched protocol needs hardware checks for short and held
chords, releases, and normal USB keyboard operation. Confirm USB
installation and rollback on a spare unit of the exact revision before
offering an optional firmware. No firmware was modified or flashed.

## HallJoy support for open-air75he

The added Windows and Linux source targets wired NuPhy Air75 HE ANSI
`19F5:6120`, USB product `Air75 HE (open-air75he)`, MI_01 with collection
`FF60:0061` and 64-byte unnumbered input/output. This separates custom
firmware from stock, keyboard/media/gamepad interfaces, and bootloader
`19F5:6F10`. The app confirms protocol v3 with read-only GET_INFO and
requires a complete round of GET_DEPTH (30 + 30 + 24 positions) to publish
and select the layout. Reply opcode, page position, page length and travel
range are validated. Name and report caps are rechecked on open. Release
version, onboard modes, reported metadata counts and firmware assignments
do not gate independent physical depths.

The [reviewed source](https://github.com/androettop/open-air75he/tree/2559d9a67ca6c602bf111f9aad2c8957bee120b4)
is v1.8.0. Release asset digest is
`b7f1703215fb51d4db20d7d6d60dce7f4a99bd84526e5b489647ad989325eda6` as
reported by GitHub. All 84 decoder positions match the upstream factory
matrix and the augmented HallJoy preset (the former 83-key preset
omitted Print Screen). The upstream keymap SHA-256 is
`93556e7ec458f7200959d9b36c68ecc47ec403e2ddd0c5526250d3b795cd5697`.
The physical Fn position uses HallJoy's Fn action. Firmware remaps affect
normal typing but depth indexing and HallJoy's bindings use physical keys.

The firmware's internal travel runs from 0 to 250 after its sensor
filter and dead zone. It exports that value multiplied by four, including
zero on release, so HallJoy normalizes the exported value with no further
integer quantization. One complete round can contain keys on all pages.
Pages are read serially and can reflect different MCU scan instants.
Incomplete rounds publish no partial state and session loss clears held
values before recovery. Polling is independent of ordinary typing and
does not send any mute, calibration, mode, bootloader or save command.
Exit, disconnect and crash need no firmware stop command. The source and
software replay establish command behavior and output cleanup, not
physical HID latency, missed-tap rate, or concurrent configurator behavior.
The onboard gamepad remains controlled by firmware settings. No new
firmware image is distributed with HallJoy.

On 2026-12-09, Discord tester tvvoty confirmed that analog reporting works
on their Air75 HE in the Windows HallJoy test build with open-air75he.
The result covers the wired Air75 HE ANSI custom-firmware route. Linux
shares the Rust decoder and has software coverage. The stock A0 route
remains available with the cadence limits described above. Air60 HE and
other NuPhy models are outside this firmware confirmation.

On 2026-12-09, Google Sheets Main!C614 was updated from Supported to
Supported with custom firmware. Live readback verified NuPhy Air75 HE,
the original dropdown, matching green base and effective colors in B:C,
and unchanged neighboring values. The supported-layout check passed
for all 103 entries using the compiled catalog and the live Sheet.
The notice catalog check passed for all 288 yellow entries.
The current working Windows EXE passed all 39 linked tester cases,
including 84-key ANSI autoselection, simultaneous travel, release and
cleanup after a failed page. EXE SHA-256:
`90ab06e492042b4057e9e0b1816d3398ea5613a9ac7cbd98250eae2dac476c9a`.

The focused Rust transport replay passed for simultaneous travel, shallow
input, independent release and cleanup after a failed page. Both headless
and desktop Linux target checks passed. The Windows release candidate
passed the NuPhy stock check, full catalog check and all 38 linked tester
cases (candidate SHA-256
`f40fac4b995b68a0add43d0f247f332823fc1d9a852fc602143051f1c4a2f4e1`).
The expanded native suite currently stops at existing HERO84 static
assertions. The gamepad-only release packaging step reports the existing
MIDI settings string, so development delivery uses the standard Rust
working-build script with the same linked tester gate.

The installed Rust working build passed all 38 linked tester cases and
the overlay checks. Its SHA-256 is `4fbcb06ef127ebf5b920e348a42d7de60e79e9af5d895a4b8e7d6636cef35259`.
The standard publisher replaced `build/bin/Release/x64/HallJoy.exe`
and restored the previously running window.
