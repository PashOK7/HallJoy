# HallJoy testing

Current workflow as of 2026-12-20. Run from HallJoy-main. Read
[active context](../current/OWNER_CONTEXT.md) and [build guide](BUILD_README.txt).
Scripts define current gates; old release-readiness records describe their candidates.

## One command for all checks

`command/Test.cmd` runs the checks of `BUILD.cmd` and continues after a failure. It does
not replace `HallJoy.exe`. The report with every failure is copied to the clipboard and
saved as `build/test-report.txt`. Full logs are in `build/test-logs/`.
`command/Test.cmd quick` runs the static audits and Rust tests only.
Both also run the network policy and, if `cargo-audit` is installed, compare every
lockfile with the RustSec list. See [Security review](SECURITY_REVIEW.md).

## Keyboard tester delivery

Before a tester EXE, follow [TESTER_BUILD_CONTRACT](TESTER_BUILD_CONTRACT.md).
The normal release wrapper validates registered end-to-end admission receipts on
the exact candidate, before installation, and records its hash. Metadata-only
variations must reach analog subscription/read; justified hard refusals must have
negative cases and ordinary-log reasons. See `tester_delivery_cases.json`.

## Shared scene in compiled targets

Use the Cargo depfiles from the same checkout immediately after building.
The following check is read-only and accepts any combination of the
Windows, Linux, macOS and Android binary depfiles.

```powershell
python tools/check_shared_app.py --windows build/obj/HallJoyWindows/x86_64-pc-windows-msvc/release/HallJoy.d --linux build/obj/HallJoyLinux/x86_64-unknown-linux-gnu/release/halljoy-linux.d
python -m unittest tools.tests.test_shared_app
```

The report counts unique Rust modules in each crate's src directory and
the lines in those files. Shared files can contain conditional code and
inline tests. Generated catalogs, dependencies, assets and build scripts
are outside this count. Use the runtime gates for behavioral parity.
A single platform checks the required modules without printing a sharing
ratio. The desktop must exclude the former Win32 surfaces and schedulers.
Those modules build with the optional win32-reference feature for the old
MSBuild host or as independent core test fixtures.

The shared test target has an ignored, off-screen measurement of the eight
tabs. Set HALLJOY_MEASURE_DIR to a path that does not exist in a private
scratch directory. From each OS build run the exact
`desktop::isolated::measure::measure_tabs` test with `--ignored --exact`.
Use the same window and profile fixture on both sides. The PPM files are
software samples of the egui meshes and masks. Compare the preview separately
from the body and keep the original RGB values.

The default fixture is English at 100%. For the compact K4 HE ANSI
fixture set `HALLJOY_MEASURE_SCENE=ru-mouse` for both runs. It keeps the
945 × 904 physical client, uses Russian at 150% and enables mouse buttons
and mouse-to-stick. Use a separate new output directory for each run.
Pass `--geometry` to compare both `geometry.tsv` files byte for byte. The columns are
page, control type, index, left, top, right and bottom in physical pixels.
Keyboard and mouse regions use preview coordinates. Tab coordinates are
relative to the client. This check is independent of the glyphs.
The geometry check also rejects partial tables, out-of-range indices and
duplicate IDs. For this fixture keys occupy indices 0 through 99, mouse
buttons 100 through 106 and tabs 0 through 6 with optional MIDI at 7.
It takes the preview/page split from the last tab edge on each page.

Use the [Rust frame comparator](../../tools/compare_desktop_frames.rs) to
check the same application on two builds. For example, on Windows use a
private build/obj directory with a fresh output name and the frame
directories from the measurement tests.

```powershell
python tools/build_cpu_budget.py --run rustc --edition 2024 -O tools/compare_desktop_frames.rs -o build/obj/compare_desktop_frames.exe
build/obj/compare_desktop_frames.exe build/obj/frames-win-old build/obj/frames-win-new --exact
build/obj/compare_desktop_frames.exe build/obj/frames-win-new build/obj/frames-linux --geometry
build/obj/compare_desktop_frames.exe build/obj/ru-win build/obj/ru-linux --mouse-labels
```

Use `--mouse-labels` for two `ru-mouse` directories. This includes the geometry
check. It requires visible, inset lettering in all 56 button regions across
the eight pages and allows a one-pixel difference in each text edge. The
first three buttons must have bright text in the upper half of the rightmost third
where the final B is present in LMB, RMB and MMB. This catches a low ellipsis
of the same width. This fixture uses the top left of the client as the
preview origin. The separate `mouse_buttons_resize_with_complete_labels`
test compares complete alpha masks at 20 control sizes.

The comparator expects eight raw 945 × 904 P6 frames. Without a geometry or label check
it uses y=328 for the original English fixture and accepts older captures.
It reports changed pixels, pixels with an absolute difference
over ten in any channel and mean absolute channel error. A missing file,
wrong dimensions, truncated input or extra bytes fail the run. `--exact`
requires identical pixels for the same font on the same host. A comparison
across fonts is descriptive. Check the baseline and positions separately.
The font handoff test simulates the system font arriving ahead of regional
discovery. Captions and icons must stay on the fallback until the keyboard
atlas has actually changed. The support notice layout check runs before
and after installing the faces. On Windows the weight check uses the
installed Light, Semilight, Semibold and Black faces when available.
The font tests exercise the initial atlas, fallback repertoire and 348
native-versus-substitute placements on a Windows machine with Segoe UI.
The source checks require both font assets, verify the upstream hashes
and license text, then count each original font once in each single-ABI
image. An atlas and a mask renderer can otherwise link duplicate byte arrays
even when Cargo reports only one dependency path for the file.

The normal application tests include changed_atlas_during_motion and
page_cache_survives_frames_and_expires_with_the_atlas. The former swaps
font definitions mid-transition with a connected keyboard fixture in
Japanese. It requires the old rows to differ from a fresh layout, then
compares every visible text run in the current page with that fresh layout.
The latter changes the atlas capacity while retaining the same DPI. Both
check that the page cache follows changes to texture storage.

For motion, check the desktop executable with `--halljoy-test-rust-ui` and require both
`HALLJOY_PAGE_TRANSITION=PASS hz=60,240` and `HALLJOY_UI=PASS`.
The opt-in Windows test `desktop::window::pixels::window_tab_pixels` uses
a hidden D3D11 buffer with WARP and the installed graphics driver. On
Linux, `private_egl_tab_shutter` exercises both GL and GLES and
`private_egl_legacy_shutter` exercises GLES 2.0 with
`MESA_GLES_VERSION_OVERRIDE=2.0`. Use a private surfaceless EGL driver.
Run only the matching ignored tests with `--nocapture --test-threads=1`.
Compiler commands on Windows go through `tools/build_cpu_budget.py --run`.

For each renderer require three `TAB_PIXELS=PASS` records. The test clicks
the Keyboard tab and renders the 100 ms midpoint with and without the
actual callback at 60, 144 and 240 Hz and scales 1, 1.25 and 1.5. Both
passes use the same resources and draw list. A direct Gaussian calculation
predicts the motion across high-contrast detail. At least 90% of these
samples must change and the total absolute prediction error must stay
below 12% of the predicted change. Every pixel outside the moving page
must be identical. The older step-pattern tests remain independent.
Offscreen results do not establish live compositor timing on a monitor.

The optional Linux dummy USB runner also accepts `--model MAD68Dual`.
Its initramfs must launch the actual executable by its regular interpreter
path. Running it through the dynamic loader as a program would change
`current_exe()` for the recovery process. The guest verifies map reads,
intermediate axis levels and a single typing restore on both orderly and
abrupt exit. It requires the complete control/stream pair. Never run the
guest's PID 1 script on the host.

## Ordinary source change

Use the combined command with the exact-input test cache enabled.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File ./tools/build_release.ps1 -RunNativeChecks
```

Windows, Linux and macOS compile the same Rust desktop entry. Android shares
the scene from NativeActivity. The combined command runs the isolated reference
profile simulator, Rust core and desktop suites, then validates the staged
Windows image with required receipts. The file, product and shared versions
must match. Tests run without opening the interactive profile.

The image check `--halljoy-test-rust-ui` clicks an adjacent tab at 60 and
240 Hz. It checks the viewport clip, blur through the moving frames and the
sharp endpoint. Windows also checks actual filter weights. The separate
D3D11 and EGL pixel tests require their documented GPU environments.
See [shared application evidence](../current/SHARED_APP_2026-12-20.md).

The combined command executes the shared support diagnostics gate in the native
run, ahead of the Release compile. The wrapper without -RunNativeChecks runs the
standalone support diagnostics gate. For native-only work use
`python tools/run_native_backend_checks.py --require-compiler`.

Never `HALLJOY_NO_TEST_CACHE=1`; do not repeat PASS without a relevant change.
`research_reference_checks.py --record` only follows a changed pinned source.
Full dependency rebuilds use BUILD.cmd, which already runs the unified gate;
do not duplicate the full and incremental workflows merely to repeat checks.

For Windows MinGW g++ tests linking settings.cpp, keep -latomic after the
sources. MouseSpeedCurve uses atomic loads and stores that require this library.
The MSVC application does not acquire a new runtime dependency.
The MinGW UI font test uses ui_font_windows.exe.manifest alongside the
temporary executable to load Common Controls v6, matching app_deps.cpp.
This is required for the named GetWindowSubclass import.

The process supervisor fixture requests a planned stop when the parent probe
observes child readiness. Keep the separate pre-signalled stop, startup timeout
and forced termination scenarios independent of this trigger.

The native runner validates static contracts and portable C++ behavior. The release
wrapper builds a complete candidate and runs linked-image, legal-resource,
production-profile/layout and startup recovery checks before installation.
The incremental wrapper runs exact-image checks first, then the isolated
profile simulator. Tester cases run one at a time in contract order.
Both gates must succeed before publishing.
Read CANDIDATE_GATE, PROFILE_GATE and POST_BUILD_GATES wall times in build logs. It
enforces the independent full native catalog and Supported layouts. The publisher
closes/restores only the exact installed app when necessary:
[build lifecycle](../current/BUILD_LIFECYCLE_2026-09-27.md).
For source-only investigations, --static-only is available; it does not replace
compilation of changed C++. Keep diagnostics isolated from real user profiles.

## Documentation and workflow checks

`python tools/project_context.py --check` checks active local links, required
entry points and bounded startup context without launching HallJoy.
`--topic` selects the source map; `--search` locates historical decisions;
`--hash-exe` reads the actual delivery hash. Local release state is not a live
GitHub assertion. Workflow regressions:

```powershell
python -m unittest discover -s tools/tests -p test_project_context.py
python -m unittest discover -s tools/tests -p test_support_promotion.py
python src/HallJoyProject/tests/s20_build_docs_static_audit.py
```

These checks do not establish app behavior or skip mandatory source checks.

## Required regression coverage

[Historical-loss audit](../current/LOST_FIXES_AUDIT_2026-11-17.md) records the
review of retained snapshots. `regression_contracts.json` is an independent,
explicit ledger of required test registrations, profile receipts and minimum
exact-image family cases. It is not generated from the suite it protects.

`python tools/check_regression_contracts.py` checks the source registrations
before the ordinary build. The native runner discovers the static audit and its
negative-fixture tests. The profile wrapper also passes its actual result file
with `--profile-evidence`: test source presence cannot substitute for execution.
Existing behavioral tests and exact-image checks remain authoritative; this
small file-only guard adds no compiler pass or hardware access. Intentional
replacements must update the ledger with documented equivalent coverage.

## Targeted regression evidence

- [Input lifecycle](../current/INPUT_LIFECYCLE_REVIEW_2026-09-20.md): join producers
  before shared-state reset on Pause / failed Resume.
- [Profiles](../current/PROFILE_PERSISTENCE_REVIEW_2026-09-20.md): isolated save,
  migration, concurrency, interrupted files and startup recovery.
- [Automatic layout](../current/AUTOMATIC_LAYOUT_REVIEW_2026-09-20.md): coherent
  evidence, ambiguity, hotplug and manual isolation; inspect newer model fixes.
- [Diagnostics](SUPPORT_DIAGNOSTICS_CONTRACT.md): telemetry coverage, writer policy
  and scoped capture/trace exceptions.
- [Support sync](SUPPORT_STATUS_SYNC.md): live Sheet, full yellow reconciliation,
  Supported coverage, structure and base/effective colors.

Narrow checks include tools/generate_attackshark_family.py --check and the existing
protocol tests. Choose checks for a concrete failure hypothesis. No speculative
long soak is required.

## Hardware and visual limits

Software PASS is not USB timing, every firmware revision, sensor resolution or
gameplay proof. The owner evaluates visual behavior; the agent checks code and
automated behavior, not visual runs. Tester feedback and emulation are separate
evidence. Record model/transport/firmware limits in
[SUPPORTED_HARDWARE](../SUPPORTED_HARDWARE.md). Physical testing per model is not an
automatic Supported gate when protocol and implementation are established. Do not
invent testing or promote unresolved paths based on a suite alone.
Do not infer a blanket ATTACK SHARK freeze from a superseded September guide;
read exact current model records and owner decisions.
Continuous logging is optional; required incidents still log when OFF. Limited/
unstable banners do not themselves force logs. Tester flow: one ordinary EXE,
HallJoy.log / Open log.

## CI, publication and history

.github/workflows/native-backend-checks.yml runs automatic checks on Windows
for push/PR. Its production build job is manual workflow_dispatch. Release tooling
runs one local suite/build; CI supplies clean-checkout checks. Local builds are not
publication authorization. Check publication inputs in the cleaned Git checkout,
not the extracted workspace.
[Historical guide](../archive/TESTING_BEFORE_2026-09-20.md) retains older qualification
and soak evidence. Those dates/targets are not additional release gates.


Windows build resource limits (2026-12-17)
------------------------------------------
Independent Windows build trees take turns. Each job has a 25% CPU cap,
BelowNormal priority and a 6 GiB total commit limit shared by descendants.
At the limit allocations can fail and stop the build. Do not retry uncapped.
The limit covers committed memory in the job, not total system RAM or disk I/O.
MSVC and the Windows native runner use at most two parallel compiler workers.
The wrapper sets Cargo, Rust test and Rayon worker counts to two or preserves one.
At normal wrapper exit BUILD_MEMORY reports peak_commit_mib for the entire job,
including children that already exited. The publisher runs outside the job.
Covered entry points include BUILD.cmd/full build, ordinary
build_release.ps1, profile simulator, Rust working build and run_native_backend_checks.py.
The wrapper joins before starting a compiler; children inherit the same job, so
nested entries do not multiply caps. A retained job handle preserves the limit
after the helper exits. An unavailable limit fails explicitly before compiling.
MSBuild node reuse is disabled for these wrapped invocations. The build publisher
and its restored ordinary HallJoy process stay outside the compiler job. Other
programs can still contribute additional CPU load. Query/readback tests cover
child/grandchild inheritance, repeated join, priority, arguments and exit codes.
See tools/build_cpu_budget.py and build_cpu_budget.ps1; no extra install required.

## Windows resource incident, 2026-12-17

The owner observed a 32/32 GB system RAM peak. The previous job allowed 90%
CPU and had no job commit limit. The earlier run did not record its peak.
No per-process attribution can be made from that graph. After the change,
the three focused budget tests verified live kernel limits, inheritance,
peak reporting, serialization, failure handling and exit codes. The two
PowerShell gate launchers were exercised with tiny stand-ins. No stress
test or complete rebuild was run under the new limits.

Separate exit crash observed in Windows Application Error and a dump for
the candidate running --halljoy-test-rust-ui. GDI32.dll access violation
0xc0000005 during Rust TLS destruction, return RVA 0x90c2c after SelectObject
in Surface::drop (windows_ui_surface.rs). The linked gate reported success.
An earlier installed image showed the same stack. This does not establish
memory exhaustion as the cause. Check teardown and Windows events as well as
the test result on the next verified build.

## Windows GDI cleanup, 2026-12-17

The 1.7.0.0 dump for the previous EXE (SHA-256 prefix f04414fbb7a5)
has exception 0xC0000005 in GDI32+0x26cc. The image's call at 0x90c26
targets SelectObject, followed by DeleteObject. Symbols identify the Rust
TLS destructor list and process exit. Do not rely on TLS destructors to
release Windows drawing resources during DLL_PROCESS_DETACH.

The scope guard in wWinMain releases the UI thread's compositor pool,
icon and graph surfaces before returning to the CRT, including early exits
from headless checks. Empty caches create no DCs. Outstanding saved DCs
are restored before selecting the original bitmap and freeing each DIB/DC.
The Rust UI check counts GDI resources on two allocation/release cycles,
including an unfinished paint, double release, empty caches and reuse.
GetObjectType on a stale handle was unreliable even after successful
DeleteObject/DeleteDC, so the check uses GetGuiResources and cache state.

Verified local EXE 1.7.0.0 SHA-256
`4d87fda0268b5caa43fc1a8b4f8602b271db8df830e5e56d9c2b2b9f54ce3859`.
Native checks passed. The first candidate was rejected by the stale-handle
test. After replacing that check, 47 linked checks, 50 tester cases, profile
transactions and 19 recovery scenarios plus repeated startup passed.
The installed path has RUNASADMIN. The same bytes at the candidate path
were run under a debugger to process exit with --halljoy-test-rust-ui
twice, --halljoy-test-rust-resize and --halljoy-test-rust-page-cache.
All four exited zero with no access violation or other unexpected exception.
No new HallJoy Application events 1000/1001 or dumps during verification.
No manual or elevated interactive window test. Local evidence lives in
`.local/research/gdi-exit-20261217/`. Maximum observed job commit across
these builds was 5878 MiB for the profile gate, below the 6144 MiB limit.
