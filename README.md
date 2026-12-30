# HallJoy

**Gamepad and MIDI controls for analog keyboards**

HallJoy reads how far you press each key and turns that into a virtual Xbox
controller, MIDI notes, or both. Press a key halfway to take a corner gently.
Hit it harder to play a louder note. It is free, open source and talks to the
keyboard directly over HID.

- Up to four virtual Xbox controllers. Any key can be a button, stick or trigger.
- Separate curves, deadzones and sensitivity for each binding.
- MIDI notes with velocity and pressure, including an 88-note QWERTY layout.
- Mouse buttons and the wheel as bindings, or mouse movement as a stick.
- Last-key priority and Snap Stick for opposite directions.
- Bound keys and mouse buttons can be hidden from the game.
- Profiles that switch with the game in focus.
- A browser overlay that shows your key travel in OBS.
- 26 colour themes and 23 interface languages.

[Watch HallJoy on YouTube](https://youtu.be/MI_ZTS6UFhM?si=Cpn9DY95S9no9ncJ).

## Why HallJoy exists

I bought a DrunkDeer A75 Pro HE and wanted a native gamepad mode, but could not
find one that matched what I needed. So I built HallJoy with heavy ChatGPT assistance, 
then kept improving it feature by feature.

I didn't write a single line of code, I'm not a programmer, even this readme
file was written by chatgpt and claude completely except for this paragraph 🙂

## Quick start

You need Windows 10 or 11 (x64) and a [supported keyboard](#compatible-keyboards).
For Windows on ARM, Linux and macOS see [all downloads](docs/DOWNLOADS.md).

1. Download [HallJoy.exe](https://github.com/PashOK7/HallJoy/releases/latest/download/HallJoy.exe)
   and run it. There is nothing to install.
2. For a virtual Xbox controller, let HallJoy install **ViGEmBus 1.22.0** when it
   asks. For music, go to [MIDI](#midi) instead.
3. Close the browser tab with your keyboard's configurator. Two programs reading
   the same keyboard often get in each other's way. Desktop software such as
   Razer Synapse can usually stay open.
4. Leave **Automatic layout** on. If your keyboard is not recognized, or several
   are connected, pick the layout by hand.
5. Drag controls onto keys in **Remap**, adjust the feel in **Keyboard**, then
   look at the result in **Gamepad Tester**.

## Several keys on one stick or trigger

A plain drop replaces what the key did before. Two modifiers change that:

- **Ctrl** puts keys into a group. With two keys, each gives up to half of the
  range, and both together give all of it.
- **Shift** adds an independent key with the full range. The strongest one wins.

Ctrl-dragging a key that already has a binding copies it. On a K4 HE, use the
software gamepad for groups and for several keys on one trigger.

## MIDI

1. Choose **Remap > Add MIDI Device** and drag notes onto keys, or load the
   88-note QWERTY layout.
2. In **MIDI**, set the velocity curve, thresholds and pressure. **MIDI Tester**
   shows what each key plays, even with no output selected.
3. To hear it, select a Windows MIDI output. For a DAW, install a virtual MIDI
   cable, select it in HallJoy and use it as the input of your instrument track.
   HallJoy does not include one. Turn on monitoring in the DAW to hear the notes.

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

### No profile for your keyboard yet

HallJoy also has layouts for keyboards it cannot read yet, such as IQUNIX EZ60 to
EZ80 HE, Akko 3061S HE, MelGeek MADE84 Pro and Varmilo Minilo75 HE. They were drawn
from manufacturer photos and only show the keys. Analog input still needs support
for that keyboard. Ask for it on [Discord](https://discord.gg/X5QsZJdN5a).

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

1. Open **Input Overlay** and click **Start server**.
2. Copy the address and add it to OBS as a **Browser** source.
3. Give the source the same proportions as your layout.

Under **Shown keys** you can limit the overlay to WASD or the arrow keys. Labels
and depth of the other keys are then not sent to the browser. The server listens
on `127.0.0.1`, so other computers cannot open the page.

To test a keyboard, turn on **Show pressed keys and percent at /data** and open
`http://127.0.0.1:8765/data`. The page draws your keyboard in 3D. The keys go down as
far as you press them, with the travel in percent, and a key that chatters is marked in
orange. Drag to turn it, scroll to zoom, double-click to go back. The page is off by
default, saves nothing and follows **Shown keys**. It shows passwords as well, so keep it
off your stream.

## Layout editor

Move, add and delete keys, change labels, sizes and spacing, and save the result
as an `.ini` file you can share. Hover over a layout in the list to preview it.
Changing the layout does not change how HallJoy reads the keyboard.

## Languages and themes

Both are in **Global settings**. English, Korean, Japanese, Russian, Spanish,
Italian, French, German and Simplified Chinese came first. Ukrainian, Polish,
Portuguese, Traditional Chinese, Arabic, Hindi, Indonesian, Turkish, Vietnamese,
Bengali, Urdu, Persian, Dutch and Romanian are new, and no native speaker has
read them yet. Corrections are welcome: every new language is one JSON file in
[`src/HallJoyRust/catalog/languages`](src/HallJoyRust/catalog/languages).

## Updates

HallJoy sends nothing until you ask it to. In **Global settings** you can click
**Check for updates**, or turn on **Check for updates at startup** or **Check once a
day**. Both are off. Each check asks GitHub for the latest release of `PashOK7/HallJoy`.
GitHub sees your IP address and the name `HallJoy-Update-Check`, nothing about you or
your keyboard.

Nothing is downloaded or installed until you click. The SHA-256 shows that the file was
not damaged. It does not prove who published it: releases are not signed yet.

On Windows, **Install update** downloads the file, compares its SHA-256 and swaps it
when you confirm the restart. If the new version closes with an error in its first
seconds, the old one comes back. The replaced file stays next to it as
`HallJoy.previous.exe`. If you used the setup program, run the newer setup instead.
On Linux this also works for the portable archive. An installed `.deb` is downloaded,
checked and opened in the system installer.

## Where your data is

Settings, profiles, layouts and curves are in `%LOCALAPPDATA%\HallJoy`.
To keep them next to the program, create an empty file named `HallJoy.portable`
beside `HallJoy.exe` before the first start.

If the `Layouts` folder has more than 2048 entries or 64 MiB of layouts, HallJoy
starts with the built-in ones and says so in the settings. Your files stay as they are.

## If every value stays at zero

1. Close the keyboard's browser configurator. If that is not enough, close its
   desktop program too.
2. Turn off **Turbo** or similar modes. On some keyboards they switch off the
   analog data HallJoy needs.
3. Reconnect the keyboard and restart HallJoy. **Gamepad Tester** shows whether
   reports arrive.
4. Still nothing? Click **Copy summary** in **Global settings** and paste it on
   [Discord](https://discord.gg/X5QsZJdN5a). It contains the version, system and
   counters. You see the text before it is copied.

## More documentation

- [Input and privacy](docs/INPUT_AND_PRIVACY.md)
- [Portable copies and backups](docs/PORTABLE.md)
- [Driving example](docs/DRIVING_SETUP.md)
- [HallJoy on Linux](docs/development/LINUX_DESKTOP.md)
- [Optional Windows installer](docs/development/WINDOWS_INSTALLER.md)

Quick-start translations: [Русский](docs/translations/README.ru.md), [Español](docs/translations/README.es.md), [Français](docs/translations/README.fr.md), [Italiano](docs/translations/README.it.md), [Deutsch](docs/translations/README.de.md), [简体中文](docs/translations/README.zh-CN.md), [日本語](docs/translations/README.ja.md), [한국어](docs/translations/README.ko.md), [हिन्दी](docs/translations/README.hi.md).

## Building from source

Install Visual Studio 2022 C++ Build Tools with x64 Clang, Python 3.12, Git, the
MSVC toolchain of Rust, and PowerShell. Then run `BUILD.cmd`. The result is
`build\HallJoy.exe`, the same file as `build\bin\Release\x64\HallJoy.exe`. The [build guide](docs/development/BUILD_README.txt)
covers incremental builds.

## License

HallJoy uses dual licensing:

- open-source use is available under [AGPL-3.0](LICENSE);
- a separate [commercial license](docs/legal/COMMERCIAL_LICENSE.md) is available for
  proprietary distribution, embedding, or licensing without AGPL obligations.

Commercial licensing inquiries: Discord **`pash.ok`**. Third-party components
and their licenses are listed in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
