HALLJOY - WINDOWS X64 BUILD
==========================
Current workflow as of 2026-12-20. The application version comes from
src/HallJoyApp/VERSION. The reference version.h must match it.
Run from HallJoy-main, not from the outer session folder.
Windows x64 is the supported target.

Requirements
------------
Visual Studio 2022 C++ x64 tools / MSBuild, LLVM clang++ for portable checks,
Rust with Cargo and the x86_64-pc-windows-msvc target, Git, PowerShell 5.1 or later and Python. Local Python 3.10.9 is the verified
existing environment; hosted Windows CI selects Python 3.12. Firmware research
has separate environment locks. Do not replace a working runtime or install
global packages merely to match an old guide.

Read-only entry: python tools/project_context.py --check

Ordinary source change - each once, with the test cache enabled:
  powershell -NoProfile -ExecutionPolicy Bypass -File .\tools\build_release.ps1 -RunNativeChecks
Never HALLJOY_NO_TEST_CACHE=1; do not repeat PASS without a relevant change.

Compatibility alias for the incremental build without the native suite
  powershell -NoProfile -File tools/build_rust_mapping.ps1
Start build/HallJoy.exe, a copy of build/bin/Release/x64/HallJoy.exe. Both entries use
src/HallJoyWindows/Cargo.toml, the shared src/HallJoyApp/src/main.rs and
src/HallJoyRust. Cargo builds the intermediate executable in
build/obj/HallJoyWindows/x86_64-pc-windows-msvc/release. Only HallJoy.exe
is staged in build/obj/ReleaseCandidate/x64. The publisher checks the
candidate and installed hashes before replacing the working image.
The working, ordinary, and package entry points require native HID input.
Image checks verify the absence of the UAP DLL and the presence of the
ViGEm installer, embedded licenses and license viewer.
Windows 1.7 includes MIDI with output off in new profiles. The ordinary and
working builds use test_rust_image.ps1 for exact-image checks, including WinMM
imports and the MIDI replay. The isolated profile simulator also links Rust
to exercise numeric entry and verifies a MIDI-only profile with zero pads.
See RUST_MIGRATION_PLAN.md.
research_reference_checks.py --record only follows a changed pinned source.

For a memory-constrained Windows build, set $env:_CL_ = '/MP2' in a
dedicated PowerShell process before running the build script. This limits
MSVC to two translation units at a time even when MSBuild uses /m. One
coordinator and two workers can appear as three cl.exe processes. Close
the shell when done. Do not set a machine-wide environment variable.
The shared CPU job and the release checks still apply.

Optional Windows setup package (separate from normal portable builds):
  powershell -NoProfile -ExecutionPolicy Bypass -File tools/build_windows_installer.ps1 -CheckOnly
  powershell -NoProfile -ExecutionPolicy Bypass -File tools/build_windows_installer.ps1
Only optional packaging requires NSIS3. It reads the existing verified ordinary
EXE and creates a new build/packages directory; it does not replace or launch it.
See WINDOWS_INSTALLER.md. BUILD.cmd remains application-only.
Incremental builds discover Python3.10+ x64 without making Clang mandatory for
an existing MSVC + supported portable compiler environment.
The Python native/diagnostic gates also discover x64 Clang through Visual Studio's
vswhere, including Community and custom installation paths, when CXX and PATH
provide no compiler. Explicit CXX and PATH compilers retain priority.
The Windows SDK and MSVC provide the linker and resource tools. The independent
profile simulator also uses MSBuild and the legacy reference application.
The working Windows desktop uses the same Rust scene as the other platforms.
The MSBuild source-encoding target uses the discovered python on PATH; a separate
py.exe launcher is not required for installed uv-managed Python interpreters.
Discovery regression: python -m unittest discover -s tools/tests -p test_compiler_discovery.py
Full BUILD.cmd initializes that same environment before its first Python command.
It uses the discovered x64 Clang for native checks unless CXX is explicitly set. This keeps the full build's test
executables on the same Windows toolchain as CI. The normal double-click build
does not require changing Windows App execution aliases or the permanent PATH.
Read-only Python/Clang discovery: BUILD.cmd -CheckOnly
This command ends after FULL_BUILD_ENVIRONMENT=PASS. It performs environment discovery only.
Explicit interpreter: BUILD.cmd -PythonPath "C:\path with spaces\python.exe"
Full-entry regression: powershell -NoProfile -File tools/test_full_build_environment.ps1

Full dependency rebuild, when needed:
  BUILD.cmd
Equivalent:
  powershell -NoProfile -ExecutionPolicy Bypass -File .\tools\build.ps1
The full entry already runs unified checks. Do not run both workflows just
to repeat validation.
The full and incremental entries build the shared Rust desktop and stage
the EXE before replacement. The combined command runs Rust core and application
tests and the isolated reference simulator. The staged executable is checked
again for real startup, persistence, CLI receipts and tab motion.

Output and replacement
----------------------
  build\bin\Release\x64\HallJoy.exe

Candidates stage in build\obj\ReleaseCandidate\x64. The installed app stays open
through compilation and checks. The shared publisher closes only the exact target,
atomically replaces it and restores it if previously running. Failed/unchanged
candidates do not close it. Closing HallJoy is authorized; elevated handling is
in AGENTS.md. Do not create other delivery folders to avoid a locked EXE.
Preserve profiles and unknown files. See the build/replacement lifecycle in
  docs/current/BUILD_REPLACEMENT_LIFECYCLE_2026-09-19.md
  docs/current/BUILD_LIFECYCLE_2026-09-27.md

Validation
----------
Current scripts are authoritative. build_release.ps1 checks dependencies,
identities, notices and diagnostics; builds the complete ordinary native catalog;
runs linked-image self-tests, embedded-license checks and production-linked
profile/layout/startup recovery tests before replacement. Independent full-catalog
and Supported-layout gates are mandatory. These checks are not hardware tests,
driver installation or visual acceptance.
ViGEmBus 1.22.0 is embedded and verified; installation requires user action.
Native HID backends read analog depth directly.
The reference Debug|x64 simulator retains the compatible static release CRT.
The full build also updates package/license/checksum sidecars. Incremental EXE
replacement alone does not prove old sidecar hashes were refreshed.

Logging
-------
Ordinary builds support optional continuous logging (off by default), plus required
crash/missing-source/recognized-failure reports even when it is off. Limited or
unstable warnings do not themselves authorize forced logging. Tester delivery:
one ordinary EXE, one normal HallJoy.log through Open log.

Release and CI
--------------
Publication needs owner authorization. Write docs/releases/RELEASE_NOTES_v<version>.md:
  python tools/release.py <version> "v<version>: title" --publish
The command uses a fresh cleaned-main clone, publication/private-data checks,
one native suite/build, packaging and server-side asset hashes. Without --publish
it still prepares/builds local files, but does not push. Do not initialize Git
in this extracted workspace or push a stale mirror.
GitHub checks run on Windows for push/PR; the separate production build job is
manual workflow_dispatch. CI is the clean-checkout run; do not duplicate it locally.
See docs/development/TESTING.md and current OWNER_CONTEXT before delivery.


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
nested entries do not multiply caps. Independent entries wait for the slot,
because Windows cannot nest one job beneath two unrelated launcher jobs.
A private inherited job name keeps nested callers in the same tree.
A retained job handle preserves the limit
after the helper exits. An unavailable limit fails explicitly before compiling.
MSBuild node reuse is disabled for these wrapped invocations. The build publisher
and its restored ordinary HallJoy process stay outside the compiler job. Other
programs can still contribute additional CPU load. Query/readback tests cover
child/grandchild inheritance, repeated join, priority, arguments and exit codes.
The native runner executes the independent-tree queue probe before acquiring its
own compiler slot. That probe skips nested execution beneath an active owner;
otherwise it would wait on the runner that is waiting for the probe to finish.
See tools/build_cpu_budget.py and build_cpu_budget.ps1; no extra install required.

2026-11-17: independent-tree CPU-budget regression uses a unique test-only mutex
name while exercising the same kernel lock/job code. This prevents a concurrent
real build from overtaking the second fixture and causing its ten-second timeout.
The production mutex stays Local\HallJoy.CompilerTree90.v2, with no CLI/environment
override. The name retains the historical 90 suffix for mutual exclusion.
The fixture workers only
print/wait. Native/build entry points need no manual ordering workaround.
