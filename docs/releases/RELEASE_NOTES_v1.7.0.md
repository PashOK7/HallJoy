# HallJoy 1.7.0 for Windows x64

## Play MIDI notes with your analog keyboard

Open **Remap**, choose **Add MIDI Device**, and drag notes onto keys or use
the 88-note QWERTY layout. Open **MIDI** to adjust the velocity curve,
attack and release thresholds, motion filter and pressure. Quick strikes
with too few samples use the end of your velocity curve. Holding Shift
keeps natural notes playable where there is no black key.

Leave the output unselected to monitor notes in HallJoy. To hear them,
select an existing MIDI output. For a DAW, select a MIDI cable as the
output in HallJoy and enable the same cable as an input in your DAW.
HallJoy does not create its own virtual MIDI port. Choose an instrument
in the DAW and enable monitoring on that track.

New profiles start with one gamepad and MIDI off. You can use MIDI on its
own or alongside a gamepad. Editing the velocity curve while holding a
chord keeps the current notes playing. The next attack uses the new curve.

## Share an axis between keys

Bind a stick direction or trigger, then hold **Ctrl** when dropping the
same control from the palette onto another key. Two keys give 50% each
and 100% together. **Shift** adds an independent full-range key. Profiles
remember these groups. Use software output for this on the K4 HE.
Thanks to [tvvoty](https://github.com/PashOK7/HallJoy/pull/18) for the
proposal and implementation.

## Mouse and controls

- Bind mouse buttons or the wheel to gamepad controls. Adjust the wheel
  step size and decay for analog actions.
- Map mouse movement to a stick with its own response curve. **Hold stick
  position** keeps the stick where you left it when you stop moving.
- Block bound mouse buttons with a shortcut and optionally keep left click
  available. Click a slider value to enter a precise number.

## Keyboard input

- HallJoy reads supported keyboards directly over HID. Keyboard and mouse
  curves now have separate live previews.
- Added wired CritHit C-LAVA 81 PRO with automatic ANSI layout selection.
- Added experimental wired Akko 5075 V3 HE support for board 2807 and
  MonsGeek M1 V5 TMR UK ISO support for board 2536.
- Added automatic layout selection for EPOMAKER Magcore 87 and experimental
  EPOMAKER HE80. Updated wired support for AULA HERO84 HE, WIN 68 HE Standard
  and ATTACK SHARK R98 HE.
- NuPhy Air75 HE supports analog input with the
  [open-air75he firmware](https://github.com/androettop/open-air75he/releases/tag/v1.8.0).
  This firmware is specific to the Air75 HE.

Download **HallJoy.exe**. Existing profiles are retained. The Windows
gamepad output uses ViGEmBus. The MIDI output uses Windows MIDI ports.
