# Next release (unreleased)

- Added Start with Windows in Global settings. Sign-in launches start in the tray
  when minimize-to-tray is enabled.

- Jet75-family analog event reads now stay pending during idle periods.

- HallJoy warns when Virtual Gamepad is active over USB and key travel is
  missing on the NuPhy Halo65 HE, BH65, Field75 HE or WH80.

- Experimental wired analog for Akko MOD68 HE board 3163 with automatic ANSI layout.

- Experimental wired analog for HATOR Skyfall 65 MAG Ultima 8K Wireless
  (`379A:1809`, boards 2876, 2919 and 2920) with automatic ANSI and ISO layouts.

- The separate Resume shortcut now works when pressed while Pause is still
  releasing devices. HallJoy resumes after cleanup completes.
- The Resume shortcut can also use the focused HallJoy window's keyboard
  message if the global keyboard hook misses the press while paused.

- Configuration: adjustable post-curve activation threshold for digital gamepad
  buttons and D-pad (0.1–100%, default10%), independently overridable per key.
  Sticks and analog triggers keep their continuous output. Profiles preserve the
  values; curve presets do not overwrite them. The graph marks the threshold.
- K4 HE custom onboard firmware: HJP3 transfers per-key button thresholds.
  Default10% profiles remain compatible with HJP1/HJP2 firmware; custom thresholds
  require the updated firmware, with an explicit message on older firmware.
  Firmware source and a local build are prepared; no device was flashed.
- Build CPU budget: independent compiler trees share a build slot; nested entries
  reuse the same verified90% job. This also works under unrelated launcher jobs.

- Configuration: align the dashed button-threshold line with the inner curve
  plot, including its0%/100% endpoints, rather than the padded outer frame.

- Configuration: separate curves for multiple gamepad actions on one key. Enable
  the key's curve override, then Separate curve for each gamepad action directly
  below Override. Choose
  the action using the existing Remap icons beside the graph. Each action keeps
  its curve across profiles, presets, reset, mode changes and pad compaction.
- K4 HE custom onboard: negotiated HJP4 transfers exact per-action curves with
  shared-curve deduplication and explicit firmware-version/profile-memory errors.
  Progressing profile uploads renew preparation without changing crash expiry.

- Configuration: clicking blank keyboard-preview space clears the selected key.
  The selected key's button threshold can be edited directly, independently of
  curve Override; cancelling a drag restores both value and global inheritance.

- EPOMAKER HE1082.4GHz: recover the receiver control channel before identity on
  reopen and finish a dispatched FC before stream-off cleanup. Accept complete
  64/65-byte feature replies while retaining strict framing/board proof. Ordinary
  logs distinguish native I/O errors from invalid lengths and show recovery state.

- Akko MOD007 V5 HE /5087 V3 HE snapshot input: reject unprocessed E5 request
  echoes even on empty physical pages and retain delayed live requests with GET
  only. Preserve sample expiry and real-stall warnings; ordinary logs summarize
  completion waits. No keyboard configuration or calibration writes are added.

- MonsGeek MG75S HE: experimental read-only current-cache input for exact
  board1674 / RFv2.00 on USB3151:4035 or5009, with83-key ANSI auto-layout.
  No simulation-test or calibration mode; firmware depth quantization is retained.

- Womier M68 HE Pro: recognize the wired 39AB:9016 variant after board 3719 confirms its identity. Automatic ANSI layout includes 67 keys and the volume knob. Connection is confirmed by the first physical depth report.

- MonsGeek MG75S HE is Supported for board 1674 on USB 3151:5009 with RF firmware 2.00. Rocket League testing confirmed analog steering and triggers.

- MADLIONS NANO68 Pro: experimental USB analog for 373B:106D on the audited
  stock v1.08 build, with a built-in 68-key ANSI layout and automatic selection.
  HallJoy restores its debug flag on normal pause or exit.

- MCHOSE Ace 68 III: keep the HID reader posted between reports. Record
  separate receive and travel counters in the support log.
- JEDEL KL166 (wired USB): verify the exact board before trying alternate
  HID report lengths. Added a built-in 68-key ANSI preset and autoselection.
- IPI Flash 75 PRO / Gemini Seven-Star (wired USB): built-in 82-key ANSI
  layout and automatic selection after exact board identity and live travel proof.
- SteelSeries Apex Pro Mini Wireless (2022): experimental analog input over USB
  and 2.4 GHz on stock firmware 3.24.1, with automatic 61-key ANSI layout selection.
  Hardware feedback is tracked in [issue #13](https://github.com/PashOK7/HallJoy/issues/13).
- ASUS ROG Falcata shows a named unsupported notice on wired USB, scoped to
  the reviewed stock firmware 8.00.24.

- MonsGeek FUN87 HE is Supported over USB (38EE:0001) for board 4088,
  with automatic 88-key ANSI layout selection. Hardware testing on stock
  5.03 confirmed simultaneous analog input and left-stick output.

- Informational keyboard/testing banners can be closed for the current run after
  one minute using a button beside the QR code. Restarting restores the banner
  and delay. Operational and limited-firmware warnings remain visible.
- Improved Profiles shortcut/Clear button spacing before the scrollbar, localized
  mode-label sizing and profile-selector insets. Dropdown fills now follow both
  rounded corners, including when hovering over the arrow.
- Korean, Japanese and Simplified Chinese UI text requests installed Windows
  script-appropriate fonts; the EXE does not bundle or download font files.

- Added a Language dropdown above Factory reset in Global settings. English
  remains the default; Korean, Japanese, Russian, Spanish, Italian, French,
  German and Simplified Chinese are available for common interface controls.
- The language applies immediately, persists independently of game profiles and
  falls back to English for unknown values. Failed saves retain the prior choice.
- Added delayed explanations for selected Global settings and Configuration
  controls in the eight additional languages. Detailed diagnostics and some
  specialist editor/error messages remain in English. See the
  [language guide](../development/INTERFACE_LANGUAGES.md) for scope and contribution
  instructions.
