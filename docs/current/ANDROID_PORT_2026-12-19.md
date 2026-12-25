# HallJoy on Android, 19 December 2026

This is the USB host and built-in tester port described in the
[platform plan](../development/RUST_MIGRATION_PLAN.md). The host builds
on Windows with the existing Android SDK 35, NDK 27.2 and Rust 1.94.
Production targets are arm64-v8a and x86_64 on API 28 and later. Keep
the version from `src/HallJoyApp/VERSION`. A full checkout also verifies the
reference version.h. No compatibility status or release changes.

The common Rust engine owns device identification, layout selection,
analog reports, calibration, profiles, bindings, curves and rendering.
Android owns lifecycle, USB permission, interfaces, storage and delivery
to system services. The in-app tester is distinct from an Android
InputDevice visible to other applications. Do not claim external game
support on the basis of tester output. Do not request INJECT_EVENTS,
root, USB debugging, a privileged service or seizure of a typing keyboard.

Use the platform USB host permission for each device. AOSP can withhold
boot-only keyboards from applications. Composite devices are considered
when at least one interface is permitted. Losing the connection, a
revoked permission or an obsolete interface must stop delivery and
release the corresponding controls. No permanent USB authorization is
assumed. Android uses its own private profile directory.

* [Host access and user consent](https://developer.android.com/develop/connectivity/usb/host)
* [Native connection handles](https://developer.android.com/reference/android/hardware/usb/UsbDeviceConnection)
* [USB interface filtering](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/usb/java/com/android/server/usb/UsbHostManager.java)
* [Application permissions](https://android.googlesource.com/platform/frameworks/base/+/android16-qpr2-release/core/res/AndroidManifest.xml)
* [Android 16 KiB page support](https://developer.android.com/guide/practices/page-sizes)

## USB transport

The Android adapter validates the active configuration, interface,
attachment generation and HID report descriptor again when opening
each route. The engine selects protocols using the common Rust catalog.
A vendor collection sharing an input interface with normal keyboard,
keypad, mouse or pointer events cannot be held exclusively. For M HUB
and FuryCube the additional requirement is a pair of 64-byte interrupt
endpoints. Support logs use the authorized inventory without new requests.

A kernel test used the Android USBFS implementation with a K4 HE fixture
on an isolated Linux dummy host controller. The first attempt exposed
an empty transfer, now requeued without publishing a release. With a
concurrent producer and bounded deadlines the test passed descriptor
change rejection, read-only and exclusive access, interrupt output
and 48 consecutive inputs in order. Peak host commit was 1869 MiB.
This covers USBFS below Android permission handling. No real keyboard
or Windows USB driver was attached to the guest.

## Native window and delivery

The Android Activity owns one EGL window and a one-pixel parking surface
for rotations. The shared App draws the pages. A lost surface can rebuild
the texture namespace and layout grid without discarding the editor.
Pause releases keyboard and pointer state, pauses the engine, flushes
settings and restores the previous pause choice on return. The UI offers
only the foreground shortcuts. Android cannot install the desktop global
input filters. The USB panel and tester explain the output limitation in
all nine interface languages. Small Java adapters receive
framework callbacks for the activity, input methods and the MIDI service. MIDI destinations,
device matching and sending are in Rust.

The integrated ARM64 check passed. The first release library passed ELF
checks for ABI, version, both NativeActivity entry points and 16 KiB
alignment. Four foreground/input tests and four packaging tests passed.
A full launcher check remains separate. Two software-only attempts with
the Android 15 host emulator stopped before the guest booted. Exit code
0xFFFF7001 is [Crashpad termination without a dump](https://chromium.googlesource.com/crashpad/crashpad/+/refs/heads/main/util/win/termination_codes.h).
The [Android emulator command reference](https://developer.android.com/studio/run/emulator-commandline)
describes the limitations of running without a hypervisor.

## Input, documents and preview package

Touch dragging over the free area of a page pans the viewport without
stealing a slider, a binding or a curve control. Cancelling a touch or
losing focus clears held pointer buttons. InputManager notifies Rust when
a device disappears. A field-specific session rejects stale IME events
after changing fields. A non-drawing input connection forwards Unicode
and composition events to egui. It wakes the native event loop only when
the event queue changes from empty to nonempty.

Profile imports and exports use the Android system document chooser.
A new file is committed only through the usual Rust profile validator.
The content URI stays with Android, the operation takes no permanent
storage grants and a display name cannot be a filesystem path. The limit
is 1 MiB per profile. The USB panel tracks the pending one-shot request.
When it is consumed, only a new authorization check permits opening. A
refusal or revocation returns the panel to its connect state.

Six foreground tests passed, including unicode composition, delayed field
events and device removal. Four SDK package tests passed. The second
release build on each architecture completed under the build budget
with peak commit below 812 MiB. The local APK passed the manifest, DEX
class, native entry, zipalign and signature checks with a temporary
test key. Uninstalling to change signer also removes private profiles.
Export them before switching preview keys.

Two versions of the official Windows emulator (37.3.10 and 35.6.11)
hit an access violation in qemu-system-x86_64-headless.exe during
software-only startup of an API 30 guest, before the Linux kernel log.
Switching guest graphics off did not change the failure point. This
happened before any APK installation. No hypervisor or system settings
were changed.

* [Android document access](https://developer.android.com/training/data-storage/shared/documents-files)
* [IME adapter](https://developer.android.com/reference/android/view/inputmethod/InputConnection)
* [Device changes](https://developer.android.com/reference/android/hardware/input/InputManager.InputDeviceListener)
* [PendingIntent lifetime](https://developer.android.com/reference/android/app/PendingIntent)
* [Signing](https://developer.android.com/tools/apksigner)
* [SDK emulator archive](https://developer.android.com/studio/emulator_archive)

## Checkout packaging and runtime checks

The --build --preview path compiled both targets, generated the Java
bridge, linked the UI and checked the signed APK with a peak host commit
of 846 MiB. The local mobile5 package has SHA-256
649d9a1eef4df678a3c4228ddd7f274ef32586def309b2f31402369b284ffdd2.
The packaging suite passed 14 cases across the three platforms. Five
additional tests check the dependency notices. On the locked manifests
the offline generator produced the same bytes as the reviewed reference
notices on all three platforms. It unions native targets and keeps the
font licenses. No release key or password is required for a preview.

The 32.1.15 Windows emulator booted the API 30 x86_64 image using
software emulation in an isolated AVD and a private adb server. The
first boot took 442 s. During installation the guest system server
exited and the package service disconnected. With two virtual CPUs and
480 by 800 pixels the next boot took 351 s. The guest reported ANRs
in System UI and the network stack before it could launch HallJoy.
These are guest OS events. Do not treat either boot or the APK checks
as evidence of application launch, real device performance or USB
permissions. No physical device, hypervisor or machine-wide setting
was changed.

### First successful package installation on Android 11

With a virtual CPU clock and HPET disabled in the private AVD, Android
reported boot complete after 329 seconds and Package Manager installed
the two-ABI APK. The application entered android_main. Android then
denied the hard link used to publish the first settings file. The
SELinux audit and the app error identified the same process, file
operation and time. No frame was presented in this run.

Profile publication in private storage now uses
[renameat2](https://android.googlesource.com/platform/bionic/+/main/libc/include/stdio.h)
with [RENAME_NOREPLACE](https://man7.org/linux/man-pages/man2/rename.2.html)
when available. On API 28 and 29 an exclusive store lock and a process
mutex serialize the same-directory rename after a final collision check.
The fallback is restricted to the private store. External documents go
through the user-selected content provider. Renaming an inactive curve
preset uses the same primitive and preserves the original bytes. No
additional permissions or system policy changes are required.

### Window and lifecycle checks

The next boot reached the profile, engine and native window. Requesting
only ES3 prevented the first frame on that guest configuration. The
renderer now negotiates an RGBA8 surface, tries ES3 first and can
fall back to ES2 with 32-bit mesh indices. The ES2 path lets glow
resolve the OES vertex array entry points. An unsupported renderer
stops cleanly instead of repeatedly rebuilding the same surface.
See [OpenGL ES support](https://developer.android.com/develop/ui/views/graphics/opengl/about-opengl)
and [OES_element_index_uint](https://raw.githubusercontent.com/KhronosGroup/OpenGL-Registry/main/extensions/OES/OES_element_index_uint.txt).

On 19 December a clean API 30 x86_64 virtual device installed the
two-ABI preview with SHA-256
`f7dca71e264f42364cdaf9f402a14f42fad302aad34db157c6f7e9f3777ac7f3`.
The actual context reported ES3. HallJoy published its first profile,
started the engine, presented a frame, gained window focus, paused
on Home, resumed in the same process, ended the Activity on Back
and presented a frame after reopening. The emulated CPU clock makes
this a functional check only. Physical USB permission, the Android
MIDI service with another app, IME composition, the document chooser
and the ES2 fallback still need separate runtime checks.

* [Build and launch instructions](../development/ANDROID.md)
* [Bundled notices](../legal/rust/README.md)

## Android framework test coverage

The optional instrumentation package is separate from the application.
Its manifest declares android:testOnly and targets the temporary preview
of HallJoy. The runner accepts only ranchu and goldfish emulator hardware.
It uses Android's [Instrumentation](https://developer.android.com/reference/android/app/Instrumentation)
and [MidiManager](https://developer.android.com/reference/android/media/midi/MidiManager)
APIs. A test subscriber reads a three-byte note, pressure and release
from the actual framework service. It does not measure sensor velocity
or stand in for a live hardware session. See the [build instructions](../development/ANDROID.md).

### First framework run on API 30

The x86-64 ranchu guest installed the preview c6d9ef7dbd0211487325be0f1e475a57b57a2dd5e088431206b2986c9fee0552
and its test APK. The regular launcher passed Home, return, Back and
reopen. Android then ran the separate checks with result code -1.
The profile was present in application storage. Both orientations kept
the activity. The IME connection accepted Japanese composing text,
Cyrillic, CJK, a supplementary character and backspace. A superseded
or closed connection rejected late input. The system result callback
handled cancellation, a content URI and an invalid URI. The test did
not open an external document. A MidiManager client subscribed to the
service, received exact note-on, poly pressure and note-off bytes and
disconnected. This checks the service transport. The messages were
injected at its input by the framework test, without a physical keyboard.
Host peak committed memory for the isolated emulator job was 4092.2 MiB.

### Provider round trip

The second API 30 run used application SHA-256
fcb5d868f999880fff4068e3904ddad747fecc99319e0bb210b21e2f37b0a205.
The standalone APK contains the normal arm64 and x86_64 libraries.
The separate test library compiles the application's documents module with
a test JNI entry point. The test APK is excluded from distribution.

All six instrumentation stages passed, including an actual Android
[MediaStore](https://developer.android.com/training/data-storage/shared/media)
provider. The application received the chooser result through its normal
activity bridge. The tests rejected a non-content URI, an empty stream and
a stream one byte larger than 1 MiB. Export truncated the old data and
replaced it with a multichunk UTF-8 sample. Import recovered the name and
all bytes. Only one private pending entry created in the virtual device
was used and deleted. The chooser UI and a physical keyboard were outside
this test. The emulator job peaked at 4077.2 MiB of committed host memory.

The disposable emulator retained a package signature without an APK path
after the prior run. The harness now waits for the package manager and
checks retained package records too. The temporary preview signing key
changes between builds. Keep exported profiles before changing signers.

## Graphics configuration and touch input

The API 30 emulator reported ES3 after EGL initially declined the ES3
configuration. A fallback request for ES2 therefore did not describe the
current context. The renderer now reads GL_VERSION once the context is
current and selects the corresponding library and vertex array entry
points. On ES2 the OES names remain available. On ES3 a fallback request
no longer hides the core functions. The loader uses C strings directly.
The first draw checks for a driver error once per context. Destruction
calls GL only if the owned context is still current on the thread.

Seven foreground tests passed, including an ES2 vendor suffix containing
3.2 and an ES3 vendor suffix containing 2.0. The separate emulator test
uses [PixelCopy](https://developer.android.com/reference/android/view/PixelCopy)
on the target app window and
[Instrumentation](https://developer.android.com/reference/android/app/Instrumentation)
touch events. It looks for the tab highlight in the rendered buffer
before the first tap, after opening Keyboard and on return to Remap.

* [OpenGL ES version string](https://docs.gl/es3/glGetString)
* [Android NDK native APIs](https://developer.android.com/ndk/guides/stable_apis)

## Language selection and fonts

The base language from AConfiguration alone loses the script and country.
At first run Rust now reads the activity's Configuration.getLocales()
and [toLanguageTags](https://developer.android.com/reference/android/os/LocaleList#toLanguageTags()).
An existing choice still wins. The shared policy can distinguish zh-Hans
from zh-Hant and try a second language when the first is unsupported.

In the [Android 11 font configuration](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-11.0.0_r1/data/fonts/fonts.xml#L566-L579)
NotoSansCJK-Regular.ttc uses index 0 for Japanese, 1 for Korean and 2 for
Simplified Chinese. The old file-level check always stopped at the first
language that used that path. The current font cache chooses the face
before deduplicating coverage. This applies to macOS and Linux as well.

## Rotation and navigation

The first tap after rotation in andr-boot21.log did not move the
selection. The next run used the same application code and waited for
two successive stable window captures before tapping. In andr-boot22.log
the active line moved from [23,95) to [98,192) and back. The same
run passed storage, rotation, IME, picker, provider and MIDI tests.
It used up to 4116 MiB of committed host memory. The test only reads
the target window and keeps no images.

At 480 by 800 and a scale of 1.5 the selected line was at y=655.
This left 145 physical pixels including the second row, margins and
system bars. A scrollable long banner now reserves more space for the
controls below it. Back dismisses a popup or cancels an outstanding
confirmation before considering a request to close the activity.

The preview tested in andr-boot23.log on Android 11 x86_64 passed install,
cold launch, Home, resume, close, reopen and rotation. At 480 by 800 and a
scale of 1.5 the selected line moved up to y=496. UI automation switched
Remap to Keyboard and back. The profile picker and USB window both opened
and Back returned the sampled panel to the same content. IME, Android
document picker, content provider and service MIDI checks also passed.
Host peak commit was 4131.8 MiB. The checked APK contains both ABIs and
is 22,803,002 bytes. SHA-256 for this build only is
9c46a4743142b9b4be74a6084acc60c29af6194a9612cd64a8a5e7e42956ff64.
The checked APK was copied to build/packages/HallJoy-Android.apk.

## Shared application and resource recovery, December 20

The common UI and catalog are in the [shared Rust build](SHARED_APP_2026-12-20.md).
The current local preview is `build/packages/HallJoy-Android.apk`,
24,203,834 bytes. SHA-256
`8a726ab88fe171cfd288bd80a0a4b61b2cc2bd467b04d99d905d457ca25423cc`.
The application contains one copy of each original Selawik face in each
ABI. It uses cached typefaces when recreating the graphics context. An
unchanged language selection must still install them into the new atlas.

andr-package-full20 passed seven host tests, both ABI source checks,
16 KiB package alignment and signing checks. andr-boot24 ran on a
private Android 11 x86-64 emulator at 480 × 800, scale 1.5. Cold launch,
Home, resume, close, reopen, storage, rotation and the embedded catalog
passed. Taps moved the active line from Remap to Keyboard and back.
Back dismissed the profile menu and USB panel. Both returned to the
original sampled panel. IME, picker, provider and MIDI service checks passed.

With the activity retained in the background, the low-memory callback
released the graphics resources. A new frame followed on resume without a
surface retry. The selected tab and all sampled points matched before and
after (`graphics_recovery_ok changed=0`). Peak host commit was 4,182.9 MiB.
This tested a simulated low-memory event and service calls. Physical USB
and ARM64 runtime remain outside the check. The built-in Gamepad Tester
does not create a system controller for other Android apps. The signing key
is temporary. Export profiles before uninstalling any previous preview.

## Android 15 phone installation, December 20

ADB installed the verified 1.7.0.0 preview on a physical Android 15 phone.
Package Manager selected arm64-v8a and resolved the launcher to
`org.halljoy.android/.HallJoyActivity`. The installed base APK matched
the SHA-256 above. This check covered installation and launcher registration.
No application launch or USB keyboard test was performed on the phone.
