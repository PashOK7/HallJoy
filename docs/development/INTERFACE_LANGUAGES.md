# Interface languages

Open **Global settings → Language** to select a language for the whole
application. On first launch or upgrade with no saved language, the shared
Rust selector reads the Windows user interface language, Linux message
locale, the macOS preferred language list or the Android application
[locale list](https://developer.android.com/reference/android/content/res/Configuration#getLocales()).
Keep ordered alternatives, script and region in the mobile tags.
On Linux, LC_ALL takes priority over LC_MESSAGES and LANG. LANGUAGE
can supply an ordered list of alternatives. Unsupported locales and unknown
language codes fall back to English. A saved selection, including English,
takes precedence over subsequent system changes. Simplified Chinese is
selected for Hans, CN and SG, Traditional Chinese for Hant, TW, HK and MO.
The script takes precedence over the region.

The Linux, macOS and Android builds compile the same nine columns of the
UTF-8 catalog as Windows. Additional languages described below use separate files. A worker discovers system fonts and keeps a single
copy of each selected collection. The active language selects its regional
face first. If it lacks one of the other scripts the selector keeps an
additional face so the other language names can still appear. The shared
desktop window applies a language change without a new font search.

On Linux the optional test installed_noto_collection requires Fontconfig,
a single Noto Sans CJK Regular collection covering all three regions and
HALLJOY_FONT_CHECK=1. It checks the font selected by egui after switching
from Japanese to Korean, Simplified Chinese and back to Japanese.

The shared catalog also covers the portable layout picker,
replacement and reload prompts, shortcut feedback, layout detection,
profile and curve preset errors. Keep operating system and protocol
diagnostics separate from the messages shown in support banners.

| Language shown in the dropdown | Settings code |
| --- | --- |
| English | `en` |
| 한국어 | `ko` |
| 日本語 | `ja` |
| Русский | `ru` |
| Español | `es` |
| Italiano | `it` |
| Français | `fr` |
| Deutsch | `de` |
| 简体中文 | `zh-CN` |
| Українська | `uk` |
| Polski | `pl` |
| Português | `pt` |
| 繁體中文 | `zh-TW` |
| العربية | `ar` |
| हिन्दी | `hi` |
| Bahasa Indonesia | `id` |
| Türkçe | `tr` |
| Tiếng Việt | `vi` |
| বাংলা | `bn` |
| اردو | `ur` |
| فارسی | `fa` |
| Nederlands | `nl` |
| Română | `ro` |

The shared language dropdown shows each name in its own script. Selecting a
language refreshes cached pages and labels without restarting the engine.

With a language other than English selected, hold the pointer still over these
settings for about two seconds to see an explanation:

- Global settings: language, automatic layout, engine pause/resume, logging,
  minimize/close to tray and factory reset.
- Configuration: Snap Stick, Last Key Priority, Block Bound Keys, axis inversion
  and the response-curve graph.

Help uses a tooltip with a 1,800 ms hover delay and no repeating app timer.
It hides when the pointer leaves, a button is pressed, the page scrolls or hides,
capture changes, or the language changes. English retains the existing interface
without these additional explanatory tooltips.

## Additional languages

Languages after the nine shared columns cover the strings of the shared Rust
application. A native speaker has not reviewed them yet.

| Language shown in the dropdown | Settings code | Notes |
| --- | --- | --- |
| Українська | `uk` | |
| Polski | `pl` | |
| Português | `pt` | One text for pt-BR and pt-PT, with Brazilian vocabulary |
| 繁體中文 | `zh-TW` | Converted from the Simplified Chinese column with OpenCC (Taiwan phrases) |
| العربية | `ar` | Modern Standard Arabic, written from right to left |
| हिन्दी | `hi` | |
| Bahasa Indonesia | `id` | |
| Türkçe | `tr` | |
| Tiếng Việt | `vi` | |
| বাংলা | `bn` | |
| اردو | `ur` | Written from right to left, Naskh style |
| فارسی | `fa` | Written from right to left |
| Nederlands | `nl` | |
| Română | `ro` | |

The native C++ reference host keeps its nine languages. Each additional
language is one JSON file in `src/HallJoyRust/catalog/languages/`, from English
text to translation, sorted by key. `build.rs` compiles these files into the application. `python tools/language_packs.py` checks that both nine-column
catalogs match, that every file keeps printf arguments, `{0}` names, line
breaks and outer spaces, and that no string used by the application is
missing. It runs with the other source audits. `--export DIR` writes one CSV
per language with the English key, the Russian text and columns for a reviewer.

Append new languages at the end of `LANGUAGES` in
`src/HallJoyRust/src/language.rs`: existing indices are shared between hosts.

### Scripts that need shaping

The text renderer (epaint 0.33.3) places one glyph per character from left to
right. Arabic letters join, Indian scripts combine and reorder signs, so such
text would be drawn incorrectly. `script_shaping.rs` shapes every word of the
selected translation with an installed font and stores it as one glyph of a small
font in memory. `desktop_scripts.rs` adds that font to the interface:

- A worker prepares a language once per process. Until it is ready, or if no
  installed font contains every letter, the interface stays in English.
- Nothing is copied into the distribution. Windows supplies Segoe UI, Nirmala UI,
  Leelawadee UI, Myanmar Text and Ebrima. Other systems use their own fonts.
- In a right-to-left language the words of each line are placed from right to
  left. Latin names, numbers, paths and their brackets keep their order, and
  wrapped paragraphs align to the right. The page layout is not mirrored.
- Texts of these languages contain private use characters. Call `locale::plain`
  before passing a text to a window title, dialog, tray menu, notice or clipboard.
- Mark permitted line breaks with U+200B in scripts written without spaces.
- Names typed by the user are not shaped.

`script_shaping` supports the Arabic, Devanagari, Bengali, Telugu, Tamil, Gujarati,
Kannada, Odia, Malayalam, Gurmukhi, Thai, Burmese and Ethiopic scripts. Run
`installed_fonts_cover_every_translation` with `--ignored` on Linux with Noto fonts
to check that every listed language can be drawn completely.

## Translation boundaries

The embedded catalog covers HallJoy's tabs, controls, editor feedback, support
banners, Gamepad Tester and Configuration telemetry, recovery prompts, and
Input Overlay controls, errors and browser title. Profile and curve-preset
feedback keeps its message key and values so an existing message follows
language changes. The browser receives the localized title when it requests the
overlay page.

Windows supplies its own controls in the system language, including the standard
file picker and confirmation buttons. License bodies, diagnostic log records and
protocol identifiers are kept in their original form. The translations are
maintained in the project and remain open to native-speaker feedback.

## System fonts and readability

Keep the installed Windows typeface when available. Bundle the exact
[OFL subsets](../../src/HallJoyApp/fonts/README.md) needed by the catalog,
including all language names. Never depend on a language pack installed by
the OS to show a listed UI language. A system font can still extend coverage
for user-supplied names outside the embedded repertoire.

The shared renderer shapes Arabic, Persian, Urdu, Hindi and Bengali with
rustybuzz. Each selected script language builds a cached word font. This
keeps ordinary user data in Unicode and lets the renderer measure joined
letters and wrap between words. Only use the prepared display text after
the corresponding font becomes active. Use `locale::native` or
`locale::plain` for operating-system surfaces, files and clipboard output.
Right-to-left line order applies to translated text. The application layout
and keyboard geometry keep their original orientation.

### Historical GDI and GDI+ reference

The Windows app uses the Input Overlay body font as the default for its own
controls, labels, fields, and menus. Mouse text uses it both in the retained
layer and during animations. The dropdown selection animation uses installed
Segoe UI at the same size and weight when GDI+ needs a scalable face.

Russian uses Windows Segoe UI at a DPI-scaled size across tabs, retained
controls and localized native labels. Input Overlay resolves the copy
confirmation, clipboard errors, field validation and editing menu in the
current language. The URL itself is displayed verbatim.

The tab strip keeps its native Windows font at startup in English, Spanish,
Italian, French and German. Returning from a language that uses a locale-specific
font restores the original tab font and tab size. The native font test compares
the English tab rectangle before and after switching to Russian and back.

For Korean, Japanese and Simplified Chinese, the UI requests **Malgun Gothic**,
**Yu Gothic UI** and **Microsoft YaHei UI**, respectively, from the fonts already
installed in Windows. If the requested family is unavailable, it requests Segoe
UI and leaves script fallback to Windows. No font is downloaded, installed,
embedded in the EXE or copied into the distribution. These Windows fonts are
proprietary system resources, not fonts relicensed under HallJoy's source license.

The Rust caption renderer reads installed Segoe UI outlines for eligible
single-line tabs and controls. It measures and draws the same glyph sequence
and caches coverage independently of the caption color. The existing native
font and shaping paths cover bitmap tabs, complex scripts, linked fonts and
wrapped text.

Microsoft's [font redistribution FAQ](https://learn.microsoft.com/en-us/typography/fonts/font-faq)
permits Windows applications to use system fonts for screen rendering and
distinguishes that from redistribution or embedding, which requires separate
rights. The families are documented in the
[Windows 11 font list](https://learn.microsoft.com/en-us/typography/fonts/windows_11_font_list).
Do not copy font files from Windows or another application into HallJoy.

The GDI UI font cache retains explicit heading sizes and provides CJK body text
with a minimum 13-pixel character height at 96 DPI, scaled for the target window.
It preserves the existing fonts in the other five languages. CJK UI text drawn
with GDI+ requests the same installed family. Key legends and model identities
are not translated. Native font tests exercise 96/144/192 DPI, cache reuse,
family selection, line metrics and sample glyph coverage when the family exists.

## Testing invitation for connected keyboards

When the current session has live travel data and the only advisory is
ordinary hardware review, show "Help test your keyboard". The message
describes the incoming travel and suggests binding a key to a gamepad
control, pressing it, opening the log and sharing HallJoy.log on Discord
with feedback on input latency and how reliably presses register. Use the exact localized Open log caption in each translation.
HallJoy does not send files automatically. All 23 languages use the same presentation
decision in [support_advisory.rs](../../src/HallJoyRust/src/support_advisory.rs).
Model identification alone is insufficient. Preserve separate connection
errors, unlisted protocols, firmware limitations and model-specific instructions.
There is no change to admission, status or the existing dismissal timer.

Maintain the same nine fields in the [Rust catalog](../../src/HallJoyRust/catalog/ui_catalog.rs)
and native translation source. The Rust table is sorted by English lookup key.
The regression test uses TAC75 HE RongYuan board 2782 and covers all 23
locales, a missing travel snapshot, multiple keyboards and specific notices.

## Dismissing the keyboard community banner

An informational keyboard/testing invitation exposes a close button to the right
of its QR code after the first 60 seconds of each application process. Closing it
reclaims the banner's space for the pages below. The choice lasts only for that
process: reconnecting a keyboard or changing language does not reset it, while
restarting HallJoy restores the banner and the one-minute delay. The timer wakes
once; there is no persistent preference or repeating countdown repaint.

Communication errors, a keyboard held by another program, unsupported hardware,
research-only or unavailable support, and known limited-firmware notices remain
visible. They can replace a previously dismissed informational invitation.
The permanent Discord card in Global settings remains available.

Profiles shortcut rows allocate Clear buttons from the content's right edge,
reserve a gap before the scrollbar, and measure the localized button caption.
The profile selector measures its mode label and keeps both controls inset;
dropdown backgrounds and arrow hover fills follow the rounded outer boundary.

Device/model names, ANSI/ISO/JIS variants, physical key legends, user-created
profile/layout/preset names, paths, URLs and configuration identifiers keep their
original values. Changing the language does not alter keyboard compatibility or
hardware support status.

## Persistence and failure behavior

Both hosts validate changes against the Rust language catalog. A stale
selection index leaves the language unchanged. Linux saves the language in
the Default document before switching the translated captions. It also
clears the page cache and releases the previous field focus. The settings
layout uses the new caption widths and wrapped heights on the next frame.

`settings_ini.cpp` stores `Language` in the application's `[Window]` section.
The ordinary atomic window-settings transaction writes and reads it back before
replacement. If saving fails, the previous language and dropdown selection are
restored. Profile-only loads ignore this key, including a manually inserted one.
Factory reset removes the preference together with the other app settings and
therefore runs system language selection again on restart.

## Shared desktop notices

Runtime notices carry a category, a catalog key or numeric arguments.
Only the UI resolves them, using the active language on every draw.
Do not pass an error's display string, a backend label or a formatted
sentence to the banner. Use a typed failure and a localized template.
For output errors substitute the gamepad slot and OS code after lookup.
Keyboard support notices may substitute a model name. Keep the brand
and model literal where those fields are names.

Use `banner_text` for notices, their actions and K4 status messages.
An unknown or empty entry falls back to a localized instruction to open
the log, even in English. A missing key is a test failure. Verify every
runtime category, waiting hint and support advisory in all 23 locales.
The shared desktop and core tests also inject unknown backend messages
to check that the original text cannot reach the user through this path.

## Adding or correcting UI text

The working application uses the [shared Rust catalog](../../src/HallJoyRust/catalog/ui_catalog.rs).
Maintain matching rows in the native reference catalog for comparison.
Supply the same key in every [pack](../../src/HallJoyRust/catalog/languages).
Run `python -B tools/language_packs.py` and the desktop locale tests. The
release preflight validates argument order, named placeholders, embedded
newlines, protected identifiers, pack order and shared key coverage. All
packs must include the same keys, even for indirect messages. Keep the
exact localized caption of Open log in the keyboard testing invitation.

The desktop tests exercise every language name and UI translation with
no installed fonts, verify complex-text round trips and measure support
buttons at four DPIs. The automated checks cannot judge idiom, typography
or the natural reading order of every possible interpolated label.

### Native reference

The source files are under `src/HallJoyProject/HallJoy/`:

- `ui_language.h`: locale metadata, English fallback and refresh revision.
- `ui_translations.inc`: UTF-8 catalog, one row per message, with nine columns in
  the order declared at the top. `Help.*` keys identify the localized explanations.
- `ui_language_win32.h`: explicit native-label registration, refresh broadcast
  and retained-page hover help.

Use `UiText` explicitly at presentation boundaries and `UiCompose` for messages
with runtime values. Use `UiMessage` when a status stays visible across language
changes, and resolve it where it is shown. Do not apply translation to settings
keys, names stored by the user, protocol values or serialized data. Use
`PremiumCombo::AddUiString` for fixed UI options: it translates their appearance
while keeping canonical item text and indices for existing logic. Continue using
`AddString` for user names, hardware and language names. Retained item models keep
English source text and translate when painting, so switching back to English
does not retain a translation from an earlier language.

Use `UiLabel` or `UiCreateWindow` only for fixed UI captions that need live
updates. Never register edit-box contents or user-created names. Keep closed
combo faces in the retained page; show a combo HWND only for its existing popup
interaction. Help and localization do not introduce another scroll architecture.

`ui_language_test.cpp` checks the nine language codes, default/fallback,
representative translations, catalog uniqueness/completeness and printf argument
contracts. The production-linked private-desktop picker test also exercises
selection, saved preferences, old/unknown values, profile isolation, failed-write
rollback and native tooltip visibility. Run the repository's normal native suite
and release build; see the [validation record](../validation/INTERFACE_LANGUAGES_2026-11-15.md).

## Localization coverage and merge readiness

The normal native suite runs the inventory audit. To run it and the stricter
merge-readiness check separately:

    python src/HallJoyProject/tests/ui_localization_coverage_static_audit.py
    python src/HallJoyProject/tests/ui_localization_coverage_static_audit.py --require-complete

The audit requires nine non-empty cells per catalog row and unique message keys.
It compares named-by-index interpolation fields and ordered printf arguments.
It scans explicit localization calls, known native rendering and control
arguments, and indirect producers for profile feedback, support banners, analog
diagnostics, native keyboard status, overlay errors and resource/browser
captions. MIDI settings, tester, output status and MIDI-enabled branches in
the tab and Remap code also reject raw literals outside translation keys,
including prose passed as a runtime substitution value. The guard checks
representative regressions in these paths on each run.

The audit checks placeholder keys and raw text passed as literal dropdown
items, GDI+ drawing calls and layout/shortcut feedback. It also checks the
retained Input Overlay item labels, curve-stat format strings and dependency
dialog fields. Layout-picker action and category labels use AddUiString and
retain their original catalog mapping. Manufacturer, model and user-supplied
names use AddString. Input Overlay editor feedback stores a UiMessage and
resolves it in the current locale. Transient shortcut and delete notices are
dismissed when the language changes. Profile file filters localize the
descriptive text while preserving the original file patterns.

The strict command requires an empty inventory and runs in MSBuild before
compilation, including before Cargo in the Rust working build. The inventory
command reports stale allowlist entries. Add new indirect UI producers to
the audit when they use presentation paths it does not yet check.

Keep system-created profile identifiers (including Default), user-entered
profile names, app names, executable paths, URLs, physical key legends and
device model identifiers verbatim. Translate application-authored text around
those values. Use a complete localized message with placeholders for dynamic
prose so each language can arrange the values naturally. Preserve placeholder
counts and test substitution. Never route arbitrary profile names through
the translation table.

Owner and native-language review still cover readability, terminology and
visual presentation. Automated geometry checks exercise all nine languages
at multiple window widths.

## December 2 localization follow-up

The catalog and native locale tests passed across all nine languages with 762
entries. The layout editor, optional MIDI and dependency source audits passed.
The single Rust working EXE passed 38 image checks and was restarted.
SHA-256: 2285554c94b450d69767ec58943767e757af24a77ddb7b33b693dea947970e54.
The pre-change sources are in .local/backups/ui-localization-20261202-231247.

## Text fit at narrow widths

Measure application captions in the active locale and drawing font during
layout. Size each control for its caption and padding. When a row runs out of
room, allocate another row or wrap descriptive text before falling back to
ellipsis. Use the same rectangles for drawing, popup anchoring and hit testing.
Popup menus and dropdown lists can grow wider than their anchor up to the
display work area. Variable user data such as profile names, port names and URLs
can still use ellipsis when it exceeds that space.

Configuration measures Mode and Preset labels before placing the two dropdowns.
The curve controls and the sections below it move together when the second
group needs another row. The mode names are Smooth and Linear, with localized
equivalents in all nine languages. The two mode values and stored profile data
keep their existing semantics. The executable geometry test checks translated
labels and bounds at three window widths. The Rust geometry tests also vary DPI.

Remap allocates height for its complete help text. Its add buttons and MIDI rows
reflow at narrow widths. Profiles, Global settings, Input Overlay and Mouse to
Stick measure buttons and descriptions before assigning their space. The layout
editor measures its toolbar and inspector. Support banners and the Gamepad Tester
allocate additional lines for long titles, messages and diagnostic text.
