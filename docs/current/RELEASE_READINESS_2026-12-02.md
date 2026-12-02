# HallJoy 1.6.19 release readiness — 2026-12-02

## Baseline and checks

- Latest public release is [v1.6.16](https://github.com/PashOK7/HallJoy/releases/tag/v1.6.16), commit `8cb462b3d649a5174077dc5fadf54a198aa309e0`. The release scope below compares that tag with GitHub main `f36d314c129ebec256e0cae8f1f33d7db3fe622a`. Source and the ordinary local EXE identify themselves as `1.6.19.0`.
- Full `BUILD.cmd` passed with zero compiler warnings. [Windows CI on main](https://github.com/PashOK7/HallJoy/actions/runs/46869098505) passed. The linked gates covered 33 tester cases, profiles and recovery, English tab geometry, Gamepad Tester report updates, multiple trigger bindings and tray lifecycle. The strict nine-language audit recorded 657 catalog rows and zero pending. Local ordinary EXE SHA-256 `a9d8d4e81ee9a82e685db4a47c7155f4059b0d1638681ffd8eb0c706dc17a21e`.
- Fresh Main A:C values and effective fills matched the compiled layout catalog and generated runtime notices. `SUPPORTED_LAYOUTS=PASS models=102 catalog=True sheet=True` and `SUPPORT_NOTICE_CATALOG=PASS models=286 live_sheet=True`. The 16 targeted rows preserved `ONE_OF_LIST` validation and their green or yellow effective fill. Read-only evidence is in `.local/release-audit-20261202/`.
- The extracted workspace differs from tracked main in the local WIN68 HE Pro diagnosis document. Review the release staging list for any additions from the working folder. The audit used no tag, push, release, Sheet write or new build.

## Release scope in current main

- Interface language selection, eight translations plus English, translated dynamic UI and Input Overlay feedback, script-appropriate system fonts and restored English tab sizing. Saved profile names stay verbatim. Informational testing notices can be dismissed for the current run after one minute.
- Start with Windows in Global settings. Sign-in launches start in the tray when minimize-to-tray is enabled. Resume presses survive pending Pause cleanup and have a focused-window fallback. Setup remains optional, with uninstall removing only its own startup registration.
- Separate response curves per action on the same key, adjustable digital button and D-pad activation thresholds, and up to eight bindings each for software LT/RT. The strongest curved input drives a trigger. The Gamepad Tester refreshes from the current virtual-pad report. K4 HE custom onboard support uses negotiated HJP3/HJP4; firmware capabilities and the single onboard key per trigger still apply.
- The Supported layout manifest adds Akko 5075 V5 HE-B (USB board 3951), MOD68 HE (USB board 3163), TAC75 HE (wired BY variant), IPI Flash 75 PRO / Gemini Seven-Star, MonsGeek FUN68 HE (USB board 3091), FUN87 HE (USB board 4088), MG75S HE (board 1674, 3151:5009), Rampage ZENITH PRO (board 2310), and URX Core 75HE. MCHOSE Ace 68 GT also moves from experimental in the 1.6.16 notes to Supported in the current list and Sheet.
- Experimental paths cover SteelSeries Apex Pro Mini Wireless 2022 (USB and paired 2.4 GHz receiver, stock 3.24.1), MonsGeek FUN60 Max (USB and 2.4 GHz), HATOR Skyfall 65 MAG Ultima 8K Wireless over USB, FuryCube M30HE, MADLIONS NANO68 Pro, and AULA WIN68 HE Standard (returned to Experimental with the new W669 route). Related changes include JEDEL KL166 and MCHOSE Ace 68 III, Womier M68 HE Pro scope, NuPhy Virtual Gamepad conflict notices, and a named unavailable notice for stock ROG Falcata. See individual reports for USB IDs and board restrictions.
- Improved Jet75-family idle reads and release logging, Akko snapshot reply handling and the EPOMAKER HE108 wireless reopen/cleanup path. Ace 68 II sticking, FuryCube M30HE retest, Nano68 Pro HID contention and Apex Mini Wireless hardware feedback remain open investigations. The established experimental scopes carry these uncertainties. MIDI remains disabled in the ordinary EXE.

## Local preparation complete

- The owner reported testing the local EXE on 2026-12-02. The tested build remains
  in the ordinary build path.
- `OWNER_CONTEXT.md` is 20,154 bytes. Calling `release.publication_context`
  with the planned 1.6.19 record replaces the preparation entry and produces
  20,123 bytes under the 20,480-byte limit. The limit and release code are
  unchanged. The verified documentation backup is
  `.local/backups/prerelease-v1.6.19-docs-before-2026-12-02.zip`.
- The English [versioned notes](../releases/RELEASE_NOTES_v1.6.19.md) are ready for
  the release pipeline. The public release index is updated by that pipeline.
- After publication authorization, review staged inputs, run the standard build and
  packaging once, then verify the four uploaded asset hashes. Keep
  [issue #13](https://github.com/PashOK7/HallJoy/issues/13) available for hardware feedback.
