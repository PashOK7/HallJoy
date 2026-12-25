# HallJoy on macOS, 19 December 2026

The Mac target uses the existing Rust desktop entry point, generated
layout catalog, version, localization and mapping library. Desktop
changes stay in the shared modules. Native transport and window services
live in src/HallJoyMac. No status or firmware decisions change here.

## Build evidence

The verification host runs Windows. Rust apple-darwin standard libraries
come from the installed toolchain release manifest, verified by SHA-256
and installed under the private build folder only. The local link check
uses the open source cross-sysroot 0.7.3 import data. The ordinary Mac
build uses the SDK supplied by the developer's Xcode tools.
Compilation, static link checks and runtime observations are distinct.

* [Target support in rustc](https://doc.rust-lang.org/rustc/platform-support/apple-darwin.html)
* [Cross-sysroot imports](https://docs.rs/cross-sysroot/latest/src/cross_sysroot/lib.rs.html)
* [Apple virtual HID capability](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.hid.virtual.device)

## USB transport

The desktop targets use the same Rust receiver, protocol, subscription,
depth, calibration and release paths. IOKit inventory groups interfaces
by physical USB parent and retains the registry ID of each service. Open
validates that ID, its USB parent, VID/PID, interface and descriptor again
after the OS opens the device. Normal open uses no seize flag. A file lease
serializes HallJoy writers to each interface. IOHIDDeviceSetReport and
IOHIDDeviceGetReport keep numbered report IDs and omit the artificial
leading zero on unnumbered requests. Input goes through a bounded queue.
Removal, truncated frames and overflow invalidate the session rather
than replaying buffered depths after a disconnect.

Digital hints stay within the same verified keyboard parent. Firmware
paths which need proof that no keys are held reject an incomplete initial
snapshot. A NuPhy warning can observe only interfaces 01 and 03 after
the existing USB and controller checks. A bare vendor interface cannot
activate Keychron onboard output on macOS. A visible controller accepted
by the OS still needs to be established. The ordinary depth route remains
available. Exclusive Linux usbfs claims have no IOKit equivalent here.

The --diagnose entry point queries metadata and event authorization without
opening HID endpoints or prompting. macOS sleep recovery compares two
kernel clocks. Only the continuous clock advances through sleep.

* [IOHIDDevice functions](https://github.com/apple-oss-distributions/IOKitUser/blob/main/hid.subproj/IOHIDDevice.h)
* [IOKit status codes](https://github.com/apple-oss-distributions/xnu/blob/main/iokit/IOKit/IOReturn.h)
* [Clock source in Darwin libc](https://github.com/apple-oss-distributions/Libc/blob/main/gen/clock_gettime.c)

## Desktop services

The Mac target includes the existing eframe application, curve editor,
keyboard and mouse preview, profile manager, MIDI panel and bindings.
Linux and macOS compile the same input filter policy and mouse processing
pipeline. Quartz handles suppression only when authorized. Uncertain
keyboard attribution leaves the original event intact. Mouse deltas come
from individual IOHID pointers. The menu bar uses NSStatusItem. Its four
commands dispatch the same application events as the Linux tray.
The activation socket checks the peer user and runs in the profile directory.

Carbon registers only configured shortcuts. Failure to register leaves the
focused-window route available. The application switch observer uses
NSWorkspace. Process rules work without window title access. Title matching
requires an existing rule and Accessibility access. The login item uses
SMAppService on macOS 13 or later, from the complete application bundle.

First launch reads the preferred system languages. The font worker resolves
installed faces through CoreText. It checks the PostScript name, including
the collection index for CJK. No system font files ship in the archive.
AppKit screen work areas use a bottom-left origin. Convert them to desktop
coordinates at the saved scale, then correct for the current display scale
once at startup. Keep negative monitor positions.

The first full desktop check including tests passed on arm64 and x86_64.
Fourteen portable tests for report queues, keyboard event matching, repeat
ownership, mouse input and drag policies passed on the Windows host.
No Mac has executed these binaries yet.

* [NSLocale preferred languages](https://developer.apple.com/documentation/foundation/nslocale/preferredlanguages)
* [Font URLs](https://developer.apple.com/documentation/coretext/kctfonturlattribute)
* [Visible screen area](https://developer.apple.com/documentation/appkit/nsscreen/visibleframe)
* [Login item management](https://developer.apple.com/documentation/servicemanagement/smappservice)
* [Accessibility attributes](https://developer.apple.com/documentation/applicationservices/axuielement_h)
* [Carbon event ABI](https://github.com/tauri-apps/global-hotkey/blob/dev/src/platform_impl/macos/ffi.rs)

## Cross-platform profile safety

Before accepting a K4 firmware lease, the host must support a positive
controller-presence check. The macOS adapter has no verified XInput
endpoint check. This disables the runtime preference, takeover, firmware
lease and its indicator on macOS, even if a copied profile contains
K4OnboardMode=1. The imported setting stays available to the other hosts.
K4 depth reporting is independent of this preference.

Support reports label the operating system, HID transport, output check
and route scope consistently. The inventory coverage limit is 256
interfaces for the snapshot on both platforms. macOS reports preflight
results for listening and posting. Virtual HID permissions remain
unchecked until the OS handles an actual creation request.

## Local input decisions

A blocked key can overlap a normal press of the same key on another
keyboard. The ordinary press keeps its repeats in both orders. A lost
owner or a timestamp collision must leave unrelated keystrokes usable.
A mouse manager can open with no attached mouse. Button suppression
requires input from a relative pointer, a physical button or a wheel.
Continuous gestures and events containing horizontal movement stay
with macOS. Clearing a detached pointer resets pending movement and
wheel deltas before applying later samples. Button edges stay ordered.

[Build instructions, access and limitations](../development/MACOS_DESKTOP.md)

## Universal 2 package

Both optimized GUI binaries and both native test suites linked. The
five package tests passed on Windows. The Intel build carries the
CPU_SUBTYPE_LIB64 capability from ld64.lld. The fat header preserves
that bit and rejects x86_64h, arm64e and unknown capabilities. LLVM
read both slices back as Mach-O executables for macOS 12.0. The archive
preserves the input slices byte for byte and includes 121 dependency
notices, the app icon, login agent, privacy manifest and instructions.

An independent check compared all 367 direct arm64 and 369 Intel
imports against the public system library export lists. None were
missing. Runtime checks are still required for dynamically loaded
functions, the native CLI, interaction, MIDI, device access and signing.
The local ZIP has no Developer ID signature or notarization. No
hardware, OS permission or application compatibility check is inferred
from the link or static checks.

The archive SHA-256 is
5b3665185bc3cd4ac0f1c93af6b8554a51b175c02c8e601d96e9a03962d3a4cf.
The arm64 and x86_64 release binaries have respective SHA-256 values
aeec33778bdaead25fce4e4542a84e446f87498f313372546d9079f390e81df9
and 7c48f47fd73982fe12ce2c02570a6212e05aa7e6c45e9d2a41c5ed636a31bb01.

* [CPU subtype definitions](https://github.com/apple-oss-distributions/xnu/blob/main/osfmk/mach/machine.h)
* [Universal header format in LLVM](https://github.com/llvm/llvm-project/blob/main/llvm/lib/Object/MachOUniversalWriter.cpp)
* [System library export lists](https://github.com/phracker/MacOSX-SDKs/tree/master/MacOSX11.3.sdk)

## Foreground updates

The workspace observer uses the same bounded notification queue as
the Linux adapters. Repeated title changes replace the pending state
for that process. The worker tracks the latest 12 distinct identities.
The UI receives a single wakeup per batch. Only title-based rules ask
for the optional Accessibility title lookup.

## Shared application and typefaces, December 20

The [shared application](SHARED_APP_2026-12-20.md) now supplies profile and
catalog checks, input mapping, UI, caption choice and transition rendering.
The two original Selawik faces are embedded once per slice. The macOS
adapter still locates installed fonts and supplies the native shell.

The current local Universal 2 ZIP has SHA-256
`7416a846936c3e43fcc5b3902758557a950d404049cdd096346ea2b5ae8e3a60`.
Both slices and each platform's three test executables linked. Reopening
the archive verified the application metadata, minimum system 12.0, icon,
file mode, launch agent, dependency notices, privacy declaration and both
executable byte streams. The x86-64 slice has SHA-256
`08313fe4f65132b815ff12ba140be47edbba138541db87e500e25053bcaff17e`
and the arm64 slice has SHA-256
`313776d0d791b245f0fc363ec4de6ae8e5482e6298f1b4ff967b405232e6938a`.

All previously verified direct imports are still present. Each slice
adds fdopendir (INODE64 on Intel), openat and unlinkat. Both the link
stubs and the [macOS 11.3 libSystem export list](https://raw.githubusercontent.com/phracker/MacOSX-SDKs/master/MacOSX11.3.sdk/usr/lib/libSystem.B.tbd)
include all three on the relevant targets, bringing the totals to
372 on Intel and 370 on arm64. This is cross-build verification only.
Runtime permissions, native input, graphics, MIDI, controller creation,
Developer ID signing and notarization still require a Mac.
