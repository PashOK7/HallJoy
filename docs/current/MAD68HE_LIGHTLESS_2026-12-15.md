# MADLIONS MAD68 HE Lightless USB — 2026-12-15

The 1.6.19.1 support report at 11:25:07 UTC lists MAD68 373B:1057
on interfaces 00, 01 and 02 across three inventories. The last of seven
snapshots reports no analog source. 3142:00A8 is the microphone.
The native Rust matrix allowlist omitted 1057. The log does not include
the vendor descriptor or a successful analog response, so additional
hardware issues cannot be excluded.

The [FGG Hub](https://hub.fgg.com.cn/) catalog pinned by
tools/prepare_madlions_layouts.py, index-CfSMCN5O.js SHA-256
c2855cf201713fe102b110f96423f70310c8e7623afc0a943119a66d6dd27418,
assigns 373B:1057 to DuckBread, MAD 68 Lightless, title MAD68 HE,
FF60:0061, 5 rows x 15 columns, four layers. The boot product 2023
is excluded. DuckBread uses the V2 ADC travel getter (custom 96,
adcTripCompStatusBuffer 1C). Reuse the existing read-only 02 96 1C
poller with the 75-slot, 68-key [factory map](MADLIONS_LAYOUTS.md).
No calibration, mode switch, firmware update or remap writes.

- Windows and Linux accept this exact additional ID through the shared
  Rust map. A neighboring product or bootloader is not a match. Only
  the reviewed collection and report sizes may be used. Ordinary Windows
  logging includes the probe PID, invalid report lengths, open/lock/read
  stage, first successful round and chunk failures. The existing normal
  collection and USB access checks still apply.
- The original HE family (1057–105A, 105C) now supplies the MAD68HE ANSI
  preset after a live sample. Windows uses the preset ID hash and Linux
  resolves the catalog alias to MADLIONS MAD68HE + MAD68R ANSI. This is
  the shared geometry only. Protocol selection does not use a V2 identity.
- Reconstructed replies test two metadata variants and seven negative
  cases, including bootloader exclusion and short data. The ordinary
  image tests proof, simultaneous travel, independent releases, all 68
  owned keys, automatic layout, hotplug and cleanup. These checks used
  reconstructed data. The December 15 follow-up is recorded below.
- Five Rust MADLIONS tests passed with portable-hid-catalog. Linux desktop
  cargo check --tests passed for x86_64-unknown-linux-gnu. Generated Linux
  alias and preset verified. Windows build_rust_mapping.ps1 passed,
  including full catalog, no UAP, all 47 delivery families and overlay.
  Installed EXE SHA-256
  5ce35a18ce66c851a8c7cc0991dbed0da042e0969e467155148991f11871e05a.
- Main!A528:C528 read back on 2026-12-15 as MADLIONS / MAD68HE /
  Supported. C has ONE_OF_LIST validation. B and C are green (#A8DDB5).
  Existing status retained, no Sheet edit or release. Local source backup
  and restore manifest are in .local/research/mad68he-1057-20261215/.

## Hardware follow-up on December 15, reviewed 2026-12-26

The tester who reported the original MAD68 detection failure confirmed
that the replacement Windows build worked. The owner waived the follow-up
log. The original 11:25:07 UTC report identifies USB 373B:1057. The
confirmation covers basic operation. Travel range, update rate and
simultaneous input on that unit remain unmeasured.

Main!A533:C533 read back as MADLIONS / MAD68HE / Supported. The same
review confirmed CritHit C-LAVA 81 PRO (191), Dark Project ALU87B Gamma
(208), HATOR Skyfall 80 MAG Ultra 8K (372) and IPI / QBZ Cloud98 (396).
All five retained Supported, strict ONE_OF_LIST status validation and
green (#A8DDB5) base and effective colors in B and C. All 284 yellow
rows matched the runtime notice catalog. No Sheet edits were needed.
