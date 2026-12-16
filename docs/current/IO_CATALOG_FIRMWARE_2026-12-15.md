# IO magnetic keyboards, 2026-12-15

Follow-up to [September](IO_CATALOG_FIRMWARE_2026-09-30.md) and
[October](IO_PWNAGE_RECHECK_2026-10-02.md). Public catalog review and
offline firmware tests only. No device I/O, flashing, HallJoy runtime
changes or public support decisions.

## Inventory and acquisition

The former web.io.vision/update.json and the previous direct 68 BL and 84
Black HEX URLs now returned HTTP 404. [IO Hub](https://web.io.vision/)
served index-n9Uy7EMo.js, BwQslLVK.js, B9HI14p7.js and B33-gCxG.js.
The [DriveAll IO client](https://io.driveall.cn/) served
layout-classic-1Khcy25-.js with 41 IO keyboard definitions including 22
magnetic entries counting colors and transports. IO Hub also lists a
Type 68 Magnetic Pro BL on 0256. These are configuration records, not a
count of released models. [IO's download folder](https://disk.yandex.ru/d/3s8_z8ttXK438w)
still lists keyboard folders for SXT and the Typex mechanical family.

The [IO USB index](https://cp.driveall.cn/api/device/firmware/index?supplier_name=io&connect_type=USB)
returned 35 rows. All 12 magnetic URLs matched the model queries and
were downloaded as distinct Intel HEX images. New here means newly
located since the previous check, not necessarily newly built.
No claim of the latest factory version on any given hardware unit.

| Family | USB PID under 0C45 | Reviewed versions for both colors | Scan / command group / serializer in newest image |
|---|---|---|---|
| Type 68 Magnetic | 0256 | 1.37, 1.51 | 3AE8 / DA9A / BF0 |
| Type 84 Magnetic | 80D6 | 1.17, 1.20 | 3AAC / DAF2 / BF0 |
| Type 68 Magnetic Pro Wireless | 80C9 | 1.27 | 4810 / EAEE / BFC |
| Type 84 Magnetic Pro Wireless | 80D6 | 1.27 | BL 4800 / EA7C / BF8, WH 4814 / EA98 / BF8 |

[IO announced both Pro models at retail](https://t.me/io_tme/390).
Additional Pro identities 0256/80CA (68) and 80D9 (84) did not yield
matching named packages. The shared 2.4 GHz receiver uses FEFE.
The radio index requires manufacturer and product identifiers. Rechecks
with 7/35 (68) and 7/34 (84) from the respective Pro images at 900C,
using the board and receiver PIDs, returned empty results. No separate
radio firmware was established. The USB component tests do not model RF.

- [Type 84 Magnetic Sakura](https://t.me/io_tme/454) and
  [Ghost](https://t.me/io_tme/456) are announced special editions.
  Both appear in IO Hub, as does FE. Amour appears in DriveAll only.
  All four share 80D6. Type 105 Magnetic (8007) and Typex Magnetic
  Black / White (80D7) appear in both clients. No matching USB images
  were found for these six names. Their output remains unknown. Do not
  substitute a same-PID image. No retail confirmation claimed for FE,
  Amour, Type 105 Magnetic or Typex Magnetic.
- [M79 and M95](https://t.me/io_tme/466) are marketed as membrane boards.
  No evidence of USB travel output was found for them.
- [IO Hub update](https://t.me/io_tme/469) includes DKS and Snap Tap
  editing. In B9HI14p7.js, he.telemetry starts simulation for the older
  protocol. The newer batched status getter appears in frameVersion 1
  calibration. See [SDK](https://docs.driveall.cn/keyboard/performance.html).
  Client support alone cannot establish that a given device implements it.

## Component results

Adapted the [previous Type 84 test](../firmware/io-type84-magnetic/DEEP_REVERSE.md)
to each image. All 12 dispatchers processed 66 and 67 and toggled the
simulation flag. In the 6x branch only 64 through 67 were handled. With
simulation on, 60 and 68 with two synthetic slots returned the input bytes
with header 55 instead of AA. There was no measured status payload.

Each scanner ran against synthetic endpoints 2200/1900 with an identity
ADC filter stub. Normal key processing was stubbed and its entry counted.
The original travel calculation and serializer ran. Matrix position 0
at ADC 2100 yielded travel 93 and report key 0. Position 1 at ADC 2000
yielded travel 167 (182 on 68 Pro) and report key 32 on 68 or 16 on 84.
Position 0 at ADC 2150 then changed to travel 43 without any serializer
call. The next scan of position 1 still serialized that key. All four
steps reached the normal processing stub. Travel numbers are internal
units. The traces demonstrate missing independent updates on this path,
not physical timing, typing coexistence, full release or USB packet loss.
They do not rule out undocumented routes. No calibration writes proposed.

Local evidence under `.local/research/io-20261215/` includes catalog.json,
model requests, radio-urls.json, both web clients, HEX files, SHA256.txt,
and replay.json with source URLs, addresses, hashes and traces. Each
trace row records position, injected ADC, computed travel, serializer key
arguments and normal processing call count. Reproduce from HallJoy-main
with `python .local/research/io-20261215/replay.py` (IntelHex, Capstone,
Unicorn). Replay JSON SHA-256 on this machine was
`15c5d703282a1831c1e408f9b2b64e849fdf3f7c113268ef43556722d733fc01`.
Vendor files remain local. Twelve reproduced counterexamples do not
qualify these protocols for independent multi-key input.

## Follow-up — simultaneous typing, travel and recovery

Scope: both colors of 68 v1.51, 84 v1.20 and 68/84 Pro v1.27 above.
Local reproduction from HallJoy-main:
`python .local/research/io-deep-20261215/deep.py`.
The harness verifies the original replay and HEX hashes, executes both RAM
scatter initializers and uses the initialized GET callback pointer. Recorded
`results.json` SHA-256 is
`2cdd5ae9cfa41022dbd7c49500a69a6e2271684ff117488da30f31152e4672ed`.

- With simulation off and on, ran vendor requests 11–18, 1C, 32, 60 and
  68 (hex, byte 2 = 4, remaining bytes zero). Changing the ADC and both
  per-position travel arrays from 20 to 190 produced identical replies
  within each mode. Memory hooks observed no reads of those arrays.
  The 66 branch sets a flag. Its body has no per-key selection parameter.
- Called the initialized feature GET routine directly for IDs 0–255
  under both fills. Only 0 and 2 succeeded, returning the same seeded
  64-byte buffer. This checks the callback, not all USB interfaces or
  all possible writers to that buffer. No physical USB or radio test.
- With artificial endpoints 2200/1900, the same four samples as above
  reached the normal processing stub in ordinary and simulation modes.
  Forcing only the calibration flag blocked that path on all four.
  No calibration commands were sent. The normal processing stub and
  identity ADC filter do not establish end-to-end typing behavior.
- Normal mode produced positive depths on all non-sentinel scanner
  positions (68, 74, 90, 90 respectively per color, including possible
  reserved positions). A synthetic fast return from 2100 to 2200 took
  the rest branch at scanner + 0x16A and left the old depth in RAM on
  all 644 trials, with the key-state bitmap clear. This is a scanner
  component result, not evidence that real stock typing sticks.
- An external observer used the calculated value for a processed key
  and zero on this rest path. On 84 v1.20 the two-key observer went
  (93,0) → (93,167) → (43,167) → (0,167) → (0,0). RAM alone ended at
  (43,167). Other state paths and actual calibration need validation.
  For custom firmware, capture independent travel plus explicit releases
  alongside normal processing. Publish completed snapshots with sequence
  and page numbers outside scanning, leaving normal HID reports intact.
  This observer does not patch code or implement a USB transmitter.

### Reset and firmware replacement

All eight images map scanner data to slot 106. Base tables 9600/BA00
contain 02 00 4C 00 (Delete), secondary tables B000/BC00 contain
0D 00 00 01 (FUNC 1). The [function table](https://docs.driveall.cn/keyboard/characters.html)
indicates a long press, consistent with holding Fn + Delete on factory
bindings. No duration or physical test confirmed. The
[device API](https://docs.driveall.cn/keyboard/device-info.html) describes
a settings reset and options to erase calibration. It does not document
image restoration. Do not treat this as emergency boot entry.

The HEX packages name HFD8KCZ700 and contain a contiguous first segment
starting at zero plus 55 55 AA AA at 0x7DFFC. All have isBootUpdate=false.
DriveAll's explicit switch-to-boot and reconnect branch is conditional
on that flag. Its absence does not prove that there is no bootloader.
IO Hub has translated prompts to select a USB bootloader and the same
model/color after an interruption. Text alone does not establish that
this workflow is enabled for these boards. No verified forced entry
with a broken application, automatic factory-image fallback, or acceptance
of modified images was established. Before testing any modified image,
obtain a revision-specific recovery procedure independent of the application,
a matching stock image and a spare board for a stock recovery rehearsal.

[Boot and stock recovery follow-up](IO_BOOT_RECOVERY_2026-12-15.md)
traces the actual HEX update path to the separate SONiX loader in all
12 images. Forced entry on IO hardware and stock recovery remain untested.
