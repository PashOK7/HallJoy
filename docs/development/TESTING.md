# HallJoy testing

Current workflow: 2026-10-31. Run from HallJoy-main. Read
[active context](../current/OWNER_CONTEXT.md) and [build guide](BUILD_README.txt).
Scripts define current gates; old release-readiness records describe their candidates.

## Keyboard tester delivery

Before a tester EXE, follow [TESTER_BUILD_CONTRACT](TESTER_BUILD_CONTRACT.md).
The normal release wrapper validates registered end-to-end admission receipts on
the exact candidate, before installation, and records its hash. Metadata-only
variations must reach analog subscription/read; justified hard refusals must have
negative cases and ordinary-log reasons. See `tester_delivery_cases.json`.

## Ordinary source change

Use the combined command with the exact-input test cache enabled.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File ./tools/build_release.ps1 -RunNativeChecks
```

The combined command executes the shared support diagnostics gate in the native
run, ahead of the Release compile. The wrapper without -RunNativeChecks runs the
standalone support diagnostics gate. For native-only work use
`python tools/run_native_backend_checks.py --require-compiler`.

Never `HALLJOY_NO_TEST_CACHE=1`; do not repeat PASS without a relevant change.
`research_reference_checks.py --record` only follows a changed pinned source.
Full dependency rebuilds use BUILD.cmd, which already runs the unified gate;
do not duplicate the full and incremental workflows merely to repeat checks.

The native runner validates static contracts and portable C++ behavior. The release
wrapper builds a complete candidate and runs linked-image, legal-resource,
production-profile/layout and startup recovery checks before installation.
The exact-image checks overlap the isolated profile simulator gate. The tester
runner uses up to three isolated processes in the incremental wrapper and keeps
all receipts in contract order. Both gates must succeed before publishing.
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


Windows CPU budget (2026-11-16)
------------------------------
Compiler trees and the native test runner share one Windows job with a90% CPU
hard cap and BelowNormal priority. Entry points: BUILD.cmd/full build, ordinary
build_release.ps1, profile simulator, Rust working build and run_native_backend_checks.py.
The wrapper joins before starting a compiler; children inherit the same job, so
nested entries do not multiply caps. A retained job handle preserves the limit
after the helper exits. An unavailable limit fails explicitly before compiling.
MSBuild node reuse is disabled for these wrapped invocations. The build publisher
and its restored ordinary HallJoy process stay outside the compiler job. Other
programs can still contribute additional CPU load. Query/readback tests cover
child/grandchild inheritance, repeated join, priority, arguments and exit codes.
See tools/build_cpu_budget.py and build_cpu_budget.ps1; no extra install required.
