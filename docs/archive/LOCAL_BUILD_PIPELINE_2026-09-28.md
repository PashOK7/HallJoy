> Historical record restored on 2026-11-17. Its commands and flags are superseded.
> Use [current build guide](../development/BUILD_README.txt) and
> [current testing workflow](../development/TESTING.md). Do not restore the old
> shortcuts that bypass the mandatory ordinary checks. Original text follows.

# Local tester build pipeline — 2026-09-28

The owner reported that a small Pause shortcut change took far too long to
deliver. The previous run repeated the entire portable test suite (429 s),
the Release gate (177 s), and a simulator build in a fresh output directory
(159 s). It also used the profile test role with missing flags twice. Those
steps were launched manually and serially, with no single success summary.

## One command for an ordinary local EXE

Run `tools/build_local_test.ps1 -Area PauseHotkeys` for Pause/Resume changes.
It runs the two relevant native tests, a dedicated production-linked
private-desktop Pause/Resume UI/settings test, and `tools/build_release.ps1`.
The ordinary builder still
checks the exact-image full catalog, linked self-tests, licenses and the
diagnostic contract before replacing `build/bin/Release/x64/HallJoy.exe`.
`-Area General` runs the ordinary builder; `-UiChecks` adds the broad profile
UI/settings test when that area changed. `-FullChecks` is the broad source,
profile and uncached diagnostic pass
for publication readiness, not the default for each owner test iteration.

The profile test script now invokes the actual simulator role with
`--halljoy-test-layout-storage`, `--profile-storage-verify` and
`--halljoy-test-forbid-backend-init`. It uses its stable MSBuild output
directory so incremental compilation can reuse objects and linker state.
Its `-Quick` mode stops after the production UI/settings transaction tests;
catalog and recovery checks remain in the full mode.
The dedicated Pause test uses `--pause-shortcut-verify` in the same stable
simulator output. It checks the actual controls, modifier labels, distinct
chords on one main key and persisted window value. It does not run the unrelated
tray, telemetry, catalog or recovery cases. A repeated broad profile run did
fail early on a tray lifecycle check while the isolated Pause test passed;
that failure is retained as separate evidence, not treated as a Pause failure.

The diagnostic gate always reruns its short static audits. For local builds
only, `-ReuseDiagnosticEvidence` allows the expensive native test results to
be reused when the compiler and a conservative byte hash of their source,
transitive local includes and third-party headers are unchanged. A change to
an unrelated Pause header does not invalidate the writer/session tests. A mismatch
reruns the complete native diagnostic gate before updating the cache. Standard
`tools/build_release.ps1` without this switch runs the full gate, as does the
wrapper's `-FullChecks` mode. Cache state is local under `build/obj/` and is
never a publication input.

## Measured result and limits

The first diagnostic cache fill took 128 s; the dependency-aware revision
required one new full pass of 129 s. The unchanged gate then took about 1 s
while retaining static audits. The fixed broad profile quick mode took 13 s;
the isolated Pause test passed after a 17 s incremental simulator rebuild.
A complete local cycle after changed C++ sources took 30 s: targeted tests 4 s,
isolated UI 2 s, Release build and image checks 24 s. After a further Pause UI test
change, the cycle took 36 s (4 + 12 + 19 s); its EXE SHA256 was
`265287F3DFAE9AE6F2A32494BC95A3C38F3EF8588CC5743205A76434713435F1`.
The next unchanged-source cycle took 16 s.
These timings describe this machine and source state; changed dependencies may
force a full gate. The wrapper records detailed output in `.local/build-logs/`
and prints only stage times, result, EXE path and hash.

This changes tooling and isolated simulator tests only. No physical UI or keyboard result is inferred and
no support status changes. GitHub publication remains pending the owner's
test of the EXE.
