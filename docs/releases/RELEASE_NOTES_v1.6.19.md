# HallJoy 1.6.19

## Interface and startup

- Choose your language in Global settings. English is the default, with German,
  French, Italian, Spanish, Russian, Japanese, Korean and Simplified Chinese
  also available. The language changes immediately and is saved independently
  of profiles. Profile names, including Default, stay as entered.
- Prompts, status messages and Input Overlay feedback follow the selected
  language. English tabs keep their original size. Russian and East Asian text
  use appropriate Windows fonts when available.
- Start with Windows is available in Global settings. When minimize-to-tray is
  enabled, HallJoy starts in the tray at sign-in.
- Informational keyboard notices can be dismissed for the current session after
  one minute. Connection and firmware limitation warnings stay visible.

## Gamepad controls

- Gamepad Tester refreshes stick, trigger and button readings as the virtual
  controller report changes.
- Hold Shift while dropping LT or RT to add another key. Each virtual trigger
  accepts up to eight keys and uses the strongest value after applying the curves.
- A single key can use a separate response curve for each assigned action.
  Set a global activation threshold for digital buttons and the D-pad and
  override it per key. Sticks and analog triggers remain continuous.
- Resume waits for an in-progress Pause to finish before restarting input. The
  shortcut can also work in the focused HallJoy window while input is paused.
- Keychron K4 HE onboard profiles support these threshold and curve settings
  with compatible custom firmware. Onboard profiles accept one key per trigger.

## Now supported

- **Akko** 5075 V5 HE-B (USB board 3951), MOD68 HE (USB board 3163) and
  TAC75 HE (wired BY variant).
- **IPI** Flash 75 PRO / Gemini Seven-Star (wired USB) with its automatic ANSI layout.
- **MCHOSE** Ace 68 GT (wired USB) with its automatic ANSI layout.
- **MonsGeek** FUN68 HE (USB board 3091), FUN87 HE (USB board 4088) and
  MG75S HE (board 1674, USB `3151:5009`, RF firmware 2.00). The alternate MG75S
  USB `3151:4035` remains experimental.
- **Rampage** ZENITH PRO (USB board 2310) and **URX** Core 75HE (USB boards 4175,
  4248 and 4325).

## New and improved experimental support

- **SteelSeries Apex Pro Mini Wireless (2022)** adds experimental analog over USB
  and through the paired 2.4 GHz receiver on stock firmware 3.24.1. HallJoy
  automatically selects its ANSI layout. Hardware feedback for both modes is
  welcome. [Issue #13](https://github.com/PashOK7/HallJoy/issues/13)
- **MonsGeek FUN60 Max** board 2306 supports experimental analog over USB and
  2.4 GHz with automatic ANSI layout selection. The receiver uses factory key
  assignments.
- **HATOR Skyfall 65 MAG Ultima 8K Wireless** gains the wired USB variant
  `379A:1809` and automatic ANSI or ISO layout selection.
- **AULA WIN68 HE Standard** gains a dedicated wired analog path and automatic
  ANSI layout. Its support status returns to Experimental pending a hardware
  retest. WIN68 HE Pro and Max use a separate input path.
- **FuryCube M30HE** adds wired analog on the reviewed stock 1.11 build and first
  onboard profile. **MADLIONS Nano68 Pro** adds wired analog on reviewed stock
  1.08 and 1.10 builds. Device access and firmware behavior still need wider testing.
- **JEDEL KL166**, **MCHOSE Ace 68 III** and **Womier M68 HE Pro** receive wired
  detection or input improvements. **Everglide SU75 Pro V2 / SU75 Ultra** gains
  automatic selection of its own ANSI layout after live analog is verified.

## Keyboard fixes and availability

- The Jet75-family reader stays ready during idle periods to reduce the chance of
  missing an event. Open log records Ace 68 II depth and release events for bound
  keys to help diagnose the reported sticking issue.
- Improved depth reply handling on Akko MOD007 V5 HE and 5087 V3 HE, and wireless
  receiver startup and shutdown on EPOMAKER HE108.
- HallJoy can flag a Virtual Gamepad conflict on NuPhy Halo65 HE, BH65, Field75 HE
  and WH80 when analog travel is missing. Stock ASUS ROG Falcata 8.00.24 shows a
  dedicated unavailable-support notice over wired USB.
- MIDI remains in development. The standard Windows build provides gamepad output.

[Full keyboard list and support statuses](https://docs.google.com/spreadsheets/d/1ueQ4labXpuBOmGjCkUcJllNJ68Jzx4py2MuQm-p-R7c/edit#gid=0)
