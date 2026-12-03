# HallJoy for Linux (experimental)

`halljoy-linux` turns an analog (Hall effect) keyboard into up to four virtual
Xbox 360 gamepads on Linux. It is a small background program without a
window: bindings and curves are written in an INI file, in the same format the
Windows HallJoy uses, so a profile made on Windows loads unchanged.

The gamepad logic is shared with the Windows build: bindings
(`bindings.cpp`), per-key settings (`key_settings.cpp`), curve math
(`curve_math.cpp`) and the report builder (`configured_xusb_builder.cpp`) are
compiled from `src/HallJoyProject/HallJoy` as they are. Only input, output and
configuration loading are Linux-specific.

| | Windows HallJoy | HallJoy for Linux |
|---|---|---|
| Keyboard input | Native protocols + Wooting Analog SDK / Universal Analog Plugin | Wooting Analog SDK plugins |
| Virtual gamepad | ViGEmBus (Xbox 360) | `/dev/uinput` (Xbox 360 compatible, `045e:028e`) |
| Bindings, SOCD, curves | yes | yes, same code and file format |
| Per-key curves `[KeyDeadzone]` | yes | yes |
| Per-binding curves `[BindingCurves]` | yes | not yet (the key's own curve is used) |
| Settings window, layouts, overlay, MIDI, mouse-to-stick | yes | no |

## Requirements

- Linux 4.5 or newer with the `uinput` module (all current distributions);
- the [Wooting Analog SDK](https://github.com/WootingKb/wooting-analog-sdk)
  (`libwooting_analog_sdk.so`) and an analog plugin for your keyboard.
  The Wooting plugin ships with the SDK; other keyboards need a plugin that
  supports them.

### Installing the Wooting Analog SDK

Download `wooting-analog-sdk-v*-x86_64-unknown-linux-gnu.tar.gz` from the
[SDK releases](https://github.com/WootingKb/wooting-analog-sdk/releases), then:

```sh
tar xf wooting-analog-sdk-v*-x86_64-unknown-linux-gnu.tar.gz
sudo install -Dm755 wooting-analog-sdk-*/wrapper/sdk/libwooting_analog_sdk.so /usr/lib/libwooting_analog_sdk.so
sudo install -Dm755 wooting-analog-sdk-*/wrapper/sdk/libwooting_analog_plugin.so \
    /usr/local/share/WootingAnalogPlugins/wooting-analog-plugin/libwooting_analog_plugin.so
```

Paths inside the archive can differ between SDK versions; the plugin must end
up in its own folder under `/usr/local/share/WootingAnalogPlugins/`.

## Install on Arch Linux

```sh
git clone https://github.com/PashOK7/HallJoy.git
cd HallJoy/src/HallJoyLinux/packaging/arch
makepkg -si
```

This builds the program, runs the tests and installs:

- `/usr/bin/halljoy-linux`;
- a udev rule that gives the logged-in user access to `/dev/uinput` and to
  Wooting keyboards (no root, no `input` group);
- `uinput` in `modules-load.d`;
- the `halljoy.service` systemd user unit;
- an example configuration in `/usr/share/halljoy/halljoy.ini`.

Log out and back in once so the udev permissions apply.

## Build on any distribution

Needs GCC 12+ (or Clang with libstdc++ 12+) and `make`:

```sh
cd src/HallJoyLinux
make            # build/halljoy-linux
make check      # unit tests
make e2e        # end-to-end run against a scripted fake SDK
sudo make install
```

## Usage

```sh
mkdir -p ~/.config/halljoy
cp /usr/share/halljoy/halljoy.ini ~/.config/halljoy/halljoy.ini

halljoy-linux --list-keys    # press keys to see their codes for the INI
halljoy-linux --print        # test bindings: prints gamepad frames, no gamepad
halljoy-linux                # run
systemctl --user enable --now halljoy.service    # start with your session
```

Edit `~/.config/halljoy/halljoy.ini`, then apply it without restarting:
`systemctl --user reload halljoy.service` (or send `SIGHUP`).

To reuse a Windows setup, copy `HallJoy.ini` or an exported profile and pass
it with `--config`. Several `--config` files can be given; later files
override earlier ones, so a Windows profile can be combined with a small file
that only holds the `[Linux]` section.

Without any config file HallJoy uses the same first-run bindings as on
Windows: W/A/S/D on the left stick of pad 1.

## Configuration reference

See [examples/halljoy.ini](examples/halljoy.ini). Sections:

- `[Main] VirtualGamepads` — number of pads (1–4);
- `[Input]` — global curve, button threshold, SOCD (`SnappyJoystick`,
  `LastKeyPriority`); fractions are in milli-units (`80` = 0.08);
- `[PadN_Axes]`, `[PadN_Triggers]`, `[PadN_Buttons]` — bindings, USB HID key
  codes in decimal; up to 8 keys per direction (`LX_Plus`, `LX_Plus2`…);
- `[KeyDeadzone]` — per-key curves, as written by Windows HallJoy;
- `[Linux]` — `PollHz`, `SdkLibrary`, `UinputDevice` (ignored on Windows).

## Troubleshooting

- `cannot load the Wooting Analog SDK` — install the SDK (see above) or set
  `[Linux] SdkLibrary=/full/path/libwooting_analog_sdk.so`.
- `initialisation failed: NoPlugins` — the SDK found no plugin in
  `/usr/local/share/WootingAnalogPlugins/`.
- `0 analog device(s)` / no keys in `--list-keys` — the plugin cannot open the
  keyboard: check that a udev rule gives you access to its `hidraw` node
  (`ls -l /dev/hidraw*`). For non-Wooting keyboards add your vendor ID as
  described in `70-halljoy-uinput.rules`, then re-plug the keyboard.
- `cannot open /dev/uinput` — run `sudo modprobe uinput` and log in again so
  the udev rule applies.
- Games do not see the pad — check `evtest` or `jstest-gtk`: the device is
  called "HallJoy Virtual X-Box 360 pad 1".

## Status

Experimental. Unit and end-to-end tests run against a scripted SDK; the
uinput device and real keyboards need testing on real hardware. Reports
with your distribution, kernel and keyboard are welcome.
