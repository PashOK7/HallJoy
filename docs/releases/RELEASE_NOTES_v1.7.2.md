# HallJoy 1.7.2 for Windows x64

HallJoy now speaks 23 languages. This release adds keyboard support, makes the Input Overlay more responsive and fixes several issues with gamepad output and the keyboard preview.

**Updating from 1.7.1?** Close HallJoy, replace **HallJoy.exe** and start it again. Your profiles are preserved. If you use OBS, refresh the HallJoy Browser Source once to load the new overlay. Keep the same URL.

## Keyboards

- **CHERRY MX 8.2 Pro TMR Wireless** now works over USB with automatic ANSI and German ISO layout selection. Analog input requires magnetic switches.
- **Akko 5075 V5 TMR** (board 3800) and **ATK RS8 Air** now have confirmed wired ANSI support with automatic layout selection.
- **Redragon K617 HE** is now Supported over USB for ANSI, ISO and ABNT2.
- **GamaKay TK75 HE V2** now selects UK ISO automatically for board 3138. This revision remains experimental. US board 3167 keeps its ANSI layout.
- **Bloody MS98 Plus** has experimental USB support for ANSI keyboards that send A0 travel reports.
- **MonsGeek FUN60 Pro** can now try 2.4 GHz on boards 2463, 2600 and 2785. HallJoy gives sleeping receivers more time to reply. Wireless support is experimental. For wired mode, press **Fn + U**.
- **Keydous NJ98-CP V4S TMR** now retries a missing report on 2.4 GHz to prevent a stick from staying off-center after release.

## Input and OBS

- Reduced redundant work when sending and drawing Input Overlay updates. Existing layouts and smoothing settings are preserved.
- Fixed a startup failure that could show Windows error 87 with older ViGEmBus drivers.
- Improved how quickly held controls return to neutral when you pause HallJoy or another virtual gamepad fails.
- Reduced processing time for RongYuan keyboards when several input channels control the same key.

## Languages, layouts and profiles

- Added Arabic, Bengali, Dutch, Hindi, Indonesian, Persian, Polish, Portuguese, Romanian, Traditional Chinese, Turkish, Ukrainian, Urdu and Vietnamese. Choose a language in **Global settings → Language**. Bundled fonts help display text when system fonts are missing.
- Restored the green digital press indicators. The keyboard preview also reflects inversion and dead zones.
- Search for models with or without spaces, hyphens and underscores. Scrolling through results no longer draws rows over the search field.
- The layout editor highlights overlapping keys. Click the pair count to jump between them.
- Added [ten manual layout presets](https://github.com/PashOK7/HallJoy/blob/v1.7.2/docs/current/MANUAL_LAYOUTS_2026-12-27.md). These provide key positions only. Analog support depends on the exact keyboard.
- Scrolling the running-app picker no longer scrolls the Profiles page behind it.
- Support notices now offer **Save log as...** and explain when HallJoy is receiving analog input but the keyboard still needs testing.
- Fixed pixelated Windows tray icons and improved taskbar icon sizing.

Thanks to [d9911](https://github.com/d9911) for the language packs, layouts, editor and input improvements contributed in [PR #24](https://github.com/PashOK7/HallJoy/pull/24), and to everyone who tested their keyboards and shared logs.
