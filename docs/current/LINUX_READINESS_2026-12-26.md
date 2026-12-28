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

## 2026-12-27 · Local 1.7.1.0 Linux handoff

The first Xfce Live test reproduced EPERM on the very first desktop launch.
The staged profile was on FAT32, which cannot publish a file via a hard
link. [Profile publication](../../src/HallJoyRust/src/profile_files.rs)
now tries same-directory renameat2 with RENAME_NOREPLACE on Linux and
Android. Linux retains the previous link-based fallback where the syscall
is unavailable. The private locked fallback remains Android-only. Both
paths are covered for racing creates and an occupied dangling symlink.
The new Linux and Windows builds share 271 compiled Rust files and 98,535
source lines (93.4% of Linux, 92.5% of Windows by check_shared_app).

- Built local tar.gz, DEB and RPM sets for x86-64 and AArch64. Verified all
  six packages and both receipts against the two Linux builds and Windows module list. Both
  architectures passed DEB extraction and desktop entry validation in
  isolated Linux guests. RPM contents were checked with RPM tooling.
- On the fixed amd64 build, 749 automated checks passed, including profile
  publication and 256 SDL trigger values. The AArch64 run passed 753
  checks including the four helper tests. The amd64 helper suite, HTTP
  overlay checks and desktop VM launch/exit passed separately.
- The USB uses the [Debian Live](https://www.debian.org/CD/live/) 13.8.0
  amd64 Xfce base. The signed ISO digest was checked. The UEFI guest
  logged into the Russian session automatically, trusted the launchers,
  ran HallJoy as uid 1000, wrote settings.ini on the second FAT32 volume,
  detected the application window and read eight evdev axes independently.
  The physical build omits VM serial output, test autorun and shutdown.
  All written disk ranges and all 20 mounted files matched SHA-256 on
  readback. The Linux session is disposable. Only HallJoy data on HJDATA
  persists. Connect the wired K4 HE before startup for session access.
- Before the FAT fix, synthetic input passed K4 permission checks, ALSA
  reconnect, pause/resume and steam-runtime-tools direct and udev enumeration
  of four controllers. Wine 8 without SDL2 failed to expose XInput. With
  SDL2 the probe observed trigger steps 0, 32, 128, 255, 0. The SDL game
  recording initially missed a step during startup. Longer warmup and
  dwell yielded all five expected movement/button states in 215 commands.
- Physical USB boot, K4 input latency, actual GPU behavior, host sleep, OBS
  capture and Steam/Proton gameplay remain hardware checks. No public
  release or change to the Windows installation. The local verification
  record is in `.local/usb27/WORK.md`.

## Physical Live USB follow-up (2026-12-27)

- First boot on the owner's desktop succeeded. After sleep the desktop
  malfunctioned and HallJoy could no longer save. The FAT32 data volume
  had lost chains. Repair preserved the original HallJoy files and
  recovered a report through 659.706 s, before the failure. There is no
  recorded cause of the system-wide wake failure.
- At the last complete snapshot the wired K4 HE had 124,868 HJO1 reports
  (189 Hz, maximum gap 7 ms). Of 6,531 sensor updates none reached the
  8 ms threshold to uinput, with a 66 µs maximum. This measures the
  software path only. The Linux browser recorded 78 of 3,625 paints over
  8 ms of drawing work, a 118 ms maximum and 18 client errors.
- An optional Logitech receiver (046D:C547) lacked access even while
  the K4 delivered input. Keep the diagnostic, skip repeat opens while
  the node still lacks permissions and suppress this unproved optional
  denial in the UI when another source is live. Required device and
  output errors, failures after proof and lone denial remain visible.
- The shared browser overlay now reuses idle key and label sprites within
  a scene. A synthetic 100-key workload reduced each kind of lookup from
  9,820 to 280 at the same draw order. This is not a hardware FPS result.
- Updated the local x86-64 stick. Xfce idle sleep and display power-off
  are disabled for the live session. Keep the boot USB awake, scope
  persistence to HallJoy, add display settings and record active modes
  and drivers in halljoy/display.txt at launch. Old third-party config
  directories on HJDATA are untouched.
- The Linux guest passed 750 checks before the final HTTP change.
  The separate client-limit check exposed a missing best-effort 503 on
  saturation. Restore a single nonblocking write without reading the
  request in the accept thread. With the new binary, the unchanged
  overlay suite observed 503 for client 17 and verified recovery. This
  test does not establish saturation in the physical session.
- Verified packages and the final Live image in UEFI emulation with
  autologin, desktop launch, external controller detection, Xfce power
  settings and display file. The data volume unmounted normally.
  At shutdown the live medium still reported busy before power-off.
  No release published. Recheck monitor modes, overlay timing and the
  warning with the real K4 and receiver. Manual suspend/resume remains
  unverified.

## Input Overlay follow-up, 2026-12-27

This is a later local build than the Live USB refresh above. It uses the
shared input ring, stream protocol and renderer described in
[Input Overlay Notes](../development/INPUT_OVERLAY_NOTES.md). See the
[measurement record](RUNTIME_WORK_2026-12-26.md#input-overlay-2026-12-27)
for the browser test conditions. No USB partition was mounted for writing
or updated by this follow-up.

- Local x86-64 ELF SHA-256 `973b0796798c6be960498f61564d9dbbebd3571294ec844706c5ec77e3d694cf`.
  Debian package `588b7e44a759935c40d6ae70c4c25845ffff660b5955e337ba36c394ae388f9d`.
  Packages and receipts are in `.local/linux26/dist27overlay/`.
  The separate local Live payload in `.local/usb27/overlay-20261227/HJ/`
  replaces only `HJ.DEB` and its manifest `SHA256`. Keep that pair together.
- x86-64 QEMU guest passed 753 cases, including six kernel and SDL cases
  and four session-bus cases. The exact server passed 24 transitions per
  transport, framing, rejection of external origins, eight slow clients,
  saturation and recovery. The 17th client received HTTP 503. Extracted
  packages passed the RPM and Debian checks. The tarball, DEB and RPM
  hashes match the local receipt.
- Booted the same Debian Live kernel and read-only filesystem with temporary
  RAM storage in a disposable guest. Headless Firefox 153.5.1 ESR opened
  the page from the new Linux server. The 900 × 514 canvas sample changed
  on Space, returned to the original value on release, went neutral after
  stopping a held input's host and followed a new press and release in the
  same tab after restart. See `livefx2.log` under
  `.local/backups/overlay-20261227/`. The guest lacked a physical GPU.
  This check establishes recovery and rendering, without measuring Live
  graphics, physical keyboard latency, display mode or OBS.
- AArch64 ELF SHA-256 `731a4e47f135c0bd1f784d4de5e6df5bebeee821be990d8e353e0c4737646350`.
  Debian package `6ce8939de89096bd448d392936eaff599d9249460a80cdd33302db6827fa75b7`.
  The separate AArch64 guest passed 757 cases, including the four additional
  access-helper cases. The arm64 DEB passed extraction, binary and startup
  checks. `tools/linux_artifacts.py` verified all six packages and the
  shared module inventory against the Windows Cargo dependency file.
  Firefox was exercised in the x86-64 guest only.

## Physical USB delivery of the overlay build, 2026-12-27

- Replaced only HJ/HJ.DEB and HJ/SHA256 on HALLJOYBOOT. The new amd64
  DEB matches the local tested package above (SHA-256
  588b7e44a759935c40d6ae70c4c25845ffff660b5955e337ba36c394ae388f9d).
  To roll back, restore both files from
  .local/usb27/overlay-20261227/before-usb/ to HALLJOYBOOT/HJ/
  and check against .local/usb27/followup/deployed.json.
- Read and verified all eight original boot and Live files against
  ready.verified, including the full squashfs. Flushed the boot volume
  and verified all 12 payload files against the staged copy and all 11
  manifest entries again. Volume IDs match GRUB and the Live setup hook.
  Both volumes were clean. No HJDATA files or profiles were changed.
- The previous log on HJDATA was empty. Continuous logging is opt-in
  and DiagnosticLogging was absent. Enable logging in Global settings
  before measuring and exit normally to preserve the session. Connect
  the wired K4 HE before boot. Check the real display modes, keyboard
  and browser latency on the next boot. Manual resume remains unverified.

## 27 December · second physical session, K4 HE ANSI HJO1

The Linux field log started passive HJO1 on USB 3434:0E40, interface 01,
revision 1212. An optional 046D:C547 HID++ receiver was inaccessible and
never supplied evidence of a second analog keyboard. The old handoff
counted the unverified candidate. The owner also confirmed global axis
inversion was enabled in the session. See the [runtime notes](RUNTIME_WORK_2026-12-26.md)
for the preview and switch correction. Do not silently rewrite the saved
profile to make the symptoms disappear.

- Skip the denied optional receiver for native admission only while the
  attachment still matches, the probe remains denied and this receiver
  has never proved a keyboard. Keep it visible to diagnostics. Reconsider
  admission after access changes or physical replacement. Await a pending
  probe and keep the single-keyboard requirement for a real second source.
  Defer the visibility of the optional access hint until the UI takes
  its snapshot, including the first passive report after native release.
- The separate k4onboard permission covers only the HJO1 control interface
  on revision 1213. The Live hook requests it for an attached matching
  1212 keyboard. In the installed application it is an optional Linux
  device-access rule. Do not widen existing hidraw permissions. The test
  kernel has no matching xpad USB alias. The udev helper validates the
  current interfaces and removes its temporary driver match after probing.
- The offline Linux 6.12 guest used two dummy_hcd controllers, FunctionFS,
  the real udev and xpad drivers, and simulated HJO1 replies. The first
  completed fixture with an independent tester exposed a stale permission
  warning when reverting to passive. The fixed run passed the ignored
  usb_fixture_onboard_with_inaccessible_receiver case through the normal
  engine as uid 1000. One acquisition, 241 chunks with CRC over a 5,044-byte
  profile, 17 keep-alives, native LX 17111 and 0 in evdev and the Live tester,
  one release and a fresh passive report. The synthetic gadget disconnect
  can log xpad endpoint teardown (-19). This RAM-only chroot validated
  uaccess tags but had no logind and granted the tagged nodes to the test
  user explicitly. Local recipe and evidence are in
  .local/usb27/second-session/{nativeqa8.sh,native8.py,native8.log,liveqa.py}.
  Use only with the isolated guest, no physical USB passthrough.

### Timing boundary

The owner's slow motion captures show the built-in Gamepad Tester.
The 10% key-gap threshold to 10% blue LX bar threshold took 27 nominal
960 fps intervals on Linux (28.1 ms) and 19 and 16 on Windows (19.8
and 16.7 ms). At 50% the corresponding inner-strip estimates were 25.0,
17.7 and 12.5 ms. Only one complete Linux press and two Windows presses
were usable and frames appear interpolated. The roughly 10 ms difference
is a display observation, not an estimate of extra controller latency
or proof of a particular display bottleneck.

- The original Linux session used nouveau and three displays at 144,
  200 and 240 Hz. HJO1 delivered about 189 samples/s with a 7 ms maximum
  gap. For 4,928 virtual output updates the largest recorded wait from
  sensor to driver was 305 microseconds. The video cannot partition the
  remaining time between the key, UI thread, compositor and monitor.
- Skip an extra GL swap wait if an X11 compositor owns the screen. Pace
  only back-to-back redraw bursts on that path, before sampling the state.
  A bare X server keeps vsync. The independent Live tester reads event
  notifications for the virtual pad or the verified native K4 instead of
  a 12 ms polling timer. It was not the application shown in those clips.
  Confirm latency with fresh, repeated captures of the same tester,
  display and profile in software mode. Record native mode separately.

### Live USB and login-session verification, 27 December

The final amd64 package passed an offline UEFI boot in a disposable copy
of the Debian 13 Xfce medium. The instrumented copy uses simulated USB
devices. No physical keyboard or host drive is exposed to the guest.

- The real login session granted an ordinary user access to uinput and
  the two successive HJO1 control nodes. With the optional HID++ receiver
  still inaccessible, HallJoy transferred a 5,044-byte profile in 241
  chunks, verified the CRC, stayed active through the watchdog, then
  released the lease and resumed passive analog after USB 1212 → 1213
  → 1212. The transient xpad match list was empty after binding. Kernel
  events and the separate Live tester both saw LX 17111 → 0.
- Earlier login tests blocked USB service while checking the tester or
  read the simulated endpoint before reconfiguration (ESHUTDOWN).
  The fixture now checks events independently and waits for the endpoint.
  Production timeouts and polling rates were unchanged by these retries.
- The guest passed the catalog, UI, 60/240 Hz page-transition and desktop
  launch checks. X11 reported the dark window hint. Twelve title samples
  ranged from #000000 to #060606. The xfwm4 theme is local to this Live
  session. An installed desktop retains control of its decorations.
- On the physical USB, only HJ.DEB, SETUP.SH, USER.SH, START.SH, TEST.PY,
  HELP.TXT and SHA256 changed. Readback verified all twelve HJ files,
  including the eleven manifest entries, and eight boot and OS files.
  The data volume retained the original profile, support log and display
  report byte for byte. The deployed package SHA-256 is
  `ae4d1678751df5efbd791af2b12fa4df7fcb271ae1a34fd0cd3a63c1ea74a57b`.
  The HJ manifest SHA-256 is
  `ea1133411c4e884e756397ca1843270ab6f7e9ce0eb4c083dc2c766d487880ea`.
  Local evidence under `.local/usb27/second-session/` includes
  `lab9-boot.log`, `deliver1-installed.json` and `deliver1-verified.json`.
  Only the normal payload is on the physical stick. The test scripts,
  virtual USB fixtures and serial output stay local.

For the next physical check, connect the wired K4 before boot. The last
profile requests onboard mode and inversion, with both horizontal left
stick directions cleared. Observe the resting preview before editing.
For a software latency comparison disable inversion and onboard mode,
bind D to positive LX and use the same display and Gamepad Tester page
on both systems. Test the actual native pad and return to software mode
separately. The emulated boot cannot verify those physical timings.

### Linux package checks for the second session

Local release-format builds remain at 1.7.1.0. The x86-64 guest passed
484 mapping, 269 desktop and 5 access-helper tests. The ten additional
private-bus and kernel cases also passed. Nine of those needed a fixture
correction after the initial chroot lacked a resolvable bus user and
the evdev module. See `guestall.log` and `extras.log`. The separate
HJO1 USB and full login trials above are additional checks.

The emulated Debian ARM64 guest passed 768 cases including the private
bus and kernel tests. The extracted ARM64 Debian package matched the
built program and helper and passed desktop entry, catalog, MIDI and
typing checks. This covers software execution in the test guest without
a physical ARM64 keyboard or MIDI device. The arm64 package SHA-256 is
`7328c350bb0e7f72572d8e0fea26de415a8de4810063a557f1162700ca454307`.

Both architectures have deb, rpm and tar.gz sets with local receipts in
`.local/linux26/dist27k4/`. The six hashes and common source inputs
passed `tools/linux_artifacts.py` against the Windows release depfile.
Guest logs are `armunit.log`, `armdeb.log`, `packx.log` and `apack.log`
under the same local evidence directory. Temporary writable test disks
were discarded after shutdown. Logs and reproduction scripts remain.

## Third Live session, 2026-12-27 — K4 and Mouse to Stick

The earlier second-session settings above are historical. The third
report and saved profile show Russian, inversion off at exit, K4 onboard
off at exit and Mouse to Stick enabled for the right stick. The button
preview and Hold were off. No profile edits are needed to test software
mouse motion on the next boot.

- HJO1 on the wired K4 HE ANSI activated at 2934 ms. A mapping change
  with global inversion off and the last native sample share 11981 ms.
  The route ended at 14014 ms with 724 updates and `kind=Some(Other)`.
  Passive input returned at 14080 ms. The second activation at 421159 ms
  stopped at 424938 ms without a second changed native pad frame.
  The old report contains no command, cause or displayed text. Its 2033 ms
  age includes USB cleanup and does not measure a single input stall.
- Ten retained engine snapshots reported `mouse_denied=1`. All 682
  `trace.pad` records have a centered right stick. The virtual gamepad
  accepted writes. Device permissions for HID++ control and those for
  evdev mouse input are independent. The former alone cannot diagnose
  missing motion.
- On the previous reader, the isolated Debian kernel reproduced one
  accepted XInput transfer followed by a blocked submission until a
  consumer opened the gamepad. Linux starts the [xpad reader](https://github.com/torvalds/linux/blob/v6.12/drivers/input/joystick/xpad.c#L1739)
  when an input consumer opens it. HallJoy now holds the specific verified
  gamepad event node for the lease. It never grabs that node.
- The [HJO1 firmware](../../firmware/keychron_k4_he/halljoy_onboard.c)
  invalidates `have_last_report` at COMMIT. The next 7A read can contain
  no mirror yet. Only after a changed, confirmed commit does the shared
  client allow up to 200 ms for a new frame. Initial activation retains its
  two-second limit. Repeated edits cannot extend the window indefinitely.
  An empty reply in steady state or a malformed header still fails. A real
  20-byte neutral report remains valid. No firmware image changed.
- Native X11 can supply relative X/Y for a denied event node. HallJoy
  matches the XInput device's node to the denied list, excludes its own
  relay, and accepts only relative slave pointers. The direct evdev path
  remains preferred. No extra udev rule or group membership is needed for
  this fallback. The adapter passes counts to the shared pointer worker.
  Mouse buttons, the wheel, blocking and native Wayland still need their
  usual device access. Switching to a profile with mouse bindings or Mouse
  to Stick releases the K4 lease and uses the software pad.
- A virtual USB test also caught a brief receiver warning after returning
  to passive mode. The pending keyboard already owned an input slot, but
  the new HJO1 proof and first sample had not arrived. Only the optional,
  unproved receiver notice yields to the input owner. Actual errors for
  required devices remain visible. The old report does not identify which
  of these paths produced the physical failure.

Local, unpublished evidence is kept in `.local/usb27/third-session/`.
The original report starts with SHA-256 `d34f6a269dace4ca`. The control
run is `baseline2.log`, the first combined failure is `passmouse.log`,
and `fixed2.log` records both a live change and an independent external
consumer opening and closing the gamepad.

### Third session regression fixtures

- The final USB gadget and Xorg test (`joined2.log`) ran under an
  unprivileged user. It required two confirmed profile commits, including
  one live change, then three empty 7A replies before a fresh, non-neutral
  report. A separate input client could open and close the controller
  without ending the lease. Enabling Mouse to Stick returned to software
  output with one STOP. The external reader observed RX and RY and both
  returning to center. The supervisor recorded `result=handoff stage=profile`,
  `commits=1 empty=3` and `restored=1`. Reacquiring the keyboard did not
  announce a new upload or report the unrelated receiver as a failure.
- Denying read access to the actual fixture controller (`padaccess2.log`)
  still failed the native handoff, recorded `result=error stage=open_pad`
  and restored passive input. The desktop reports a localized gamepad
  access problem. No device permissions were relaxed in the Live payload.
- `xi2.log` covers the hidden preview, both sticks, pause/resume, held
  output and disconnect with no permission to read the mouse event node.
  `compare.log` used the ordinary binaries extracted from the previous
  and current amd64 packages. The two processes used separate in-memory
  copies of the same saved settings and profiles on one offline Xorg
  server. With an unreadable relative mouse, the old executable
  (`85c67c115b55f905`) emitted no right-stick events in either direction.
  The new one (`fc62d980c5a6860d`) logged `mouse_motion=xinput2` and
  `mouse_denied=0`. The external kernel reader saw (5571, -3523) and
  (-5571, 3523), each followed by (0, 0). These are fixture axis values,
  not a measurement of physical latency.
- `guestall.log` records 275 desktop, 5 access helper and 485 mapping
  tests on Debian amd64, plus 4 private D-Bus tests and 6 kernel/SDL
  cases selected explicitly. Tests tagged for real hardware were not run.

### Active session and profile behavior

The offline UEFI boot (`lab11.txt`, `lab11.user`, `lab11-boot.log`) ran
the Live Xfce login with the candidate amd64 package. An emulated K4 and
receiver exercised the real kernel, seat access rules, xpad and HID paths.
The ordinary user could open both 1212 and 1213. The application owned a
non-exclusive controller handle before the external reader opened it.
The reader saw X=17111 followed by X=0. Stopping native mode restored 1212.
The same login also passed the mouse fallback, UI, frame, external tester
and catalog checks. The emulated USB, synthetic mouse, test scripts and
suite binary were confined to the lab image. No device firmware was
flashed or modified.

The saved desktop settings also contained a separate application rule.
In the default profile Mouse to Stick targets the right stick. The profile
associated with a text editor has Mouse to Stick off and retains the profile
until exit. The first simulation merely waited a fixed time after changing
focus. In `profile2.log` the guest waited for the X11 watcher and verified
the actual selection in the temporary settings before reading output.
With the editor selected, motion stopped. Switching focus away left that
profile active. Closing the editor restored the default profile and motion
on both axes. This is expected for the saved rule. It does not explain the
earlier denied mouse node. The field log does not record application names
or establish which window had focus at the time. The physical settings
and game profiles were not edited.

### Reproducing the K4 and mouse cases

The ignored tests in `src/HallJoyLinux/src/platform/usb_fixture_tests.rs`
require an isolated guest with `HALLJOY_VIRTUAL_USB_TEST=1`. Run the test
binary as an ordinary desktop user with one test thread. Do not select
all ignored cases or run a USB fixture against a physical keyboard.
The markers below describe guest state. Creating them alone cannot
simulate the devices.

- `usb_fixture_onboard_with_inaccessible_receiver` uses the
  `/run/halljoy-virtual-k4` marker, two dummy host controllers, an
  unreadable optional receiver and a K4 gadget named `HJ-TEST-HJO1`.
  Supply the native pad through FunctionFS and xpad. Leave every
  external device reader closed for the first ten reports. A reader
  started at boot masks the one-packet stall. Then attach and close
  an independent reader and require continued delivery in both cases.
- Add `-update` to the marker name for a second marker. Check the
  profile CRC, clear the mirror on COMMIT, return three empty replies,
  then confirm a changed held axis (17111 to 11222) before releasing.
  Add the `-mouse` marker as well to exercise the switch to software
  output and require one STOP and a restored passive report. In a
  separate `-denied` run with no edit markers, withhold only native
  pad access and require `stage=open_pad` and `restored=1`.
- `x11_stick_without_evdev_access` requires `/run/halljoy-virtual-x11`,
  native Xorg and access to uinput. Xorg must be able to open the
  synthetic relative mouse while the test account cannot. Observe the
  virtual gamepad independently. Check both stick pairs, return to
  center, pause, resume and removal with the preview disabled.

### Local distribution and media state (2026-12-28 local time)

Both Linux targets passed 775 selected tests per architecture, including
kernel and SDL scenarios. The arm64 Debian package also passed the
unprivileged extraction, catalog, MIDI and typing guard checks.
`tools/linux_artifacts.py` verified all six packages and the shared
application sources against the Windows release dependency file.
The local directory is `.local/linux26/dist27session3`. SHA-256 values
for the Debian packages are

- amd64 `e56784665b9a87f2b3baaf7ead6c75eeff200f7462cceb0e5f90d81ee409b6dd`
- arm64 `fbac001c491aab86a6ff77dbc15d83b1f29eadaa3b8e6006a6da0cdf7a31226c`

The local media directory is `.local/usb27`. The file
`HallJoy-1.7.1-K4-USB-HJ-20261228.zip` contains only the 12 files of
`HJ/` with their manifest. Its SHA-256 is
`65d0442b99fedf5955fcc7ddbe0696e78407a552878012862bb36667378b125a`.
`HallJoy-Live-1.7.1-K4-20261228.img` is a clean sparse image for a
64,160,400,896-byte device. It contains no personal settings. Restoring
that whole image would replace both partitions. Prefer the verified
file update for a healthy existing volume.

The image validator compared both FAT copies and all 21 files. Debian
mounted the exact image read-only through emulated USB, validated both
partitions with `fsck.fat -n`, checked the files and read the squashfs
through a loop device. `HJ.DEB` unpacked to the same executable as the
tested amd64 build. The first verification script looked for the root
README on the boot partition instead of the data partition. The second
checked executable access on a deliberately noexec mount. After fixing
both test assumptions, `third-session/recovery_reader3.log` recorded a
pass without changing the image.

**First physical update interrupted.** The USB device disappeared while
flushing the first temporary file, before replacing any payload file.
Windows recorded storage events 51 and 153. Both a targeted device
restart and a subsequent cycle of its failed USB port led to another
address assignment failure. The update never wrote to HJDATA. Keep the
initial backup. On reconnect verify disk identity, both file systems,
the previous manifest and any temporary file before continuing. Read
back the installation before calling the physical medium ready.

### Reconnection and five keyboard cases · 2026-12-28

The target USB payload is **deliver2**. See [the keyboard record](USB_RADIO_2026-12-28.md).
The first image above and its deliver1 package are historical backups.
The amd64 build in `.local/linux26/dist28session5` passed the package
integrity check and source comparison against the ordinary Windows release.
The three archive SHA-256 values are in `HallJoy-Linux-x86_64.json`.
The Debian package is 9,471,608 bytes with SHA-256
`13e45ba2e9ab01c5f0adb0f30e0c1b49ecb124b151c2b3ecbd381d4a23aeb171`.
Its application matches SHA-256
`a5dc03f2c00a6c3316519eb30e018cc073be4619c6e8f57e1870bd17656e9275`.

The exact Live kernel and root filesystem in a disposable guest passed
776 selected tests (276 application, 5 helper, 486 mapping, 4 private
bus and 5 kernel/SDL). These include mouse-to-stick and preview toggling.
The extracted package passed the five keyboard self-tests, full catalog,
K4 onboard and a byte comparison of the layout export with Windows after
normalizing line endings. There was no physical Linux login in this run.

The local archive `.local/usb27/HallJoy-1.7.1-K4-USB-HJ-20261228-r2.zip`
contains only 12 `HJ/` files. SHA-256
`402f234d03a6c7e94124d76bf9a4295ab35693292c8b4fb3782d32a65d547789`.
It changes `HJ.DEB`, `HELP.TXT` and `SHA256`. No personal data is included.

* Reconnection confirmed the original Samsung FIT with both volume
  identifiers, all 12 old payload files and all 8 boot/system files.
  HJDATA was clean. Saved all 10 HallJoy files from its data directory
  before the repair. The local backup in `.local/backups/20261228-five`
  is private. Do not copy it into a public package.
* The first interruption left an invalid initial allocation on the staging
  file `T50b8b04.TMP`. After a guarded repair of HALLJOYBOOT, both volumes
  were healthy. An independent filesystem check returned 0 and the previous
  files and personal settings matched the backup.
* At 08:50 UTC the Samsung disconnected during a second temporary write
  (`T7196b66.TMP`) before any replacement. Windows logged disk 51 and 153
  and the device went to No Media (0 bytes), then stopped enumerating.
  The reported block differs from the previous event. This alone cannot
  distinguish a flash defect from controller or USB connection problems.
  Do not assume the post-disconnect directory is clean.
* The fallback publisher stages all three files first, writes through in
  32 KiB portions and flushes every 256 KiB. It compares old and new hashes
  before replacement. The local dry run confirmed rejection of a mismatched
  old file and all three verified replacements. This is separate from
  physical readback.

#### Recovery image and package checks

The local file `.local/usb27/HallJoy-Live-1.7.1-K4-20261228-r2.img`
is a sparse replacement image of 64,160,400,896 bytes. It contains a
clean HJDATA partition. Writing the entire image would overwrite both
partitions including any saved data. Prefer the three-file update on a
healthy, previously prepared drive. A replacement needs at least the
logical size of the image. No personal files or guest tests are part of
the image.

* An independent read of the MBR, both FAT32 volumes, both FAT copies
  and all 21 expected files passed. The guest saw the image as a read-only
  xHCI USB device. Both filesystem checks, content hashes and the live
  root filesystem check passed. The matching `.verified` file is a
  manifest, not a byte hash of the sparse image.
* In the disposable Debian guest, the unchanged `HJ/SETUP.SH` unpacked
  HallJoy into a RAM overlay and installed four executable launchers for
  uid 1000. Running `halljoy-session` unprivileged returned 1.7.1.0 and
  passed the full catalog requirement. See `imgverify2.log` and
  `fullusbqa2.log` in `.local/research/hj-20261228-five/qa`.
* The separate ARM64 package passed 777 selected tests in the ARM guest
  and a Debian package check. The ARM64 DEB SHA-256 is
  `283618db8dfa8024ea28f195546d2d5f26441a688960973661a78545b860679e`.
  All six Linux archives passed the packaging and Windows source check.
  See `armu5.log`, `armdeb5.log` and `linuxVerifyBoth.log`. The Live image
  uses the amd64 package only.
* A second guest booted a temporary test copy through EDK2, GRUB,
  the Live kernel and Debian live-config over a simulated USB drive.
  Only the boot commands and a test hook outside `HJ/` changed for the
  headless check. The hook ran the original setup, checked the exact
  installed binary digest and desktop files and ran the session launcher
  as uid 1000. HJDATA was mounted by the original setup on the same
  simulated device. The guest wrote through the per-user HallJoy link
  and read the data back after unmounting and mounting HJDATA read-only.
  The test used snapshot writes, no host devices and no graphical session.
  `bootcold.log` records `HJ_USB_QA_PASS`. The transient copy was removed.
  This test does not show whether Windows can write to the physical FIT.

#### Compact spare for a different capacity

`.local/usb27/HallJoy-Live-1.7.1-K4-20261228-compact.img` is a
3,879,731,200-byte image for a spare 512-byte-sector USB drive that
fits it. Its full-file SHA-256 is
`4d72e3da1af74763fa72836eb421d119464ac2221842c43738b7df12de734570`.
Its MBR disk signature is different from the original one. The two
volume IDs match the boot and setup configuration. Boot with only
one of the HallJoy drives attached. A whole-image write destroys
old partitions. Back up files first. The compact image reserves
3,328 MiB for HALLJOYBOOT, 370 MiB for HJDATA and leaves any extra
capacity unallocated. The device payload and the Windows and Linux
releases did not change.

All 21 file hashes match the larger r2 image. An independent FAT
parser and a Debian guest with the compact image mounted read-only
verified both partitions, the live filesystem, user launchers and the
full catalog. The normal entry was exercised with the larger test
copy. The compact test copy used the safe graphics entry and checked
`nomodeset`, the device and data partition sizes, HJDATA data
persistence across remount, and the unprivileged application version
and catalog. The temporary copy used serial output, a headless test
hook and the second boot menu entry by default. Neither test launched
the graphical desktop. See `compact28.log`, `compactDeb.log` and
`compactSafe4.log` in the same local QA folder.

#### Physical delivery paused by owner

The owner asked to leave the physical USB drive alone. No update was
installed on the physical drive. At the original USB
port Windows reported an address error (code 43) after the interruption.
Neither volume was available. If this work is resumed, first recheck
device identity, previous contents, the presence of an incomplete
staging file and filesystem state before any new write. The local staged updater is
`.local/research/hj-20261228-five/qa/staged28.ps1`
(SHA-256 `352c56502cfef701582245911a52e9cbdc89933c6a1a3bb043309a8ab74f94ed`).
It targets the original disk geometry and files only. The accepted
source manifest `.local/usb27/third-session/deliver2.json` has SHA-256
`a51d819ee93a1a1abe34057e4ff9fc0e684cbe5b6aefaea011d5fc89562f8960`.
Use a dry run before applying. For a changed layout or new media,
identify the new target afresh. After the write verify the payload and
the user data separately with uncached reads. A local image check
does not qualify as a USB installation.

### CHERRY MX 8.2 Pro TMR wired confirmation and local packages (2026-12-28)

The [Windows report for board 3098](USB_RADIO_2026-12-28.md#wired-confirmation-2026-12-28)
shows analog W and S travel, both stick endpoints and release. The green
markers the tester saw on all keys reflect digital input. USB support
applies to magnetic switches on 046A:012D, with board 2494 selecting
ANSI and 3098 selecting ISO-DE. The shared Rust advisory requires the
corresponding board and preset. An unproved identity or a swapped
layout retains the testing notice. The release catalog checks all 87
and 88 positions and the two Enter shapes. Wireless modes remain
outside the confirmed scope.

The Windows 1.7.1.0 image is 19,855,872 bytes with SHA-256
`cc0d6c9f6a1a8502e5ebfaef690c1a64c572319d2c21bf4ad837abeeda7a9936`.
The native preflight, 59 registered device cases, 57 desktop cases and
profile recovery passed. The CHERRY case covers 34 positive and 33
negative scenarios. The Windows layout export retained SHA-256
`fa972de23fc84cd5186ee25963bd192bd429b1e3933e95449b8584dd3ec71489`.

After checking both built-in layouts against the intended sheet,
changed [Main!C170](https://docs.google.com/spreadsheets/d/1ueQ4labXpuBOmGjCkUcJllNJ68Jzx4py2MuQm-p-R7c/edit#gid=0&range=B170:C170)
for CHERRY XTRFY MX 8.2 Pro TMR Wireless from `Implemented; awaiting hardware testing`
to `Supported`. Updated only the status and the B170:C170 status colors.
The new read matched all 685 intended rows, the original dropdown,
green base and effective formatting, and the unchanged neighbors.
K5 Pro TMR Compact at row 169 is still awaiting testing.
The compiled Supported layout check passed for 117 models and
the testing-notice catalog matched all 285 yellow entries.

On Debian x86-64, a disposable USB gadget and an independent evdev
reader exercised the application from the DEB package. Each board ran
once with 05 1B interrupts and E5 reconciliation and once with E5 pages
alone. For each of 41 mapped W/S samples, the nearest depth in 1/100 mm
was reconstructed from the logged per-mille value and checked by
round-trip. With default curves and the Linux Y-axis convention, all
164 resulting stick positions matched the Windows trace. A separate
three-key check held a direction, Enter and the regional key (ISO extra or ANSI backslash).
Each released independently. Unplugging with three controls active
returned the stick, button and trigger to neutral. These are synthetic
state checks. The original timing and physical sensors were not replayed.

The x86-64 and arm64 DEB programs passed the full catalog check,
five keyboard self-tests and comparison with the Windows layout export.
Both RPMs passed verification after including the distribution's
`rpmkeys` tool in the isolated packaging guest. All six archives and
their shared source receipts passed `tools/linux_artifacts.py --windows`.
The local package directory is `.local/linux26/dist28cherry`.
See `releaseCh.log`, `distCh.log`, `mxGuestCh.log`, `linuxChArm.log`,
`armGuestCh.log` and `verifyCh.log` under
`.local/research/hj-20261228-five/qa`. These local builds supersede the
earlier trial packages for desktop testing. No release was published.
The existing boot images, staged payload and physical flash drive were
left unchanged.
