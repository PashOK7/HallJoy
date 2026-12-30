# HallJoy documentation

Read [active owner context](current/OWNER_CONTEXT.md) first. Both workspace and
project AGENTS.md apply. Later owner decisions override dated audits. This index
routes work; it is not a release log or an extra compatibility catalog.

From HallJoy-main: `python tools/project_context.py --check`.
Use `--topic <name>` for a focused source map and `--search "model or feature"`
for current records and preserved decisions. No application/device is started.

## Task entry points

| Task | Read first | Code / tool entry |
| --- | --- | --- |
| Workspace / Codex | [Agent workflow](development/AGENT_WORKFLOW.md), [project layout](current/PROJECT_LAYOUT.md) | `tools/project_context.py` |
| Build / tests | [Build](development/BUILD_README.txt), [testing](development/TESTING.md) | `build_release.ps1`, `run_native_backend_checks.py` |
| Runtime performance | [Current Rust measurements and regressions](current/RUNTIME_WORK_2026-12-26.md), [goals](development/PERFORMANCE_AND_STABILITY_GOALS.md) | `platform/mod.rs`, `gamepad_profile.rs` |
| Linux AppImage | [First launch](development/LINUX_DESKTOP.md#appimage), [build and validation notes](current/LINUX_APPIMAGE_2026-12-28.md) | `tools/package_appimage.py` |
| Rust migration | [Linux readiness and shared application boundary](current/LINUX_READINESS_2026-12-26.md), [Second Windows parity review](current/DEEP_WINDOWS_AUDIT_2026-12-26.md), [Windows audit disposition, all 80 items](current/WINDOWS_AUDIT_2026-12-26.md), [Windows parity after 1.7.1](current/WINDOWS_PARITY_AFTER_1.7.1_2026-12-26.md), [Single Rust application](current/SHARED_APP_2026-12-20.md), [Linux parity audit](current/LINUX_PARITY_2026-12-18.md), [macOS port](current/MACOS_PORT_2026-12-19.md), [Android port](current/ANDROID_PORT_2026-12-19.md), [Migration plan](development/RUST_MIGRATION_PLAN.md), [Linux routes](development/LINUX_KEYBOARD_ROUTES.md), [Linux build and setup](development/LINUX_DESKTOP.md), [macOS build and setup](development/MACOS_DESKTOP.md), [Android build and setup](development/ANDROID.md), [working build](current/RUST_MIGRATION_STAGE1_2026-12-02.md#рабочая-сборка-на-rust) | [build_rust_mapping.ps1](../tools/build_rust_mapping.ps1) |
| Promote to Supported | [Agent commands and examples](development/SUPPORT_PROMOTION_TOOL.md) | [support_promotion.py](../tools/support_promotion.py), [read_support_sheet.js](../tools/read_support_sheet.js) |
| Support / Sheet | [Support sync](development/SUPPORT_STATUS_SYNC.md), [Sheet rules](development/KEYBOARD_SHEET_RULES.md) | `supported_layouts.json`, `support_notice_catalog.py` |
| Layout | [Pipeline](current/LAYOUT_PIPELINE.md), [catalog](KEYBOARD_LAYOUTS.md) | `layout_pipeline.py summary <Brand>` |
| Local keyboard protocols | [Self-service proposal](development/USER_KEYBOARD_PROTOCOLS.md) | Design only |
| Protocol / firmware | [Behavior review](development/FIRMWARE_BEHAVIOR_REVIEW.md), [foundation](current/FIRMWARE_FOUNDATION.md), [corpus](current/FIRMWARE_CORPUS.md) | `native_analog_backends.def`, `firmware_inspect.py` |
| Logs / tester issue | [Diagnostics contract](development/SUPPORT_DIAGNOSTICS_CONTRACT.md) | `analyze_support_log.py`, `support_log.cpp`, `input_trace.cpp` |
| UI / scrolling | [UI architecture](development/CUSTOM_UI_ARCHITECTURE.md), [transitions](current/TAB_TRANSITIONS_2026-10-03.md) | `custom_page_surface.h`, `custom_page_controls.h` |
| MIDI | [Final product contract and roadmap](development/MIDI_ROADMAP.md), [Rust core and output delivery](current/MIDI_RUST_DELIVERY_2026-12-02.md), [runtime baseline](current/MIDI_RUNTIME_2026-11-08.md), [M2 touch](current/MIDI_M2_TOUCH_2026-11-15.md), [MIDI settings UI](current/MIDI_SETTINGS_UI_2026-11-15.md) | `midi_touch.h`, `midi_output.cpp`, `midi_settings_page.cpp` |
| Interface languages | [Language settings and translation guide](development/INTERFACE_LANGUAGES.md) | `ui_language.h`, `ui_translations.inc`, `keyboard_subpages.cpp` |
| Profiles / persistence | [Profiles v2](current/GAME_PROFILES_V2_2026-10-03.md), [recovery](current/STARTUP_PROFILE_RECOVERY_2026-09-11.md) | `global_profiles.cpp`, `profile_ini.cpp`, `settings_ini.cpp` |
| K4 input modes | [Rust and UAP](current/K4_UAP_MODE_2026-12-02.md), [onboard](current/K4_ONBOARD_ONLY_2026-10-03.md), [wireless](current/K4_WIRELESS_GAMEPAD_2026-10-24.md) | `keychron_depth_backend.cpp`, `keychron_onboard_backend.cpp`, `firmware/` |
| Optional installer / portable helpers | [Packaging](development/WINDOWS_INSTALLER.md), [portable data](PORTABLE.md) | `build_windows_installer.ps1`; default BUILD remains EXE-only |
| Publication / legal | [Policy](legal/PUBLICATION_POLICY.json), [distribution audit](legal/DISTRIBUTION_AUDIT_2026-09-27.md), [history cleanup](legal/HISTORY_CLEANUP_2026-09-27.md) | `release.py`, `check_publication_inputs.py` |

C++ filenames are under `src/HallJoyProject/HallJoy/`; Python/PowerShell tools
are under `tools/`. The focused command prints verified repository-relative paths.

## Current baseline and recent work

- [Versioning and roadmap](releases/README.md#versioning-and-roadmap) and [published release notes](releases/README.md#published-releases).
  Read `version.h`, `.local/release-state.json` and the actual EXE for current local
  values. A remote/latest claim requires a live GitHub read.
- [AG75](current/AULA_AG75_2026-10-29.md),
  [Mix 87 III](current/MCHOSE_MIX87III_FIRMWARE_VERSION_2026-10-29.md),
  [GT75](current/MCHOSE_GT75_2026-11-14.md),
  [Ace 60](current/MCHOSE_ACE60_IMPLEMENTATION_2026-11-15.md),
  [K552-M](current/REDRAGON_KUMARA_K552M_2026-10-28.md),
  [RT75 Pro](current/YUNZII_RT75PRO_2026-10-28.md),
  [X82 HE retry](current/X82HE_BUSY_INVENTORY_2026-10-26.md).
- [Unreleased notes](releases/RELEASE_NOTES_NEXT.md) and [published notes](releases/README.md).
  Draft notes alone are not a complete ledger of changes since the last release.
- [CHERRY MX 8.2 Pro TMR, Bloody MS98 Plus, FUN60 Pro wireless](current/USB_RADIO_2026-12-28.md) · [CHERRY USB confirmation and packages](current/LINUX_READINESS_2026-12-26.md#cherry-mx-82-pro-tmr-wired-confirmation-and-local-packages-2026-12-28)
- [Product README](../README.md), [hardware evidence](SUPPORTED_HARDWARE.md),
  [public Sheet](https://docs.google.com/spreadsheets/d/1ueQ4labXpuBOmGjCkUcJllNJ68Jzx4py2MuQm-p-R7c/edit).
- [Codex migration and connection verification](current/CODEX_WORKFLOW_2026-10-31.md).

## History and evidence

- [External keyboard protocol survey](research/OPEN_KEYBOARD_PROTOCOLS_2026-12-06.md).

The [prior owner ledger](archive/OWNER_CONTEXT_BEFORE_CODEX_2026-10-31.md) and
[prior index](archive/DOCUMENTATION_INDEX_BEFORE_CODEX_2026-10-31.md) preserve all
earlier decisions and topic navigation. Relative links were rebased; exact original
bytes are in the migration backup. Dated model reports remain in `docs/current/`.
`docs/v1.4/` and older audits are historical evidence, not universal startup gates.
Private correspondence and vendor inputs without redistribution rights stay local.

Keep this index for routes, OWNER_CONTEXT for active decisions, and the relevant
model/feature document for evidence. Do not prepend routine tasks/releases here.
