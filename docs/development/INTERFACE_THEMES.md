# Interface themes

Choose a theme in **Global settings → Theme**. Hovering an entry previews it.
A click saves it for the whole application in `[Window] Theme`; closing the
list restores the saved theme. Unknown identifiers show Classic.

## How it works

Widgets draw the original Classic colors. `desktop_themes.rs` translates the
shapes and shared control images of a finished frame with the table in
`src/HallJoyRust/src/ui_themes.rs`. New controls therefore follow every theme
without extra code. Classic returns before any translation.

- Neutral colors follow the window, panel, control, border, muted and text roles.
- The original blue becomes the accent and the original orange the signal color.
- Other status colors keep their hue and are darkened on light themes.
- The QR code, the Discord button, color pickers and application icons keep
  their own colors. Use `themes::original` or `themes::keep_original` for such elements.
- Add an image that contains final interface colors to `IMAGES`.

Input Overlay has its own colors and does not follow the theme. The Windows
title bar, the profile notification and the background shown while a Windows
window is being resized also keep the original colors.

## Palettes

The tests require a contrast of at least 7:1 for text, 4.5:1 for muted text and
accent, and 3:1 for signal, error and check marks. Published colors below
these limits were moved toward white or black; borders were raised to 1.5:1.
Ocean, Forest, Sakura, Ember, Light, High Contrast and Black & White are HallJoy palettes.

| Theme | Color source |
| --- | --- |
| GitHub Dark, GitHub Light | npm `@primer/primitives` 11.10.1 |
| One Dark Pro | Binaryify/OneDark-Pro |
| Dracula | dracula/visual-studio-code |
| Night Owl | sdras/night-owl-vscode-theme |
| Tokyo Night | enkia/tokyo-night-vscode-theme |
| Catppuccin Mocha, Latte | catppuccin/palette |
| Nord | nordtheme/visual-studio-code |
| SynthWave '84 | robb0wen/synthwave-vscode |
| Shades of Purple | ahmadawais/shades-of-purple-vscode |
| Ayu Dark, Mirage, Light | ayu-theme/vscode-ayu |
| Gruvbox Dark | morhetz/gruvbox |
| Rosé Pine | rose-pine/vscode |
| Solarized Dark, Light | microsoft/vscode, bundled Solarized themes |

These are adaptations, not official ports. Only color values were used.

## Window shortcuts

The option in Global settings is off by default. It works only in the focused
main window and is suspended while text is edited or a list, dialog or the
layout editor is open, and when one of its chords belongs to another HallJoy
command. It sends nothing to games or the operating system.

- Hold F8 for 450 ms to open Gamepad Tester.
- Press Ctrl+K, then Ctrl+T within 750 ms, to save the next theme.

~~~ini
[WindowActionsV1]
Enabled=1
Hold1=F8
Hold1Ms=450
Sequence1=Ctrl+K,Ctrl+T
Sequence1TimeoutMs=750
~~~

Times accept 100 to 5000 ms. An invalid or ambiguous set uses these defaults.
