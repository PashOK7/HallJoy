# HallJoy for macOS

This is a development build. The universal application targets macOS 12 or
later on Apple Silicon and Intel. Signing with a Developer ID, notarization,
native testing and validation on physical devices are outstanding. Keep
Gatekeeper and System Integrity Protection enabled.

## First run

For a DMG, drag HallJoy.app to Applications and eject the mounted image.
For a ZIP, extract it and move the entire app to Applications. Open the
copy in Applications on a trusted test Mac.

If Apple cannot verify HallJoy.app is free of malware, choose **Done**.
Only proceed if you trust the source and have verified the download against
the developer's checksum. Open **System Settings → Privacy & Security**,
scroll to **Security**, choose **Open Anyway** for HallJoy and confirm.
This option usually appears for about an hour after the launch attempt.
Leave system protections enabled. If the option is missing, the message
changes or macOS reports damage or malware, stop and report the exact
message and macOS version. See [Apple's first-launch guidance](https://support.apple.com/en-us/102445)
and [the per-app exception](https://support.apple.com/guide/mac-help/mh40616/mac).

Profiles live in ~/Library/Application Support/HallJoy.

1. Connect the keyboard by USB, close the vendor configurator and open
   HallJoy. Check the detected layout. Slowly press and release W and D.
   Look for gradual changes in the key fill. A digital indicator alone
   cannot confirm that the keyboard provides analog travel.
2. Map W and D to up and right on the left stick. On Gamepad Tester, try
   both keys together and release them one at a time. Check that the stick
   returns to center. If possible, verify the controller in a game too.
   Save the log while HallJoy is open, including when a step fails.
3. For mouse movement or blocked bindings check Input Monitoring and
   Accessibility under System Settings, Privacy & Security. Only grant
   access to builds you trust. If the OS asks, relaunch after changing
   access. Global shortcut registration is independent of blocking.
4. To use MIDI, add a MIDI device. Select HallJoy (CoreMIDI) as the input
   source in a music app, or select an existing MIDI destination in HallJoy.
5. For gamepad output the OS must permit creation of a virtual HID device.
   The report describes a generic controller. Game compatibility varies.
   A failed creation leaves the window, analog preview and MIDI usable.

The menu bar icon opens the window and controls pause, input overlay and
exit. Launch at login requires macOS 13 or later and the application bundle.
A title-based profile rule requires Accessibility access. Executable
rules do not read window titles.

Profile cards and the games list ask NSWorkspace for the icon of the
application bundle containing the executable. The background loader
requests a 64-point image and limits cached bitmaps to 256 pixels per
side. A missing bundle or unsupported representation leaves the initial
letter visible. Check icons after switching profiles and restarting the
application on a test Mac.

## Diagnostics

Use Open log or Save log as... when the support banner is visible.
Include the keyboard model, connection type and the first step that
failed. Review the report before sharing. The macos.runtime line records
the OS version and the architecture of the running process. The
macos.virtual_hid line counts missing APIs, failed device creation,
accepted initial reports and failed submissions for this session.
An accepted report does not establish that a game recognized the pad.
The separate virtual_hid=unchecked field refers to the passive permission
check, which never creates a device.

Optional command-line checks from the directory containing HallJoy.app

```sh
HallJoy.app/Contents/MacOS/HallJoy --version
HallJoy.app/Contents/MacOS/HallJoy --diagnose
HallJoy.app/Contents/MacOS/HallJoy --halljoy-require-full-catalog
```

The diagnostic command lists interface metadata and permission checks.
It does not open a keyboard, change a setting or create a controller.
The last command checks the compiled routes, layouts and warnings. It
prints `HALLJOY_CATALOG=PASS` on success.
The application support log keeps a bounded history without typed text,
HID payloads, serial numbers or local device paths. It can include recent
gamepad bindings and their input and output values. When MIDI is enabled,
playing notes can save their timing, velocity and delivery results even
with continuous logging off. A MIDI-only save omits gamepad and sensor
histories. Regular reports for AULA HERO84 HE can include positions, ADC
values, calibration and travel of unbound keys. Review before sharing.

## Build with Xcode command line tools and Rust

From the source root, install both Rust standard library targets and use
the SDK selected by Xcode. Use the same source revision for both builds.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
export MACOSX_DEPLOYMENT_TARGET=12.0
export CARGO_TARGET_DIR="$PWD/build/obj/HallJoyMac"
cargo fetch --locked --manifest-path src/HallJoyMac/Cargo.toml
cargo test --locked --manifest-path src/HallJoyMac/Cargo.toml -- --test-threads=1
for cpu in aarch64 x86_64; do
    cargo build --locked --release --target "$cpu-apple-darwin" --manifest-path src/HallJoyMac/Cargo.toml || exit 1
    python3 tools/check_shared_app.py --macos "$CARGO_TARGET_DIR/$cpu-apple-darwin/release/HallJoy.d" || exit 1
done
python3 tools/package_macos.py \
    --arm64 "$CARGO_TARGET_DIR/aarch64-apple-darwin/release/HallJoy" \
    --intel "$CARGO_TARGET_DIR/x86_64-apple-darwin/release/HallJoy"
```

The ZIP is created in build/packages. Check each local binary with
`lipo -archs`, `otool -L` and `--diagnose`. A developer distribution
requires a separately reviewed signature, capabilities and notarization.

[Apple guidance on notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution)

[Preparing the bundled Rust dependency notices](../legal/rust/README.md)
