# Redragon Fizz Magnetic+ BR recovery investigation, 2026-12-17

[Issue #20](https://github.com/PashOK7/HallJoy/issues/20) concerns a 63-key
ABNT2 K617RGB-MP-PT, AmberMag. The owner reports a transition from
`2E3C:C365` to persistent `2E3C:2F00` after an SDK bootloader request.
They report no subsequent host erase or write. The IAP identity is
`W669,34,KB,FR,7153BRHEXYXCPARGB,V3.17.03`.

**Disposition.** No verified non-writing return to application mode or
publicly downloadable matching recovery package found. The exact YBY351
firmware remains unavailable for comparison. No device was accessed or
flashed. No installer or updater was launched. No support status changes.
HallJoy's normal W669 reader targets C365. The BR factory map describes
key positions and cannot restore the firmware.

## Exact product and distribution

- [Redragon Brasil product page](https://novo.redragon.com.br/produto/fizz-magnetic60)
  identifies K617RGB-MP-PT, EAN 6950376736932. The linked V2.06.04 (V1)
  ZIP SHA-256 is `baa14947d7c9c2673bd11c69a21d04b82b59c1e61381f7b783984dbd884e8694`.
  Installer SHA-256 is `b09185f65a4b0b6433e175d74c1cd923c02d4a5f7ca0ac8d9e7e00c5d580bb61`.
  Offline extraction confirms the empty UpdateFirmware directory. The SDK
  identifies M484 YBY351 and the BR HID name. No BR firmware file was
  found. The exact .bin filename was absent as ASCII, UTF-16LE and UTF-16BE
  in both executables. Online firmware check and download strings suggest a
  separate delivery route. Availability for this SKU is unverified.
- [iLLumiPC key map](https://www.illumipc.com/config/keys/7153BRHEXYXCPARGB.json)
  SHA-256 `e0d9486fb36c93faec8419b325d8fb5a93c9604b3c6c3aa872e4273e00aadcc8`
  matches the issue. [Web client](https://www.illumipc.com/app.js) SHA-256
  `ad660a7c0dbc9da69c4a71e8d8e8bd23f5b60235f307a023b3383a1c9cc5e0e2`.
  K617RGB-MP (PT) is present in the device list. The separate firmware
  catalog contained 40 records with 39 filenames and no YBY351 or
  7153BR/US image. The client can report alreadyLatestVersion when no
  catalog entry matches. Its factory reset and bootloader entry are
  separate application functions. No verified IAP exit was found there.

## Offline comparison

These public [iLLumiPC](https://www.illumipc.com/) packages are comparison
data only. None is a recovery candidate for this keyboard.

| Board | W669 family | App | Archive SHA-256 |
| --- | --- | --- | --- |
| YBY302 | FR | 3.13.05 | `8000f9349bc91fb5d9650b0f2e8243c5dfc66e1c0ec83964dad562dcdb98853c` |
| QZ031 | FR | 2.05.02 | `bebbb698a867a9ff207be7eb1fc3a483b0a4ebd5b8ca613ba606b78b66f0582e` |
| GD284 | SI | 3.17.05 | `05ec23984aeec318e9e8374c08ae6ddbd8472d12c18c95fd51a072330a3cc0f7` |
| GD285 | SI | 3.17.08 | `b3a8a1ce180884491a2ec473a2bdfa79fc3b8f083066df0b0dd1ab9f22605309` |
| GD342 | SP | 3.20.06 | `ca500e94ba939aa11f971880a10d03c0b0c4799c1117307aa8817cc9e6c2c476` |

The first 16 KiB are byte-identical across the four 3.x images
(SHA-256 `e848f44097288f13121d9d3318aa2f19d49c986918d4e8ad0dc2623b1b356552`).
The same boot region also appears in the prior GD278 SI 3.14.30 sample.
QZ031 uses a different boot build. Shared boot code does not establish
application or matrix compatibility.

1. Static Thumb analysis traced the application bootloader request to a
   flash page erase followed by processor reset. The targeted region
   contains a word checked at startup before application handoff. This
   explains how bootloader entry alone could persist across power loss
   even without a host firmware transfer.
2. In the inspected IAP HID dispatcher only identification and update
   operations were found. The update completion path resets the processor.
   A reset alone does not reconstruct missing application metadata.
3. The identity reply reads a separate WIT-INF copy. It substitutes
   `34` (3.x samples) or `33` (QZ031) for the stored second field `01`.
   A valid-looking version string proves neither integrity nor bootability.
4. Offline Unicorn checks ran the five application entry handlers with
   peripheral calls stubbed and stopped before hardware reset. A synthetic
   identity copy was populated from each image. The model cleared only
   the final 512 bytes of the application metadata area to represent loss
   of the checked word. This is not a measurement of erase granularity.
   All five passed the two initial checks before the change, then took the
   IAP branch while returning the same identification data. A separate
   test with just YBY302 boot code and a synthetic BR identity reproduced
   the reporter's string without application code. This is a feasibility
   demonstration only. The contents of the reporter's device are unknown.

## Follow-up

Use the [Brazilian support form](https://solid.movidesk.com/form/7252/)
linked by the product page. Request a vendor-approved recovery tool that
recognizes 2E3C:2F00 for YBY351, 7153BRHEXYXCPARGB, 63-key ABNT2, with
the exact IAP string. Ask for explicit confirmation of compatibility and
recovery procedure. Avoid the 61-key US firmware, unrelated W669 images
and speculative writes. The vendor may have a service-only option.

Local evidence and offline checks are under
`.local/research/redragon-k617br-20261217/`. No GitHub reply posted.
