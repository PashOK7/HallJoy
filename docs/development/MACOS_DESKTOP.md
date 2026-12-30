# HallJoy for macOS

This is a development build. The universal application targets macOS 12 or
later on Apple Silicon and Intel. Signing with a Developer ID, notarization,
native testing and validation on physical devices are outstanding. Keep
Gatekeeper and System Integrity Protection enabled.

## First run

Open the complete HallJoy.app bundle on a test Mac where the build is
trusted. In the disk image, drag HallJoy to Applications. Without a
Developer ID macOS blocks the first start: open System Settings, Privacy &
Security and choose Open Anyway. Profiles live in ~/Library/Application Support/HallJoy. The app
opens the same keyboard, mouse, MIDI and profile editors as on Linux.

1. Connect the keyboard by USB. Close the vendor configurator.
2. Check keyboard travel on the Gamepad Tester page. A keyboard which can
   type does not necessarily expose analog HID reports to this process.
3. For mouse movement or blocked bindings check Input Monitoring and
   Accessibility under System Settings, Privacy & Security. Only grant
   access to builds you trust. If the OS asks, relaunch after changing
   access. Global shortcut registration is independent of blocking.
4. To use MIDI, add a MIDI device. Select HallJoy (CoreMIDI) as the input
   source in a music app, or select an existing MIDI destination in HallJoy.
5. For gamepad output the OS must permit creation of a virtual HID device.
   Apple allows this only to an app signed with the entitlement
   `com.apple.developer.hid.virtual.device`, which it grants to members of the
   paid developer program on request. Builds from this repository do not have it.
   The report describes a generic controller. Game compatibility varies.
   A failed creation leaves the window, analog preview and MIDI usable.

The menu bar icon opens the window and controls pause, input overlay and
exit. Launch at login requires macOS 13 or later and the application bundle.
A title-based profile rule requires Accessibility access. Executable
rules do not read window titles.

## Diagnostics

From the directory containing HallJoy.app run the following in Terminal.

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

## Build a disk image

`BUILD.cmd` creates `build/HallJoy-macOS.dmg` and `build/HallJoy-macOS.zip` on
Windows. `python tools/build_packages.py macos` does only this step, on any
system. No macOS SDK is needed: `tools/macos_imports.json` names the system
functions that HallJoy uses. If the linker reports a new one as undefined, add it
there. The app gets an ad hoc signature without a publisher.

On a Mac the tools of Apple can do it instead. An app built on the same Mac starts
without a warning. With a Developer ID the script also signs and notarizes, so that the
image opens everywhere; the variables are described at its top. With the Xcode command line tools, Rust and Python 3.11 or newer installed,
run this from the source root. It creates `build/HallJoy-macOS.dmg`.

```sh
bash tools/build_macos.sh
```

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
