# Next release (unreleased)

- Added experimental wired support for the Akko 5075 V5 TMR (ANSI, board 3800), including automatic layout selection and remapped keys.

- Keydous NJ98-CP V4S on 2.4 GHz now retries a missing matrix page after checking the keyboard identity. This addresses a stall that could leave a stick off-center after release.

- Redragon K617 HE (USB) is now listed as Supported. HallJoy no longer shows the hardware testing warning for its ANSI, ISO and ABNT2 layouts.

## Interface

- 14 more languages: Ukrainian, Polish, Portuguese, Traditional Chinese, Arabic,
  Hindi, Indonesian, Turkish, Vietnamese, Bengali, Urdu, Persian, Dutch and
  Romanian. Native speakers have not reviewed them yet.
- Arabic, Urdu and Persian read from right to left. Until the text is ready, or if
  Windows has no font for the language, the window stays in English.
- 26 colour themes. Hover over one to try it, click to keep it.
- **Processor threads** in Global settings can keep HallJoy on the last 2, 4 or 8 threads,
  away from the ones that games use most. Windows and Linux only. The system decides
  until you choose.
- Optional window shortcuts: hold F8 for Gamepad Tester, press Ctrl+K and then
  Ctrl+T for the next theme. They are off by default.
- The support banner can be closed after one minute.

## Updates

- HallJoy can look for a new release of PashOK7/HallJoy at startup or once a day. Both
  are off until you turn them on in Global settings. **Check for updates** asks right away.
- Only the time of the last check is saved. GitHub sees your IP address and the name
  `HallJoy-Update-Check`. Downloads still need a click.
- A new version that hangs while it is checked no longer blocks the update, and
  **Cancel** works at every step.
- If the old version cannot be put back after a failed update, HallJoy says so and
  shows where it is.
- On Windows, HallJoy can download the release, compare its SHA-256 and replace
  itself after a restart. It goes back to the old file if the new one fails to start.
- On Linux, the portable archive updates itself in the same way. For an installed `.deb`,
  HallJoy downloads the new package, checks it and opens the system installer.

## Layouts and overlay

- GamaKay TK75 HE V2 has a UK ISO layout. HallJoy selects it automatically for board
  3138, which is still experimental.
- Ten layouts drawn from manufacturer photos: IQUNIX EZ60, EZ63, EZ75 and EZ80 HE,
  Akko 3061S HE, MelGeek MADE84 Pro, Razer Huntsman V3 HE Magnetic Mini 65%, LUMINKEY
  Magger68 HE Performance, Varmilo Minilo75 HE and EPOMAKER HE30. They do not add
  analog support for these keyboards.
- The layout list shows a preview and ignores spaces and hyphens in the search.
- The layout editor warns about overlapping keys.
- Input Overlay can show only WASD or the arrow keys.
- An optional page at `/data` draws the selected keyboard in 3D. Its keys follow the real
  travel, with the value in percent, and chatter is marked. It is off by default.
- Silent connections can no longer keep OBS out of Input Overlay.

## Packages

- `HallJoy-portable.zip` keeps settings and profiles beside the program on Windows.
- New: Windows on ARM64, as a program, an installer and a portable archive.
- The macOS test build is a disk image and a ZIP archive for Apple Silicon, Intel or both.
  It is not signed by Apple, and macOS does not let it create a gamepad yet.
- Linux has an AppImage, a DEB, an RPM, an Arch Linux package and a portable archive, for
  x86-64 and ARM64. The AppImage needs no installation.

## Under the hood

- A key page that changes several slots of one output now recalculates it once.
- A very large `Layouts` folder no longer slows the start. Over 2048 entries or
  64 MiB, HallJoy uses the built-in layouts.
- **Copy summary** in Global settings copies the version, system and counters for a
  support request.
- Arch Linux package and an optional systemd user service.
