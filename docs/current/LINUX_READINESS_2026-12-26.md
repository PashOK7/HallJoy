# Linux readiness and shared application boundary · 2026-12-26

This is a local pre-hardware qualification of the working tree after 1.7.1.
It does not publish a release or change the version, compatibility labels or firmware.

## Scope

- Keep one implementation of the editor, settings, game profiles, input processing, outputs and runtime policy. Isolate host calls in adapters. Guard the boundary in the build.
- Prepare Linux access, desktop integration, packaging and automated release checks.
- Verify current sources, both Linux architectures and the actual packaged binaries before physical Linux testing. Keep simulated results separate from hardware claims.

## Starting point

Both desktop manifests already use the same Rust entry point and mapping crate. There are still conditional behaviors in shared files. The last local Linux packages predate the current application. Previous test counts and existing Windows binaries are not evidence for the new build.

## First input pass

The desktop and test variants now compile the same MIDI control queue. The shared feedback state merges digital ownership separately from the analog depth. Linux uses read-only evdev fds on the active USB parents and shares physical edges with its relay while grabbed. No new grab for preview or MIDI. The window remains a fallback when a device is inaccessible. HID++ and the passive gamepad advisory use one keyboard selection policy. The USBFS and native HID control sessions now share the M HUB dispatch.

The mixer reports lock and processing latency on both desktops. Linux sends one uinput packet including SYN_REPORT per changed slot and measures delivery separately. See the [uinput implementation](https://github.com/torvalds/linux/blob/master/drivers/input/misc/uinput.c) and [input event protocol](https://docs.kernel.org/input/uinput.html). Timings end at the system call, not the physical switch or the game.

Initial x86-64 QEMU run (linux26-runtime05) passed 11 filtered tests, including disconnect and ownership transitions, kernel relay, virtual slot recovery and an SDL2 observation of all 256 trigger values. This checks event integrity. TCG timings do not estimate the latency on real hardware.

## Desktop integration

The same worker now owns file choice and bounded icon caching for Windows and Linux. The Linux backend uses the [desktop file chooser](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.FileChooser.html) and resolves names under the [hicolor application icon hierarchy](https://specifications.freedesktop.org/icon-theme/latest/). If there is no portal, manual path entry remains available. A cancel never means accept. This also covers native executables without an extension.

The common layout editor applies native and embedded decisions through one pending intent and one answer handler. Factory reset uses an explicit confirmation, with cancellation and disconnected workers failing closed. Clipboard commands use the same selection logic. The license viewer uses a separate viewport where the window system permits it.

Moved Linux activation and StatusNotifierItem calls to their adapters. Windows and Linux now share the pause badge pixels, action availability and profile notification preference. On Linux a requested [desktop notification](https://specifications.freedesktop.org/notification/latest/protocol.html) runs outside the frame loop and falls back to the in-app toast on bus errors.

## Linux access

The optional **Device access** action in Global settings uses the same translated controls and layout engine. Explicit permission is required for each change. A visible, focused window offers setup once on a known permission or virtual-pad failure. An asynchronous inventory only preselects uinput and unique, required, vendor-only HID writers. Keyboard and mouse event access is separate and off by default. USB device-wide permissions, ambiguous selectors and passive readers are not granted automatically.

The installed helper lives outside the UI. It is not setuid and has no polkit policy exception. [pkexec](https://polkit.pages.freedesktop.org/polkit/pkexec.1.html) is called with an absolute, root-owned program and a bounded list of selectors. No shell, firmware operations, persistent service or user-supplied paths. The helper resolves current sysfs nodes, checks descriptors again, rejects changed rules, creates private-name files in a trusted directory and rolls back if rule reload fails. The files are ordered before [seat access](https://github.com/systemd/systemd/blob/main/rules.d/73-seat-late.rules.in). [udevadm trigger](https://www.freedesktop.org/software/systemd/man/latest/udevadm.html) targets only the requested nodes. A new inventory distinguishes actual access from a disconnected device. Removal uses exact managed file contents. Existing access can survive rule removal until a reboot.

The first x86-64 disposable guest helper run passed four tests and rejected a non-root change. No host rule, group, device, session or driver was changed.

## Input ownership

A single pointer loop now handles activation, generation changes, motion integration, ordered button and scroll edges, pause, disconnect, output updates and settling deadlines. The OS readers provide counts, button masks, device availability and native waits. Windows and macOS share hook lifetime handling. Linux maintains the per-node relay and a single source for combined keyboard/mouse nodes. Android drains its native activity queue into that same loop.

The shortcut planner, digital and analog press owner and capture actions are common. Only native shortcut registration and permission prompts belong to the desktop adapter. Focused, compositor and keyboard notifications of the same chord can be paired once each, including bursts. Two presses on the same path are never time-debounced. On Linux the existing read-only feedback channel feeds the command owner only for active USB parents. Pausing drops those devices. A registered desktop shortcut can still resume. No additional grab or input history.

Relay policy and physical feedback now take one mixer snapshot per wake. A topology change, permission retry or actual filter transition refreshes the device set. A steady grabbed relay sleeps on its descriptors and eventfd with a watchdog. A pending grab checks for neutral keys before arming.

## Desktop and host boundary

The logoff path shares draft conflict handling. Unix shutdown requests signal the supervisor and wake the window without accessing UI code in a signal handler. Desktop opening of local files and folders can wait on a worker, outside input processing. The legal viewer consumes host-resolved resources. Native overlay accept notifications and vendor transport setup are isolated from the HTTP and protocol implementations.

Device setup and the command-line diagnostic now use the same permission plan on desktop and console builds. The GUI reuses the post-authorization inventory for its result. Only a verified target can be reported ready. A removal also checks the stored rules again. No automatic authorization.

## Platform separation checks

Both full desktops use the shared settings parser, recovery and autosave code. The host supplies directory locations, legacy migration and native file locking. The placement code consumes monitor geometry from a separate adapter and preserves compositor placement restrictions. An existing language choice skips the host lookup. A shared error adapter keeps platform-specific contention codes out of the RongYuan stream.

`tools/check_shared_app.py --check-architecture` scans common code for desktop-only behavior including accidental `any(windows, test)`. Native bindings, C exports, test modules and shared Windows+Linux gates are distinct. The local two-image check also compares the complete Rust dependency sets, excluding explicitly enumerated host files. The source check is a guardrail, not an AST proof. Qualify actual artifacts separately.

The loopback overlay probe now uses the normal Linux and Windows server and requires an inherited control pipe. Private bus tests can also run outside the offline guest using `tools/run_linux_bus_tests.sh`. Its [dedicated D-Bus configuration](https://dbus.freedesktop.org/doc/dbus-daemon.1.html) does not activate user services.

## Session and access qualification

A paired kernel test exposed a stop flag left set across engine restarts. A new common service lease owns signal registration, pause, stop and the input generation until all workers are joined. A competing start cannot reset a live session. Resume through process signals also wakes inactive readers. Linux headless and desktop tests compiled, as did Windows desktop tests and the Android and macOS compile probes.

The isolated x86-64 K4 harness ran a real systemd-udevd against a dummy USB controller. It rejected an unprivileged update, the wrong USB revision and the boot HID interface. It then accepted only the requested vendor, uinput and keyboard selectors, applied the tags and removed the managed files without removing another rule. The input node reports its HID version, which need not equal USB bcdDevice. No real login session ACL was claimed. The initial initramfs root had unsafe permissions and correctly failed the helper's directory check. The fixture now creates its root with mode 0755.

The two mouse scenarios then passed consecutively in one process, including
signal pause/resume, device disconnect, attempted double ownership and a
restart from pause. The standalone private session bus test passed all four
fixtures for shortcuts, file choice, notification delivery and tray ownership.

## Build and distribution checks

The [RPM adapter](../../tools/package_rpm.py) uses the same installation tree
as DEB and the original cargo binaries. It uses [rpmbuild](https://rpm.org/docs/latest/manual/spec.html)
and checks file names, ownership, modes and SHA-256 values with rpm before
publication to the build directory. No installation hooks. The portable
archive, DEB and RPM share the setup helper and notices. Release receipts
carry no paths to a user's home. They bind each set to the current source
snapshot and compiled module list. The release step checks both Linux
architectures against the Windows application before accepting them. The
1.7.x default stays Windows only.
