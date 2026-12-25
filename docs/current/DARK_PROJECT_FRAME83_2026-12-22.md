# Dark Project Frame 83 Grim and Fable — 2026-12-22

**No usable analog found** over wired USB on stock 1.19 and 1.21.
HallJoy should not enter calibration to acquire live input. No runtime, notice,
README or release change. No commands were sent to a keyboard.

## Identification

The Grim support report (HallJoy 1.7.0.0, 2026-12-18T11:03:58Z,
SHA-256 `d6d9dedd3664785c0bd87dd958d5aea4442c3af7fb39aa8dde48883fbc94fac2`)
shows USB 0C45:80F4, interfaces 00–03, metadata only. The installed firmware
version is unknown. The [product page](https://www.darkproject.ru/products/FR-83-WR-MG-01)
describes the wired magnetic keyboard. The [Hub](https://hub.darkproject.ru/)
snapshot from Dec 14 (ru.js SHA-256 `5b165bf72bd18b67f35a6524c9a77fcba9e662611aa1ce3239a49019ee26fa00`)
matches both exact USB product strings on this ID, SONiX SN34F280, shared KLE,
encoder slots 13/14. Keep separate from ALU87B Gamma and other Frame variants.

The [vendor USB index](https://cp.driveall.cn/api/device/firmware/index?supplier_name=darkprojectru&connect_type=USB)
listed four DP26103 HK8302MG images. Each version's contiguous application
segment differs between Grim and Fable only in the padded product string.
This comparison does not imply interchangeable update packages.

## Offline findings

| Version | Scan entry | Command dispatch | Simulation flag |
| --- | --- | --- | --- |
| 1.19 | 0x5898 | 0x15DB0 | 0x2000061C |
| 1.21 | 0x57A4 | 0x15CC0 | 0x20000630 |

- Replayed scan and command functions from each image with synthetic SRAM.
  Excluded sentinel 125 and encoder positions. Checked press and release for
  all 83 positions per mode, then interleaved slots 34 and 35. In normal
  and simulation scans depth changed (170, 214, 193, 0, 0 on synthetic inputs)
  and the key handler was reached. Neither mode queued a sensor packet.
  These numbers are internal test values, not the physical scale or precision.
- Commands 66/67 hex toggle a flag. The scanner did not read it in the replay.
  60/68 hex echoed the request with the response prefix. Sampled 10–18 and
  1C hex replies were unchanged through the two-key sequence.
- On 1.21 the branch at 0x58F0 gates the 0x594C call to 0x1A00 on calibration.
  With 64 hex active the scan queued 55 FB, slot at byte 2 and a changing
  little-endian ADC at bytes 8–9. The 0x596C gate skipped normal handler
  0xBE00. Exit 65 hex called the save routine (0x30D0 on 1.21).
  Intercepts on all four images recorded requests at 0x8400, 0x8500 and
  0x8600 for 256, 256 and 128 bytes respectively. No real flash write tested.
- This is a branch replay with filter bypass, normal handler and flash calls
  intercepted, and immediate draining of the pending flag. It tests through
  the queue, not physical delivery. No inference about actual USB timing,
  physical range, missed releases, host concurrency or recovery after a crash.
  No exhaustive claim about undocumented command variants.

Local bundle in `.local/research/darkproject-frame83-20261222/` includes the
index, HEX files, replay.py (IntelHex, Capstone, Unicorn), results.json and
assessment.json with SHA-256 pins. Run replay.py with Python and compare the
parsed JSON against results.json. Run `python -B tools/firmware_behavior.py
.local/research/darkproject-frame83-20261222/assessment.json` from the repo.
Execution passed, suitability verdict `NO_SELECTED_PATH`. Revisit if a newer
image changes the sensor gate or vendor software demonstrates live travel
outside calibration while typing. A second ordinary identification log alone
would not resolve the missing data path.

## Compatibility sync

On 2026-12-22 both entries were absent. Added Main!A209:C210 (Fable, Grim)
in alphabetical order with red `No usable analog found` and validated dropdowns.
Readback confirmed all 683 model/status pairs, unchanged adjacent rows,
column widths and conditional rule logic. The presentation audit also repaired
the existing K556RGB-M model cell's base color to match its effective yellow
(B678 before insertion, B680 after). Its status was unchanged.
Full structure and presentation passed for 155 blocks, live notice check
passed for 287 models. Snapshots and plan retained with the local bundle.
