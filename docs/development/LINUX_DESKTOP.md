# HallJoy on Linux

The Linux desktop build uses the same native keyboard protocols and gamepad
mapping as HallJoy's shared Rust engine. See [keyboard route coverage](LINUX_KEYBOARD_ROUTES.md)
and [desktop parity](RUST_MIGRATION_PLAN.md#окно-halljoy-в-linux) for current limits.

## Build and package

From the repository root on x86-64 Linux, use the checked-in lockfile:

```sh
export CARGO_TARGET_DIR="$PWD/build/obj/HallJoyLinux"
cargo build --locked --release --manifest-path src/HallJoyLinux/Cargo.toml
python3 tools/package_linux.py "$CARGO_TARGET_DIR/release/halljoy-linux"
```

The archive is written under `build/packages/`. It contains the same tested
ELF, an application menu entry, the HallJoy icon and license notices. CI verifies
the extracted executable. The archive uses the runner's GNU C library baseline.
The tested local cross-build needs glibc 2.35 or later. A Wayland or X11 desktop
with an OpenGL driver and system XKB support is required for the window.

Extract the archive and run `./halljoy-linux`. To add a menu entry locally,
put the executable in a directory on your desktop session's `PATH` and install
`halljoy.desktop` in `~/.local/share/applications/` and `halljoy.png` in
`~/.local/share/icons/hicolor/256x256/apps/`. For a desktop session without that
directory on its PATH, replace `Exec` in the installed entry with the absolute
path to the executable.

## Language and profiles

Use **Global settings → Language** to override the initial system language.
The choice is shared by all profiles. HallJoy asks Fontconfig for installed
Korean, Japanese and Simplified Chinese fonts on a worker thread.

In **Profiles**, click a card to inspect the profile and its game rules.
Choose **Activate** to use that profile for bindings and curves. Renaming a
profile updates its game rules. Activate another profile before deleting one.

Choose **Add running app...** on X11 or select a recent application to
match by executable name. **Browse for EXE...** lets you select a file
or enter a path. Use **Match title...** to narrow a match to a window
title substring, then choose **Save**. Exact paths take priority over file
names. A matching title takes priority among otherwise equal rules.

Enable automatic switching and choose whether Alt+Tab should keep the game
profile until exit or return to Default on focus loss. Selecting a profile
manually holds it for editing. Use **Auto edit** or the return shortcut to
release that hold. The shortcut preserves the automatic switching preference.
The focus adapter requires an X11 window manager that exposes the active
window and process ID via EWMH. Native Wayland sessions use manual selection.
A missing process ID or inaccessible executable cannot match.

HallJoy reads the Windows game rules and shortcuts from `GameProfiles.ini`
and accepts earlier Linux shortcuts. It leaves a malformed or externally
changed catalog intact. **Export** writes a portable `.hjprofile` with
bindings, curves, the profile name, executable names and title filters.
Choose a new file name for each export. Global settings and absolute rule
paths stay on the original machine. Importing or duplicating a profile
selects its card. Choose **Activate** to switch to it. When importing without
a new name HallJoy adds a suffix if needed and skips conflicting game rules.

**Undo edits** restores gameplay settings from the last activation. If no
edits are pending, it can restore the most recent deletion and its rules
during this session. HallJoy saves deleted profiles under `recovery/`.
After restarting, import the saved bundle to recover settings and bindings.

HallJoy checks settings and bindings together at startup. It keeps a verified
copy of damaged files under `recovery/` before replacing them. If recovery
cannot proceed safely, profile changes are disabled for the session.
Confirming **Reset All Settings** in **Global settings** closes HallJoy.
On the next launch it moves settings, profiles, layouts, curve presets and
game rules into a dated recovery folder and starts with defaults.

## Window size and location

The Linux window starts at 821 × 832 logical units on a clean profile.
On a normal exit, HallJoy saves the last normal size, display scale and
maximized state in the global settings. Moving or resizing the window does
not write profiles. A minimized window keeps the previous size. On X11,
HallJoy fits the saved rectangle to a connected monitor and accounts for
the desktop work area. On native Wayland, the compositor chooses the position.
If settings recovery failed or a factory reset is pending, the window does
not write settings at exit.

## Tray and second launch

With a StatusNotifier host, the menu can open HallJoy, pause or resume input,
toggle Input Overlay and exit. On X11 the minimize and close preferences can
hide the window while the tray is available. If the watcher disappears the
window is restored. Native Wayland keeps normal window close behavior.
Autostart can start hidden on X11 when minimizing to the tray is enabled.
A second normal launch by the same user requests the existing window for
that configuration directory. An import still requires exclusive access.

## Shortcuts

The three blocking controls have independent **Toggle shortcut** bindings.
The configured shortcuts are global preferences. Exporting a profile keeps
its blocking settings and omits the shortcuts. X11 registers shortcuts with
the window manager. On Wayland, HallJoy asks the desktop's
[GlobalShortcuts portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html)
for the configured actions. The desktop can present a permission dialog
and assign a different key. Without a grant the shortcut remains local.

## Diagnostics

Use **Open log** to save and open HallJoy.log. Continuous logging is optional.
The report lists the 43 Linux protocol routes, including quiet routes.
A listed route alone does not mean the corresponding hardware is connected.
The tester shows accepted input publications per second. A device that sends
changes only can show zero when held still. This is not the USB polling rate.

## Device access

Launch HallJoy as your regular desktop user. The analog route needs access to
the keyboard's vendor HID collection, normally through `/dev/hidraw*`.
Linux uses `/dev/uinput` for virtual gamepads. Some routes also use the target
USB device node or its digital event node. The exact needs are in the route
matrix. Existing permissions from your distribution or device configurator
may already cover those nodes.

On a system using systemd-logind and udev, if `/dev/uinput` is missing, load
the kernel module with `sudo modprobe uinput`. If it exists but is inaccessible,
a system administrator can install the bundled `60-halljoy-uinput.rules` in
`/etc/udev/rules.d/` and reload udev rules. This delegates access to the
active local session. Access to uinput allows creating virtual input devices,
so use this rule only on machines where that access is appropriate.

For a HID permission error, scope any local udev grant to the required device
and interface. Use the VID/PID shown in the device's sysfs or
`udevadm info --attribute-walk` output. Replug that device after reloading the
rules. The application displays permission failures in its window.

## Keychron K4 HE onboard mode

The default path reads travel over USB and creates the gamepad through
uinput. On a wired K4 HE ANSI with compatible HallJoy HJO1 firmware, open
Keyboard and enable **K4 HE onboard mode**. HallJoy saves the preference
in `[Window] K4OnboardMode`. The command-line option `--k4-onboard`
selects the K4 source and requests native output for the session.

Use a single K4 and a profile with one enabled gamepad. Mouse bindings,
mouse-to-stick, multiple physical keys on one trigger and keys outside the
K4 layout cannot be sent to this firmware. Linux needs access to the
vendor HID interface in both USB modes, plus a kernel driver that exposes
the keyboard's XInput interface as an input device. USB re-enumeration
takes a moment. The tester displays the last report submitted by the K4.
The analog preview continues to use travel samples.

Turn the switch off to return to host output. Pause and normal exit also
request keyboard mode. If native activation fails, check the message in
the window and the log. The desktop attempts to restore passive input.
Check that the keyboard has returned to its normal USB mode before
retrying. Toggle the option off and back on after correcting the profile.
This mode does not install firmware.

## Remap

Drag a gamepad action onto a key or a visible mouse button. The icon shrinks
into its slot as you approach it. Release to apply the assignment immediately.
You can start another drag while the first icon finishes moving. Hold Shift
to add another action to a key. Drag a bound action onto a different action
on the same gamepad to swap them. Right-click a badge to remove only that
assignment. Right-click the key outside its badges to clear that key on the
first displayed gamepad. Other gamepads and MIDI stay assigned. If the key
only has a MIDI binding, either click location removes it. These rules also
apply to the visible mouse buttons and wheel directions.

Hold Ctrl while dragging a gamepad button or MIDI icon to copy it. Dropping a bound icon
outside the preview removes it unless Ctrl is held. To assign a mouse input
directly, drag a palette icon and press the right, middle or side button,
or turn the wheel. Shift-release outside the preview assigns the left button.
The orange gear identifies a key with its own response settings.
On **Keyboard**, click a key to edit it. Click the preview background
to return to the global curve.

## MIDI

Choose **Add MIDI Device** on Remap. Connect your music software to the
**HallJoy** ALSA sequencer source. The desktop loads `libasound.so.2` when
you enable MIDI. If the sequencer is unavailable, you can still inspect
the velocity meter. Use **Refresh ports** to retry the connection.

In **Gamepad Tester**, the MIDI card shows the last note computed by HallJoy
and the last note accepted by ALSA. A sent message does not confirm that a
synthesizer is connected or produced sound. The card lists up to eight held
notes in channel and pitch order, with separate velocity and depth bars and a
count of any additional notes. Narrow windows put the label above the bars.
Input samples count changes to the merged keyboard state. A dash means the
input source has no separate counter for lost or invalid history.

Pause, disconnecting the last input, replacing MIDI settings and shutdown
cancel pending attacks and release notes and sustain on the output. A full
queue or a message waiting at least 50 ms resets the queue as well. If a
send fails, check the error counter and use **Refresh ports** to reconnect.

Drag notes or controls onto the keyboard, or choose **Piano preset...**.
Virtual Piano covers A0 through C8 with Shift and Ctrl layers and assigns
sustain to Space. The preset replaces MIDI assignments after confirmation.
Gamepad bindings stay intact.

On **MIDI settings**, drag a point or select one of the five points and
enter its speed and velocity. Click **Show full curve** if the horizontal
axis hides an endpoint. Drag the purple marker to change when notes start
and the blue marker to set the release threshold. The bar shows the
deepest bound note. Use a sound that responds to polyphonic aftertouch
to hear changes in key depth after the attack.

## Block Bound Keys

In **Keyboard** or **MIDI**, enable **Block Bound Keys** separately for
gamepad and MIDI bindings. Each section can leave Alt and Tab unblocked.
Blocking is off by default. It runs outside the HallJoy window, while the
corresponding output is active. With blocking enabled, HallJoy can prepare
a virtual device in the foreground. The physical device stays available to
other apps. Returning to HallJoy releases forwarded presses and exclusive
access. Switching back to a game reuses the prepared device once all keys
are up. Pausing or exiting releases the devices.

The desktop needs access to the matching physical evdev node and uinput.
HallJoy grabs only keyboard interfaces belonging to an active USB input,
then forwards unbound keys through a virtual keyboard. Keyboard selection
uses the HID scan code supplied by the kernel. Keys without a usable scan
code pass through. When enabling, release held keys to finish switching.
If the relay cannot start, normal input remains available. A device that
combines keyboard and pointer axes on one node cannot use this feature.

## Mouse preview and bindings

Open **Mouse** and turn on **Mouse to bind** to display the mouse next to the
keyboard. In **Remap**, drag a gamepad control onto a mouse button or wheel
direction. Right-click a slot to remove its binding. The display option and
wheel settings are global. Bindings are stored in the active profile and
continue working when the preview is hidden.

The mouse input service reads the physical mouse's `/dev/input/event*` node
in the background. If the Mouse tab reports a permission problem, grant the
desktop user read access to that specific mouse node. **Block Bound Mouse
Buttons** optionally filters assigned buttons and wheel directions on
physical relative mice. **Keep left mouse button unblocked** is on by default.
Motion and unassigned actions continue through a virtual pointer. The same
focus, pause and uinput requirements apply as for keyboard blocking.

## Editing numeric settings

Click the value next to a slider to replace it. Enter or a click outside
the editor applies a valid number. Escape cancels the edit. Type digits
without the unit. For a setting that shows tenths, use a dot or comma
as the decimal separator. Invalid or out-of-range values leave the setting
unchanged. When dragging a slider, release the button to apply the change.

## Mouse to stick

Enable **Mouse to stick** in the **Mouse** tab and choose the left or right
stick on gamepad 1. Sensitivity, the editable response curve, smoothing and
return time are stored in the active profile using the Windows settings
fields. Sensitivity runs from 10% to 800%, with 100% equal to 1×. The graph displays
input speed in dots/s and the preview shows the mouse contribution to the
stick. **Hold stick position** keeps the stick displaced when the mouse
stops moving.

This uses the mouse's relative evdev reports and works with the keyboard
preview hidden and with no analog keyboard attached. Pause, profile changes
and mouse removal clear the motion state. The desktop pointer stays active.

## Keyboard response curve

In **Keyboard**, drag the endpoints to change the travel range and output
limits. Drag the two inner points to shape the response. In **Smooth** mode,
hover over an inner point and use the wheel to change its weight. Right-click
the graph for **Undo** and **Redo**. The reset button straightens the response
between the current endpoints.

The graph edits the global curve by default. Select a key in the preview and
enable **Per-key curve override** to edit that key independently. If the key
has multiple gamepad assignments, **Separate curve for each gamepad action**
lets you select an assignment from the icons beside the plot. A separate
curve belongs to that key, pad and action. Axis and trigger selections omit
the digital-button threshold. Turning separate mode off uses the shared key
curve and retains the action curves for later use.

The **Preset** menu applies a curve to the active editor, creates a named
preset, or renames or deletes an existing one. **Save** and **Revert** appear
when the active curve differs from the selected preset. Edit a name directly
in the menu. Press Enter or leave the field to accept it, or press Escape
to cancel. Renaming the selected preset also saves its current curve.
To delete a preset, click its delete icon twice within 1.6 seconds.
Shift-click deletes immediately.

The diagonal button in **Keyboard** and **Mouse** straightens the curve
between its endpoints. It preserves the input and output limits and the
selected curve mode. The circular live indicator blends into the line and
fill from 5% to 15% input. Keyboard uses blue on orange and Mouse uses
orange on blue.

Presets use the
Windows `[Curve]` INI format. Copy Windows `CurvePresets/*.ini` files to
`$XDG_CONFIG_HOME/halljoy/CurvePresets/` or
`~/.config/halljoy/CurvePresets/`, then open the Preset menu to refresh it.
Drag edits are saved when you release the button.

## Layout editor

Use **Brand**, **Model** and, where available, **Variant** in Global settings
or Input Overlay. The overlay can follow the keyboard or use its own layout.
Automatic selection can show the last detected layout while the device
connects. Switching back to manual selection restores the saved preset.
A user layout in the layouts directory takes precedence over a built-in
preset with the same name.

With a single recognized RM 6×21 keyboard (Aula WIN 60 HE MAX,
WIN 68 HE PRO / MAX, HERO 68 HE PRO or GravaStar Mercury V75,
V75 Pro or V75 Lite), automatic selection follows the keyboard's Fn0
assignments. The preview and a linked overlay show the new labels.
Two switches assigned to the same key report the greater depth.
Select a layout manually to use physical positions. The app also uses
physical positions while multiple keyboards provide analog input.
Changing this setting leaves the keyboard firmware and saved layouts intact.

RongYuan Stream applies this rule to recognized layouts when the device
provides a complete profile with unique physical positions. Connect again
after changing the active bank in another tool. Some receivers only supply
factory positions. HallJoy does not write these settings to the keyboard.

Open **Layout editor** from either page. It opens a separate window when
the host supports multiple windows. Save under a new name to assign the
copy to the keyboard preview or overlay that opened the editor. Built-in layouts
always require a new name. Replacing a custom layout requires confirmation
and saves a recovery copy under `layouts/backups`. Reload first if another
program changed the source file.
**Cancel** discards the draft. Changing the source or using **Reload saved**
also starts a fresh draft.

- Drag a key to move it. Use its edges to resize it. Switch to exact pixels
  for free vertical movement and resizing from the top.
- Zoom with the wheel and drag with the right button to pan. Use **Fit to window**
  to return to the whole keyboard.
- Drag guides out of the rulers. Right-click a guide to remove it. Hold Alt
  to bypass snapping. Use **Undo** and **Redo** for key changes.
- Edit the HID number directly or click **Bind Physical Key** and press a
  key on the connected analog keyboard. Keys already down must be released first.

## Input Overlay

Open **Input Overlay**, click **Start server**, then click the URL to copy
it. Paste the address into an OBS
Browser Source. The default is `http://127.0.0.1:8765/` on the same machine.
**Open overlay** uses the desktop's default browser. Stop the overlay
before changing its port.

The server accepts up to 16 simultaneous clients and expires idle connections
after five seconds. Stopping the server closes connected clients.

The overlay uses HallJoy's shared canvas renderer and can follow the main
keyboard layout or use its own preset. It shows raw depth or depth after the
key's curve. Settings include fill direction, effects and their strengths,
label style, colors and the polling interval. Drag the hue strip and color
field or enter a six-digit RGB value such as `#3388FF`. Drag changes are
saved on release or focus loss. The global settings preserve
the running preference for the next desktop launch. The listener binds to
IPv4 loopback and uses a session cookie to read live keyboard data.

## Profiles

The configuration directory is `$XDG_CONFIG_HOME/halljoy`, or
`~/.config/halljoy` when XDG_CONFIG_HOME is unset. Use the Profiles tab to
import an existing Windows profile. **Automatic layout** selects a known factory
layout after a verified analog session publishes its first report. Selecting a
layout manually disables automatic selection across profiles.

Set a profile shortcut, next profile or return to automatic in **Profiles**.
Use **Global settings** for pause and resume. On X11, configured shortcuts
can work outside the window. On native Wayland the desktop must grant the
shortcut through the portal for use outside HallJoy. See [Shortcuts](#shortcuts). Assign a shortcut explicitly to toggle pause, or enable
**Use separate Pause and Resume keys** and assign each one. Press Esc or
click **Cancel** to keep the previous binding. **Clear** removes it.
Ctrl+P works only if assigned. Use Ctrl or Alt with a key, or F1 through F24.

Pause shortcuts are global. HallJoy reads the shared `[Window]` settings
first, including older packed `PauseHotkeys`. If these are absent, it keeps
your earlier Linux assignments from `GameProfiles.ini`. Editing the pause
keys writes the shared settings without changing the selected profile.
If a pause shortcut imported from Windows conflicts with a profile shortcut,
the profile shortcut stays active. Choose a different pause shortcut in
**Global settings** to resolve the conflict.

**Start with system** in Global settings uses the current executable path and
writes a user-level XDG autostart entry. If you move the executable, disable and
re-enable the option to update that path. [XDG Autostart specification](https://specifications.freedesktop.org/autostart/latest/).

The headless mode serves the same engine
for automated checks and environments without a desktop.
