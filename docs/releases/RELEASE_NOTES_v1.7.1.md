# HallJoy 1.7.1 for Windows x64

This update moves the Windows app to the shared Rust interface and input
engine. It adds keyboard support and changes how HallJoy delivers input to
games and OBS when the system is busy.

## Keyboards

- Added wired **IPI Cloud98** with automatic 98-key ANSI layout selection.
- Added wired **Redragon Dharma K556RGB-M** with the Brazilian ABNT2 layout.
- **Akko 5075 V3 HE** (board 2807) and **Redragon Otiim Magnetic K729RGB-M**
  now have Supported status over USB. Otiim selects ANSI or ABNT2 from
  the first travel report.
- Improved detection of **Redragon K617 HE** M and MP revisions. The USB
  reader can follow physical keys even when digital assignments are missing
  or remapped. ANSI, ISO and ABNT2 support is experimental.
- Added experimental 2.4 GHz input for **Akko 5075 V3 HE** (board 2807)
  and **MonsGeek FUN60 Pro** (board 2785). Use USB for confirmed support.
  On the FUN60 Pro, press **Fn + U** to select wired mode.

## Gamepad input and OBS

- Windows gives keyboard reading and virtual gamepad output higher priority.
  HallJoy skips unnecessary drawing when a full-screen game covers its window.
- When output falls behind, HallJoy can skip intermediate points in a
  continuous stick or trigger movement. It keeps movement starts, direction
  changes, returns to neutral and button presses and releases.
- **Input Overlay** streams changes over one local connection and redraws
  only the affected keys. A brief tap between frames can appear for one
  frame at its measured depth without extending the gamepad press.
- **Gamepad Tester** shows per-keyboard activity, update rate and the age
  of the last report. HallJoy warns when an established connection becomes
  unstable.

## Windows interface and profiles

- The shared interface uses Segoe UI on Windows. The pause notice stays
  over the keyboard preview. Mouse button labels scale with the preview.
- Game selection and profile import and export use Windows file dialogs.
  Profile switching follows changes to the active window title and can
  show a brief notification over the game.
- Improved shortcut handling for analog keys, modifiers and paused input.
  Adjusted drag and drop for quick assignments and releases outside the window.
- Fixed handling of held mouse buttons during input blocking and MIDI
  control releases when switching profiles.
- HallJoy can recover a damaged profile at startup and reports when
  recovery needs attention.

## Updating

Download **HallJoy.exe**. Existing profiles are retained. Windows gamepad
output uses ViGEmBus. MIDI uses an existing Windows MIDI output.

If you use **OBS**, refresh the HallJoy Browser Source once after the update
to load the new overlay. You can keep the same URL.
