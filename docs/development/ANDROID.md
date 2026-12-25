# HallJoy for Android

This is a local development build for 64-bit ARM and x86 devices running
Android 9 or later. It uses the same Rust engine and editors as the desktop.
The Gamepad Tester shows the controller frames inside HallJoy. This build
does not add a system controller for other Android apps. It does not require
root, an accessibility service, developer mode or USB debugging on the device.

HallJoy tries OpenGL ES 3 first. If EGL offers only an ES2 configuration,
HallJoy checks the current context before selecting the renderer. OpenGL
ES 2 devices also need OES_element_index_uint for 32-bit mesh indices. The Android 11
x86_64 emulator passed first launch, Home, resume, Back and reopen using
an ES3 context. Hardware checks are listed in the [port notes](../current/ANDROID_PORT_2026-12-19.md).

## First run

1. Open HallJoy in the foreground. Connect the keyboard with a data cable
   and, if needed, a USB host adapter. Disconnect the vendor configurator.
2. Tap **USB** beside the profile selector. Pick the keyboard and allow the
   Android USB access request. Each device is independent. A refusal returns
   to the connection button. Connecting again may require another grant.
3. Check that the selected layout and travel on **Gamepad Tester** match
   the hardware. Some boot keyboards are hidden from apps by Android.
   Normal typing does not establish access to a vendor analog interface.
4. A long warning on a small screen scrolls separately. Back dismisses the
   current popup or USB panel before leaving HallJoy.
   Drag a control to a key in **Remap**. A long touch requests the same
   action as a secondary click. Swipe an empty part of a page to scroll.
   The mouse preview responds to a physical mouse. Touching controls on
   the screen does not generate mouse-to-stick motion.
5. For MIDI, add an output in **Remap** and select a destination. To use
   HallJoy's Android MIDI port, choose it in a receiving app. Keep HallJoy
   in the foreground. System MIDI support varies by device.

A regular support log can include gamepad bindings and the corresponding
input and output values. When MIDI is enabled, playing notes can save
their timing, velocity and delivery results even with continuous logging
off. A MIDI-only save omits gamepad and sensor histories. Regular reports
for AULA HERO84 HE can include positions, ADC values, calibration and
travel of unbound keys. Review logs before sharing.
6. Use **Profiles** to export or import a profile through the Android
   document chooser. It does not request access to the whole storage
   volume. Profiles are limited to 1 MiB. The app keeps its settings in
   private storage. Export profiles before uninstalling.

When HallJoy is paused by Android it releases held input and suspends the
engine. Global hotkeys, cross-app key blocking, desktop tray functions and
the onboard controller lease are unavailable in this Android build. The
optional Input Overlay web endpoint binds only to the loopback address.
The network permission supports this local endpoint. The installer does
not ask for access to all physical keyboards.

## Developer build

Use Python 3.10 or later, JDK 17, Android SDK Platform 35, Build Tools
35.0.0, NDK 27.2.12479018 and a Rust toolchain compatible with the lock
file. Set JAVA_HOME and ANDROID_SDK_ROOT. The default NDK path is under
the selected SDK. ANDROID_NDK_HOME or --ndk selects another install.
Start from the project directory.

~~~sh
rustup target add aarch64-linux-android x86_64-linux-android
cargo fetch --locked --manifest-path src/HallJoyAndroid/Cargo.toml
python -B tools/package_android.py --build --preview
~~~

After fetching dependencies the build runs offline. On Windows this command
uses the shared CPU and commit limit. It runs the foreground input tests,
builds the Rust libraries in sequence and checks each Cargo dependency
file and binary for the shared UI, catalog and bundled fonts. It collects
the dependency notices and compiles the Android framework callbacks. It checks both library formats,
entry points, 16 KiB alignment, manifest, launcher and signatures before
replacing the package in build/packages/HallJoy-Android.apk. Omit --build
only to package libraries you already built from this revision.

The preview uses a new temporary signing key on each invocation. Android
cannot update an existing copy signed by a different key. To keep the
same signer across builds, use --keystore with a dedicated single-key
store instead of --preview. Supply its password in the environment variable
HALLJOY_ANDROID_KEYSTORE_PASSWORD. Never add keys or passwords to the repo.

## Checking the Android framework

Use a disposable emulator with no user data or existing HallJoy app.
The optional instrumentation APK is separate from HallJoy and signed
with its temporary preview key. Run both APKs from the same build.
The following example assumes a fresh device named emulator-5554.

```sh
python tools/package_android.py --build --preview --output build/obj/HallJoyAndroid/test-app.apk --checks-apk build/obj/HallJoyAndroid/checks.apk
adb -s emulator-5554 install build/obj/HallJoyAndroid/test-app.apk
adb -s emulator-5554 install -t build/obj/HallJoyAndroid/checks.apk
adb -s emulator-5554 shell am instrument -w -r org.halljoy.tests/.HallJoyChecks
```

Look for `android_checks_passed` and result code -1. The checks exercise
app storage, rotation, touchscreen input, text editing, document chooser
replies and a virtual MIDI subscriber when the guest advertises MIDI.
Look for `touch_tabs_ok` and `catalog_ok` after rotation. The instrumentation
calls the installed application's read-only Rust catalog check. It uses
the desktop list of expected protocol routes, layouts and warnings
without opening USB devices or reading profiles. It runs only on request.
For the tab interaction, the check copies only the app's
own window into memory, finds the active tab and taps Keyboard and Remap.
No image is saved. The same test backgrounds the task, calls the native
activity's low-memory callback and resumes the same instance. Check for
`graphics released on low memory` followed by `frame presented` in the
HallJoy logcat tag. The `graphics_recovery_ok` status compares the selected
tab, geometry and sampled content before and after the atlas was rebuilt.
This simulates a callback and does not exhaust host or guest memory.

The launcher intercepts document selection. On API 29 or later the test also creates
one pending [MediaStore Downloads](https://developer.android.com/training/data-storage/shared/media)
entry in the disposable emulator. The Rust picker must reject empty and
oversized data and round trip a UTF-8 sample through that provider.
Only the row created by this run is removed. Look for provider_ok.
On API 28 the test reports provider_requires_api29.

The test APK includes the halljoy_checks Rust example. It exercises the
same document worker as the app and substitutes a test activity reference.
The regular APK contains no instrumentation code or test library.

* [Instrumentation](https://developer.android.com/reference/android/app/Instrumentation)
* [Running tests from the command line](https://developer.android.com/studio/test/command-line)

## References

* [USB host and device permissions](https://developer.android.com/develop/connectivity/usb/host)
* [System document chooser](https://developer.android.com/training/data-storage/shared/documents-files)
* [Virtual MIDI output](https://developer.android.com/reference/android/media/midi/MidiDeviceService)
* [Supported page sizes](https://developer.android.com/guide/practices/page-sizes)
* [Packaging checks and remaining tests](../current/ANDROID_PORT_2026-12-19.md)

[Preparing the bundled Rust dependency notices](../legal/rust/README.md)
