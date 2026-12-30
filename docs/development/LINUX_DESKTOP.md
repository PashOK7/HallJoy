# HallJoy on Linux

The Linux desktop build uses the same native keyboard protocols and gamepad
mapping as HallJoy's shared Rust engine. See [keyboard route coverage](LINUX_KEYBOARD_ROUTES.md)
and [desktop parity](RUST_MIGRATION_PLAN.md#окно-halljoy-в-linux) for current limits.

## AppImage

Download **HallJoy-x86_64.AppImage** for a typical Intel or AMD PC, or
**HallJoy-aarch64.AppImage** for a 64-bit ARM desktop. Keep the file in
its final location before enabling launch at login. In the file manager,
open Properties → Permissions and allow running the file as a program
if necessary. Double-click to start HallJoy. No terminal or package
installation is needed on a supported desktop.

Connect the keyboard by USB and close its configurator. If access is
missing, HallJoy offers [Device access](#device-access). Review the
device list, choose **Allow access** and confirm the system prompt. You
can cancel and reopen **Global settings → Device access** later. The
system may show `/proc/self/fd/0 --halljoy-access` in the prompt details.
Only approve a prompt you initiated from a trusted copy of HallJoy.
The main window keeps running as your usual user. Existing access
needs no new approval.

The AppImage extracts itself to temporary storage at launch. Neither
Python nor FUSE is needed. The desktop must allow execution from this
location. Automatic setup uses udev, systemd-logind, pkexec and a desktop
authorization agent. If the installed helper is absent, HallJoy checks
the embedded Rust helper against its build digest and seals a copy in
memory before requesting authorization. This consistency check does
not authenticate the AppImage itself. The helper validates device choices
again before applying permissions.

The optional K4 onboard rule also needs its helper at USB reconnect.
Selecting it retains the non-setuid helper at `/usr/lib/halljoy/halljoy-access`.
Before deleting the AppImage use **Remove HallJoy rules** for permissions
you no longer want. Deleting the image leaves profiles and grants intact.

## Run HallJoy from a package or portable archive

Run `uname -m` to choose the package for your system.

| Machine | Portable archive | Debian / Ubuntu | Fedora |
| --- | --- | --- | --- |
| x86_64 | HallJoy-Linux-x86_64.tar.gz | HallJoy-Linux-amd64.deb | HallJoy-Linux-x86_64.rpm |
| aarch64 | HallJoy-Linux-aarch64.tar.gz | HallJoy-Linux-arm64.deb | HallJoy-Linux-aarch64.rpm |

Choose one format. Use a package from a trusted source and check its published
SHA-256 before installation. Run HallJoy as your regular desktop user.

* Extract the portable archive, open a terminal in that folder and run
  `./halljoy-linux`. Use `./halljoy-linux` in place of `halljoy-linux` in
  the commands below.
* On Debian or Ubuntu, open the matching DEB in the system package manager.
* On a Fedora desktop, open the matching RPM in the system package manager.

The DEB and RPM add **HallJoy** to the application menu, install its device
access helper and keep this guide under `/usr/share/doc/halljoy/`. All three
formats contain the same executables per architecture. Installation creates
no device grants. On first launch, see [Device access](#device-access) if
the keyboard or virtual gamepad is unavailable. Before uninstalling, remove
any grants you chose if you no longer need them. Package removal leaves your
profiles, settings and locally approved rules intact.

## Build and package

Use the checked-in lockfile from the repository root on x86-64 or ARM64 Linux with glibc.

```sh
export CARGO_TARGET_DIR="$PWD/build/obj/HallJoyLinux"
cargo fetch --locked --target x86_64-unknown-linux-gnu --target aarch64-unknown-linux-gnu --manifest-path src/HallJoyLinux/Cargo.toml
cargo build --locked --release --bins --manifest-path src/HallJoyLinux/Cargo.toml
python3 tools/package_linux.py "$CARGO_TARGET_DIR/release/halljoy-linux" --deb "build/packages/HallJoy-Linux-$(dpkg --print-architecture).deb"
```

Omit `--deb` for a portable archive only. To build an RPM on Linux, install
`rpmbuild` and `rpm`, then use `--rpm build/packages/HallJoy-Linux-x86_64.rpm`
instead of or alongside `--deb`. Use the target architecture in the filename
when cross-compiling. The packager checks both ELF files and derives the
package architecture and minimum glibc version from the binaries.
Dependency notices cover both Linux targets. The archive in `build/packages/`
includes the executable, an application menu entry, the HallJoy icon and
license notices. CI verifies the extracted executable on the matching runner.
Its GNU C library requirement depends on the build host. Both local
cross-builds require glibc 2.35 or later. A Wayland or X11 desktop
with an OpenGL driver and system XKB support is required for the window.
For a minimal desktop using the portable archive, check the X11 and XCB
bridge and XKB extension libraries on X11, or the Wayland client and EGL
libraries on Wayland. On Debian these include libx11-xcb1 and
libxkbcommon-x11-0 on X11 and libwayland-egl1 on Wayland. HallJoy loads
these at runtime. The Debian package declares them as dependencies.

Extract the archive and run `./halljoy-linux`. To add a menu entry locally,
put the executable in a directory on your desktop session's `PATH` and install
`halljoy.desktop` in `~/.local/share/applications/` and `halljoy.png` in
`~/.local/share/icons/hicolor/256x256/apps/`. For a desktop session without that
directory on its PATH, replace `Exec` in the installed entry with the absolute
path to the executable.

### Build an AppImage on Linux

Install the native Rust build prerequisites and squashfs-tools with zstd.
Python 3 is a build tool only. Download the
[uruntime v0.8.5 release](https://github.com/VHSgunzo/uruntime/releases/tag/v0.8.5)
asset `uruntime-appimage-squashfs-lite-{arch}` as `runtime-{arch}` and
the matching upstream LICENSE into a separate directory. Use x86_64 or
aarch64 for the architecture. The packager verifies the launcher and
license digests before setting [URUNTIME_EXTRACT=1](https://github.com/VHSgunzo/uruntime/blob/v0.8.5/docs/CONFIGURATION.md).
No external runtime is downloaded at application startup.

```sh
python3 tools/package_appimage.py --arch x86_64 --runtime-dir /path/to/verified-runtime
```

For a native ARM64 builder select `--arch aarch64`. The script first builds
the narrow device helper, then embeds it and its SHA-256 into the AppImage
desktop build. The installed and portable package formats keep their
existing setup paths. The executable and notices live inside the image.
Test launch as an unprivileged user without FUSE or Python, cancellation and retry,
then test an actual keyboard and a gamepad before release.

## Language and profiles

Use **Global settings → Language** to override the initial system language.
The choice is shared by all profiles. HallJoy asks Fontconfig for installed
Korean, Japanese and Simplified Chinese fonts on a worker thread.
Key labels and gamepad icons use Segoe UI if installed. HallJoy includes
Microsoft Selawik for these labels on other systems. Both faces are
available offline. For scripts outside the bundled font, HallJoy keeps
using the installed language fonts.

In **Profiles**, click a card to inspect the profile and its game rules.
Choose **Activate** to use that profile for bindings and curves. Renaming a
profile updates its game rules. Activate another profile before deleting one.

Choose **Add running app...** or select a recent application. Match it
by executable name or by the application ID reported by Wayland. **Open…** lets you select a file
or enter a path. Use **Match title...** to narrow a match to a window
title substring, then choose **Save**. Exact paths take priority over file
names. A matching title takes priority among otherwise equal rules.

Enable automatic switching and choose whether Alt+Tab should keep the game
profile until exit or return to Default on focus loss. Selecting a profile
manually holds it for editing. Use **Auto edit** or the return shortcut to
release that hold. The shortcut preserves the automatic switching preference.

Choose the matching rule according to what the desktop can report.

* On X11 the window manager must provide the active window and process
  ID through EWMH. HallJoy follows later PID changes and reads
  `_NET_WM_NAME` or `WM_NAME` only when a rule uses a title.
* On Wayland, a compositor offering
  [wlr foreign toplevel management](https://github.com/swaywm/wlr-protocols/blob/master/unstable/wlr-foreign-toplevel-management-unstable-v1.xml)
  reports window activation and an application ID. Pick that ID from the
  list. A profile set to stay active until exit follows the matched window
  until it closes. Two windows can have the same ID.
* When [Plasma window management](https://github.com/KDE/plasma-wayland-protocols/blob/master/src/protocols/plasma-window-management.xml)
  is available, HallJoy can also match a full path if the compositor
  supplies an accessible process ID for your account. The desktop entry
  declares the window management interface for Plasma 5. Both native
  packages provide an absolute executable path. If you install the
  archive on Plasma 5, use the absolute path in the installed Exec line
  even if the program is already on PATH. The compositor decides which
  applications can receive window information. HallJoy does not change
  its permission checks.
* A reported application ID never counts as a verified path. If your
  desktop does not share the active window, choose a profile manually
  or use a profile shortcut. HallJoy ignores partial XWayland lists.

HallJoy reads the Windows game rules and shortcuts from `GameProfiles.ini`
and accepts earlier Linux shortcuts. It leaves a malformed or externally
changed catalog intact. **Export** writes a portable `.hjprofile` with
bindings, curves, the profile name, executable names and title filters.
Choose a new file name for each export. Global settings and absolute rule
paths stay on the original machine. Importing or duplicating a profile
selects its card. Choose **Activate** to switch to it. When importing without
a new name HallJoy adds a suffix if needed and skips conflicting game rules.

**Undo edits** asks before restoring the active profile to its gameplay
settings from the last activation. Press Escape to cancel. This affects the
active profile even if you are inspecting a different card. If no
edits are pending, it can restore the most recent deletion and its rules
during this session. HallJoy saves deleted profiles under `recovery/`.
After restarting, import the saved bundle to recover settings and bindings.

HallJoy checks settings and bindings together at startup. It keeps a verified
copy of damaged files under `recovery/` before replacing them. If recovery
cannot proceed safely, profile changes are disabled for the session.
Confirming **Reset All Settings** in **Global settings** closes HallJoy.
On the next launch it moves settings, profiles, layouts, curve presets and
game rules into a dated recovery folder and starts with defaults.

### Isolated focus tests

On a Linux host with dbus-daemon, Sway, Xvfb and xdotool, run the following
as a regular user. The first check starts an isolated D-Bus session without
service activation. The display checks use Xvfb and a headless compositor
with two static XDG windows. They leave the active desktop alone.

```sh
sh tools/run_linux_bus_tests.sh cargo test --locked --manifest-path src/HallJoyLinux/Cargo.toml --bin halljoy-linux -- --ignored private_bus_ --test-threads=1
cargo test --locked --manifest-path src/HallJoyLinux/Cargo.toml --bin halljoy-linux -- --ignored private_x11_desktop --test-threads=1
sh tools/run_linux_wayland_focus.sh cargo test --locked --manifest-path src/HallJoyLinux/Cargo.toml --bin halljoy-linux -- --ignored private_wayland_compositor --test-threads=1
```

For the Plasma check, use a disposable Linux VM with a private user
session bus and a private KWin Wayland display named hj-kwin-test.
In the test image, install the Linux unit-test executable as
/usr/bin/halljoy-linux and the package's desktop entry in
/usr/share/applications. Rebuild the desktop service cache before
starting KWin. Run the command below from that virtual session as an
ordinary user only after KWin starts accepting connections. Keep KWin's
interface checks enabled. The test needs two distinct client processes
and an initially empty desktop.

```sh
HALLJOY_PRIVATE_KWIN=1 HALLJOY_PRIVATE_WAYLAND=1 WAYLAND_DISPLAY=hj-kwin-test /usr/bin/halljoy-linux --ignored private_kwin_process_focus --test-threads=1
```

## Window size and location

The Linux window starts at 821 × 832 logical units on a clean profile.
On a normal exit, HallJoy saves the last normal size, display scale and
maximized state in the global settings. Moving or resizing the window does
not write profiles. A minimized window keeps the previous size. On X11,
HallJoy fits the saved rectangle to a connected monitor and accounts for
the desktop work area. If the display scale changes, HallJoy adjusts the size
and keeps the top left corner in place as far as the work area allows.
Changing the interface zoom does not change the saved display scale.
On native Wayland, the compositor chooses the position.

HallJoy asks for dark window decorations. The desktop controls how the
frame looks. The installed application leaves your system theme alone.
On X11 with an active compositor HallJoy requests a nonblocking swap
and limits bursts of redraws to 360 Hz. An X11 session without a detected
compositor keeps display synchronization. Neither setting caps USB input.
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
its blocking settings and omits the shortcuts. On X11, a shortcut already
claimed by another program stays local. Other combinations can still work
outside HallJoy. Reassign or clear the conflicting shortcut to try again.
Holding a shortcut key does not toggle the command repeatedly.

On Wayland, HallJoy asks the desktop's
[GlobalShortcuts portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html)
for the configured actions. The desktop can present a permission dialog
and assign a different key. Without a grant the shortcut remains local.
If the portal restarts while shortcuts are active, HallJoy asks the new
service to restore the registration. Dismissing a permission request or
closing a session does not repeat the prompt.

## Diagnostics

Use **Open log** to save and open HallJoy.log. Continuous logging is optional.
Yellow notices also have **Save log as...**. Choose a folder and a .log
filename to save a fresh copy without opening a viewer. Cancel leaves the
destination alone. Without a file portal, enter a new absolute path. Saving
a copy works even if the usual log directory cannot be written. It leaves
the logging preference and default destination unchanged.
The report includes the build version, uinput access and the access mode of
each listed USB HID interface. `read_only` may suffice for passive devices.
Active protocols generally need `rw`. The `descriptor` flag records whether
the report descriptor was readable. These checks do not prove analog support.

A regular report can include recent gamepad bindings, the travel of mapped
keys and the resulting controller values. When MIDI is enabled, playing
notes can also save a report with note numbers, attack timing, velocity
and delivery results, even with continuous logging off. A MIDI-only save
omits gamepad and sensor histories. A regular report for the AULA HERO84 HE
can include the factory positions, ADC readings, stored calibration and
travel of **unbound keys** as well. Review the report before sharing it.

For local troubleshooting, `halljoy-linux --version` and `halljoy-linux --diagnose`
work without a running desktop session. The latter inspects the display
environment, uinput, ALSA sequencer and USB HID permissions. The `device_setup`
line reports the setup path, number of managed rules, suggested grants and
optional input nodes. This sends no device commands and leaves the
configuration directory untouched.
If saving HallJoy.log fails, **Global settings** displays a warning below
**Enable logging**. Correct the destination or permissions. Running a new
**Open log** request or a successful background write clears the warning.

During visible **Gamepad Tester** use, the optional `tester.ui` line summarizes
changed keyboard-driven pad frames. It separates average time to the UI
snapshot from average time to prepare the tester drawing commands. The
first and latest sample maxima show how changes were combined. These
figures end before GPU presentation, composition and display scanout.

The report lists the 44 Linux route groups, including quiet groups.
A listed route alone does not mean the corresponding hardware is connected.
The tester shows accepted input publications per second. A device that sends
changes only can show zero when held still. This is not the USB polling rate.

After a live analog frame the tester can identify a matching layout and
show the USB interface number (MI), HID usage page and usage, and maximum
input, output and feature report lengths in bytes. Lengths include the
report ID when present. The support log includes the same numeric HID
details for up to four interface/usage pairs per session. A keyboard
with several HID interfaces can have more than one entry. Report contents,
serial numbers and USB device paths are excluded from these entries.

## Checking gamepad input

Start HallJoy before opening a game. **Gamepad Tester** shows the values sent
to each virtual gamepad. In a separate Linux input viewer the devices appear
as HallJoy Virtual Gamepad and, if enabled, HallJoy Virtual Gamepad 2 to 4.
Each controller has two sticks, two triggers, a directional pad and eleven
buttons. Your desktop account needs read access to these gamepad devices.

If a newly opened game misses the first partial trigger press while
**Gamepad Tester** shows it, try a normal full press and release of each
trigger in a safe menu first. The initial axis filter in some SDL games
can suppress a tiny movement or treat the first jump to half travel as
the starting position. HallJoy sends the requested value directly and
never generates an extra press to initialize a game.

## Device access

Launch HallJoy as your regular desktop user. The analog route needs access to
the keyboard's vendor HID collection, normally through `/dev/hidraw*`.
Linux uses `/dev/uinput` for virtual gamepads. Some routes also use the target
USB device node or its digital event node. The exact needs are in the route
matrix. Existing permissions from your distribution or device configurator
may already cover those nodes.

### From Global settings

Open **Device access**. HallJoy can also offer this panel on a permission
failure. Review the selection before making changes.

* **Create virtual input devices (uinput)** enables virtual gamepads and
  forwarding unblocked input while using the blocking options.
* **USB keyboard control** is limited to a specific vendor interface.
  Check the vendor, product, interface number and revision shown.
* **K4 HE onboard mode** is a separate opt-in for a wired ANSI model with
  HJO1 firmware. Select it with **USB keyboard control** while the keyboard
  is in its normal USB mode if you want to use its built-in controller.
* **Keyboard input** and **Mouse input** are optional and initially off.
  Enable only the matching node if you need digital feedback in the
  background, MIDI control keys, mouse bindings or input blocking.

Approval gives other processes in the active local session access to
matching devices too. That can include reading keystrokes or injecting input.
Identical USB devices with the same revision can match the same rule.
Grant access only to hardware and sessions you trust.

**Allow access** opens the system authorization prompt. HallJoy checks
the result again. If a change is pending, reconnect the affected device
or reboot and choose **Check again**. To undo a grant, choose **Remove
HallJoy rules**, select the rules and choose **Remove selected rules**.
Restart Linux to clear existing access. Files edited outside HallJoy are
left alone.

For DEB and RPM, this flow needs the installed helper, [polkit](https://polkit.pages.freedesktop.org/polkit/pkexec.1.html)
with a desktop authentication agent, systemd-logind and udev. The portable
archive does not elevate an executable from a user-writable directory.
Where automatic setup is unavailable, choose **Copy rules** for an
administrator to review. The DEB or RPM installs the helper at
`/usr/lib/halljoy/halljoy-access` with ordinary executable permissions.
Keep HallJoy itself unprivileged.

### Manual setup

On a system using systemd-logind and udev, if `/dev/uinput` is missing, load
the kernel module with `sudo modprobe uinput`. If it exists but is inaccessible,
a system administrator can install the bundled `60-halljoy-uinput.rules` in
`/etc/udev/rules.d/` and reload udev rules. This delegates access to the
active local session. Access to uinput allows creating virtual input devices,
so use this rule only on machines where that access is appropriate.

For a HID permission error, run `halljoy-linux --diagnose` as the user
who will run HallJoy. If the report suggests a command, run that exact
command to preview a rule. The example below is specific to one USB
interface on a Keychron K4 HE. Use the selector from your own report.

```sh
halljoy-linux --diagnose
halljoy-linux --print-hid-rule 3434:0E40:01
```

The preview works on a connected device. It prints a suggested rule
to standard output. It does not open a HID session, install a rule, ask
for elevated access or send a command to your keyboard. It covers only
a unique, vendor-only HID interface used for reading and writing by a
known route. Ambiguous devices, mixed keyboard and mouse interfaces,
boot interfaces, optional writers and input-only streams are excluded.
Absence of a suggestion says nothing about analog compatibility.

Read both lines together. The rule checks the USB vendor, product,
revision and interface under systemd-udev. Every process in the active
local user's session could read or send raw reports on all interfaces
matching those IDs, including other units of the same revision. USB IDs
are self-reported. Only use the rule with trusted hardware and software.
A system administrator can place the reviewed text in a new file under
`/etc/udev/rules.d/` using the suggested 60- filename. Reload udev rules
and reconnect the keyboard. Run the diagnostic again. Remove that local
file, reload and reconnect to withdraw the grant. Access to evdev,
uinput, the USB bus and passive input requires separate consideration.
Avoid broad grants to every input device. If no example is available,
check the relevant device in `udevadm info --attribute-walk` and the
[route matrix](LINUX_KEYBOARD_ROUTES.md).

* [udev rule matching](https://www.freedesktop.org/software/systemd/man/latest/udev.html)
* [USB identity properties](https://github.com/systemd/systemd/blob/v252/src/udev/udev-builtin-usb_id.c)
* [systemd active-user access](https://github.com/systemd/systemd/blob/main/rules.d/73-seat-late.rules.in)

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
The keyboard preview applies the configured key curve to travel samples.

The optional rule grants access to the HJO1 control interface when the K4
changes from USB revision `1212` to `1213`. If needed, the installed helper
loads the Linux xpad driver through udev and temporarily registers the
matching vendor interface. It checks the device, firmware marker, revision,
interface and endpoints before registration, removes its registration after
the probe and leaves existing registrations alone. A kernel with xpad
support is required. The driver creates a gamepad input node.

HallJoy opens that exact controller for shared, read-only access during
the lease. On Linux, xpad starts polling when an input consumer opens it.
Keeping the controller open lets the keyboard deliver updates before a
game starts and after a tester closes. The firmware still sends gamepad
reports directly to the host. HallJoy never grabs or replays this pad.
A live profile commit invalidates the firmware's report mirror until the
next submission. HallJoy skips that temporary empty reply and checks the
next report. A real neutral report takes effect immediately.

A generic HID++ receiver that denied access before proving analog capability
does not by itself count as a second analog keyboard. HallJoy rechecks access
and the attachment during the session. A second confirmed source still
requires software output.

Turn the switch off to return to host output. Pause and normal exit also
request keyboard mode. If native activation fails, check the message in
the window and the log. The desktop attempts to restore passive input.
Check that the keyboard has returned to its normal USB mode before
retrying. Toggle the option off and back on after a connection failure.

The desktop checks the keyboard's advertised profile capacity before a mode
change. HJP2 adds multiple keys for one direction, HJP3 adds thresholds
per key, and HJP4 adds separate curves per binding. If a profile needs a
newer format, HallJoy keeps the software gamepad and rechecks on edit.
The explicit headless onboard option reports the incompatibility and stops.
HallJoy does not install firmware.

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

Choose **Add MIDI Device** on Remap, then choose the output.

- **HallJoy (ALSA)** creates the virtual source. Connect your music software
  to that source. The status shows when a receiver subscribes.
- Pick a listed receiver to let HallJoy connect directly. A profile stores
  the client and port names so it can reconnect after a number changes.
  Give identically named receivers distinct names to select one.
- **Monitor only** keeps the velocity meter active without sending notes.

Digital control keys for the piano use the same event queue as on Windows.
When using them outside HallJoy, check **Keyboard input** for that device in
[Device access](#device-access). A physical key held by two keyboards stays
down until both release it. Digital input cannot supply analog travel.

Use **Refresh ports** to find newly added receivers. A healthy connection
stays open. The desktop loads `libasound.so.2` only with MIDI enabled.
A missing sequencer leaves the meter available. A profile can hold separate
Linux and Windows output choices.

In **Gamepad Tester**, the MIDI card shows the last note computed by HallJoy
and the last note accepted by ALSA. A sent message does not confirm that a
synthesizer is connected or produced sound. The card lists up to eight held
notes in channel and pitch order, with separate velocity and depth bars and a
count of any additional notes. Narrow windows put the label above the bars.
Input samples count keyboard publications. Each keyboard owns its notes,
even when two keyboards have a key held at the same physical position.
Modifier and pedal bindings use the shared keyboard state. A dash means
there is no independent hardware history counter.

Changing the velocity curve preserves held notes and sustain. Pause, loss of
the last input, changing bindings, thresholds or pressure mode and shutdown
cancel pending attacks and release notes and sustain on the output. A full
queue or a message waiting at least 50 ms resets the queue as well. If a
send fails, check the error counter and use **Refresh ports** to reconnect.

Drag notes or controls onto the keyboard, or choose **Piano preset...**.
Virtual Piano covers A0 through C8 with Shift and Ctrl layers and assigns
sustain to Space. The preset replaces MIDI assignments after confirmation.
Gamepad bindings stay intact.

On **MIDI settings**, drag a point or select one of the five points and
enter its speed and velocity. Press Enter to apply or Escape to cancel.
An invalid value leaves the original curve intact. Click **Show full curve**
if the horizontal axis hides an endpoint. **Off scale** means the last
measured attack exceeded the visible range. When a fast attack provides
too few samples to measure speed, the marker uses the curve endpoint and
only the velocity is shown.

Drag the purple marker to change when notes start
and the blue marker to set the release threshold. The bar shows the
deepest bound note. Use a sound that responds to polyphonic aftertouch
to hear changes in key depth after the attack.

## Block Bound Keys

In **Keyboard** or **MIDI**, enable **Block Bound Keys** separately for
gamepad and MIDI bindings. Each section can leave Alt and Tab unblocked.
Blocking is off by default. While the corresponding output is active,
blocking also applies in the main HallJoy window. Blocked presses still
show analog travel, with no green digital dot. Editing a field, capturing a
shortcut or opening a dialog restores ordinary keyboard input. Release
held keys to allow the relay to rearm. Pausing or exiting releases the devices.

The desktop needs access to the matching physical evdev node and uinput.
HallJoy grabs only keyboard interfaces belonging to an active USB input,
then forwards unbound keys through a virtual keyboard. Keyboard selection
uses the HID scan code supplied by the kernel. Keys without a usable scan
code pass through. When enabling, release held keys to finish switching.
If the relay cannot start, normal input remains available.

A keyboard with a relative dial can keep using the dial while keys are
blocked. For a combined keyboard and relative pointer on one input node,
HallJoy uses a single relay. The device must belong to a live HallJoy USB
keyboard. Key and mouse blocking remain independent. When mouse bindings
and preview are off, the relay forwards pointer motion without enabling
mouse-to-stick. Devices with absolute axes or switch events stay ungrabbed.

## Mouse preview and bindings

Open **Mouse** and turn on **Mouse to bind** to display the mouse next to the
keyboard. In **Remap**, drag a gamepad control onto a mouse button or wheel
direction. Right-click a slot to remove its binding. The display option and
wheel settings are global. Bindings are stored in the active profile and
continue working when the preview is hidden.

The mouse input service reads the physical mouse's `/dev/input/event*` node
in the background. If the Mouse tab reports a permission problem, open
[Device access](#device-access) and check only the relevant device. **Block Bound Mouse
Buttons** optionally filters assigned buttons and wheel directions on
physical relative mice. **Keep left mouse button unblocked** is on by default.
Motion and unassigned actions continue through a virtual pointer. Mouse
buttons remain available while HallJoy has focus, including on combined
keyboard and pointer devices. The keyboard relay's pause and uinput
requirements also apply to pointer blocking.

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

Mouse to Stick works with the preview hidden and without an analog keyboard.
HallJoy reads relative evdev reports where available. In a native X11 session,
if the desktop owns a mouse and denies direct read access, HallJoy can use
XInput 2.1 raw motion for that same device. This needs no extra device rule.
The fallback reads only relative X and Y movement. Mouse button bindings,
wheel bindings and blocking still need direct access. Wayland sessions
require evdev access for motion as well.

Pause, profile changes and mouse removal clear the motion state. The desktop
pointer stays active. Mouse input requires the software gamepad. Enabling
it with K4 onboard mode active returns the K4 to keyboard mode. The saved
onboard preference can take effect again when the profile is compatible.

## Keyboard response curve

In **Keyboard**, drag the endpoints to change the travel range and output
limits. Drag the two inner points to shape the response. In **Smooth** mode,
hover over an inner point and use the wheel to change its weight. Right-click
the graph for **Undo** and **Redo**. The reset button straightens the response
between the current endpoints.

The blue key fill in the main preview includes the global or per-key
curve, dead zones and inversion. With the default inverted curve, released
keys fill blue and pressing a key empties it. The green digital indicator
still follows the switch. The graph shows the original input position.
Use the switch itself to change inversion or the per-key override.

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
**Save Changes** keeps the editor open. If you have unsaved edits, closing
the editor or the main window, exiting from the tray, changing the source
and choosing **Reload saved** all offer to save or discard the draft.
**Cancel** in that prompt returns to the editor. A failed save keeps the
draft open. **Reload saved** reads a custom layout from disk.

- Drag a key to move it. Use its edges to resize it. Switch to exact pixels
  for free vertical movement and resizing from the top.
- Zoom with the wheel and drag with the right button to pan. Use **Fit to window**
  to return to the whole keyboard.
- Drag guides out of the rulers. Right-click a guide to remove it. Hold Alt
  to bypass snapping. Use **Undo** and **Redo** for key changes. One drag
  or one continuous label edit counts as a single step.
- **Auto spacing** uses the stored keyboard row even when keys have distinct
  vertical offsets. Editing an X coordinate switches to manual placement.
  **Uniform gap** accepts 0 to 120 logical pixels.
- Edit the HID number directly or click **Bind Physical Key** and press a
  key on the connected analog keyboard. Release held keys first. The first
  new key to reach 12% travel is latched even if it is released before the
  preview redraws. Escape cancels the request.

## Input Overlay

Open **Input Overlay**, click **Start server**, then click the URL to copy
it. Paste the address into an OBS
Browser Source. The default is `http://127.0.0.1:8765/` on the same machine.
**Open overlay** uses the desktop's default browser. Stop the overlay
before changing its port.

The server accepts up to 16 simultaneous clients and expires idle connections
after five seconds. Stopping the server closes connected clients.

An authenticated overlay can receive changes over a continuous loopback
stream. This path does not wait for the next desktop repaint. Browser
rendering, composition and OBS frame scheduling still affect visible delay.

The overlay uses HallJoy's shared canvas renderer and can follow the main
keyboard layout or use its own preset. It shows raw depth or depth after the
key's curve. Settings include fill direction, effects and their strengths,
label style, colors and the polling interval. Drag the hue strip and color
field or enter a six-digit RGB value such as `#3388FF`. Drag changes are
saved on release or focus loss. The global settings preserve
the running preference for the next desktop launch. The listener binds to
IPv4 loopback and uses a session cookie to read live keyboard data.

## Profiles

HallJoy applies edits immediately and saves in the background. Global
preferences and a named profile have independent write queues. Adjusting
a mouse wheel slider while editing bindings preserves both sets of changes.
HallJoy drains both queues before a profile switch or exit. If a save fails, correct
the problem and click **Save** to retry. Closing the window prompts before
discarding any failed write.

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

[Preparing the bundled Rust dependency notices](../legal/rust/README.md)
