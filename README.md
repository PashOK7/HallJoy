# HallJoy

**Gamepad and MIDI controls for analog keyboards**

HallJoy is a free, open-source Windows app that turns your analog keyboard
into a virtual Xbox controller, a MIDI controller, or both.
Press a key halfway to ease into a turn, or strike it harder to play a louder
note. HallJoy reads real key travel directly from supported keyboards over HID.

Looking for a **keyboard gamepad mod**? [Check your model and connection](docs/KEYBOARD_SUPPORT.md)
before choosing a setup. The guide also covers [AI-assisted keyboard support](docs/KEYBOARD_SUPPORT.md#if-you-can-work-on-the-code).

- Map keys to buttons, sticks, and triggers on up to four virtual Xbox controllers.
- Tune response curves, deadzones, and sensitivity for each binding.
- Play MIDI notes with adjustable velocity and pressure, or start with the
  88-note QWERTY layout.
- Bind mouse buttons and the scroll wheel, or use mouse movement to control a stick.
- Choose how opposing directions interact with last-key priority and Snap Stick.
- Block normal keyboard or mouse input for bound controls.
- Save profiles and share custom keyboard layouts as `.ini` files.
- Check live input in the keyboard preview, Gamepad Tester, and MIDI Tester.
- Show your inputs on stream with the browser-based Input Overlay for OBS.

## Video overview

[Watch HallJoy on YouTube](https://youtu.be/MI_ZTS6UFhM?si=Cpn9DY95S9no9ncJ).

## Why HallJoy exists

I bought a DrunkDeer A75 Pro HE and wanted a native gamepad mode, but could not
find one that matched what I needed. So I built HallJoy with heavy ChatGPT assistance, 
then kept improving it feature by feature.

I didn't write a single line of code, I'm not a programmer, even this readme
file was written by chatgpt and claude completely except for this paragraph 🙂

## Requirements

- Windows 10 or 11 (x64) and a [supported analog keyboard](#compatible-keyboards).
- For virtual Xbox controllers, install ViGEmBus 1.22.0 from HallJoy.
- For MIDI playback, choose a Windows MIDI output or route notes to a DAW.

## Quick start

1. Download [HallJoy.exe](https://github.com/PashOK7/HallJoy/releases/latest/download/HallJoy.exe)
   and run it. The app is portable.
2. For gamepad output, choose **Install ViGEmBus 1.22.0** if prompted and
   follow the setup instructions. For music, see [MIDI on Windows](#midi-on-windows).
3. Close any connected keyboard web-driver tabs; they commonly conflict with
   HallJoy. Desktop software such as Razer Synapse does not necessarily conflict
   and can stay open if everything works.
4. Leave **Automatic layout** enabled to select a recognized keyboard and apply
   supported device remaps. If detection is unavailable or multiple supported
   keyboards are connected, select a layout manually. Manual layouts use factory
   key assignments.
5. Assign controls on the **Remap** tab, tune curves and behavior in
   **Keyboard**, and verify the result in **Gamepad Tester**.

## Combine keys on one stick direction or trigger

Drag a direction or trigger from **Remap** to a key. Hold **Ctrl** when
dropping the same control from the palette onto a second key. Each key
now supplies up to 50% of the range. Press both fully for 100%. The group
averages the values after applying the curves, including keys at rest.

Use **Shift** instead to add an independent full-range key. The strongest
independent key or group wins. A plain drop replaces the assignment.
Ctrl-dragging an existing key copies its binding. For a K4 HE, use the
software gamepad for grouped directions or multiple keys on one trigger.

## MIDI on Windows

1. Choose **Remap > Add MIDI Device**. Drag notes onto keys or choose the
   88-note QWERTY layout. New profiles start with one gamepad and MIDI off.
   Once MIDI is enabled, you can turn off the gamepad or use both together.
2. Open **MIDI** to adjust the velocity curve, thresholds and pressure.
   Check the notes in **MIDI Tester**. Leaving the output blank enables
   monitoring without sending notes.
3. For sound, select an existing Windows MIDI output. For a DAW, choose a
   virtual MIDI cable as the HallJoy output and the same cable as your
   instrument track's input. Enable monitoring in your DAW. HallJoy does
   not install a virtual MIDI cable.

## Compatible keyboards

The lists cover analog versions of the models below. The [keyboard support spreadsheet](https://docs.google.com/spreadsheets/d/1ueQ4labXpuBOmGjCkUcJllNJ68Jzx4py2MuQm-p-R7c/edit#gid=0) also covers models under investigation.

## Supported

**AJAZZ:** AK680 MAX HE, AK820 MAX HE Wired RGB (**Warning:** AK820 MAX revisions with Sonix boards are not supported)  
**Akko:** 5075 V3 HE, 5075 V5 HE-B, 5075 V5 TMR, MOD68 HE, TAC75 HE (BY)  
**ATK:** Hex80, RS6 V2, RS8 Air (wired ANSI)  
**ATTACK SHARK:** R85 HE, R98 HE, X65 Pro, X82 HE  
**AULA:** AG75, HERO84 HE, WIN 60 HE MAX, WIN 60 HE, KP-TE153, MINI 60 HE, MINI 60 HE Pro, MINI 60 HE MAX, WIN 68 HE  
**CHERRY XTRFY:** MX 8.2 Pro TMR Wireless (USB)  
**CORSAIR:** K70 PRO TKL  
**CritHit:** C-LAVA 81 PRO  
**Dark Project:** ALU87B Gamma  
**DrunkDeer:** A75, A75 Pro, G60, G65, G75  
**E-YOOSO:** HZ-94  
**EPOMAKER:** HE108, HE65 V2, HE75 V2 TMR, Magcore 87  
**Everglide:** SU75 Pro V1  
**FREEWOLF:** F68  
**GamaKay:** TK75 HE V2 US, TK75 TMR  
**GravaStar:** Mercury V75  
**HATOR:** Skyfall 65 MAG Ultima 8K Wireless, Skyfall 80 MAG Ultra 8K  
**IPI:** Cloud98, QBZ75, Aurora 75, Flash 75 PRO / Gemini Seven-Star  
**IROK:** MG75 Max, NA87  
**Keychron:** Q1 HE, Q2 HE ANSI, Q3 HE, Q4 HE ANSI, Q5 HE, Q6 HE, Q12 HE, K2 HE, K4 HE, K6 HE ANSI, K8 HE, K10 HE ([custom firmware](https://analogsense.org/firmware/) required)  
**LANGTU:** BOOM68-USB  
**Lemokey:** P1 HE  
**MADLIONS:** MAD 68 Pro R, MAD60HE, MAD68 HE V2 Flagship, MAD68HE, MAD68R, NANO68 Pro  
**MCHOSE:** Ace 60 Pro, Ace 68 Air II, Ace 68 Air III, Ace 68 GT, Jet 75 II, Mix 87 III  
**MonsGeek:** FUN60 Pro (USB), FUN60 Ultra HE, FUN60 Ultra TMR, FUN68 HE, FUN87 HE, M1 V5 TMR, M2 V5 HE, MG75S HE  
**NuPhy:** Air60 HE, Air75 HE ([custom firmware](https://github.com/androettop/open-air75he/releases/tag/v1.8.0) recommended), Field75 HE  
**Razer:** Huntsman V2 Analog, Huntsman Mini Analog, Huntsman V3 Pro, Huntsman V3 Pro Mini, Huntsman V3 Pro Tenkeyless  
**Rampage:** ZENITH PRO  
**Redragon:** K556RGB-M (Dharma ABNT2), K617 HE, K673RGB-M, K686 HE, Kumara RT Magnetic K552-M, Otiim Magnetic K729RGB-M  
**Royal Kludge:** RK68 HE  
**SayoDevice:** O3C  
**SteelSeries:** Apex Pro  
**URX:** Core 75HE  
**Weikav:** EG75 HE  
**WLMOUSE:** Ying75  
**Womier:** SK75 TMR  
**Wooting:** 60HE, 60HE+, 60HE v2, 80HE, 80HE+, One, Two, Two HE, UwU, UwU RGB  
**YUNZII:** RT75 Pro

### Experimental support

These models have analog input and gamepad bindings. Hardware validation or layout coverage is still in progress.

**AIM1:** MATATAKI US  
**AJAZZ:** AK680MC, ALUX60, ALUX68 AIR, ALUX68 PRO, NS67, NS67 PRO, NS87  
**Akko:** 5075 V5 HE, 5087 V3 HE, MOD 007 V5 HE, MOD007B V3 HE, MOD007S V3 HE, Ray68 HE, TAC75 HE (RongYuan)  
**ANGRYSHARK:** Final 75  
**ANTGAMER:** AGK75 PRO, AGK75 U2, AGK87  
**ARDOR GAMING:** Radiant, Viper  
**ASTROMEDA:** AMGK80-001  
**ATK:** 60 RX, 68 RX, 68 V2 Pro, 68 V3, EDGE 60 HE, EDGE 63 HE, EDGE 75 HE, RS6, RS6 Air, RS6 Cube, RS6 Ultra, RS6 Ultra+, RS6+, RS63 Air, RS7, RS7 Air, RS7 Turbo, RS7 V2, RS7 V2 Ultra  
**ATTACK SHARK:** Beat75, K85, K85 Pro HE, R68 HE, R82 HE, R82 Pro HE, R85 Ultra, R86 Pro HE, R98 GT, R98 Pro, R98 Ultra, X60 HE, X65, X65 HE, X68 HE, X68 MAX, X68 Pro HE, X68 Ultra, X82 Pro HE, X820 Pro, X85 Ultra, X87 Ultra, X96 HE, X98 HE  
**ATWO:** GK7 MX  
**AULA:** HERO 68 Air, HERO 68 HE, HERO 68 HE PRO, HERO 68 MINI, HERO 99 HE, WIN 60 HE PRO, WIN 68 HE MAX, WIN 68 HE PRO, WIN 68 HE Ultra  
**Blackstorm:** Renegade HE  
**Bloody:** MS98 Plus (USB)  
**BOYI:** H60 Pro  
**CHERRY XTRFY:** K5 Pro TMR Compact  
**Chilkey:** Slice75 HE  
**COLORFUL:** QY98 Ultra  
**CORSAIR:** VANGUARD PRO 96  
**DARKFORCE:** Fib(68)  
**DSPIXEL:** DS KEY, Magic 80  
**E7:** 68 PRO V2  
**EDRA:** EK368RT  
**EPOMAKER:** G84 HE, G84 HE JIS, HE60 Lite, HE60 Wired, HE60 Wireless, HE65 Mag, HE68 Lite, HE68 Mag, HE75 Mag, HE75 V2, HE80  
**Everglide:** SU75 Pro V2 / SU75 Ultra  
**EvoFox:** Ronin HS65  
**EWEADN:** DEEP68 HE, DEEP68 Pro HE, DEEP80 HE, DEEP80 Max HE, DEEP80 Pro HE, DK63 HE, DK63 Star HE, DK68 HE, DK68 Pro HE, DK68 Star HE, DK68 V2 HE, DK75 E HE, DK75 HE, DK75 Pro HE, DK80 HE, ES68, ES68 EVO, ES68 Lite, Gamma75 HE EXX, SEEK75, SMART 875 HE, V99, X87HE, ZAP68 HE, ZAP68 SE, ZAP68 Ultra HE, ZAP87 HE  
**FL ESPORTS:** Blend HE, D75 HE, D98 HE, FL750, Flame65S, GP75 HE, GP87 HE, MK870 HE, NX108, NX68 Pro, X80 HE  
**FREEWOLF:** F68 PRO  
**Fuego:** GKB904  
**Funbey:** AST V68, Coke V68  
**Fury:** Kanabo K6  
**FuryCube:** M30HE, M35HE  
**G TUNE:** GMK82  
**GamaKay:** NS68, NS75, TK75 HE, TK75 HE V2 UK ISO  
**Game Arena:** GKX68 MAGNUM  
**GAMEBOOSTER:** RAPID HE  
**GAMEPOWER:** Nexa HE60 1K, Tirus HE80  
**GamePro:** MK160B MAX  
**GravaStar:** Mercury V75 Lite, Mercury V75 Pro  
**HATOR:** Skyfall 65 MAG Ultra 8K, Skyfall 80 MAG Ultima 8K Wireless  
**HAVIT:** KB900L, KB904L  
**HAWK Gaming:** HK550, HK610S  
**IDEEZ:** SWIFT X85  
**IDJ:** H60HE  
**IPI:** AURORA65, AURORA65W, Aurora75 PRO, flash68, QBZ65, RAIN65  
**IROK:** Mars68 Pro, Mars75, Mars75 Pro, Mercury68, Mercury68 Max, Mercury68 Pro, Mercury68 SE JingTai V2, MG68 Plus, MG75 Pro, NA87 Pro, ND63, ND63 Ultra, ND68 Pro, RA68  
**IYX:** MU68 Pro  
**JEDEL:** KL166  
**JINGSU:** KA67, KB98, KCC04A, KE87  
**Keychron:** K3 HE, Q1 HE 8K, Q3 HE 8K, Q5 HE 8K, Q6 HE 8K  
**Keydous:** NJ68 Pro-CP, NJ80-CP V3 HE, NJ81-CP, NJ81-CP V3 HE, NJ98-CP, NJ98-CP V4 HE, NJ98-CP V4S TMR  
**KiiBOOM:** Cybrix29  
**Koda:** A68  
**KYSONA:** KM82 HE  
**LinkerFoo:** LF67R1  
**Logitech G:** PRO X2 RAPID  
**LOMZ:** 75S  
**M4G:** MAG 68 HE  
**MageGee:** AIR68, Captain87 JIS, MK-BOX  
**MAMBASNAKE:** M82 HE, X60 HE  
**MCHOSE:** Ace 60, Ace 60 Pro Nordic, Ace 60X I, Ace 60X II, Ace 68 I, Ace 68 II, Ace 68 III, Ace 68 Air 2, Ace 68 Turbo 8K, Ace 68 V2 III, Ace 75 8K, GT75, Jet 75 I, Mix 87 I, Zero75X  
**MechLands:** M75  
**MEETION:** Magic A68, Magic A75  
**MelGeek:** MADE68 Air  
**MICROPACK:** K-68M  
**MonsGeek:** FUN60 Max, FUN60 Pro (2.4 GHz, boards 2463, 2600 and 2785), FUN60 Ultra HE (board 2381), FUN75, M1 V5 HE, M3 V5 HE  
**MSI:** STRIKE 700 HE  
**Neo:** Neo65 Sonic HE+  
**Ninjadog:** Varna Atlas  
**NOS:** C800 ALU UK  
**Nova Gaming:** GK505 Eon  
**Nyfter:** Nyfboard HE 61K, Nyfboard HE 82K  
**Oniverse:** Maegnus  
**OUSAID:** HG68 HE  
**PIIFOX:** DEFENDER 68, ER75 PRO  
**PSYCommu:** PSY P1  
**Rampage:** KAISEL  
**Razer:** Tartarus Pro  
**Redragon:** K673WB-RGB-M  
**Royal Kludge:** A72HE  
**ROYALAXE:** X68  
**SALPIDO:** SHOT209  
**SARU:** KX69HE, KX78HE  
**SAVIO:** ASTRAL  
**Skyloong:** GK61 HE, GK68 HE, GK75 HE  
**SteelSeries:** Apex Pro Gen 3, Apex Pro Mini Wireless, Apex Pro TKL, Apex Pro TKL Gen 3  
**Sunsonny:** N-J100  
**Syntech:** Chronos 68  
**Titan Nation:** Storm68, TITAN60 PCB, TITAN68HE  
**UluGames:** Howl 75  
**URX:** Core68 HE  
**Valkyrie:** VK 99 Gaming Naruto, VK Mag68, VK Mag68 Max, VK Mag75, VK Mag75 Lite, VK Mag75 Max, VK Mag75 Pro, VK NB68, VK NB68 Max  
**Veekos:** Shine60 HE  
**Womier:** M68 HE Pro, SK61 HE  
**XINMENG:** Beat65, Beat68, Beat75, X87 TMR, X98 V3, Zero 68

## Support

For a new keyboard, setup help or a game-specific question, join
[HallJoy Discord](https://discord.gg/X5QsZJdN5a). For a keyboard request,
include the exact model, connection mode and a reviewed **HallJoy.log** in
**#keyboards**. Unknown compatibility means the model still needs investigation.

[Report a reproducible bug](https://github.com/PashOK7/HallJoy/issues/new?template=bug_report.yml)
or [propose a feature](https://github.com/PashOK7/HallJoy/issues/new?template=feature_request.yml).
See the [keyboard guide for users and AI assistants](docs/KEYBOARD_SUPPORT.md)
for compatibility checks and protocol reports.

## Contributing

I welcome focused keyboard implementations and bug fixes. Please discuss new
features with me before writing code. Keep one logical change per PR and read
the [contribution rules](.github/CONTRIBUTING.md) first.

## Input Overlay for OBS

Input Overlay renders the current keyboard layout and real HE key travel on a
transparent browser canvas. It is served locally on `127.0.0.1` and does not
publish your input to the internet.

To add it to OBS:

1. Open the **Input Overlay** tab in HallJoy.
2. Click **Start server**.
3. Copy the address using the URL field.
4. Add a **Browser** source in OBS and paste the copied URL.
5. Set the Browser Source size to match the proportions of your keyboard layout.

You can configure the fill direction, choose raw key travel or the value after
curves, change indicator and label colors, select the label font, size and
shadow, and adjust the refresh interval. Available visual effects include
Smooth response, Glass keys, Bloom, Edge sweep, Micro-scale, Label contrast,
and Rim lighting.

## Keyboard layout editor

The visual layout editor can move, add, and delete keys; change labels, HID
usages, dimensions, positions, and spacing; and save the result as a preset.
Each preset is a standalone `.ini` file, so layouts can be backed up or shared
with other HallJoy users. Layout selection is independent from the hardware
protocol used to obtain analog values.

## Saved data and portable mode

HallJoy stores user data under `%LOCALAPPDATA%\HallJoy` by default:

- `settings.ini` contains the main settings and Default profile, including bindings;
- `GlobalProfiles\` contains additional profile settings and bindings;
- `Layouts\` contains saved custom or edited keyboard layouts; built-in layouts
  are embedded in HallJoy and do not need to be written here on startup;
- `CurvePresets\` contains response-curve presets.

To use an intentionally portable installation, create an empty
`HallJoy.portable` file beside `HallJoy.exe` in a writable directory before the
first start. HallJoy will then keep its data beside the executable. Without that
marker, writable state remains in `%LOCALAPPDATA%` and is not mixed with program
files.

## Troubleshooting

If HallJoy starts but every analog value remains at zero:

1. Close connected web-driver tabs. If input is still missing, temporarily close
   the desktop configurator to check for a conflict; closing it is not normally
   required when HallJoy already works.
2. Check the keyboard firmware and software mode. On some keyboards a vendor
   **Turbo**, performance, or compatibility mode can stop exposing the analog
   interface used by external applications.
3. Reconnect the keyboard, restart HallJoy, and inspect **Keyboard** and
   **Gamepad Tester** for the detected route and live values.
4. If the problem persists, see [Support](#support).

## License

HallJoy uses dual licensing:

- open-source use is available under [AGPL-3.0](LICENSE);
- a separate [commercial license](docs/legal/COMMERCIAL_LICENSE.md) is available for
  proprietary distribution, embedding, or licensing without AGPL obligations.

Commercial licensing inquiries: Discord **`pash.ok`**. Third-party components
and their licenses are listed in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Optional setup packaging is available for users who prefer installation.
HallJoy remains a standalone EXE; the installer is built separately and is never
required. See [optional installer packaging](docs/development/WINDOWS_INSTALLER.md).
[Portable helpers and backups](docs/PORTABLE.md) · [input and privacy](docs/INPUT_AND_PRIVACY.md) · [driving example](docs/DRIVING_SETUP.md).
Quick-start translations: [Русский](docs/translations/README.ru.md), [Español](docs/translations/README.es.md), [Français](docs/translations/README.fr.md), [Italiano](docs/translations/README.it.md), [Deutsch](docs/translations/README.de.md), [简体中文](docs/translations/README.zh-CN.md), [日本語](docs/translations/README.ja.md), [한국어](docs/translations/README.ko.md), [हिन्दी](docs/translations/README.hi.md).

## Building from source

Install Visual Studio 2022 C++ Build Tools (including x64 Clang), Python 3.12,
Git, Rust (MSVC toolchain), and PowerShell. Clone the repository and run `BUILD.cmd`.
The executable is created at `build\bin\Release\x64\HallJoy.exe`.
See the [build guide](docs/development/BUILD_README.txt) for incremental builds
and the staged replacement of a running HallJoy.
