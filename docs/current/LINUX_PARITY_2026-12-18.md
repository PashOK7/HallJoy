# Linux parity audit, 2026-12-18

Local work on the 1.7 line for the future Linux release. No version bump,
publication, change of hardware status or physical USB pass-through.

## Baseline and rollback

The starting Linux archive was built on December 14. Its guest run covered
344 core tests and 95 application tests. Later changes included new keyboard
identities and Ctrl grouping. Keep the two sets of evidence separate.

Verified baseline in .local/backups/ports-20261218/baseline.zip, SHA-256
c74f62df1aa7c4b78642bc10ca9d338514d818e1a534353b61517e11eda8f3f8.
Extract to a temporary directory, verify manifest.json and compare the affected
files against the edit journal before restoring selected paths. The old Linux
archive is included.

## Findings and checks

- W669 logged the proven product without selecting its preset. Vendor HID
  and polled RongYuan sessions lost several board and region identities.
  Use the shared Windows layout catalog after protocol proof. A preset must
  never grant HID access or make a failed probe appear connected.

### Admission, layout and mapping

- The portable catalog derives all 270 exact identity rows from the same
  generated input as Windows. W669, USB and RF RongYuan, snapshot, Shark,
  MHub, JingTai, HERO, RM, addressed UUID, SparkLink, Witmod, DrunkDeer,
  Corsair and SteelSeries select only after the backend has accepted a frame.
- For transports with a verified Fn0 map the desktop may keep physical
  positions, then apply one map to the preview and output. With a manual
  layout or two active keyboards the mixer retains physical travel. A map
  that merges one factory usage into conflicting targets is ineligible.
  Swaps use the original frame and unlisted keys keep their identity.
- First pre-validation run in an isolated Linux guest used UID 65534,
  no host devices, drives or networking. 351 core tests and 99 Linux tests
  passed, including 2 D-Bus tests and 5 kernel or input integration tests.
  Only the opt-in core timing comparison was skipped. Evidence is local
  in .local/research/ports-20261218/guest1.log. Later changes require a
  fresh run. Peak job commit was 1,895 MiB.

### Hardware notices

The portable feature compiles the JSON rules used by the Windows notice
generator into a Rust table. The JSON reader runs only on the build host.
A successful session carries the actual board through the stream or receiver.
Board 4226 removes the TK75 TMR warning for its own USB and RF identities.
Other boards sharing the ANSI layout keep their own rules. Stock Keychron
travel is identified by the first completed stock round. FAR does not trigger
the warning. Only informational proposals and ordinary test notices become
dismissible after a minute. Source removal clears its own notice.

The second guest run passed 354 core and 99 Linux tests. It includes tests
of map conflicts, notice precedence, stock and FAR evidence, and review flags.
Evidence is in guest2.log. This does not claim that every physical revision
was tested. The Linux runtime still needs tests of its platform adapters.

### Gamepad consumer behavior

The output button order follows [Linux xpad](https://github.com/torvalds/linux/blob/master/drivers/input/joystick/xpad.c)
and [SDL's Linux mapping for non-Sony controllers](https://github.com/libsdl-org/SDL/blob/SDL2/src/joystick/linux/SDL_sysjoystick.c).
In the [Linux input API](https://github.com/torvalds/linux/blob/master/include/uapi/linux/input-event-codes.h)
BTN_X has code 0x133 and BTN_Y has code 0x134, also called BTN_NORTH and
BTN_WEST. The previous positional names placed X on 0x134. The receiver
test opens the uinput pad as an SDL game controller in an isolated guest.
SDL2 is not a dependency of the application. Y inversion preserves exact
neutral and both signed endpoints.

The receiver test also caught an independent GUID problem with SDL 2.26.5.
For devices with both IDs unset SDL copied bytes from the name into the GUID.
The byte at index 14 became 'r', reserved for Raw Input. The controller opened
with the wrong axes and triggers. With the same name and a private BUS_VIRTUAL
ID (0x484a, 1, 1), all 15 controls, six axes and neutral passed in the guest,
including a repeat after switching to changed-event batches. A saved mapping
using the old GUID may need to be selected again. See sdl-debug3 and sdl-debug4,
[SDL GUID handling](https://github.com/libsdl-org/SDL/blob/release-2.26.5/src/joystick/SDL_joystick.c#L2232-L2235)
and [controller selection](https://github.com/libsdl-org/SDL/blob/release-2.26.5/src/joystick/SDL_gamecontroller.c#L646-L658).

### Desktop latency and recovery

Creating or retiring Linux gamepads no longer holds the mixer lock. A lost
player slot leaves other slots in place. Retrying waits two seconds on a
creation error, even if the user drags a profile slider. Newly opened pads
receive the latest held state. Profile updates bypass the sysfs discovery
timer unless the transport changes. The window coalesces input changes
until the next snapshot. Live HID and mouse processing never wait for egui.
Animations retain their own frame requests. At rest the 8 ms focused keyboard
poll is gone. A 120 ms fallback still checks shell state and control signals.

As in the Windows desktop, edits now enqueue a complete settings snapshot.
The worker owns at most one write and one pending edit. The first deadline
is preserved across slider changes, with a 24 ms maximum coalescing interval.
Profile reads, switching, deletion, reset, closing, and unlocking drain the
writer first. Failed writes preserve the pending bytes for an explicit retry.
Ordinary close and tray exit ask before discarding a failed edit. A forced
process kill can still lose the latest edit.

Guest evidence in guest3.log and guest4.log includes access refusal, retry
with a held source, untouched player slots, SDL2, 1,000 publications with
one outstanding repaint, a deliberately blocked writer, failure and retry,
then reopening under a fresh desktop lock. Guest4 passed 356 core and 106
Linux tests. Peak job commit was 1,897 MiB or less.

### Desktop distribution and diagnosis

The version string comes from version.h. Both the CLI and the support report
include per-collection access and descriptor availability. The CLI uses
access checks and sysfs reads, without starting remapping, grabbing input
or opening a virtual pad. Guest5 passed 356 core and 107 desktop tests, SDL2
and CLI startup. A second guest with dummy_hcd and two virtual HID interfaces
confirmed denied and read-only access under a non-root account (devices1).
The test keyboard uses no physical host input.

The packaging tool can emit an additional amd64 deb alongside the portable
archive. The dpkg-check2 guest validated the archive with dpkg-deb, extracted
it, checked the desktop entry, and invoked the installed path with --diagnose
in a guest without uinput. Installation does not grant system-wide USB access.
See [Debian binary packages](https://manpages.debian.org/bookworm/dpkg-dev/deb.5.en.html).
Xvfb with no window manager verified the single-window control socket,
resize, WM_DELETE_WINDOW, and restore of a 1080 x 790 logical window at
125 percent (1350 x 988). The first Weston run verified surface attachment
and IPC. The SIGTERM check hit its 45 second limit under TCG softpipe.

The isolated devices2 run went beyond discovery. Two simultaneous CritHit
depths, 450 ms without new reports, full travel, release and hot unplug while
held passed through the automatic layout and were read back through evdev
from a real uinput gamepad. Input data is synthesized in the guest. The
protocol test does not qualify a physical revision. See
[Linux USB gadgets](https://docs.kernel.org/usb/gadget_configfs.html)
and [HID gadget reports](https://docs.kernel.org/usb/gadget_hid.html).

The Wayland failure repeated on a smaller surface. The UI thread was
sleeping in poll for 120 seconds after SIGTERM while the input supervisor
had already exited. With only vblank_mode varied, a fresh Weston session
passed with 0 (gui-wl5) and failed at the same wait with the default
(gui-wl6). The new native Wayland setting requests non-blocking swap.
Detection matches winit for both a display name and a passed socket.
The X11 swap policy is unchanged.

### MIDI routing

The Windows rule in RetainsVoices now applies to desktop velocity edits.
Changing the curve leaves a held note and pedal intact. Changing pressure
mode, attack, release, noise or assignments restarts ownership. The guest
test voices-test1 verified the retained chord and the next attack.

Linux can retain the original virtual source, monitor without output, or
connect directly to an ALSA receiver. Selection uses both names encoded
as bytes. A duplicate target prevents automatic connection. The Windows
PortUtf16 preference remains separate. Discovery and refresh use the
[ALSA sequencer](https://www.alsa-project.org/alsa-doc/alsa-lib/seq.html)
on the output worker. The API is loaded only with MIDI enabled.

The native nonblocking Wayland swap setting passed wl-smoke7 without any
vblank environment override. midi-dev2 passed both the USB round trip and a
real ALSA client pair as UID 65534 in a disposable Debian-kernel guest.
Test coverage includes two destinations with the same name, later removal
of one, pressure, sustain, release on pause and on shutdown, refreshing a
live source, and reconnecting a receiver under its stable name.

The desktop adapter now uses the same observed-source Engine as the Windows
host. Chords from a single matrix commit each affected pitch once. A second
device can own a distinct Shift layer or release while the highest depth stays
unchanged. Timestamps precede mixer locking and K4 onboard pad reads. The
support report includes invalid timing and voice capacity counters. Direct
MIDI worker tests do not claim USB MIDI hardware validation.

### Multi-device MIDI, labels and passive input

QEMU runs voices-full3 (359 mapping and 109 desktop tests plus ignored
kernel cases) and voices-dev3 (USB and ALSA) passed. Localized desktop
help uses the existing keys, delay, wrapping and visibility policy.
The output worker also checks a new ALSA subscription for an initial
sustain press. Receiver changes must not turn a release or pressure
message for the previous subscriber into an attack.

The NuPhy warning is limited to the four reviewed alternate IDs plus
an actual MI_00 controller. With a matching passive collection, the
input watcher checks only MI_01/MI_03 of that device until a press
or positive travel. It stores a timestamp, never a scan code or text.
Zero-only input cannot cancel the warning. A positive sample clears it.
Razer passive sessions show a localized stream prerequisite after two
seconds of silence. No driver mode or onboard profile writes are added.

### Running the Linux device checks

Use a Debian bookworm amd64 or arm64 kernel with its matching uncompressed
modules, static BusyBox with su and --install, QEMU, the matching GNU
runtime and libasound2. These files can come from an extracted package. No root access
to the host is required. After a release build, use the test executable
printed by cargo test --release --no-run. Run from the repository root.

~~~sh
python3 tools/run_linux_device_tests.py \
  --kernel /path/to/vmlinuz --modules /path/to/kernel/modules \
  --busybox /bin/busybox --app /path/to/halljoy-linux \
  --suite /path/to/deps/halljoy_linux-HASH
~~~

For AArch64 add `--arch aarch64` and supply the matching kernel Image,
modules, BusyBox, release ELF and Rust test executable. The runner selects
the QEMU virt machine and ttyAMA0 console. Use `--libs` for extracted guest
libraries and `--qemu` to select an alternate QEMU executable.

Use --suspend-cycle for the x86-64 CritHit fixture. It needs ACPI
suspend-to-RAM and a virtual CMOS clock with wakealarm support. Only
the guest init helper after dummy UDC verification requests sleep.
GUEST_SLEEP_CHECK=PASS confirms that guest boottime advanced during
suspend, the old held chord was released and fresh input reached evdev.

Use --input-timing for a CritHit test on either architecture. The test
collects 256 ordered press and release pairs and 128 further transitions
with no per-report handshake. It rejects missing transitions, extras and
SYN_DROPPED. GUEST_TIMING_NS reports p50, p95, p99 and max in guest
nanoseconds. The first interval starts just after the hidraw read and ends
just before uinput emission. The second runs from that same read to an
independent evdev fetch. The third includes submission to the virtual USB
gadget. Timing probes are compiled into the guest test binary only.
Emulator results are useful for checking the pipeline. Comparing systems
or measuring end-to-end physical latency requires hardware.

The runner uses separate private QEMU initramfs boots, no network, disk,
physical USB or shared directories. It invokes linux_device_guest.sh
as PID 1 and accepts only a single dummy_udc. Keep this script inside
the guest. The process under test is UID 65534. The optional --musl
argument supplies a matching loader for an Alpine BusyBox. The tests
exercise an emulated [USB HID gadget](https://docs.kernel.org/usb/gadget_hid.html)
and the real guest ALSA sequencer, hidraw, evdev and uinput drivers.
The CritHit case checks permission diagnostics, a two-key chord,
half travel, a long hold and unplug. The NuPhy case checks a separate
gamepad, keyboard and A0 interface. Both passed in fixture1.log on
Debian 6.1.0-50-amd64. The dummy controller can return ESHUTDOWN when
the test unplugs it. Test success requires the neutral frame after removal.

### HID++ RAPID

For the PRO X2, the factory table keeps working without evdev access.
A different keyboard requires the self-describing 1B08 feature, a
known v0 or v2 format with a plausible span and one local USB keyboard
event source. C35B remains disabled. No profile writes. Only the RAM
stream is enabled and stopped, including on an uncertain start.

The Rust resolver is used by the Windows backend through the existing
mapping bridge and by the portable driver. Edges correlate with motion
up to 400 ms earlier or 60 ms later. A conflict in either direction
keeps the assignment unknown. The learned table expires at disconnect.
A negative feature query does not raise an incident for a mouse. The
Linux collector reads same-device MSC_SCAN or the current physical
filter state. No additional key capture or raw packet logging.

Windows CPP and Rust fixtures passed in rapid-win1.log. The Linux runner
passed 476 cases in rapid-full1.log. The synthetic Rapid gadget in
rapid-device1.log used an intentionally different assignment than the
static model. The real evdev and hidraw adapters learned the single-key
pair, preserved the held analog depth after digital release, handled
two empty frames, then cleared on unplug. The portable tests exercise
v0, v2, ambiguity, lost frames, rejection and cleanup.

### SparkLink polling and Keyboard controls

The Linux session now consumes SparkPollMode and SparkRowLimit from the
active profile. One packed setting is updated per live session without
locking the mixer in the row loop. The default main mode is Max burst.
An old named profile without this field loads as Safe. Both preserve
explicit values. The shared per-row cadence matches the Windows adapter
including one scheduler yield every 16 queries in Max burst and the
one-millisecond wait in Safe. Six consecutive absent replies end a session.

A reduced physical prefix clears excluded rows before the next request.
An expanded prefix waits for a new measurement. If the prefix contains
no populated row, a rate-limited link check keeps settings available but
publishes neutral output only. Unchanged rows no longer rebuild a frame.
Show HE poll mode and Rows only after the backend supplies a frame.
The Rust lower-controls layout now also fits translated Windows labels,
priority sensitivity and shortcuts. Narrow widths preserve combo access.

Seven SparkLink fixtures passed in spark-q1.log. Eight configuration cases
passed in spark-q3.log including 7 display scales, 5 widths and 3 stages of
section reveal. The two Linux builds passed cargo check --tests. The Linux
store test in spark-qa1.log verifies sparse profile defaults, no implicit
writes, explicit mode and row limit round-tripping. All four Windows
source integration checks in tools/test_block_keys_group.py passed.

### Transport activity and output changes

Gamepad Tester reports HID IN and HID GET independently of published
control changes. The counters cover successful reads at the host adapter,
including protocol setup. They do not measure USB bus speed. SCAN counts
only a completed matrix traversal on instrumented routes. ROW denotes a
decoded SparkLink row. Neither the sampled depth nor a key identifier
enters report_rates. The optional RongYuan feature worker shares only its
own session. Support logs retain count, rate, age and longest gap when a
connection ends. A long idle gap in a change-only stream can be normal.

The two shared rate tests, seven SparkLink checks and four Linux logging
cases passed. rates-kernel1.log exercised a dummy CritHit gadget and an
unprivileged Linux client. Eight identical reports advanced HID IN while
the kernel axis held its value. Detach cleared both pad and source.

### Layout editor and physical key assignment

The Linux host loads the packed logical row independently of exact Y.
It preserves the manual X values while automatic spacing is enabled, plus
UniformGap, UniformSpacing and BuiltinGeometryRevision. The shared Rust
layout_spacing routine serves the normal preview and editor on both hosts.
A continuous label edit and a drag each use one undo checkpoint.

Custom saves check the filename, original byte fingerprint, regular file
type, 4 MiB read limit, decoded fields and a second read after backup.
Reload reopens the original path including a case-sensitive extension.
The dirty-draft prompt covers source changes, reload, child and parent
close, and tray Exit. Errors leave the draft available. Save-as resolves
the requested target by name after the sorted catalog changes.

layout-guest1.log passed 107 regular Linux tests, seven selected session
tests and the SDL fixture. This includes Windows spacing round-trip and
a real disposable profile, conflict, failed exit, reload, save and sorted
switch. The spacing and winner functions also passed in the guest's
372-case core run (editor-coreguest1.log). A new shared physical_binding
latch follows these checks. It rejects held keys until release, ignores
mouse channels, selects the deepest qualifying key in the first frame,
and invalidates delayed completions after cancellation or rearming.

### Editing geometry and button thresholds

The shared editor_geometry model applies snapped movement, resizing with
notches, Alt bypass, logical row versus exact Y and arrow/bracket nudges.
Windows and Linux use the same Rust geometry for these operations. Linux
shows logical rows 1 through 21 and saves 0 through 20. The same row can
contain different Y positions. The geometry tests passed in geometry-ct1
(three core cases) and geometry-q1 (five Linux cases). The previous host
capture suite passed 489 checks in capture-guest1, including release and
re-arming. Windows portable mapping and HID checks passed in editor-win1.

Both hosts share button_threshold_ui for the sizing and semantics of the
global and per-key threshold. In the Linux adapter the editable caption
uses a single click, Enter commits and Esc cancels. Dragging an inherited
value gives the selected key its own threshold on release. Losing capture
or changing the target abandons the draft. The first pointer press after
switching targets now has a stable hit area. Both real egui input tests
passed in threshold-q2, including rapid target changes.

### Keychron K4 HE onboard compatibility

The passive proof now retains the optional feature flags and advertised
RAM profile capacity separately. The shared encoder needs HJP2 for multiple
keys on a direction, HJP3 for per-key thresholds and HJP4 for separate action
curves. Linux preflights the profile before withdrawing software gamepads or
asking the device to switch USB descriptors. The UI shows the reason for
fallback and the tester waits for a valid native report before claiming
activation. An edited profile is rechecked. Explicit headless onboard output
still fails closed. An unsupported profile and a transport failure have
different retry conditions.

Capability proofs are scoped to a USB attachment. A negative HID++ analog
lookup does not make an unrelated Logitech receiver a second keyboard.
A device replacing that receiver must pass a new check. No local physical
keyboard or firmware was modified.

The K4 case of tools/run_linux_device_tests.py passed on the same Debian
kernel (k4-device1.log). A simulated HJO1 keyboard exchanged actual
host requests and responses through hidraw. The test covers a six-key
chord, partial release, HJP1 rejecting a per-key threshold before a mode
change, a refused native lease after a compatible edit, passive recovery
without an automatic retry loop and neutral output on unplug. It does
not verify the physical keyboard's native XInput interface.

### MIDI bindings in the Remap tab

The two desktop paths now use the same Rust MIDI palette, including the
last partial octave, sharp notes, and CC64. Note badges use the same
paint geometry in the palette, on a key and during drag. The Linux guest
run pal-full1 passed 503 checks, including pressed and released rasters
at four badge sizes. The K4 transport fixture was added after that run.

The RAPID Windows header change required replaying build_logitech_layouts.py
with the original sources. Both models passed (171 keys). Verified the only
changed entry in the reference manifest is that header's hash.

### Profiles and X11 shortcuts

The profile header describes the current automatic mode. A confirmation
for Undo edits names the active profile independently of the selected card.
Rule captions distinguish a full path from the icon lookup path. The file
picker labels reflect the requested operation. The running app list shows
a pending state until the server responds and uses a bounded viewport.

The X11 focus watcher accepts applications that publish their PID after
focus. It prefers [_NET_WM_NAME](https://specifications.freedesktop.org/wm/latest/ar01s05.html)
including an explicitly empty title, then tries [ICCCM STRING](https://xorg.freedesktop.org/archive/current/doc/xorg-docs/icccm/icccm.html)
for WM_NAME. Unsupported legacy character sets yield no title.

Registration moved off the UI thread. A [passive grab conflict](https://manpages.debian.org/trixie/libx11-doc/XGrabKey.3.en.html)
rolls back only that combination, including its lock variants. The new
worker maps the server's lock assignments, requests [detectable repeat](https://manpages.debian.org/jessie/libx11-doc/XkbSetDetectableAutoRepeat.3.en.html)
for its own connection and drops stale events on rebinding. Global events
wake the desktop. Different commands no longer suppress one another for
210 ms. The duplicate filter pairs local and global copies of one activation.

Run the additional ignored test with Xvfb and xdotool installed. It creates
its own display, verifies server ownership in the child process, and closes
the test display on return. No existing root properties are modified.

~~~sh
cargo test --locked --manifest-path src/HallJoyLinux/Cargo.toml -- --ignored private_x11_desktop --test-threads=1
~~~

### Windows check of the shared code

The local release build of 1.7.0.0 passed tools/build_release.ps1
-RunNativeChecks (win-release2.log). The installed binary and the
verified candidate both have SHA-256
33d1f176783930e392f238383aab1447733d2e0f707128c552426f29227b8b13.
The gate ran 47 exact-image tests with MIDI, profile transactions,
19 startup recovery scenarios plus repeated startup, and the 111-model
Supported layout catalog. No live sheet check was requested. Peak job
commit was 5607.3 MiB during the build and 5563 MiB for the profile
simulator. The previous binary is backed up in windows-before-icons.zip.
No GitHub release or tag was created.

Linux x11-all1 passed 130 guest checks including the real profile editor
and its active-profile undo cancellation and confirmation. The numeric
field tests distinguish invalid input from an unchanged value or Escape.
A measured speed outside the viewport is reported without a clamped dot.
A sparse attack shows only its velocity at the curve endpoint. Clipping
is performed before transforming the points into screen coordinates.

The private X11 test passed under QEMU as UID 65534 (x11-desk2).
It checks the peer PID on the actual X socket because Xvfb -displayfd
can omit the legacy lock file. The scenarios cover a partial F8 conflict,
F9 remaining global, immediate successive commands, physical repeat,
Caps Lock, release upon disabling shortcuts, a late PID, UTF-8 titles,
a Latin-1 fallback and an explicitly empty EWMH title. The Linux workflow
invokes this test separately. CI itself has not run from this working copy.

### Active HID metadata

The Linux session scopes descriptor inspection to device opens made by the
current transport. A staged set of at most four interface/usage pairs is
published once on the first accepted depth frame of that session. An open
that fails to publish depth cannot mark a keyboard active. The tester
displays the detected layout and the interface details. The diagnostic
entry input.interface contains numeric metadata only.

meta-tests1 passed 132 guest tests. A separate CritHit boot (meta-dev1)
verified the active MI_01 with usage 0001:0000 and 64/0/0 bytes, including
the access change, chord, held position, individual release and disconnect.
This exercises Linux dummy_hcd in QEMU and does not establish a physical
keyboard's timing. Both desktop and headless test targets compiled.

### Isolated desktop and input worker timing

The current X11 and Weston headless run (desk-qa2) passed second launch,
WM_DELETE_WINDOW, resize from 715x640 to 1080x790, restoration at 1.25
scale to 1350x988, native Wayland buffer attachment, activation and exit.
The ELF for this checkpoint was 6462477df2dfd8ebb271560c87c1ae6567465aa33d480393e4dc9b20985b71ce.
The separate desktop_tray integration test (desk-tray1) started the same
program with a private Xvfb, session bus and tray watcher as an unprivileged
user in QEMU. It verified hidden startup, no activation from a duplicate
autostart, activation on normal launch, closing to the tray, restoring after
watcher loss, re-registration, activation from the icon and normal close
after watcher loss. For a disposable Linux VM with no input devices and
with Xvfb, dbus-daemon and Mesa installed, run

~~~sh
cargo test --release --locked --manifest-path src/HallJoyLinux/Cargo.toml --test desktop_tray -- --ignored --nocapture
~~~

Calling unpark did not interrupt a Linux [poll](https://man7.org/linux/man-pages/man2/poll.2.html)
waiting on evdev. The resulting possible extra wait was up to 80 ms for
a stationary pointer and 25 ms on an open keyboard. The desktop now sends
a separate [eventfd](https://man7.org/linux/man-pages/man2/eventfd.2.html)
notification to each device worker so a control change can interrupt the
same wait. The mixer signals device arrivals and losses on session transitions.
The desktop keeps the relay available across profile edits and suspends the
exclusive grab during pending profile changes. No change in mouse motion
integration, HID request frequency or analog resolution.

### Combined keyboard and pointer devices

wake-qa1 and combined-qa1 each passed 135 Linux guest checks, including
the SDL and kernel exercises. Control notification tests cover a signal
queued before poll, a signal during a wait, and simultaneous motion and
control input. The pointer worker reuses the event buffer during bursts.
When only keyboard bindings are active its mixed-device scan is enabled
only after the keyboard worker finds an actual mixed interface.

On mixed relative-input nodes one evdev reader now owns filtering,
physical keyboard observation and mouse input. Separate keyboard nodes
with a dial retain their relative axes. The relay refuses switches and
absolute/touch axes because these need additional state. A mixed node is
eligible only under a live USB source. The event file identity includes
the inode and device for correct state when event numbers are recycled.

combo-usb1 passed on dummy_hcd. Its third test-only USB interface supplies
keyboard scans and a nested physical pointer collection. The test exercises
the kernel's [HID usage mapping](https://github.com/torvalds/linux/blob/v6.1/drivers/hid/hid-input.c#L656-L703).
The extra interface does not describe the retail CritHit. The real mixer
blocks bound A, passes B and motion, keeps the left button available, and
switches the right button from pass-through to a virtual B binding.
Changing focus releases and reacquires the grab. Disabling filtering drops
the physical-state cache. The existing movement, individual release,
disconnect and ALSA checks also passed. Synthetic uinput tests separately
change policy while pressed and check both wheel report resolutions.

### Packaging and desktop verification

The second complete runtime check on the mixed-input build (mix-test1)
passed 515 cases. The separate device guest passed the four HID and one
ALSA case. Both isolated X11 shortcut and profile cases passed, as did
the separate tray integration, X11, native Wayland and the Windows VM
launcher check. The desktop and preview guests peaked below 3.2 GiB of
host commit with the build budget active. No host USB devices were passed
through. The launcher checks the pinned kernel, init image, emulator,
startup script and archived ELF before running. Guest settings are temporary.

The small Debian guest used dpkg-deb, desktop-file-validate and the
unpacked HallJoy binary. mix-deb3 passed. Include dependencies loaded
at runtime by winit and glutin in addition to the ELF dynamic table.
The Debian runtime packages include [X11/XCB](https://packages.debian.org/bookworm/libx11-xcb1),
[XKB](https://packages.debian.org/bookworm/libxkbcommon-x11-0) and
[Wayland EGL](https://packages.debian.org/bookworm/libwayland-egl1).
This check validates the package format and installed files. It does not
install software on the owner's host. The uinput rule is an example in
the documentation directory. The package does not change device access.

The X11 restore test also exposed an origin drift at 125% scaling.
A window saved at (51,69), 1080x790, reopened at (64,86), 1350x988.
The last 24 pixels fell outside the 1650x1050 screen. Recompute the size
at the monitor DPI, keep physical coordinates, then fit to the destination
work area. The first frame supplies the actual scale and decoration
dimensions. The test expects (51,62) and checks the physical dimensions.
Application zoom is separate from the monitor DPI.

### Checked Linux package and font startup

The X11 session in dpi-win1 confirmed (51,62), 1350x988 after a restart
at 125%. This test uses Xvfb without a desktop window manager. Separate
geometry tests simulate decorations, a monitor at negative coordinates,
an unknown scale on the first frame and app zoom. dpi-qa1 passed 517
cases. The X11 and Wayland activation and shutdown probes, Debian
validation and launcher probe passed. The checked local distribution
before the font work is recorded below.

| File | SHA-256 |
| --- | --- |
| halljoy-linux | 3f338fd40f2601f8586701748362f8355b7f6eaa3fb8b40d14a70a713e6039dd |
| HallJoy-Linux-x86_64.tar.gz | ec01ee55c33866ac53c0dcf997a628e800f462c4bca833db4b70ffac92302541 |
| HallJoy-Linux-amd64.deb | 4441d6138c0c6e86fdb5ddb1a5ae759f8d31615279bff43050b5474d49becb61 |

A controlled font test in the isolated guest held fc-match at its first
lookup. On the above ELF, the visible window did not appear during 49.47
seconds of guest time. It appeared after unblocking the lookup. The UI
waited on the same OnceLock as the font worker, and the icon path could
launch another lookup directly on the window thread.

The revised host uses the font bundled with egui until discovery completes.
Only the worker reads font files and runs Fontconfig. The UI switches at a
frame boundary, clears temporary label and icon textures once and keeps
each parsed typeface. fonts-verify1 showed the window and handled a normal
close while the lookup was still blocked. Guest uptime went from 25.62
at first lookup to 38.04 at window visibility, then 60.97 at exit on
software-rendered QEMU. These figures are not native timings.

The saved Windows 945x904 K4 HE ANSI captures are from December 12.
The first comparison guest rendered the correct physical layout and was
missing the hardware connection. All eight captures were identical because
the guest had not visibly changed tabs. Treat only its header as evidence.
The comparison now checks window focus and requires distinct captures.

## December 19 follow-up

Thirty additional labels in the shared catalog cover device access,
layout and curve errors, profiles, shortcut capture and other feedback.
The Windows inventory contained 828 keys, with no pending static labels.
The release core test executable finished building at 11:12 MSK on the
18th. An unrelated desktop update interrupted the session before those
tests ran. All changed project files matched their recorded hashes when
work resumed. Two scratch manifests' lockfiles were regenerated by Cargo.

In the second comparison the tab marker was one screen behind each click.
Only six actual pages were visible after the notice, despite eight distinct
frames. The comparison now waits for the selected indicator in the guest
framebuffer and checks each saved marker before accepting a capture.
The first comparison of Keyboard showed the threshold slider within two
pixels, followed by an extra gap of roughly 22 pixels before Snap Stick.
The page now derives the gaps from the Rust editor, threshold and lower
section plans. It also retains the adjustable sensitivity track and numeric
entry when Last Key Priority is off. Only the caption and value are muted.

The same Rust module now positions the MIDI hotkey controls on Windows
and Linux. The Linux Keyboard and Mouse panes use the block shortcut
rectangles and the same 170 ms reveal as the reference window. Switching
off Mouse to bind while capturing a key cancels capture, including
during a reversal. The two Mouse header toggles use the same positions
and dimensions as the Windows controls at the same scale.

The December 19 blocks-qa1 guest passed 383 core tests, 130 application
tests and nine kernel and SDL cases. The benchmark remained excluded.
The separate USB, tray and shortcut checks are tracked independently.

### Localized remapping, cache limits and file errors

On a wider system font the old fixed 66 px Gamepad title could run into
the remove button. Both hosts now pass the maximum measured width of
the four localized titles to the shared layout. The visual button and
hit target move together when the title needs more room. Linux uses
the same Rust caption mask for measurement and drawing. The widths of
the add buttons now cover the full and available states. The Windows
sensitivity label reuses the existing correct translation.

The desktop keeps caption masks, shared controls and animated icons in
separate caches. Each cache evicts the least recently used entry, and
has a budget for texture data of 8, 16 and 2 MiB respectively. Keys
include dimensions and typography. Captions validate the actual text
on hash matches and cache missing-glyph results. Lookup reuses the
texture ID without cloning the handle. These limits cover the caches,
not all GPU or process memory.

The support log worker reports write recovery once and keeps the failed
state visible in Global settings until a write succeeds. The test makes
the application log destination a directory in a private temporary
folder, then removes that obstruction and enables continuous logging.
It verifies a full snapshot without opening a viewer. The localization
audit passed with 828 strings and no outstanding static labels. The
log-guest1 run passed 526 cases including the new cache and log tests.

The fourth screenshot run verified the selected marker on Remap,
Keyboard, Mouse and Gamepad Tester. It missed the next click. A one
second test press could span a renderer frame in software emulation.
The updated helper presses for 60 ms and verifies the keyboard light
has finished fading in and out before saving those two screens.

### Global preference writes

Mouse wheel, mouse visibility, logging, shortcut, tray, layout, language
and overlay preferences previously read Default, flushed the selected
profile and wrote the file on the UI thread. The desktop now reserves
one background queue for settings.ini and a second lazy queue for a
named profile. Each destination has at most one write in flight and one
replaceable snapshot. A change to Default uses the live document so
pending bindings survive. When a named profile is active, the global
snapshot starts with the selection transaction. Both queues drain before
selection, explicit reads and exit. A failing writer cannot prevent the
other from draining. The same Save action retries failures.

The pref-guest1 run passed 384 core, 135 Linux and nine special cases.
Tests interleave the two destinations, reopen both files, block a named
destination and verify that a later retry retains the global change.

The X11 comparison guest uses DejaVu Sans. In the 96 DPI comparison its
regular face needed 319.2 physical pixels at a 14 px em for the English
community body. The text area is 302 pixels wide. Desktop substitutions
with very wide Latin advances now reduce inter-letter gaps by at most
0.03 em, measured once from the installed face. Glyph shapes and heights
stay unchanged. The caption renderer and width calculation use identical
spacing. Fixed-width faces, CJK glyphs and the native Windows font stay
unchanged. Longer translations still wrap.

During a page transition the outgoing page now retains each managed
texture referenced by its recorded shapes exactly once. Evicting a text
mask or icon no longer invalidates live page commands. Non-reusable
snapshots are captured again and handles are released with their page.
The lifetime test evicts the last ordinary owner before releasing the
recorded page.

The disp5 end-to-end pass reached all seven desktop pages and the initial
notice in an isolated 945 × 904 X11 window. Each capture requires the
expected tab indicator. Keyboard and Mouse also wait for the case glow
to settle. The tab strip starts at y=304 on Windows and Linux. Different
font advances moved the interior dividers by at most three pixels. All
nine horizontal lines in Gamepad Tester matched the Windows reference.
Bindings and saved profiles in those screenshots are intentionally different.

Surface-qa1 passed 530 cases. The no-desktop check passed. Pixel probes
then showed that a one-pixel button edge occupied two rows in the Linux
adapter. Face plans already contain the 0.5-pixel inset. Applying it
again blended the top edge across values 48 and 52 instead of 70 then
34. The portable renderer now uses the same sampling mode as aligned
Windows buttons. Track geometry retains the old slider offset.

The disp6 X11 capture repeated the seven-page run after the edge fix.
On the two Remap add buttons, all 2,784 sampled grayscale values in
the three-pixel top and bottom strips match the saved Windows image.
The focused renderer regression compares aligned sampling at four
scales. This is a comparison of the borders, not a whole-window claim.

## Shared device transport

The analog protocol handlers now call a small host interface for HID
enumeration, identity checks, file ownership, input readiness, control
reports and feature reports. The Linux implementation still opens
hidraw with OS-specific descriptor validation, locking and ioctls.
The device callback and stream parsers remain in shared Rust. Linux
desktop and no-desktop checks passed. The private D-Bus tray test
passed against the rebuilt binary, including restoration after losing
the watcher and normal exit without a tray.

The transport-qa1 release run on 19 December passed 535 checks. Four
emulated USB fixtures (K4, Rapid, CritHit and NuPhy), the ALSA client
test, separate X11 input suite and X11/Wayland close, IPC and window
placement checks passed. Both local x86_64 packages contain the same
ELF with SHA-256 7ec4c72f62f24dd2ce0b86a43c0f5a252decc80ec3dee66c8d03a28f1e951efa.
The Debian metadata and extraction check and a fresh QEMU boot from
the compressed archive passed. The preview leaves host USB devices
attached to Windows. These are isolated OS tests with virtual devices.

## Desktop platform split verification

On 19 December the apple-split1 build passed 537 checks in the isolated
Linux guest. Outside that count the K4, Logitech Rapid, CritHit and NuPhy
emulated USB sessions passed, as did the X11 shortcut and profile tests,
private tray session, X11 restore, single-instance activation and Wayland
close. The localization audit counted 831 keys with zero pending entries.
The Linux probe, desktop and headless builds use the same Rust HID code.
Only the OS adapter owns device handles and operating system calls.

The package check extracted the Debian archive with dpkg-deb. Both
archives contained the exact tested x86_64 release binary. The preview
launcher booted this archive again in the isolated VM with no USB
passthrough. The ELF, tar.gz and .deb SHA-256 values follow in order.

~~~text
b9a2e1644cc8bdd9135ce042d7a9164d857138c0badcce4d17cf1012ab101a73
32f07a38be59b2db888126f14eab30f3d0521ca37935da6d23c422f71060b28c
a6e858073c5cebba92382b4394ee84b636e5c24b7371221c5195e88893deb67f
~~~

## Compact window, touch and Wayland hotkeys

The shared egui window reserves both tab rows and part of the active
page when a translated device message is long. Only an oversized banner
scrolls independently. The editor accepts touch scrolling over free
areas. A cancelled drag cannot use the synthetic pointer release to
unbind a key. An interrupted layout gesture restores the preceding key,
guide and view without adding an undo step.

The mobile-linux-q1 run passed 539 tests. These included three short
or narrow windows with a nonzero inset, all tab rectangles inside the
client area and a retained touch scroll offset after lifting. The same
run checked cancellation followed by a successful remap with a profile
readback, and refusal to take exclusive USB ownership of combined desktop
input. These are geometry and input checks on Linux.

The GlobalShortcuts worker now associates a session with the unique
D-Bus name that created it. A vanished owner clears the confirmed
bindings. An authorized session can bind again when the service returns.
A denial or a normal Closed signal ends the registration. The app drops
old notifications if a permission change overtakes the UI queue.

Four focused tests passed in portal-watch-q1. The private bus replaced
the portal owner without a Closed signal, kept the former owner connected,
sent a late activation, changed the chord and closed the replacement.
The previous label disappeared and the new binding fired once. This
covers the client against a controlled service in QEMU.

* [GlobalShortcuts session and signal contracts](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html)
* [D-Bus name ownership in zbus](https://docs.rs/zbus/latest/zbus/proxy/struct.Proxy.html#method.receive_owner_changed)

## Foreground profiles and window identity

An enabled rule set can follow native Wayland focus. The worker opens
a separate connection, requests a bounded registry snapshot and binds
an advertised [Plasma](https://github.com/KDE/plasma-wayland-protocols/blob/master/src/protocols/plasma-window-management.xml)
or [wlroots](https://github.com/swaywm/wlr-protocols/blob/master/unstable/wlr-foreign-toplevel-management-unstable-v1.xml)
interface. It does not activate or close windows. KWin changed from
[integer IDs to UUIDs](https://github.com/KDE/kwin/blob/master/src/wayland/plasmawindowmanagement.cpp#L201-L210)
in protocol version 13. Only an accessible same-user process can
provide the full executable path on this route. A path-like application
ID cannot satisfy a path rule. When the protocol supplies no PID, each
window has a separate local identity until its close notification.
A compositor without activation information leaves automatic mode off.

X11 ignores title changes for rules based on the executable alone.
The X11, Wayland and AppKit workers now share a queue with one pending
record per window or process and at most 12 records. A burst needs
one UI wakeup. A disconnected worker cannot apply stale focus.

The private X11 test passed under Xvfb. The private Sway test passed
in a separate guest under uid 65534. Two Rust XDG surfaces with their
own Wayland connections exercise first activation, a deduplicated list
of running applications, a second window of the same application,
title suppression, focus return and retirement of both window tokens.
The static shared-memory surfaces replace an animated Weston demo that
aborted with both buffers in use. No real desktop was touched. The
protocol tests additionally exercised wlroots and two Plasma protocol
versions. The KWin guest run is recorded below.

## MADLIONS MAD 68 Pro R

The portable path and Windows now share digital correlation and analog
threshold proof in Rust. Positions use the reviewed three-byte descriptors
and native 0–1600 values. Release or press mismatches gate one stale
position until its next valid A0. Other positions keep their own depth.
Quiet stationary keys have no expiry. Windows and Linux accept a leading
matching report for 250 ms and allow up to 3 s when other slots are busy.
The desktop hosts use device-specific input only. Android cannot establish
a complete baseline across focus changes and stays passive.

Control requires the exact reviewed revision and interface, a physical
keyboard and permission. Linux checks both interrupt endpoints too.
Before any rebase, recheck all keys after the preflight acknowledgement.
Restore typing as soon as the A8 attempt ends and check A9 even when
cancelling. Missing A8 acknowledgements can only use fresh coverage
during arming. Negative replies always fail. See the [firmware review](../protocols/MAD68_PRO_R_FIRMWARE_FINAL_AUDIT.md).
The 10 focused Rust cases passed in QEMU, including cancelled and failed
transactions, one-key starvation, silence, loss of input access and the
rolling two-retry budget. These cases used simulated packets.

A second test used the Linux USB gadget driver with a standard keyboard
and a separate read-only vendor interface. The deliberately unreviewed
revision sent no control commands. The guest selected the MADLIONS MAD
68 Pro R ANSI layout, preserved two different depths through 2.1 s of
silence, gated a missing release, discarded a value above 1600 and resumed
that position at 79/1600. Unplug cleared both positions. The Windows
fixture now checks the same 68 descriptors and 67 assigned HID usages with
both the C++ reference and the Rust library. Both passed.

The subsequent Linux guest run passed 553 checks across the core,
application, kernel adapters and SDL. Desktop and headless type checks
also passed. These are isolated software results with no physical board.

## Polling with MIDI

The Windows Bindings_IsHidBound lookup includes enabled MIDI note and
controller assignments. Only the ATK RS6 V2 Hex80 scheduler explicitly
selects a uniform sweep during MIDI. The portable worker used that
exception for all three protocols. The worker now receives an explicit
scheduler policy from each driver. HERO and addressed polling merge the
current MIDI assignments with the gamepad plan without demoting axes.
The disabled path performs no MIDI table scans and the session retains
its previous schedule if the mixer is temporarily locked.

## KDE package integration

[The KWin 5.27 interface filter](https://github.com/KDE/kwin/blob/v5.27.5/src/wayland_server.cpp#L133-L193)
uses [the installed application entry](https://github.com/KDE/kwin/blob/v5.27.5/src/utils/serviceutils.h#L24-L51).
The Debian launcher now uses the installed absolute path and requests
only org_kde_plasma_window_management. On a portable installation the
executable location is chosen by the user. No desktop or process outside
the guest has been modified. On current compositors we negotiate version
17 per the [Plasma specification](https://github.com/KDE/plasma-wayland-protocols/blob/master/src/protocols/plasma-window-management.xml).
Older compositors use their advertised version from version 4 up.

The polling regression test runs against the production mixer. It passed
for a profile with mixed continuous and threshold controls, a second
MIDI key, a pedal, repeated slots and invalid IDs. It restores the
gamepad plan after disabling MIDI. The compositor protocol tests also
passed for wlroots and Plasma revisions 4, 12, 13, 16, 17, 18 and 22,
including the negotiated version cap. Packaging tests check the absolute
Debian Exec path and the exact KDE interface declaration.

A private KWin 5.27.5 Wayland session on Debian accepted the packaged
desktop entry and logged authorization for the installed test ELF.
Version 16 was negotiated. Two XDG clients with different PIDs exercised
focus changes, title suppression, one executable in the running list,
return to the original window and removal of both windows. The first
trial found that a client waiting only for its parent's pipe stopped
responding to display pings. The test now polls both descriptors and
the original exact title check passes. The host desktop was untouched.
Host peak committed memory for the virtual machine job was 3962 MiB.

## Optional Linux permission example

The new preview command reuses automatic detection against a single
sysfs inventory. It offers only restricted read/write control interfaces
with exclusively vendor report pages. The command checks for ambiguity
on a fresh snapshot and only emits numeric IDs with fixed formatting.
It does not request access to a device, edit a rule or open the keyboard.
Matching raw permissions apply to the active user. The rule uses the
systemd usb_id properties so that revision and device identity come from
the USB device while the class, number and protocol refer to its interface.
See the [access guide](../development/LINUX_DESKTOP.md#device-access).

The Debian 6.1 guest ran udevadm test with the generated rule. Only the
vendor K4 endpoint received the uaccess tag. The keyboard input endpoint,
an altered product ID and an altered bcdDevice remained untagged. Run the
K4 fixture with --udev-tools pointing to udevadm and its matching shared
libraries for this check. The guest has no logged-in desktop seat.

A separate live permission test starts the engine as UID 65534 with both
hidraw1 and uinput denied. It checks the distinct user-facing errors,
grants access first to uinput and then to this one hidraw node, and
verifies the existing engine recovers and routes a chord through uinput.
The test grants access inside its private dummy USB guest. All five
device cases and the ALSA case passed on x86-64, with a peak host
commit of 1871 MiB. No host input permissions were changed.

## AArch64 Linux

The [AArch64 Rust target](https://doc.rust-lang.org/rustc/platform-support/aarch64-unknown-linux-gnu.html)
builds the same Linux crate and catalog. The package checks derive portable
names and Debian architecture fields from little-endian ELF64 headers,
reject unsupported machines and preserve the previous packages on invalid
input. Both targets are covered by the offline notice generator. Ten local
packaging and notice tests passed. The existing Linux validation job now
uses the [GitHub x64 and arm64 runner labels](https://docs.github.com/en/actions/reference/runners/github-hosted-runners).
Only its structure was checked locally. No remote job was started.

The local arm64 build used Rust 1.94.0, clang and a Debian bookworm sysroot.
The compiler job peaked at 1228 MiB of committed memory. The ordinary
release executable ran under UID 65534 on Debian kernel 6.1.0-50-arm64
in a [QEMU virt machine](https://www.qemu.org/docs/master/system/arm/virt.html)
with no disks, host USB or network. Version, help and hardware metadata
diagnostics reported Linux aarch64 and a writable guest uinput node.

The ARM64 guest passed all five USB fixtures including the udev tag
and permission recovery checks. A separate ALSA test reconnected two
subscribers and verified release. Host peak commit was 2060 MiB.
A packaging test compares the 42 ordinary backend names in the Linux
guide with the Windows descriptor list after excluding the six
diagnostic and simulation entries. This catches missing rows in the
documentation. Protocol and input behavior use separate Rust tests.

The same test selection passed on both x86-64 and AArch64. Each run
covered 399 core tests, 148 application tests, seven selected Linux
input and SDL checks and two private D-Bus tests. This is 556 successful
checks on each target. Other opt-in integrations are counted separately.

The arm64 window test initially stopped at context creation because
the disposable root filesystem omitted the Mesa software driver's tar
hard link and the large LLVM runtime library. Adding those two guest
dependencies let the unchanged release binary complete X11 secondary
launch, window manager close, geometry restoration and native Wayland
secondary launch and close under Weston. The window test used an
unprivileged guest account and peaked at 3670 MiB of host commit.
These functional tests do not measure performance on physical ARM devices.

## Input in a real SDL game

The first ARM64 Debian package passed /usr/bin/dpkg-deb -I and -x,
the arm64 control field check and desktop-file-validate. The extracted
program matched the release ELF and passed --version and --diagnose.
The guest also provides a BusyBox dpkg-deb applet without -I. The first
attempt picked that applet. Using the full Debian tool fixed the check.

In a disposable ARM64 Debian guest the unprivileged 1.7.0.0 headless
application read a synthetic CritHit keyboard through hidraw. The stock
Debian udev rules identified HallJoy Virtual Gamepad with
ID_INPUT_JOYSTICK=1. The unmodified Debian package of
[Chocolate Doom](https://packages.debian.org/bookworm/chocolate-doom)
ran [Freedoom Phase 2](https://freedoom.github.io/) under Xvfb with
joystick input selected by GUID. No SDL device path override or digital
movement/fire key was supplied. The only test key sent to X11 was Q
to finish recording. The external program and all game data stay outside
the project and packages.

The game's own recording provided an independent consumer check. After a
sub-threshold movement, half travel, fire, movement release and fire release,
the (forward, fire) commands were (0, 0), (25, 0), (25, 1), (0, 1),
(0, 0) across 53 game ticks. This verifies simultaneous control and
independent release. The trace is in play-run2.log. It does not measure
analog precision, latency on real hardware or compatibility with Steam.

## Held mouse and complete reset

The regression test in held-before-run1.log retained A, RX 24575, RY
-16384 and LT 191 after clearing all inputs with a held stick and scroll
decay set to zero. A full reset now clears the cached pointer and
invalidates both worker accumulators before publishing neutral. Removing
a single keyboard still leaves an independent mouse alone. Each direction
of the wheel has a precomputed set of controller and analog side assignments.
Changing the assignment clears the scroll accumulator without moving
the held stick. Activating a different profile resets both. Ordinary binding
edits with the same routes keep the two values.

The x86-64 regression suite passed 400 core, 150 application and nine
kernel, SDL and D-Bus tests (held-tests1.log). A virtual mouse test held
the primary button during a live switch from LX to LT with 30% residual
scroll. A new 90% detent produced 90% after the edit. Profile activation
cleared the scroll while preserving physical button state.

A guest-only deep suspend with a six-second RTC alarm passed after a
suspend-to-idle preflight failed to wake the virtual machine. During the
real guest suspend the CritHit fixture held half travel and A. Upon resume
the independent controller reader verified neutral, then a half-travel
report without A, the chord, release and unplug. The ALSA reconnection
test also passed in the same boot. See held-sleep1.log and the
[Linux sleep states](https://docs.kernel.org/admin-guide/pm/sleep-states.html).
No power action was taken on the workstation.

The timed x86-64 CritHit run in timing-dev1.log passed all 512 synchronous
transitions and the trailing 128-report burst. The same guest then passed
deep suspend and ALSA checks. Peak host commit was 1870 MiB. The intervals
below use the emulator's clock in microseconds. The mapping interval ends
before the uinput syscall. Host scheduling, the dummy controller and the
emulator all affect these figures.

| Interval in the guest | p50 | p95 | p99 | max |
| --- | ---: | ---: | ---: | ---: |
| hidraw read to uinput submission | 207.6 | 352.4 | 462.6 | 514.7 |
| hidraw read to independent evdev reader | 346.1 | 627.7 | 954.9 | 1971.1 |
| USB gadget submission to evdev reader | 3496.4 | 4206.1 | 4859.6 | 5796.9 |

## Keyboard timing and fonts on Linux ARM64

The same CritHit check on the Debian ARM64 guest recorded 512 acknowledged
transitions and 128 consecutive reports without a missing transition
(arm-timing1.log). Each interval has 256 samples in guest microseconds.
These measurements include emulation and scheduling inside QEMU. The
first event for each sample is a synthetic USB transfer or a completed
read. They cannot establish latency from physical key motion.

| Interval in the guest | p50 | p95 | p99 | max |
| --- | ---: | ---: | ---: | ---: |
| hidraw read to uinput submission | 126.2 | 256.6 | 344.8 | 768.5 |
| hidraw read to independent evdev reader | 403.0 | 859.9 | 1415.0 | 4391.4 |
| USB gadget submission to evdev reader | 3501.7 | 4353.4 | 6230.3 | 9529.4 |

In arm-font1.log the open window's egui context switched from Japanese
to Korean, Simplified Chinese and back to Japanese using the same installed
Noto Sans CJK collection and Fontconfig. The test verifies the selected
face and the presence of the requested glyphs. No system font is included
in the distribution. The ARM64 suite in arm-unit2.log passed 561 tests
with a peak of 2355.2 MiB committed on the host. This suite includes
the compact viewport and mouse state regressions. The executable used
for the CLI smoke check in that run predates the new tests.

## Bounded MIDI and controller evidence

The Rust clients now describe the controller bindings and resulting
frames in the ordinary HallJoy.log. MIDI attacks use the shared calculation
and record the delivery stage and result. The two histories are separate.
Only enabled MIDI sessions allocate a MIDI trace. See the
[diagnostic contract](../development/SUPPORT_DIAGNOSTICS_CONTRACT.md).

The x86-64 Linux guest passed 564 checks in trace-unit1 and 567 checks
in trace-pad-unit1. A fast attack produced velocity 127 and the adjacent
unbound key was absent from the log. A second ALSA client received attacks
at velocities 127 and 108 and corresponding releases. The driver reports
and releases were present in the ordinary log. The trace-pad-dev1 guest
also passed the USB timing and suspend cycle checks. The CLI smoke test
in these runs used the earlier executable. Unit and gadget tests linked
the changed Rust modules directly.

In trace-pad-dev3 the unprivileged x86-64 guest received a CritHit chord
through dummy_hcd. The app snapshot, independent evdev reader and regular
report agreed on LX 16384, A and RT 0, 128, 255 and 0. Unplug released all
three. The 512 timed transitions, the 128-report burst, real guest suspend
and the independent ALSA and MIDI log assertions passed in the same boot.

## Linux controller consumers on x86-64

The unprivileged guest used the [Steam Runtime input monitor](https://github.com/ValveSoftware/steam-runtime/issues/422)
from [Valve's scout packages](https://repo.steampowered.com/steamrt-scout/dists/scout/Release)
version 0.20261007.0+srt1. In srt-monitor4 the direct and udev backends both
reported zero devices named HallJoy Virtual Gamepad initially, four while
the application was running and zero after normal exit. The JSON for each
node reported readable event access, joystick classification, eight
absolute axes and the HallJoy virtual bus identity. Both backends agreed on
the device names and nodes. The Steam client and Steam Input are untested.

The same opt-in SDL axis test passed with Debian SDL 2.26.5 (sdl-ramp1)
and Valve SDL 2.32.10 (sdl-ramp-valve2). Once initialized, both independent
triggers delivered all 256 levels in opposing sweeps. On a freshly opened
controller the very first 1/255 step read as zero and the very first leap
from zero to 128/255 on the opposite trigger did not generate a controller
axis event. The evdev reader saw the requested values. Both
[SDL 2.26.5](https://github.com/libsdl-org/SDL/blob/release-2.26.5/src/joystick/SDL_joystick.c#L1425-L1447)
and [SDL 2.32.10](https://github.com/libsdl-org/SDL/blob/release-2.32.10/src/joystick/SDL_joystick.c#L1817-L1835)
suppress small initial changes and can treat an extreme followed by a
near-centre value as neutral. Changing the evdev resolution alone does not
help because [the backend rescales the input](https://github.com/libsdl-org/SDL/blob/release-2.32.10/src/joystick/linux/SDL_sysjoystick.c#L1718-L1742).
The output remains a true 0 to 255 trigger. There are no synthetic warm-up
presses or forced calibration.

Wine 8.0 with the SDL backend reproduced the missing initial half event
(wine-guest5 and wine-guest6). In wine-guest8 a separate Windows process
using XInputGetState on a stock, disposable Wine prefix observed neutral,
LX 16384, LX 16384 with A, LX 32767 with A, each release independently,
RT 32, 128, 255 and 0, then ERROR_DEVICE_NOT_CONNECTED at HallJoy exit.
The neutral Y coordinates were -1 after the first packet, consistent with
[Wine's Y conversion](https://github.com/wine-mirror/wine/blob/wine-8.0/dlls/xinput1_3/main.c#L582-L599).
The kernel neutral remains zero. This confirms one Wine integration,
without making a general claim for Proton or all games.

## Shared release candidate, December 20

The desktop now builds with the Windows and macOS application entry in
`src/HallJoyApp`. The current release source comparison, executable checks
and local package hashes are in the [shared build log](SHARED_APP_2026-12-20.md).
System Segoe UI remains first choice. The bundled Selawik faces cover
missing Latin control labels, followed by installed system fonts for
additional languages. The x86-64 preview boots the tested tarball and
keeps settings in a disposable virtual machine. No USB device is attached.

The ARM64 guest ran 635 checks in u-arm-unit4. The aarch64 tarball and
arm64 DEB contain the same 24,290,360-byte executable. The ARM guest
ran the catalog, MIDI, support, typing guard, tab motion and UI checks
after unpacking the DEB (arm-deb4). Differences between the x86-64 and
ARM64 portable archives are confined to the executable. For SHA-256
values see [the ARM64 record](SHARED_APP_2026-12-20.md#linux-arm64-packages).
