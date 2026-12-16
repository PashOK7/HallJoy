> 2026-09-21 follow-up: K6 HE ANSI, Q2 HE ANSI and Q4 HE ANSI are now implemented with custom FAR firmware, distinct Fn2 and generated transport maps. Catalog now has 39 variants (37 generated plus the two preserved arrays). The old second-Fn blocker below remains historical for these three variants; K6 ISO / Q2 HE 8K / Q0 remain unfinished. See [record](KNOWN_PROTOCOL_ADDITIONS_2026-09-21.md).

# Keychron catalog and compound keys — 2026-09-09

Owner approved compound-key support during the request to remove Imported from
display names and import the remaining available Keychron layouts. No analogue
protocol changes, firmware flashing, HID discovery or user-settings migration.
Backup: `.local/backups/keychron-catalog-20260909/` (source and previous EXE).

## Implemented catalog: 36 variants

| Family | Variants |
| --- | --- |
| K2 HE, K3 HE, K4 HE, K8 HE | ANSI, ISO, JIS each |
| K10 HE | ANSI, ISO |
| Q1 HE, Q3 HE, Q5 HE, Q6 HE | ANSI, ISO, JIS each |
| Q12 HE | ANSI, ISO |
| Q1 HE 8K, Q3 HE 8K | ANSI, ISO, JIS each |
| Q5 HE 8K, Q6 HE 8K | ANSI each |

Two previously shipped K4/Q1 ANSI arrays retain their storage identities. Thirty-four
new arrays, preset registry and first-run identities are generated together by
`tools/build_keychron_layouts.py`. UI uses display names without Imported. No
renaming/removal of user files; saved references, user edits and catalog indices
of existing presets are preserved. Exact first-run matching uses VID/PID, usage
page/usage and the complete matrix dimensions; saved/manual selection still wins.

## Source and reproducibility

- Launcher flat JSON: `https://launcher.keychron.com/static/device/{vpid}/json/v3.json`.
- Original download index:
  https://www.keychron.com/pages/firmware-and-json-files-of-the-keychron-he-series-keyboards
- QMK commits: `bc56b3c611dcc1a8ed9a2acb8bdc4da5e1a80c27` and
  `9ada9b7baecb9591c469b9b068146ac5891a480a` (official Keychron/qmk_firmware).
- Eleven factory tables extracted from official K3 HE / HE 8K firmware, not
  copied from similarly named ordinary HE boards. Different matrix dimensions
  and several moved matrix positions were found. `keychron_firmware_keymap.py`
  pins every image hash and table offset; validates product identity, base-table
  anchor, every occupied key, every empty matrix cell and unknown actions.
  QMK keycodes: `KC_AUDIO_MUTE=0x00A8`, `QK_MOMENTARY=0x5220`,
  `QK_UNDERGLOW_MODE_NEXT=0x7821`, verified against pinned `quantum/keycodes.h`.
- Source JSON/C and the eleven images plus manufacturer metadata (including
  original download URLs) are retained in `docs/research/keychron-catalog-sources/`.
  `sources.json` is the original ZIP-download manifest; its `.local` paths describe
  the download stage, not the inputs used by the offline generator.
- Per-layout `docs/exports/keychron-he/*-review.json` records all source hashes,
  coordinates, original key actions, exclusions and physical-code overrides.
  Generated UTF-16 INIs are offline exports, not extra copies in the user's folder.
- QMK source code and downloaded JavaScript/firmware are never executed.
  Knob push actions are excluded, not misrepresented as keyboard HID mute keys.
  Fn/RGB/assistant/OEM keys use existing HallJoy physical-code conventions;
  this is not a claim of hardware testing of each custom firmware.

Reproduce without network or devices:

```powershell
py tools/build_keychron_layouts.py --check
py -m unittest discover -s tools/tests -p test_layout_import.py
py -m unittest discover -s tools/tests -p test_keychron_catalog.py
py -m unittest discover -s tools/tests -p test_compound_overlay.py
```

`--update` is an explicit maintainer regeneration operation, after backup; it
snapshots existing generated contents and refuses concurrent changes before writes.
Default generation refuses overwrites. No runtime importing/downloading added.

## Compound geometry

One KeyDef, one HID, one history entry. `notchW/notchY` describe a bounding
rectangle with its bottom-left corner removed. Zero/zero is a legacy rectangle;
otherwise `0 < notchW < width` and `0 < notchY < height`. All observed ISO/JIS
Enter shapes use this outline (12 px inset, 40 px top arm at default scale).
Other polygons remain explicitly unsupported, not flattened to rectangles.

- Optional `NotchWn/NotchYn` INI fields, validated on load, atomic write validation
  and draft commit. Old files without fields remain rectangular. Invalid shapes
  cannot overwrite a good file. Older EXEs do not understand the new outline;
  do not use them to edit compound presets.
- Editor: contour fill/analogue clipping, shape-aware hit tests, grips exclude
  the absent corner; width/height resize preserves and validates the inset.
  Selected compound keys expose pixel-exact Inset and Top arm fields, using the
  existing dimension row. Shape changes participate in dirty comparison, grouped
  undo/redo, duplicate, save/discard and snapshot ownership.
- Main preview: Win32 polygon region created only on layout/shape changes, not
  on ticks. It clips the actual key HWND and its input region. Remap proximity
  uses the two real arms, not the missing corner. Labels/indicators fit the leg.
- Overlay: outline and fill share a canvas path. Geometry invalidation and the
  bounded sprite-cache key include notch dimensions. No additional timer, network
  request, frame loop or per-tick window-region allocation.

## Not finished: no invented mappings

- K6 HE ANSI/ISO, Q2 HE ANSI, Q4 HE ANSI and Q2 HE 8K ANSI: need the actual
  custom-firmware physical identity for the second Fn. Current UAP enum has one
  Fn; mapping both to it would create a collision. K6 ISO also lacks a matching
  factory source in the checked QMK branches. Owner asked for the conversion
  tool name/source; do not re-open the question of whether analogue exists.
- Q0 HE: firmware downloaded; factory table at image offset `0x20d20` found,
  including four macro keys and Fn. Need verified physical identities for the
  macro keys, rather than assuming macro actions are HID usages.
- J12 HE, J14 HE, Q16 HE 8K, C0 HE 8K: complete exact source set not found yet.
  Their presence in a store catalog is not sufficient to invent IDs or geometry.
- Additional regional 8K variants are not inferred from the ordinary HE model.
  Official page contains copied/mislabeled links; Q12 ISO was instead recovered
  from its real QMK PID and corresponding Launcher JSON. K3 JIS was discovered
  through the manufacturer API despite omission from the original page.

## Validation

Code-only: native and simulator builds; all static native audits; portable editor
math/history and per-identity matching; importer fixture/negative tests; complete
catalog source counts and unique codes; firmware tamper rejection; production
overlay JavaScript syntax and executed outline path. Windows private-desktop
tests exercise actual edit notifications, undo, scaled HWND regions, save/load,
invalid-shape save rejection, existing configuration transactions and Brand/Model.
No screenshots or visual approval claimed. Native release hash is recorded in
`build/release/SHA256SUMS.txt` after the final build.

Final native EXE: `1618566F32DA2FCDFAC83E9E54294EF6630441A8980AB593EDD6109C52F34F91`.
Profile/event suite PASS: `HJProfileTest-64031236fd524ad8a7c00df68fb7c458`
in the Windows temporary directory. 21 Python importer/catalog/overlay tests
PASS; native and simulator builds PASS (existing ViGEm PDB warning only).

## Keychron K3 HE firmware availability (2026-12-08)

The custom-firmware label came from the built-in FAR route. The three
K3 HE entries in `keychron_far_maps.h` are FAR-only, with exact USB IDs
`3434:0E30` (ANSI), `3434:0E31` (ISO) and `3434:0E32` (JIS).
Their layouts were extracted from stock Keychron Launcher images.
The saved ANSI Launcher metadata identifies stock firmware 1.0.1.

The [AnalogSense image list](https://analogsense.org/firmware/) contains
no K3 HE build. The K3 HE target was absent from the complete GitHub tree
results checked on the Keychron QMK branches `2025q3`,
`hall_effect_playground`, `master`, `wireless_playground` and
`wls_2025q1`, and the AnalogSense QMK `master` branch. This leaves the
existing HallJoy FAR route without a publicly verified K3 HE image.

[PadForge documents stock K3 HE travel](https://padforge.org/docs/reference/analog-keyboards-internals/)
through a per-key `A9 30` USB read and reports a raw maximum of 174
from firmware analysis. HallJoy's existing legacy normalization uses
235 as its full-scale denominator, which would map a K3 HE raw value
of 174 to 74% if the stock branch were enabled without a scale change.
Both the Windows route and the shared Rust HID session currently reject
legacy replies for the three FAR-only entries. Stock support needs an
explicit per-model scale, reply validation for the requested matrix
position, and checks for early travel, simultaneous keys and release.
FAR remains available for compatible firmware. The stock path studied
here reads one key per reply. MAD60HE's four-key reads do not establish
K3 HE update rate or release latency.

The public Supported wording claims more than the verified installation
path provides. Support status and runtime admission were reviewed only.
No physical test or stock implementation change was made.

## Public firmware source coverage (2026-12-08)

For this classification, published means there is source for the exact board
and layout that can serve as the basis for a custom build. A stock binary,
Launcher JSON, a CAD package, or an AnalogSense download does not establish
that source is available.

Searched the public [Keychron QMK branches](https://github.com/Keychron/qmk_firmware/branches),
including the complete [2025q3 tree at 57e682c](https://github.com/Keychron/qmk_firmware/tree/57e682caa0a821e6de1b589e6f983f266151ab02/keyboards/keychron)
and hall_effect_playground. Keychron's [MKF repository](https://github.com/Keychron/MKF)
contains only a license. The following HallJoy catalog variants have no public
build target found. All USB IDs have VID 3434.

| Model | Catalog variants and PIDs |
| --- | --- |
| K3 HE | ANSI 0E30, ISO 0E31, JIS 0E32 |
| Q1 HE 8K | ANSI 1010, ISO 1011, JIS 1012 |
| Q3 HE 8K | ANSI 1030, ISO 1031, JIS 1032 |
| Q5 HE 8K | ANSI 1050 |
| Q6 HE 8K | ANSI 1060 |

All 11 entries above required FAR in HallJoy at the time of this source audit. The Q1, Q3, Q5 and Q6
HE without 8K have public source targets. The other catalogued K and Q HE
variants, including Q2 HE ANSI, Q4 HE ANSI and Q12 HE ANSI/ISO, have targets
in 2025q3. This inventory does not verify that those targets reproduce the
latest Launcher binaries. See the [Q3 HE 1.3.0 source request](https://github.com/Keychron/qmk_firmware/issues/542)
and the [K10 HE ISO version discussion](https://github.com/Keychron/qmk_firmware/issues/551).

Related exact variants outside the current HallJoy catalog are K2 HE Version 2
ISO (0E26, [source request](https://github.com/Keychron/qmk_firmware/issues/547))
and K6 HE ISO/JIS (0E61/0E62, [PadForge catalog](https://github.com/hifihedgehog/PadForge/blob/v6.1.0/PadForge.Engine/Common/AnalogKeyboard/Data/keychron.json)).
Keychron publishes the original K2 HE's targets and the K6 HE ANSI target.
The K2 HE Version 2 request reports a different PCB, so the first revision's
source is insufficient evidence for building firmware for Version 2.

Native stock HID support is a separate route. The
[stock protocol review](https://padforge.org/docs/reference/analog-keyboards-internals/#notes-by-family)
identifies a per-key reply with 16-bit travel for the HE 8K boards. The K3 HE
stock scaling alone will therefore not enable the 8K boards. No firmware was
built or flashed and no compatibility statuses were changed in this audit.

## Stock USB implementation (2026-12-08)

Exact scope is the 11 VID 3434 entries above. Windows and Linux share the
Rust format negotiation and travel decoder. The existing factory matrices
supply key position and layout selection. Each route requires the existing
FF60:0061 collection and a matching analog reply. A genuine FAR version
marker still selects FAR.

- K3 HE version 4 uses the stock 0–174 range. Raw readings below 5 are
  treated as rest. The last nonzero steps retain separate values up to
  the firmware maximum of 174.
- Q HE 8K version 5 uses both little-endian travel bytes. Use the reported
  axis maximum if the capability is advertised and yields a valid value.
  Otherwise use the Launcher 3.35 mm maximum in the unit reported by the
  keyboard. With neither a usable maximum nor a known unit, the decoder
  has no scale. The host does not add a dead zone to the 16-bit route.
- The decoder checks row and column echoes before updating either key.
  The transport can skip stale replies, within a bounded receive loop.
  Digital holds and already active analog positions are polled every pass.
  Rotating background groups keep shallow movement discoverable without a
  preceding digital key press. A failed round is discarded and teardown
  releases cached positions.
- All requests are read-only. Settings, typing mode, mappings and firmware
  are left to the keyboard. HallJoy uses factory physical positions.
  The stock mode displays a low-quality firmware advisory in the Windows
  window because the keyboard answers one position per transaction. An
  8 kHz digital keyboard rate is not the analog update rate. Close the
  Launcher during use to avoid contention. Analog cadence, input noise and
  typing coexistence under sustained load require live measurement.

Evidence sources are the saved Keychron Launcher firmware images and layout
metadata in the local Keychron corpus, plus the
[versioned stock protocol analysis](https://github.com/hifihedgehog/PadForge/blob/v6.1.0/PadForge.Engine/Common/AnalogKeyboard/AnalogKeyboardPollers.cs).
Saved firmware versions: K3 HE ANSI/ISO 1.0.1 and JIS 1.0.0, Q1 HE 8K
ANSI 1.0.4, ISO 1.0.2 and JIS 1.0.1, Q3 HE 8K ANSI 1.0.2, ISO 1.0.0 and
JIS 1.0.1, Q5 HE 8K ANSI 1.0.2 and Q6 HE 8K ANSI 1.1.0.

The software test uses reconstructed vendor-format replies. It exercises
exact factory layouts, a valid first sample, simultaneous keys, independent
release and cleanup, a reported 16-bit range and the unit-based fallback.
It rejects mismatched positions, unreadable scale and unexpected matrix
versions. No hardware was opened or flashed.

Verification passed in the installed Windows working build
`build/bin/Release/x64/HallJoy.exe` (SHA-256
`ed81c1dafc2fd7db406a011f428dc270ce6a58eea91604f80da46a1699144d55`).
The exact-image Keychron receipt covers all 11 USB identities. All 37
registered delivery cases passed. The Rust suite passed 13 Keychron tests
with the portable catalog and the Linux input backend passed a Linux-target
compile check. Physical keyboard timing remains unverified.

Live support sheet synchronized on 2026-12-08. Main!C444, C451, C455,
C458 and C460 changed from Supported with custom firmware to Supported.
Exact model names, adjacent cells, validation and green effective colors
were read back. The layout and support notice audits passed on the verified
live snapshot. The stock update-rate limitation is documented here and shown
by the Windows advisory after a live stock sample.

The owner revised the classification on 2026-12-08. K3 HE and Q1/Q3/Q5/Q6
HE 8K are **Experimental** until hardware validation. These five rows are
yellow in Main!B444:C444, B451:C451, B455:C455, B458:C458 and B460:C460.
Their status is `Implemented; awaiting hardware testing; low quality expected`.
This status is available in the five affected dropdowns. The existing
yellow formatting rule covers it. The specific expected limitation is lower analog update frequency, particularly with
several keys held. It is not a measured quality result. The existing
Windows yellow stock-firmware warning remains tied to live stock travel.

The full Sheet readback confirmed values, base and effective colors,
dropdowns and neighboring rows. Supported-layout and runtime notice
reconciliation passed. A focused check found all 11 Keychron presets in the
compiled catalog. The wider yellow-layout audit still stops on Akko 5075
V3 HE, a failure also reproduced with the Keychron notice group removed.
