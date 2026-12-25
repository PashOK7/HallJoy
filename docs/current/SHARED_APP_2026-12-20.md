# One HallJoy application · 2026-12-20

The owner wants one Rust application with the original Windows window as the visual
and functional reference. A platform adapter supplies OS services only. No release
or change of the 1.7.0.0 version was requested.

## Current local builds

For the new Windows package see [local 1.7.1 preparation](RELEASE_1.7.1_PREP_2026-12-25.md).
The table below records the 1.7.0.0 build targets. Older checksums in
the chronological log identify earlier builds. The previous Windows
image is retained for rollback. No release or device firmware was changed.

| Target | Local artifact under the project root | Checks |
| --- | --- | --- |
| Windows x64 | `build/bin/Release/x64/HallJoy.exe` | [Windows application, motion and resize](#working-build-after-the-tab-fix) |
| Linux x86-64 | `build/packages/HallJoy-Linux-x86_64.tar.gz` and `HallJoy-Linux-amd64.deb` | [Guest tests, DEB and QEMU launcher](#linux-x86-64-with-synchronized-fonts-and-bounded-motion) |
| Linux ARM64 | `build/packages/HallJoy-Linux-aarch64.tar.gz` and `HallJoy-Linux-arm64.deb` | [AArch64 guest tests and package checks](#linux-arm64-packages) |
| macOS Intel and Apple Silicon | `build/packages/HallJoy-macOS-universal.zip` | [Cross-linked, no Mac runtime or Developer ID signing](MACOS_PORT_2026-12-19.md#shared-application-and-typefaces-december-20) |
| Android ARM64 and x86-64 | `build/packages/HallJoy-Android.apk` | [Android 11 emulator on x86-64](#android-preview-and-graphics-recovery) |

The Windows and Linux source comparison covers 238 common Rust files.
The keyboard, mouse, gamepad glyphs and page camera use the same Rust
code. Keep native Segoe UI Regular and Bold where available. Otherwise
use the original Selawik faces and OS fallback for other scripts.
The automated scenes exercise an in-memory profile, without physical
USB input. Their geometry and rendering checks do not prove physical
display pacing, hardware latency or identical glyph outlines on other
systems.

The local `build/packages/Preview-HallJoy-Linux.cmd` runs the x86-64
tarball in a disposable QEMU guest with no USB passthrough. It depends
on the private local guest tools. For installation use the packages
and [Linux guide](../development/LINUX_DESKTOP.md).

## Source boundary

* `src/HallJoyApp` owns the common window, profiles, remap, layouts, curves, device
  selection, input and output pipeline, diagnostics and OBS overlay. Desktop
  manifests use the same main.rs and build.rs. Android loads those modules from
  its NativeActivity entry.
* `src/HallJoyRust` contains shared protocol, mapping, control and drawing primitives.
* The OS directories own native inventory and I/O, platform events and session
  integration. Their manifests keep OS dependencies out of other targets.
* The previous working Windows image is the comparison baseline, SHA-256
  `33d1f176783930e392f238383aab1447733d2e0f707128c552426f29227b8b13`.
  Its verified local source and binary backup is `single-base-20261220/baseline.zip`.
  Keep the baseline available until the standalone Rust candidate has passed the
  independent catalog, profile, device and UI checks. Compilation alone is
  insufficient to claim visual or functional equivalence.

## Verification log

* Relocated 51 files into the shared app. Both desktop and headless Linux test
  targets passed a locked x86-64 cross check. Windows integration is in progress.

* The Windows manifest now points at the same entry and engine as the Linux
  and macOS binaries. The Windows I/O adapter adds native device discovery,
  per-collection report capabilities, overlapped HID I/O, Raw Input,
  WinMM, settings discovery and ViGEmBus. The pad process runs the same
  image with a private bounded queue and a parent lifetime job. The initial
  Windows headless run passed 45 tests (one child-only test selected by the
  IPC test). This covers the simulated bus, not hardware validation.
* The macOS desktop and Android arm64 checks pass with the new source paths.

* First Windows desktop run reproduced two OS leaks. OBS attempted to use
  /dev/urandom and the diagnostics snapshot declared Linux transport coverage.
  Windows now uses the system RNG and reports HID and ViGEm explicitly.
  Re-run passed 141 tests including the OBS loopback transport.
* The build-independent application catalog and mapping tables were exported
  only after byte comparison of four target builds. Moved 18 legacy extraction
  modules into the optional reference checker. The Windows release metadata,
  OBS page, raw icon, keyboard geometry, K4 slot map, protocol and language
  tables are now data alongside the Rust sources. Compatibility notice rules
  remain generated from keyboard_support_notices.json. Normal builds no longer
  need regex to parse C++ source. The independent reference tool re-read
  the legacy source and compared 41 exports plus the icon successfully.

* After the catalog switch, the Rust Windows executable linked and the desktop
  tests passed. The common core on Windows passed 414 tests. A separate
  neutral attach, report and detach on the installed ViGEmBus passed.
* Catalog parity audit found a real gap. BOOM68-USB needs its own complete
  session, despite an existing parser. Preserve the F75 and Alumix68 disabled
  routes, the limited Alumix104 investigation, MAD68 V2 warning and
  independent exact-image gate. These gaps block promotion of the candidate.

### Common device admission and safety

The reviewed BOOM68-USB route now uses the shared Rust transport, full-channel
proof and a separate 0x68 status-only advisory. The temporary Windows core
test u-boom1 covers 18 receipt conditions and 14 refusals, without hardware.
Stock F75 and Alumix 68 stay disabled by prior owner decisions. Alumix 104
Yotei 55FB exposes only one selected key. A per-key cache would be stale and
must not be used for gamepad, MIDI or layout activation.

* The Rust app now reads the existing red model catalog at build time. Only
  exact USB/product matches are excluded. Product-specific notices never
  supersede a live source. No Sheet or support scope changes. The disabled
  Alumix 68 path does not block AULA's separate read-only identity check.
  A named Alumix 68 or RSQ-20058 cannot enter the MINI60 probe.
* The diagnostic-only Yotei transport requires 0C45:80AC, the exact product,
  a unique unnumbered FF68:61 pair and 64-byte payloads. It collects counts,
  never publishes depth and always attempts OFF, with one retry. OFF and
  its acknowledgment are separately observed. The 418-test Windows core
  run passed, including malformed, cancelled and interrupted I/O cases.
* The M HUB family with exclusive control now verifies that its 64-byte
  unnumbered pair is the sole application before taking a control lease.
  Windows uses share mode zero. macOS opens just that dedicated IOHID service
  exclusively. Linux USBFS and Android keep endpoint checks. Shared readers
  cannot act as owners. Ordinary HID and typing interfaces stay shared.
  Attachment lifetime checks use the platform identity even without sysfs.
  The Windows app suite passed 142 tests. Three opt-in cases were excluded.
  Linux and Android compiled. The macOS check exposed an old generated icon
  path. All desktop menus now reference the same bytes as the common window.

- Added attachment-scoped activation history to the common USB worker and
  M HUB drivers. An exclusive writer can enable a stored flag once with
  verified readback. Nano68 can inspect a shared control without writing.
  The cleanup simulation checks profile changes, unrelated settings and
  lost acknowledgements. Six M HUB qualification cases passed on a virtual
  transport, followed by a Windows test-target check. No real keyboard was
  contacted.

- Shared firmware and report checks for Open Air75, Magcore 87, HE80 and
  BK-X68 now use exact_usb.rs. Tests cover negative identity / report cases,
  interrupted subscriptions, release and a ten second stationary BK-X68
  chord. The tests passed, as did Keychron K3 and HE 8K stock travel for the
  three scale paths and the model table check for all 11 regional entries.
  The virtual transport uses deterministic deadlines and a command cap.

- Gamma GK8440 1.0.6 / 1.0.7 and RS6 V2 replay passed. The Gamma clock includes
  all input reports and no artificial idle between direct rounds. RS6 tests the
  reviewed fallback scale and four full sweeps. W669 ties activation to the
  attachment proved on the same handle and publishes the layout on first
  valid input. WIN68 Standard tested on both SI2828 branches and descriptor
  fallback, including failed subscribe cleanup. Passive A0 tests exercise actual
  CritHit C-LAVA 81 and Otiim ANSI / ABNT2 state updates with unrelated packets,
  MAD68 Lightless accepts both input envelopes. Linux test targets checked.
  The Apex Mini USB, receiver and TKL Gen 3 cases exercise delayed replies,
  receiver availability, calibration and assignment refresh after refusal.
  21 of 50 in-image qualification suites are wired at this checkpoint.

- SU75, HZ94, Viper, AK980 (offline diagnostic only), Cloud98 and TAC75 BY
  checks passed. The shared Witmod path stages assignments once to avoid
  lost HZ94 remaps and double Viper remaps. Cloud98 checks all 98 keys,
  concurrent Esc / Ctrl, partial transfers and cancellation after metadata.
  TAC75 validates its known UUID, saved ranges and first live poll before
  reading assignments. Missing records can fall back to physical keys,
  explicitly unbound records remain unbound. This order and all 83 positions
  were replayed for UUIDs 4D, 4E and 59. These are simulated read transactions,
  not hardware certifications. 27 of 50 qualification routes now present.

- Descriptor parsing, K4 slot geometry, route and both RongYuan transports
  now live in HallJoyRust with no dependency on the window. The five snapshot
  suites passed, including nonce/retained replies on 1674, GET-only late
  completion, refusal of mixed identities and neutralization on stale pages.
  Paired streaming acquires both collections before subscribing, with one
  duplicated handle when they are the same collection. Windows and Linux
  test targets compile. Wired replay passed for all 12 suites (44/50 total).
  In particular a legacy 33-step URX test expects 16/33 at its lower midpoint.
- Womier 3719 polls populated pages sequentially alongside the interrupt
  listener, stops its optional table after three initial misses and backs
  off after an established table fails. Bound-key release tracing includes
  post-edge reads, superseded zeros, pending at 120 ms and source of the
  final zero. OS state is observation only. Replay checks missed deltas,
  newer interrupts, silent table and held-then-released input. The monitored
  OS key uses the current device assignment at session startup.

* RF replay for HATOR, HE108, FUN60 MAX, TK75 and Keydous now exercises a
  single pending remote mailbox, delayed FC and F7 responses and cleanup
  before a reopen. The shared client preserves an in-flight ticket across
  late replies. Feature returns accept either the full 65 bytes or the
  documented 64 byte payload at the correct offset. Pending and completed
  progress includes the requested page and age. All five suites passed.
* The last device suite covers F75 research with a concrete Replay only,
  including negative framing, echoed requests, monitor ACK without data,
  disconnect and disabled stock recognition. The Sonix status reader is
  shared with BOOM68. All 50 individual suites have run as library checks.
  These are isolated protocol checks, not physical tests or support changes.

### Exact Windows image and the desktop

* The Windows library run passed 468 tests (two explicitly isolated).
  The host ran 114 tests before enabling the previously ignored gesture suite.
  The preliminary Windows debug image 44de02ec07976c86c3869988d0d249006cd9421310ab8717453d3900505b878d
  passed all 50 exact-image tester receipts. Updated source references in
  tester_delivery_cases.json to follow the moved code. Scenario requirements,
  refusal explanations and expected counts stayed the same.
* Independent desktop coverage now includes the route list, dispatch against
  explicit USB examples, restricted stock devices and their notices.
  The check passed, including the MAD68 V2 Dual and Yotei branches.
* Windows writes native icon, manifest, version and RCDATA resources directly
  from Rust. Windows reported 1.7.0.0. The isolated verifier checked the
  embedded ViGEmBus 1.22.0 bytes, the locked copy, WinVerifyTrust and execute
  access without running setup. Launching it requires the install action.
  Licenses now use one selectable, scrollable viewer, including Android.
  Byte validation and the offscreen viewer check at 1024x768 and 340x520
  passed. The Linux test target compiled with the updated interface.
* These are intermediate debug checks. Run the release checks against the
  actual candidate before replacing the working executable.

## Window equivalence

* The isolated window uses the regular profile and model code with a fresh private
  directory. It skips system registration and device output. The complete
  remap pointer and persistence interaction test now runs by default. It
  passed at multiple DPI settings, including the restricted 2048 px GPU limit.
  Large controls, captions, palette and layout grids use cropped or tiled
  textures at that limit. The test exposed an unintended language change on
  partial profile replacement, now covered.
* For controlled comparisons, set HALLJOY_MEASURE_DIR to a **new** temporary
  directory and run the ignored test `measure_tabs`. It renders the real
  texture deltas, scissors and triangles to PPM in software without any
  interaction with the desktop or user files. The English reference client is
  945 x 904. The archived Windows captures use an active K4 and user bindings.
  Exclude live readings and profile-dependent values from static comparisons.
  This helper is test-only and is not linked into the shipped app.
* The classic control line is 16 pixels at 96 DPI. Tab widths use measured
  label advances plus 12 units, with a 24-unit row. The small common font uses
  original Rust stroke rows with fractional coverage at scaled DPI. System
  font files are not bundled. Where the small face lacks coverage, shaped text
  and the locale-aware fallback remain available.

## Owner manual regression candidate, 2026-12-20

* Cargo release for x86_64-pc-windows-msvc, version 1.7.0.0, is in
  `build/obj/HallJoyWindows/x86_64-pc-windows-msvc/release/HallJoy.exe`.
  File size 18,717,184 bytes. SHA-256
  `faeef97d5841c2b62272afe98ee74b3caa823eeb1a2f305919ac4ee9aa562c40`.
  The working mixed EXE retained its previous hash. No publication or
  replacement. The build used the CPU budget with two jobs and peak commit
  of 1044.6 MiB.
* Exact image passed 50 tester delivery cases, full catalog, UI, license
  viewer and embedded ViGEm verification without running the installer.
  Optimized builds fold option comparisons and widget IDs. The read-only
  license verifier now checks stable viewer strings and both outcomes of
  the scrollability probe. Both EXEs passed and three in-memory negative
  controls failed as expected.
* A temporary reader using the same store and release library loaded the
  copied profile data, four profiles and 274 layouts including 100 K4 keys
  without layout warnings or changes to any of the 99 inputs during opening.
  The owner can run the candidate directly with its HallJoy.portable marker.
  The release **directory contains private user data** and must never be
  published or archived as a package. Keep the marker while testing.
  OS-level actions such as changing the Windows login entry are still live.
* Still pending manual visual and hardware comparison, and full regression
  and release integration. No interactive device session was started.

## Owner feedback on preview 1, 2026-12-20

* A narrower window shortened LMB to L… in the Rust preview. The shared label
  cache now measures the whole caption at the target DPI and fits to both
  dimensions with quarter-pixel steps. All seven identifiers match the expected
  unabridged mask at 20 sizes each, including the small 8 px content area.
* The visible one- or two-frame stretch while dragging a border is consistent
  with old client bits being reused or a delayed swap. Windows requests fresh
  pixels only on real resizes. During eframe's synchronous WM_SIZE redraw it
  uses the current window's WGL swap control if present and restores the
  previous interval on return. No timer, additional render loop, DwmFlush or
  permanent vsync change. See [WINDOWPOS](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-windowpos)
  and [WGL_EXT_swap_control](https://registry.khronos.org/OpenGL/extensions/EXT/WGL_EXT_swap_control.txt).
  Three tests passed, including an isolated hidden Win32 resize and an actual
  WGL context with a successful interval round trip. A human check of the
  compositor during live dragging is still needed. The first owner binary
  is backed up without any of the private portable settings.

## Shared controls and overlay verification

* Switches, checkboxes and wrapping now measure the glyphs they actually
  draw. On the fixed 945×904 fixture, Snap Stick, priority, key blocking and
  the optional K4 control have the same baselines as the reference. The two
  graph palettes share the same 2 KiB gradient design, with separate texture
  IDs for each accent. Five clean fill samples differ by at most two channel
  levels. Metrics5 uses the archived smooth-curve mode explicitly.
* The isolated OBS command exercises real loopback I/O using the compiled
  default layout and a neutral source. It requires a pipe and stops on EOF.
  Windows accepted sockets use blocking reads with timeouts. Restore the
  canonical same-origin response headers only after validating Host and
  Origin. Python tests validate the hexadecimal 128-bit reference and 192-bit
  Rust cookie shapes and reject a changed same-length token. Framing,
  responsiveness, eight concurrent state reads alongside eight slow clients,
  rejection at the 16-client limit, origin checks and close during read passed
  on the development image. Repeat on the delivery image.

* The frozen catalog retains all 285 layout sources alongside 245 displayed
  variants. Five merged shapes had different label/order data. Recreate
  the exact original for a custom edit, while untouched aliases still
  deduplicate. Retain the narrow RT control and short media controls on
  MCHOSE GT75 and three SteelSeries TKL variants through editing and
  serialization. The built-in catalog command checks an INI round trip
  per source. tools/check_app_layouts.py exports the actual desktop image
  and runs all three independent audits. Development image passed, 111
  supported entries and 286 experimental model checks. No change to public
  statuses.

### Second owner candidate

* SHA-256 47046c90b7134b6e90b3d58a07eda57a9a98e3c7182c2bfdf860d0be0633f627
  at the same isolated path, 18,804,224 bytes, 1.7.0.0. Passed the exact 50
  protocol/transport scenarios, full catalog, UI command, installer verification,
  license viewer, legal audit, layout checks and concurrent OBS suite. The
  separate owner-data copy opened 4 profiles and 246 visible layouts with
  zero warnings and no writes to the 99 inputs. Includes the size and caption
  changes. No change to the installed EXE or settings. This precedes the
  next recovery changes.

### Persistence parity

* The shipping Rust entry point recognizes the isolated startup test only
  with both identical temporary roots and both safety switches. It exercises
  Store, language selection and compilation, with no keyboard enumeration,
  autorun, tray or virtual output. The same save transaction handles the
  five injected failures. Pre-commit checks cover settings and bindings.
  A concurrent change makes this session read-only and preserves the newer
  bytes and both backups.
* Preserve an unlocalized legacy pair until an actual edit. Complete missing
  bindings using a validated backup or defaults. Bundles never revive stale
  neighbors. For Windows the startup backup lives under
  .internal/ProfileRecovery, other hosts retain recovery/. Root settings
  use Kind=Settings, named/portable files use ProfileSettings. Remove the
  retired PollingMs only on a real conversion or save. Restore Windows
  section spelling for INI tools with case-sensitive section names.
* All 19 original startup cases with repeat runs passed on the development
  executable. 129 application and 469 shared tests passed. Four host and two
  shared isolated tests were not part of this default run. Two of the
  application tests exercise a concurrently changed INI and bindings without
  settings. The image check now runs the independent startup and layout
  scripts. Repeat on the delivery image.

## Windows frame presentation

* The owner still saw a stretched frame and an occasional dark flash on the
  second manual build (WGL). Its hash starts 47046c90. Saved a rollback with
  the executable alone. The mouse legends now measure the entire label
  before choosing its font size.
* Replaced the Windows presentation adapter. App::update_frame, layout,
  painting, textures, editor and hit testing remain shared Rust. The native
  host submits those egui meshes to a D3D11 flip chain with scaling disabled.
  The window stays hidden through the first successful frame. A stale size,
  empty scene or busy queue cannot publish a cleared buffer. Allocate in
  128-pixel blocks and defer memory trimming until the size is stable.
  GPU shaders are compiled by the build script. No driver compiler is invoked
  at startup.
* Hardware and software (WARP) hidden-window tests passed at 48 sizes each,
  including scale factors 1, 1.25, 1.5, 2 and 336 readbacks per renderer.
  A separate hidden application test passed 16 window changes across tabs
  including an independent editor. These inspect real buffers and commands
  but cannot establish compositor smoothness on the owner's desktop.

* Added coverage for editor discard passes, visibility transitions, hidden
  restore, deferred focus and recreating the GPU. Five adapter checks passed.
  The third owner preview is build/obj/HallJoyWindows/x86_64-pc-windows-msvc/release/HallJoy.exe,
  18,369,536 bytes, SHA-256 0644983f76058e68e70819702f67bfee064d8f35636cc7871a87138f5575642f.
  The owner had already closed the previous window when the build started.
  The preview passed the exact image gate of 50 offline scenarios, catalog,
  19 startup recovery cases plus repeat runs, layout, overlay concurrency,
  legal viewer, embedded installer and isolated UI tests. A throwaway copy of
  99 private INI files passed initial read without changes. This is still a
  developer preview. Neither the published version nor build/bin was changed.

## Page shutter and offline qualification

* Replaced two translucent offset copies of each element with a horizontal
  Gaussian on the composited page strip. Original timing, velocity retarget,
  180-degree shutter, 48 physical pixel sigma cap and hard edges are retained.
  Both backends receive the same viewport, symmetric sample weights and offsets.
  Wide kernels use horizontal prefiltering with variance compensation. The app
  submits the page once. Static frames have no extra render pass. The preview,
  tab strip, popups and foreground controls stay outside the shutter.
* On Windows the hardware driver and WARP passed ten reference frames each.
  Each comparison uses an odd-width strip, an independent Gaussian, adjacent
  unfiltered lines and a sharp foreground control. A UI test checks clicks,
  early reversal, clipping, resize and final frames. 130 app tests passed and
  five hidden presentation checks were exercised separately.
* The fourth owner preview in the same object directory has 18,402,816 bytes,
  SHA-256 70bed6bec93cf450f059b0247d649f064027af49b506ca093c5892bcebee1473. Saved preview 3
  under the local backup root before rebuilding. Version remains 1.7.0.0.
  All 50 exact-image protocol cases, profile recovery, overlay, licenses,
  embedded installer, layout catalog and the private profile copy passed.
* Added offline firmware frame checks for the native onboard Keychron path,
  Sayo, HEX80, matrix/stream readers, Alumix104, Neo65, NuPhy including CritHit,
  Razer, MADLIONS, Wooting, DrunkDeer and NA87. They exercise Rust decoders
  against fixtures without claiming a physical keyboard run.

* Linux EGL passed the same ten-frame pixel fixture on Mesa 22.3.6 in a
  private QEMU guest with desktop GL 3.3, ES 3.1 and the ES 2.0 fallback.
  The two ignored tests use the locked glutin dependency and offscreen
  pbuffers. No desktop or user data is captured. GPU readback exists only
  in tests. macOS arm64 and Android arm64 passed compile checks. These are
  separate from physical presentation and frame pacing on each system.

## Locked Windows graph and exact-image checks

* In the Windows Rust candidate, common CLI checks now include BOOM68, Mini60
  shifted keymap and chord cases, 37 Shark selectors and two Ronin aliases,
  HERO84 ranges, mapping and the MIDI player. The MIDI case includes legacy
  piano layers and notes, attack, pressure, moved sustain and disconnect.
  Support tests exercise the real translated message metrics. The legacy
  88-note layout's implicit controls are resolved in memory on profile merge.
  Explicit controls stay authoritative.
* The ordinary PE has a compressed RCDATA 135 appendix generated offline
  from its locked runtime graph. RCDATA 133 and 134 remain byte-identical
  to the license and third-party notices. The dialog decodes the index only
  when opened and lays out one selected section at a time. Linux, macOS and
  Android use the same viewer and their packaged notices. The clipboard-win
  fallback was verified against DoumanAsh/clipboard-win revision
  a71229f8eab05000491982a0e6b4b3e66b3e0c6c, logged in docs/legal/rust.
* Debug image 742a0685d3fe5d87b3a5ce5c4899475913baf9f1180aabf0d250da453b64b387
  passed 48 commands, 50 offline tester cases, 99 dependencies, both absent
  UAP payloads, overlay framing, concurrency and origins, 285 layout sources,
  19 recovery scenarios and repeat startups. The shared viewer also passed
  Linux, macOS and Android compile checks. No change to model statuses.

## Profile, crash and Keychron qualification

* A single validated profile now supplies the saved bytes, mapper and editor
  indexes at startup. Disabled pads are absent from the binding picker even
  if their old bindings are retained. The MIDI editor and mapper agree on
  valid decimal and hex fields, legacy markers and inactive controls. Avoid
  serializing the header again during recovery. The core suite passed 473
  tests with two isolated tests excluded.
* The in-image profile transaction test uses an isolated store, switching,
  repeated startup, MIDI-only and ordinary profiles, per-binding curves,
  layout aliases, an external write and five injected file failures. It
  detected the previously inconsistent gamepad list. The crash report gate
  uses synthetic Rust panic and Windows exception records in a temporary
  root. The live reporter installs only after opening the settings directory.
  It writes HallJoyCrash.txt atomically and omits payloads and full paths.
  Windows passed 135 application tests with six isolated cases excluded.
* The FAR command exercises the live Rust reader for 41 Keychron and
  Lemokey identities, chord and release frames, holes, a dropped final page
  both on initial probe and after activation, and a wrong firmware marker
  for FAR-only models. Stock is a separate gate.
* Debug 76f1777444bc0683d0eeae23ff8f38834b32705e406e5495f6591c42f2a92c2e
  passed 51 commands, all 50 tester fixtures, 99 dependency notices,
  overlay origin and concurrency, 285 layout sources and startup recovery
  (19 scenarios including repeat launches). These are isolated software
  checks. The production image is still the earlier reference.

## Desktop safety, animation and the ordinary build

* A desktop emergency process watches the parent pipe only for the two
  reviewed MAD68 modes which may suspend typing. The parent arms it
  before the first mode-changing command, disarms only after the restore
  acknowledgement and otherwise closes the pipe. Windows passes a duplicate
  of the verified handle, Linux passes the specific hidraw descriptor and
  macOS checks the retained IOKit service. Revalidation covers identity,
  revision and endpoint. Failed startup leaves the Pro R passive. Android
  cannot use this companion. No physical device was put into a test mode.
* The isolated desktop test clicks an adjacent tab at 60 and 240 Hz and
  requires a single clipped filter on the moving page, a clean stop and
  an unfiltered header. The Windows test reconstructs the filter width
  from its actual sample weights at 100 ms. Separate D3D11 and EGL pixel
  fixtures cover the GPU passes. This automated evidence does not rate
  how the animation looks on the owner's monitor.
* The debug Windows EXE passed 52 explicit in-image receipts including
  transitions at both rates and eight companion lifetime cases, 50 tester
  fixtures, embedded notices for 99 packages, overlay concurrency and
  origin validation, 285 layout sources and 19 recovery cases with repeat
  launches. Checks use private directories and no controller installation.
  Logs u-buildgated and u-gateimgd are local.
* The primary Windows entry now builds the locked HallJoyWindows desktop
  target. Native regression tests remain independent reference fixtures.
  A candidate must pass the shared scene, protocol, profile, legal and
  overlay gates before the working copy can be replaced. Both the staged
  and installed hashes are checked again at replacement. The version
  source in HallJoyApp and the legacy header must agree. No version bump,
  publication, hardware status edit or external message is part of this work.

## Display interval and source checks

* In a nonblocking swap chain a draw attempt may be rejected or replaced
  within the same refresh. Only an accepted root Present advances the
  interval used for exposure. Re-reading the display mode is limited to
  monitor, focus and DPI events. Input delivery and the 200 ms timebase
  are unchanged. The shared viewport takes the larger of its ordinary
  interval and the host's measured presentation interval. The original
  camera still clamps to 1/240 through 1/30 of a second.
* An isolated test exercises a missed submission at 99 ms and a retry
  at 100 ms. u-wclock1 passed the retry, monitor change and high refresh
  cases. u-wpix6 passed all six checks with 48 sizes and 336 samples on
  each renderer, plus the hidden main and editor windows.
* The Linux guest ran 625 tests including real SDL event reads and the
  packaged-command UI exercise (u-guestapp4). The private harness now
  requires the remap persistence check in the default suite, where it
  moved from the ignored cases. It rejects a zero-count run. The separate
  MAD68 Pro R gadget exercise passed in u-fakemad3. These binaries predate
  the extra 99 ms retry check.
* The publication preparation records 53 moved Rust source paths in
  shared_app_moves.json. A dry comparison to the clean 1.7.0 local baseline
  found all originals and replacements. A changed original or missing
  destination fails preparation. Only the local disposable release checkout
  is eligible. Version updates and failure rollback were tested in private
  fixtures. No release was prepared.
* Replayed only the changed Rongyuan reference audit for recording. All
  280 revisions and 160 models passed. The sole changed pin among 318
  inputs was the Rust implementation. Full Windows replays are now limited
  to two workers within the existing job. The runner audit explicitly
  checks both locked Linux host and package architecture combinations.

## Linux emergency typing fixture

* Added a guest-only MAD68 V2 Dual model with distinct keyboard, control and
  stream interfaces. It has a dedicated product string and the test requires
  a dummy_udc, the guest kernel flag and the private opt-in. The test account
  gets output access on the emulated control interface only. The guest uses
  the normal ELF interpreter path to exercise re-execution of the released
  headless binary by its recovery process.
* The keyboard simulator answers the map reads, verifies checksums, sends
  native 12-bit fragments and reads the virtual gamepad from evdev. The
  parent exits once via SIGTERM and once via abrupt loss. The expected
  result is exactly one full return-to-typing report per run and no duplicate
  from the backup guard after a successful acknowledgement. Qualification
  pending. The device admission rules and production protocol are unchanged.

## Working Rust Windows image

* The ordinary publisher installed `build/bin/Release/x64/HallJoy.exe`
  (1.7.0.0, 18,642,944 bytes). SHA-256
  `70ef18e381c1bbc2af468707e169ea8b7ebc6645f75cb45d0e4855b31c4e2ef4`
  matches the Cargo artifact, staged candidate, 50-case tester record, working
  file and SHA256SUMS.txt. The embedded installer signature and the locked
  notices for 99 packages passed. The ordinary LICENSE, notices and dependency
  metadata match the inputs of tools/build.ps1. This was local only.
* The native and portable reference checks and the Windows profile transaction
  harness passed, then 474 Rust core tests, 139 application tests and 52
  exact-EXE checks passed in u-ordinaryc. All seven opt-in cases stay outside
  the default UI suite. Dedicated GPU checks and the private self-test exercise
  the tab camera separately. The installed image passed the overlay tests,
  285 layout source checks and 19 recovery cases with repeated startup before
  installation. The compiler job was restricted to 25% CPU and 6 GiB of commit.
* u-owner-profile5r parsed a private, byte-verified snapshot of 99 INI files,
  four profiles, 16 configurations, 246 layout choices and 100 K4 keys.
  No first-load rewrites or layout warnings. The portable developer directory
  is private. Never ship it or copy local profiles to the distribution.
* For rollback keep baseline.zip (the preceding working Windows image is
  recorded above) and the pre-sync metadata in 22-ordinary-provenance.zip.
  Close only the verified working process before replacing a changed EXE.
  Check the archive entry against manifest.json and the destination against
  the installed hash. Retain the current file, replace the binary atomically,
  refresh its local hash file and keep the owner's settings in place.

## Cross-platform checks before font adjustments

* Linux x86-64 ELF 7998e440541ce1c01293fb89f86d494f8a5d28e33783ff23c6e21dc27771026f
  passed u-guestapp5 with 625 guest tests and isolated scene checks at
  60/240 Hz. u-device5 passed all seven dummy models. For the new Dual
  test the first guest also passed both recoveries, but the outer script
  expected just the label and rejected the full receipt. The corrected
  host requires the exact two outcomes. u-sleep5 separately passed sleep,
  input timing, virtual gamepad and ALSA checks. u-short5, u-tray5 and
  u-window5 passed X11, tray, restore and IPC/close on X11 and Wayland.
  u-pixels5 checked ten directional filter frames per Mesa profile
  (GL 3.3, ES 3.1, ES 2.0) under QEMU. No USB passthrough.
* The first pair of release depfiles included 238 common Rust files
  (88,039 lines) out of 284 Windows and 254 Linux. The Windows build
  compiled eleven unused reference-only modules, 4,011 lines. The final
  PE imports from GDI32 in this image are CreateRectRgn, DeleteObject
  and GetDeviceCaps. The prior drawing and text APIs are absent. Extraction
  from the build now uses an explicit win32-reference feature for the old
  MSBuild target. The new source check rejected the older Cargo depfile
  for all eleven as intended. A single depfile reports module presence,
  never a sharing percentage.
* Software comparison u-crosspix1 used the same deterministic window at
  945 x 904 on the Windows and Linux test hosts. Each body starts at
  y=328. The Mouse and Tester bodies matched exactly. The common upper
  area had 7,091 pixels with a channel difference above ten. The differing
  runs align with key labels and the profile strip. Windows used its
  installed text and icon faces, the minimal Linux guest used the fallback.
  On the first row the bright text on Windows matched the original
  baseline at y=30–38. The fallback drew y=29–37. This comparison checks
  the software scene, independent of the pixel tests of the GPU passes.

## Owner choice of control fonts, 2026-12-20

* Keep the appearance of the current Windows build. Use installed Segoe UI on other systems if available, then a close substitute.
* The shared caption and icon caches now use the actual Unicode family and weight of the chosen face. Fontconfig can return a successful match for an unrelated font. Segoe UI Regular and Bold retain their native metrics. On other systems and while the worker is pending, the first compact labels and icons use the original two Microsoft Selawik 1.01 faces. Shared line layout applies the Segoe UI ascender and descender to the regular substitute only. A string outside this repertoire still uses the installed font and the text renderer's regional fallbacks.
* The two OFL files, upstream hashes and link are in [fonts](../../src/HallJoyApp/fonts/README.md). [Third-party notices](../../THIRD_PARTY_NOTICES.md#microsoft-selawik) include the upstream copyright and complete license. No system font copied. The source test verifies both font hashes and the LF-normalized original license.
* u-staticfont22 passed seven tests. u-faces22 verified four tests including actual Windows installed glyph pixels, a first-frame handoff and baseline fitting. u-fontquick22 checked every mouse caption at 20 sizes, with the full pixel mask compared to the unshortened string. No visible desktop or real device used.

## Windows verification with the selected typefaces

* u-ordinaryd installed the ordinary Rust image in `build/bin/Release/x64/HallJoy.exe`, version 1.7.0.0, 18,747,392 bytes. SHA-256 `3ec3bb524c7fef4c89899d6ad020a2e5f7647c320a0a8036e739987b23a9768e` matches Cargo, staging, the tested delivery image and the working SHA256SUMS.txt. The rollback archive 24-fonts.zip still holds the previous installed executable. The regular and bold Selawik byte sequences occur once each. Neither installed Windows font file is in the image. Installed LICENSE and dependency metadata match source and the adjacent notices are updated.
* The reference tests used 156 cached inputs and one recompilation. Profile transactions, 474 core tests, 142 application tests, 52 exact-image checks, the 50-case delivery record, 285 layout sources, overlay isolation, 19 recovery cases and repeated startup passed. The release depfile has 273 first-party Rust files, with no legacy Win32 surface components. The checker stops the local build on their inclusion. Peak measured job commit in this build was 1,617.8 MiB.
* u-wresize6 used a hidden window to exercise 16 client extents with the new text caches, opening and closing the editor, tray hide/restore and a simulated graphics reset. No owner profile changes. This test checks presented geometry and resource lifetime. It does not measure how a physical monitor composites drag frames.

## Keyboard atlas follow-up

* u-guestapp6 exercised 627 cases on x86-64, including 60/240 Hz and the full mouse-label checks. u-window6 passed IPC, close and restore on X11 plus IPC and close under Wayland. u-crosspix6 measured eight 945 × 904 client frames at the same profile settings. Compared with pair1 every Windows frame remained byte-identical. On Linux the changed gamepad area dropped from 1,464 to 271 pixels above a ten-level RGB channel difference. The first keyboard row still showed 1,967 such pixels. The masks affected controls, but the live keyboard used a separate proportional glyph atlas.
* A local inspection of cmap, hmtx and units-per-em found matching advances for all 95 printable ASCII characters between Segoe UI and Selawik, for both tested weights. This result is specific to the installed fonts. The first frame no longer relies on the default atlas while the font worker looks for a system primary. It uses the bundled regular face before and after a substituted OS lookup, ahead of the locale fallback, unless a matching Segoe UI is available.
* u-atlas1 found a one-pixel error at 34 physical px and 125% scale. Preserve epaint's two snapping operations by rounding the top of the reference line before translating to the substitute baseline. u-atlas2 matched the original Windows key painter in 348 cases at 100, 125, 150, 175, 200 and 250% scale, 6–34 px text, with integral and half-pixel key centers. The installed face retains its original anchor. The check compares origins, baselines and width, not glyph outlines.

* u-crosspix7 compared the Linux application with the frozen Windows reference from pair2, which matched all eight pair1 frames. The high-contrast left column in the preview now occupies y=30–38, 76–84, 122–130, 168–179 and 214–222, matching Windows at 945 × 904. The upper region including the tab bar has 2,226 pixels with an absolute difference over 10 in any 8-bit RGB channel, down from 7,091. Its mean absolute channel error fell from 2.278 to 0.341. All eight complete screens range from 0.261% to 0.358% above that threshold. Below y=328 Mouse and Tester were byte-identical. The other pages retained small runs on labels and icons. No claim of identical letter shapes between typefaces.
* u-staticatlas22b passed eight tests. The dependency check now requires both original font files, the keyboard atlas, compact masks and common text module. The first negative fixture accidentally reused an existing test directory. Each generated fixture now uses a fresh directory inside its temporary root.
* u-ordinarye passed the reference and profile checks and all 474 core tests, then kept the working image unchanged after the atlas test expected the old unsnapped origin. Its replacement checks the actual 40px baseline before and after a substituted lookup. Only that test changed after u-crosspix7. u-atlastest3 then passed all 144 default Windows app tests. Seven opt-in tests stay outside this default run.

## Final Windows checks for shared font fallback

* u-ordinaryf produced 18,791,936 bytes with SHA-256 `333af9604ee953a5036c68dbd4e0ef68d784a58be25e1be0516553312daaf1be`. It passed the Windows image tests, but a byte scan found two copies of the regular Selawik file. The binary check reproduced the failure on this archived file. The atlas and compact label renderer now read the same static array. The checker requires exactly one copy of each original font in the Windows image as well as both paths in the source dependencies. The preceding working executables are in 25-before-font-atlas.zip and 26-embedded-font-dedup.zip under the backup root.
* u-staticatlas23 passed 9 tests. u-atlastest4 passed 144 default Windows UI and platform tests. u-ordinaryg installed the ordinary 1.7.0.0 executable (18,747,392 bytes, SHA-256 `7b62bb556ece899e4aa780c261e3e297d18d4e6799290b4b1dc6de0edf4fd196`). The staged image, Cargo result, 50-case tester record, working EXE and local digest all match. Each original font occurs once. The support checks, 52 exact-image cases, overlay tests, 285 layout sources and 19 profile recovery cases plus a second launch passed. Peak commit for the compiler job was 1,001 MiB with the existing 25% CPU cap.
* u-wresize7 exercised 16 client extents in a hidden window, the editor, tray hide and restore, and graphics reset. u-wcompare7 and u-framewin23 verified all 8 deterministic Windows software frames with zero changed pixels against the Windows Rust reference before the font change. This comparison does not imply a visual identity with every archived native window. Both comparator tests passed with warnings denied. u-framelin23 found 39,739 changed pixels across all 8 screens with the substitute font in the Linux guest. Per-area deltas are in the comparison log.

## Packaging from the common catalog

* The three non-Windows packaging paths now read `src/HallJoyApp/VERSION` directly and cross-check version.h only in a checkout that includes the C++ reference. They validate the shared desktop PNG against the corresponding 256 × 256 frame of the shared ICO. The PNG has SHA-256 `38c6214421385e39fe760c6063ba708022a50ea3c47a56ffdc783119c6ffe664`, identical to the former source. The build host still keeps its original reference checker. No project version was changed.
* Windows ZIP and optional setup now match the product version in the supplied PE with the same application version. Both require a bounded, valid resource 135 with Windows Rust dependency entries and reject resources 130 and 131. The release checker also compares every dependency notice with the locked Cargo graph. Installer-only hosts need no Rust compiler. The previous installer test still took the retired runtime DLL as input. Its replacement checks version and notice mismatches and omits the old source tree completely. Updated the two setup guides to describe integrated HID input, optional MIDI and mouse controls. No setup or driver was installed.
* u-pkgtests23 passed 28 isolated package, version and embedded appendix tests. u-portable23 verified the 99-crate Windows graph, the current EXE and the other four portable entries. The test ZIP stays in local research storage. Rollback checkpoint 27-shared-package-inputs.zip has SHA-256 `1457bdb091b58b57c7c3e005ae60be883012a71d648a3c389fdd8cbe9329c9e6`.


* u-setup23 stopped in an old test harness after PowerShell 7 supplied its module path to a Windows PowerShell process. u-setup23b explicitly imported the host utility module. All 26 checks passed, including bad inputs, failure of the NSIS compiler and preservation of the existing package and ordinary EXE. Both private installers had the same digest and all seven input hashes matched. The test did not launch an application, install anything or publish a package.

## Linux x86-64 and Windows common sources

* u-guestapp7 passed 628 checks on the final x86-64 Linux ELF. The application exercised real pointer events in its isolated UI and recorded the page transition at 60 and 240 Hz. u-fontblock7 passed with a delayed font lookup. u-window7 passed IPC, X11 close and restore and Wayland IPC and close. mix-deb8 passed installation and checks inside the guest, and mix-preview8 verified loading the exact tarball without USB pass-through. The local preview launcher checks the ELF digest and uses temporary settings.
* The ordinary Windows and Linux depfiles reference 238 common Rust files and 88,374 common source lines, out of 273 files / 94,285 lines (93.7%) and 254 files / 93,514 lines (94.5%) respectively. This is measured across first-party source file paths in the two release depfiles. It includes conditional sections and test bodies in those files, excludes dependencies, generated data and build scripts, and does not measure UX or percent of work completed.
* ELF SHA-256 `625ed44c462e9e31ddc8e7db313760fc5c0a5900273e6526457c288f8f34e8cf`.
* Tarball SHA-256 `dab408f94d0f86090df36943fc23efa3c5b02750207fef8b5fa6e4e41dbaae9b`.
* Debian SHA-256 `d1bf724828efb96bfaa549ea91771b9a54e45fe3266487cda34d1873d309828e`.

## Renderer verification with the actual moving controls

* The new opt-in test produces a real Remap to Keyboard transition. Each renderer submits the same scene twice, skipping only the page callback in one copy. It compares all outside pixels and high-contrast samples of the moving text, edges and controls against a separate Gaussian convolution at the expected peak camera speed.
* u-wtabreal2 passed both WARP and the physical D3D11 renderer on hidden windows. The expected standard deviations of the horizontal spread were 25.79, 10.74 and 6.44 px respectively at 60, 144 and 240 Hz on the 945 × 737 fixture. The ratio of summed absolute RGB error to expected change on the selected high-contrast samples ranged from 0.92% to 2.33%. The keyboard, tab bar and all other outside pixels were unchanged. This check is entirely test-only and does not add capture or readback to normal operation.

* u-scenes1 ran the same comparison on Linux x86-64 under QEMU with Mesa 22.3.6. Desktop GL 3.3, GLES 3.1 and GLES 2.0 each passed the ten synthetic filter frames and all three real content samples. Computed relative errors were 1.76%, 1.25%, 0.69% and every pixel outside the moving page stayed identical. These tests are quantitative checks of the submitted image and do not measure display latency.

## Late font installation during tab motion

* u-wchangedatlas1 and 2 covered English and Japanese with the missing-keyboard help banner. Its layout could change and invalidate both pages on its own. The first ARM guest (u-arm-unit1) passed 464 core tests but its English fixture saw zero body text runs, so it rejected the vacuous comparison. The replacement fixture explicitly chooses Japanese, removes the help banner through a simulated connected keyboard and checks that old text actually changes under a fresh layout.
* u-wchangedatlas3 exposed 74 stale text runs out of 74 in the latter scenario. The texture manager reuses Managed(0) for a replacement font atlas. The shared viewport now compares one cached zero-row layout during motion. Rebuilding the atlas invalidates that layout. Normal frames reuse the same snapshots and release the marker at rest.
* u-atlastest5 passed 146 Windows application tests. Eight require explicit opt-in. The new comparison found 0 stale runs out of 74, with a positive control of 71 changed runs on the preceding frame. The second fixture verified fifteen consecutive reuses, one new capture after changing the atlas size without changing the viewport, and reuse again. Both renderers passed the real page comparison in u-wtabreal3. Rollback checkpoint 28-atlas-pass.zip SHA-256 `0521848dbd4659971c9ab6d52a467cdb4a4ccc3f5773aca12ed83ded85874125`.
* The release metadata, shared app and embedded license unit tests also passed when run as a group (u-pygroup24, 19 cases).

## Windows working image with atlas invalidation

* u-ordinaryh built and installed `build/bin/Release/x64/HallJoy.exe` (1.7.0.0, 18,768,896 bytes, SHA-256 `b35d833953b5327bd7a29fd55cee8ec15e80e978ab063bc1697d7434416b1e06`). The staged image, Cargo artifact, 50-case delivery receipt, installed image and adjacent SHA256SUMS.txt match. The gate passed all 52 image tests with MIDI, embedded licenses and installer validation, OBS overlay, 285 layout sources and 19 profile recovery cases plus repeat startup. The compiler job used up to 997.9 MiB of commit. No version change or online publication.
* The previous comparison script was pinned to 144 tests and stopped before running. The updated input check verifies 146, the new cache regression and the zero-stale receipt. u-wcompare10 matched all eight stationary Windows scenes byte for byte against the Windows Rust reference before the control font change. u-wresize10 passed 16 extents with editor, hidden window, restore and device reset. These checks do not capture the owner's desktop, physical monitor or HID input.

## Shared catalog on mobile and exact font styles

* Checkpoint `29-shared-mobile-receipt.zip` SHA-256 `22e907724104151e28e733403946ef091d43250de5d4246b806abf48e206f054` precedes the Android source check. Android packaging now checks both Cargo depfiles and requires the shared catalog verifier, including actual routing and preset checks. Previously a desktop-only gate left that verifier out of Android. The instrumentation can invoke it through a read-only JNI method inside the activity. It opens no devices and does no extra work on normal startup. u-apkg24 passed 13 packaging tests. Additional unit fixtures check both the positive paths and a missing source before packaging.
* u-guestapp9 passed 630 checks in the x86-64 guest. u-scenes9 repeated all three Mesa comparisons after the atlas change. GL 3.3, GLES 3.1 and GLES 2.0 retained the same spread and hard clips. The guest process tree peaked at 3,178.9 MiB of committed memory.
* Checkpoint `30-font-weight.zip` SHA-256 `8c9ce6f1afab33b55de65eda34d26ee00d199cff0f63cce5900f9a02c9800e89`. A font's typographic family and bold flag alone can match Light, Semilight, Semibold and Black. Require OS/2 weight 400 and 700 for the original regular and bold choices. The installed reference fixtures cover these neighboring weights when present. No system font files are copied.

## Font startup synchronization and compact comparison

* Rollback checkpoint `31-font-activation.zip` SHA-256 `8733adbf72826011ce545ad7672dab70165151a501f2dab571023c19cd381fe8`. u-atlastest6 rejected all four adjacent weights on Windows. The new handoff test failed. The pair (keyboard atlas active, control masks active) was (false, true) both before and during the set_fonts request and (true, true) only on the next pass.
* Primary font discovery finishes ahead of regional fallback and egui queues the atlas replacement. The shared code now selects the installed control faces only once the primary entry is present in the current atlas. New UI contexts reset the selection. The startup support-notice fixture now measures both stages. The ignored mesh comparison also supports the compact Russian 150% mouse scene and emits the same geometry table on every host.
* Android package 17 passed both source and font checks, 252 first-party modules for each ABI. This intermediate package predates the handoff change. It was left in local staging.

* u-atlastest7 passed 148 tests with 8 explicit opt-ins. The three observations in the handoff test now match the expected selection. Windows supplied all four non-reference weights. The localized support check passed for 96, 120, 144 and 192 DPI with both selections. The motion fixture retained zero stale rows.
* u-fontblock9 passed with the font query intentionally blocked, followed by IPC and window close on both Linux displays and X11 restore in u-window9. The ARM64 guest u-arm-unit2 passed 630 checks including the real uinput/SDL paths. These three guest checks precede the final synchronized activation change.

## Graphics context and fallback fonts on Android

* Checkpoint `32-shared-faces.zip` SHA-256 `855457861b2dbd6ee7c6d67015ad4bad40afef74e79dcd02c9c308b66171de0f` covers the desktop startup fix. Android retains its App across graphics resets. An unchanged language index could keep the new context from installing the previously discovered fonts. The new atlas now gets the cached faces before the first frame if available. Discovery still runs separately when pending.
* Both ABIs in andr-package-full18 built and passed source, alignment, package and signature checks along with seven host tests. Checkpoint `33-context-lifecycle.zip` SHA-256 `a4ee40db0ee534235699cb6c275e3a94ac4cc6a6f5d28865928636f007c2a49f` includes the recreation fix. The next instrumentation also verifies the retained activity, native surface release and content after an explicit low-memory callback.

## Cross-platform qualification and tab reversal, 2026-12-20

* u-guestapp10 (Linux x86-64) and u-arm-unit3 (Linux AArch64) passed 631 checks each, including the synchronized change of face, shared UI and SDL trigger levels. u-arm-fonts3 passed the Noto CJK collection test. u-crosspix10 exercised all eight desktop pages. u-frames25 verified the image comparator against three fixtures.
* Before that last change to startup, u-arm-device2 passed the guest paths for MAD68Dual, HERO84, MAD68ProR, K4, Rapid, CritHit and NuPhy, including guest pad and ALSA logging. u-arm-window2 passed X11 activation, close and restore plus Wayland activation and close. A separate SDL program in the ARM64 guest received 44 updates, going through (0,0), (25,0), (25,1), (0,1), (0,0) in u-play-run2. Those are virtual devices in the guest.
* andr-package-full19 passed seven host checks and verified both local 16 KiB ABIs plus the new instrumentation package. Runtime lifecycle testing is separate.
* u-reversalold1 measured at most 549.41 px (seven tabs) or 672.57 px (eight tabs) uncovered on a 917 px page after clicking the penultimate tab 144 ms into a full-width traversal. Both directions reproduced this. With the new bounded carry term the worst gap on the same sequences in u-reversalsmooth1 was 24.00 px, the normal gap between pages. The fixture also covers a target that is still ahead of the moving view, where a clamp used to reduce the exposure at the instant of the click.

## Windows startup and geometry measurements

* u-ordinaryi passed the 474 core and 148 desktop cases, the 52 installed-image checks with MIDI, 50 tester paths, layout and overlay checks and 19 profile-recovery cases plus repeat startup. Working image 1.7.0.0 SHA-256 `f43722372b881e151f48ecbfdb1e0b68de85ecbd4d00784657537cd1e9195232`, 18,734,592 bytes. u-wresize11 exercised 16 resizes, editor, restore and device reset. u-wcompare11 matched all eight stationary software scenes from the Windows reference before the switch to a shared fallback.
* u-ruimages5 and u-rucompare5 verified identical geometry for 913 records across all eight pages in the Russian mouse-visible fixture at 150% against the matching Linux x86-64 guest. u-encompare5 found 857 identical records without the mouse at 100%. The TSV records contain keys, mouse buttons and tabs. They do not measure other controls. Differences in outlines are still expected with different installed faces. No image was taken from the owner's desktop.
* Checkpoint `34-before-tab-edges.zip` SHA-256 `254f8b0d9f6c637378f8f4317e45f3fcea39b91b2153f392e959b71e0a306b5e`. The shared Rust tab transition now limits the distance carried by the incoming motion and preserves speed on fast reversals and short forward hops. Legacy C ABI behavior is retained for comparison.

## Label bounds and compositor timing

* The comparison used the physical K4 HE key and mouse rectangles in the 945 × 904 client. Counting neutral ink with all channels above 125 and a spread below 5 produced the same four margins in all 56 pairs of button labels in the 150% fixture. LMB, RMB and MMB each had three pixels on both sides in a 26 px control. The full-string mask test also covered each button at 20 sizes. The K4 remap scene had no empty or edge-touching labels in either system. Only the J outline differed by more than one pixel in those bounds. Selawik's capital J extends below the other capitals. Font outlines are not adjusted individually.
* u-coreturn1 passed all five tab motion tests. u-atlastest8 passed 149 desktop tests, including two new clicks in opposing directions while resizing. The atlas fixture still showed zero stale rows.
* The isolated u-waylandrate2, 3 and 4 probes used a private Weston headless compositor. It reported 60,000 mHz for its virtual output and discarded the surface presentation feedback. Even intentionally spaced commits did not yield a successful timing sample. This environment cannot establish a relationship between hardware scanout and rendering speed. The experimental clock was not incorporated in the shipping host. The Wayland event loop still avoids a blocking swap wait. The D3D11 presentation clock remains specific to that backend.

## Repeatable rendered-caption check

* The optional frame comparator now accepts `--mouse-labels` for two compact captures. It validates the complete hit table, seven regions on each page, inset bright lettering, the upper-right ink of the three B suffixes and a one-pixel tolerance for bounding boxes. Mode `--geometry` still compares the recorded regions independently of lettering. Both checks reject out-of-range indices. See [testing](../development/TESTING.md).
* u-frames26 passed the four Rust checks, the prior eight-page exact baseline comparison, 857 wide geometry records and 56 compact label comparisons. A negative fixture had a tall stroke and three low dots with identical outer bounds. Only the version with ink on the upper right passed for LMB. A complete capture without a mouse was rejected by the mouse check.

## Working build after the tab fix

* u-ordinaryj ran the full pre-link and profile suites with 156 cached and one recompiled C++ reference check, 477 core and 149 Windows desktop tests. The exact candidate passed 52 in-image cases with MIDI, 50 tester paths, embedded licenses, ViGEm validation without installation, OBS concurrency, 285 layout sources and 19 profile recovery cases plus repeat startup. This preserved 111 supported and 286 experimental layout checks. SHA-256 `91347e0942fb1ae286df747194fe9a423fcb34875e87fb3a5346e9f5c359d74d`, 18,731,520 bytes, 1.7.0.0. The installed EXE and local checksum, Cargo output, staged image, delivery receipt and both bundled fonts match. No external publication.
* u-wresize12 passed 16 client extents with editor, hidden window, restore and device reset. u-wcompare12 matched all eight English stationary Windows software frames byte-for-byte against the earlier Rust window. Both sets of eight compact Russian rasters and their geometry tables also matched their own pre-motion-change versions exactly (u-ruimages6 compared to u-ruimages5).
* u-wtabreal4 exercised the real D3D11 transition with hardware and WARP. u-scenes11 exercised GL 3.3, GLES 3.1 and GLES 2.0 in the Linux x86-64 guest. For the 60, 144 and 240 Hz input intervals the nominal Gaussian sigmas were 25.79, 10.74 and 6.44 px. The maximum measured relative error against the reference convolution was 2.33% on D3D and 1.76% on Mesa. The pixels outside the page clip were unchanged. Rates describe test inputs, not measured display throughput.
* Release depfiles now have 238 common Rust files, 88,768 lines. Windows loads 273 first-party Rust files, 94,679 lines (93.8% common). Linux x86-64 loads 254, 93,908 lines (94.5% common). Conditional code and tests in those files count in both totals. This is a source comparison.

## Linux x86-64 with synchronized fonts and bounded motion

* u-guestapp11 passed 635 checks including the real click and resize sequence, virtual input/SDL integration and the catalog and UI commands on the compiled desktop. u-scenes11 measured the GL passes listed above. USB hardware stayed on the host. The dedicated seven-device run is documented separately.
* SHA-256 `1b2a4a23a9a58c5df58e3b727bf390f3b2f9613953be1b7befa2b22d54f9dde0` is the 23,968,448-byte ELF in both packages. mix-deb11 ran the checks against the extracted Debian executable. mix-preview11 loaded this digest from the tarball, reported a ready window in QEMU and powered down. The local launcher and the artifacts under build/packages now use that same image.
* `HallJoy-Linux-x86_64.tar.gz` SHA-256 `d2c7ee9e32c16f149f2bd9fd4134998b95ffb0aac701e2c7755ea94b8094b2cf`.
* `HallJoy-Linux-amd64.deb` SHA-256 `bfae039445bbbd6b3770fa4b785edf2a2f9b61e779fc12e5b11cecbd8f05fe2a`.

* u-rucompare6 checked the latest compact Russian frames at 150% against each other. All 913 geometry records matched. The seven mouse captions on each of eight tabs passed the full-label check, including the last letter of LMB. Text rasters still differ where the installed language fallbacks differ.
* Local checkpoint `35-shared-desktop.zip` contains 364 changed files before the additional packages. SHA-256 `45155aad097c37146aae41858408271584f56f43f10fe9e8d094486b6257d803`.

## macOS and common source check

* u-mac-arm3 and u-mac-intel3 produced the slices in [the Universal 2 test package](MACOS_PORT_2026-12-19.md#shared-application-and-typefaces-december-20). u-mac-suite3 and u-mac-suite-intel3 linked the unit, portable and startup executables with --no-run. mac-pack3 contains the two verified executable images, notices and fonts. There was no native macOS session. ZIP SHA-256 `7416a846936c3e43fcc5b3902758557a950d404049cdd096346ea2b5ae8e3a60`.
* The release depfiles for Windows, Linux x86-64, macOS arm64 and Android arm64 have an intersection of 228 Rust modules and 85,968 lines. Linux arm64, macOS Intel and Android x86-64 produced the same counts in a second comparison. The four-target intersection by lines is 90.8% of Windows, 91.5% of Linux, 92.6% of macOS and 94.3% of Android. This measures file overlap, including conditional and test lines inside shared modules. It does not measure runtime paths or proof of feature support.

* Verified all 331 distinct project Rust modules referenced by the seven release depfiles against the local change log. Nothing was newer than its linked executable. The two architecture-specific module lists matched exactly for each of Linux, macOS and Android. The Windows/Linux difference covers the system transports, launch and hotkey integration, driver setup, window presentation and the OS-specific inputs for the shared device readers.

## Linux ARM64 packages

* u-arm-unit4 passed 635 checks on aarch64 Linux under QEMU. arm-pack4 created the archive and DEB. arm-deb4 ran the DEB payload in the guest and passed the identity, catalog, support, MIDI, typing guard, transition and UI checks. The seven auxiliary files in the portable tarball match their x86-64 counterparts in content and mode. Both packaged guides match the checked-in source after applying the normal bundled link handling.
* SHA-256 `b25d88b72b2a6fdeac9d0b2dd67123ebdb4741527fb50a06e87553fe1cd130c3` is the 24,290,360-byte ELF in both packages.
* `HallJoy-Linux-aarch64.tar.gz` SHA-256 `ce91c4109fb02e80c503db95785e4b49d4cf359735e8db0baeb04754302cef74`. `HallJoy-Linux-arm64.deb` SHA-256 `764f138129ed08f3176929695149ad2ed4d1130e708de6a7331d6b654e883908`.

## Android preview and graphics recovery

* andr-package-full20 passed both shared-source checks, host tests, package, 16 KiB alignment and signature checks. The x86-64 Android 11 guest passed the [activity and service checks](ANDROID_PORT_2026-12-19.md#shared-application-and-resource-recovery-december-20), including catalog, rotation, touch, menu dismissal, input method, document provider, picker and MIDI. The retained activity released graphics after a simulated low-memory event and presented a new frame on resume. The selected tab and all sampled points matched the original panel.
* `HallJoy-Android.apk` SHA-256 `8a726ab88fe171cfd288bd80a0a4b61b2cc2bd467b04d99d905d457ca25423cc`, 24,203,834 bytes. The ARM64 and x86-64 library hashes are `c5e1c16aa58c3c046d4a91716f108ff47a3077989c4143ed903091797e658bde` and `60ae81ac4c8b0da471a356c9032cc3ed52d514175dc937e2873152e6c28bf199`. ARM64 runtime was not exercised. Use an exported profile backup before switching preview signing keys. The tester stays inside the application.

## Delivery checks

* SHIPPED_FILES passed on all seven linked images in the local working EXE, four Linux packages, universal ZIP and APK. The application bytes matched Cargo output, and each binary contained a single copy each of the regular and bold typefaces. The ordinary Windows checksums and bundled notices were verified. The Linux launcher and guest remain local. The public release was untouched.
* project_context passed with version 1.7.0.0. All seven artifact checksums above matched the local files, and the links to the current checks resolved. For the final changed files, keep `single-base-20261220/36-platforms-verified.zip` with its manifest, alongside the full pre-migration archive and change history.

## Background input and paused preview, December 25

The owner reported a stuck virtual stick with a wired K4 HE when a game
was foreground. The old Windows realtime_loop.cpp elevated input above
display pacing. In the shared application the dedicated reader and isolated
pad writer both ran at normal priority. The running 299938bb Windows image
had an output worker at base 8 and a display worker at 9. There was no
simultaneous trace of the reported freeze. Scheduling and stale output are
two possible contributors, pending the same physical game test.

Dedicated Windows input and pad delivery threads now request the original
priority and HighQoS locally. No process priority, timer resolution, HID
commands, curves or neutral timeouts were changed. Above the 8 ms queue age
threshold the consumer may remove interior samples of a monotonic motion
on one axis or trigger in the published batch. It never waits to batch,
crosses another pad or control command, or removes a button transition,
neutral sample, movement onset or extremum. The existing bounded overflow
stop remains. See the [timing fields](../development/SUPPORT_DIAGNOSTICS_CONTRACT.md#windows-background-input-timings-2026-12-25).

### Pause regression and scope of comparison

The December 9 archive shared-ui-20261209-122116.zip already has the
standalone pause row in HallJoyLinux/src/desktop.rs. In single-base-20261220
the baseline archive has both that row and the centered C++ PausePreview.
Archive 01-shared-window-windows-io.zip has the row in HallJoyApp. Windows
inherited the omission during the December 20 switch. Comparing ordinary
active tabs between two Rust builds could not catch this difference.

* The shared paused preview follows the reference housing, 440 by 96 logical
  pixels at most, centered independently of mouse width. It uses a 2.4 s
  amber pulse, translated title, detail and Resume. Short previews keep
  the action and omit the detail. The overlay consumes no row. Hit testing
  excludes the card and dropping there cancels a drag. Global settings
  restores the static amber Resume glow and Paused label.
* Scope of the code audit includes preview, pause actions, tester, profile
  file selection and support messages. The Rust snapshot still exposes a
  boolean pause with errors reported separately. It lacks the legacy card's
  explicit transition, failed-start and restart-required states. The tester
  shows transport rates and totals in place of some old mapped and active
  key counts. Profile import, export and game selection use a shared picker
  where the old app used Windows file dialogs. The Discord controls issue
  open/copy requests without the legacy per-action failure dialogs.
  These differences were recorded for review. Camera latency and SDK
  self-test controls were disabled in the old ordinary build too.
* Rollback inputs and SHA-256 manifests are in the local backup directory
  background-input-20261225. Use before.zip and the separate ui, panels
  and watchdog archives only after comparing the working file with its last
  recorded hash. Keep later user changes. The previous ordinary EXE hash was
  299938bb517c068aa1529b85af805639f490bb90556390219669246e9219cb2d.

### Windows validation, December 25

The first native run hit the two-minute aggregate private replay watchdog.
Allow ten minutes for serialized batches, retaining each script's own deadline
and two-worker cap. The first focused run caught an omitted onset after a
neutral report and the difference between an accepted priority request and
the priority read back under a restricted compiler job. Both were corrected.

The complete budgeted build_release.ps1 -RunNativeChecks run passed with
479 core and 156 application tests (2 and 8 ignored). The simulated worker
tests passed again outside the build job. Coverage includes delayed 8 and
80 ms queues, timer and cursor wrap, first movement after neutral, rapid
release, button edges, direction, triggers, other pads and attach/detach.
The in-memory pause card test checks centering, click, and unchanged cursor
for three sizes. Profile transactions, startup recovery, catalog, shared
source and binary checks passed. The ordinary 1.7.0.0 Windows binary was
replaced and restarted. SHA-256 383c3f36cf20468c499d7e5944770cdfad00679920faacd3a65bf18dc3230739, 18,899,968 bytes.
A read-only process snapshot after restart showed one base-10 thread
in each process, with display pacing below that level. Thread names were
unavailable. The owner's game, actual input-to-stick delay and visual
appearance remain unverified. Other platform packages were not rebuilt.
