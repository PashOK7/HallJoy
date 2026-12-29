# HallJoy task completion rules

## Keyboard questions and outside contributions

For a keyboard gamepad mod or new device, read the
[compatibility and agent guide](docs/KEYBOARD_SUPPORT.md) and
[contribution rules](.github/CONTRIBUTING.md). Check the exact revision,
connection mode and released support. Direct unresolved model requests to
[Discord](https://discord.gg/X5QsZJdN5a). With permission, coding agents can
implement and test one focused Rust change, then submit a PR or share a
concrete protocol report. Outside contributors must leave official Sheet
edits, support promotion, publication and release decisions to the owner.
The owner-workspace permissions below do not transfer to contributors.

## MIDI product scope (owner decision, 2026-11-08)

HallJoy remains gamepad-first: fresh defaults enable one gamepad and disable MIDI.
The user may explicitly enable MIDI and disable the last pad; restore saved choices.
MIDI is niche: disabled MIDI must add no MIDI worker/port polling/history/full-table
work to normal gameplay. Read docs/development/MIDI_ROADMAP.md before MIDI work.
It plans through the complete controller, including advanced optional features;
v1 alone is not final completion. Keep advanced costs and dependencies opt-in.

## Mandatory tester delivery contract (owner decision, 2026-11-08)

Before changing keyboard admission or delivering a tester EXE, read
[TESTER_BUILD_CONTRACT](docs/development/TESTER_BUILD_CONTRACT.md). List every
pre-analog refusal and prove its necessity. Metadata differences, remaps, extra
slots, unbound/duplicate assignments and arbitrary counts cannot block a safe
analog attempt merely because an ideal fixture differs. Preserve identity and
transport safety. Add realistic positive and justified negative cases through the
production subscription/sample/release/cleanup path, register the investigated
family in tester_delivery_cases.json, and pass check_tester_delivery.py on the
exact ordinary EXE. Every refusal must record its stage and concrete reason in
HallJoy.log. A parser PASS on a perfect synthetic map is insufficient.


Read `docs/current/OWNER_CONTEXT.md`, then `docs/README.md` and relevant current
documents before work. Parent AGENTS.md instructions continue to apply.

## Mandatory support-status synchronization

Whenever support changes, tester feedback changes a support conclusion, a
restriction is removed, or a release declares keyboard support, follow
`docs/development/SUPPORT_STATUS_SYNC.md` in the same task.

Do not finish after editing only code or README. Reconcile the exact affected
models with docs/SUPPORTED_HARDWARE.md and the live Google Sheet, read back Sheet
values/validation/colors, and record the result in current documentation.
Before publishing a release, check every support change since the prior release.
The owner has authorized these corresponding Sheet status updates; do not ask
again. If Sheet access fails, explicitly retain and report a pending sync item.
No physical test per model is required solely to award Supported when the known
protocol and implemented compatibility are established. Do not invent testing.

## Rust protocol migration (owner decision, 2026-12-02)

Carry forward every existing Supported status, including its scope, labels,
layouts and restrictions. Qualify the replacement per protocol and distinct
transport or firmware variant using existing evidence and parity tests. A
working Rust build tries every migrated route by default. Software parity and
existing evidence qualify it for default use without a new hardware test or
a local enable marker. Live HID proof still decides interface ownership.
The owner retired the UAP runtime on 2026-12-02. Working builds and release
packaging require native HID input without UAP. Preserve confirmed support
scope and qualify any missing revision in its native handler. The Linux port
moves an entire protocol/transport and reuses the shared model catalog,
layouts and support scope. A Supported model on a migrated route inherits that
status on Linux. Use saved reports and transport tests for parity. Physical
checks are optional and representative of the platform path. See the
[Rust migration plan](docs/development/RUST_MIGRATION_PLAN.md#удаление-uap-из-сборок).

Start HallJoy from `build/HallJoy.exe`. Every successful build replaces it with
the verified `build/bin/Release/x64/HallJoy.exe`, which the release scripts read.
`tools/build_rust_mapping.ps1` builds and checks a candidate in `build/obj`
while HallJoy stays open. The shared publisher closes the working copy only
for atomic replacement and restores the previous window when it was open.
Keep rollback copies in backups.

## Rust UI migration (owner decision, 2026-12-03)

Preserve the original HallJoy design, layout, and functions when moving the UI
to Rust. Change the appearance only to fix a specific visual defect. The
ordinary working build opens the full application. Keep prototype windows in
isolated checks and use `--legacy-ui` to compare with the previous rendering path.
Windows, Linux and future platforms use the same Rust implementations for UI
composition, drawing commands, control states and input behavior. Use the
original HallJoy window as the reference for geometry, styles and interaction.
Platform adapters own native window, display, input delivery and OS integration.
See [UI architecture](docs/development/CUSTOM_UI_ARCHITECTURE.md).

## Repository organization

Keep versioned patch notes in `docs/releases/`, detailed compatibility in
`docs/SUPPORTED_HARDWARE.md`, commercial terms in `docs/legal/`, and contribution
guidance in `.github/CONTRIBUTING.md`. Read `docs/current/PROJECT_LAYOUT.md` before
adding root files. Keep correspondence marked local-only out of publication.

## Firmware analysis decisions

Before proposing a firmware protocol integration, follow
`docs/development/FIRMWARE_BEHAVIOR_REVIEW.md`. Separate execution PASS from
suitability; surface typing loss, state changes and unknowns. Compare alternatives
and retain the best reviewed limited analog path with explicit restrictions when
no unrestricted path is established. Do not infer exhaustive absence from bounded
emulation. Do not use the retired MAD68 diagnostic directory for new builds.

## Official HallJoy updates (owner decision, 2026-12-28)

Only PashOK7/HallJoy releases may supply official HallJoy updates. Never
query a fork, third-party mirror or alternate feed for updates, even as a
fallback. Exclude the entire updater from PR #24 on every platform, including
when porting individual features. Future in-app updates must verify the
owner's signature before running or installing a download. The owner alone
controls the private signing key. Obtain separate, explicit owner approval
before changing update or release publication mechanisms. Routine permission
to publish a version does not authorize changing those mechanisms.
See [official update policy](docs/releases/README.md#official-update-policy).

## Distribution provenance

Before publishing vendor firmware, captured configurator code or vendor artwork,
record the source-specific redistribution permission. A public download URL and
HallJoy's root license are not such permission. Keep unclear acquisitions local.
Consult `docs/legal/DISTRIBUTION_AUDIT_2026-09-27.md` for unresolved published
materials and runtime notices. Preserve original third-party attribution; never
claim exclusive ownership or royalty clearance merely from a scanner result.

## Publication after the 2026-09-27 history cleanup

Vendor firmware/configurator/art/manual/copied-code files with unestablished
redistribution rights remain local. Run tools/check_publication_inputs.py against
the publication Git index before every push; adding a source-specific permission
record requires review, not just a download URL or the root project license.
Old local mirrors/backups contain removed history. Base future publication on
the cleaned remote main; never force-push stale mirrors or reintroduce old tags.
Preserve existing release asset IDs and download counters; do not delete/reupload
historical EXEs for source-history or legal-document cleanup.

## Tester delivery and diagnostics (owner decision, 2026-09-27)

Use HallJoy's normal workflow for tester investigations: deliver one HallJoy.exe;
collect the result in the existing HallJoy.log, accessible through Open log.
Do not require archives, CMD/PowerShell/Python scripts, command-line flags,
separate research exports, or manual assembly of diagnostic files from testers.
Integrate device-specific diagnostics into HallJoy's bounded background work and
existing log writer. Keep normal privacy/performance/lifecycle and logging rules;
this does not authorize forced logging for instability or limited-support banners.
Local agent research tools/artifacts remain allowed; they are not a tester workflow.
See docs/development/SUPPORT_DIAGNOSTICS_CONTRACT.md.


## Portable application; optional installer (owner decision, 2026-11-15)

HallJoy must remain runnable as a standalone EXE without installation. Ordinary
BUILD.cmd/build_release.ps1 produce build/bin/Release/x64/HallJoy.exe and must not
require NSIS or package setup. Installer packaging is an explicit separate command
using an existing verified EXE; preserve the ordinary EXE and previous packages
on failure. The full build also tries to write `build/HallJoy-setup.exe` from the
same EXE and only warns if NSIS is missing.
Uninstall must offer deletion of settings, profiles, logs, dumps and cached data
through an unchecked-by-default checkbox; silent deletion requires explicit opt-in.
See docs/development/WINDOWS_INSTALLER.md.

## Complete ordinary builds (owner decision, 2026-09-27)

Every delivered ordinary HallJoy.exe must retain all approved functionality,
including MAD68 V2 Dual limited stock analog with its red warning and no forced
logging, alongside the bounded Alumix104 investigation. Do not leave retained
implementations behind trial-only compile flags when delivering newer features.
Use tools/build_release.ps1 and its exact-image --halljoy-require-full-catalog
check. Keep the independent expected catalog explicit; do not generate the test
expectation from the same conditional manifest it must validate. New protocol
admissions must update this expectation; deliberate exclusions need an explicit
owner decision. Local builds are not GitHub publication authorization.

## Release numbering (owner decision, 2026-12-17)

Follow the [versioning and roadmap](docs/releases/README.md#versioning-and-roadmap).
Keep the current version until release preparation. Use 1.7.x for cumulative
keyboard additions and targeted fixes. Plan 1.8 for Linux delivery and 1.9
for performance and size improvements with full functionality preserved.

## Lean checks and releases (owner decision, 2026-10-11)

Checks must cost little compared with the change. For an ordinary change, run
`tools/build_release.ps1 -RunNativeChecks` once. This runs the cached native suite
and Release build with one shared support diagnostics pass. Native-only work can
run `tools/run_native_backend_checks.py --require-compiler` separately. Never set
`HALLJOY_NO_TEST_CACHE=1`. Run
`research_reference_checks.py --record` only when a referenced source changed.
Release: write `docs/releases/RELEASE_NOTES_v<version>.md`, then
`python tools/release.py <version> "v<version>: title" --publish`. It bumps the
version, transfers under the publication policy, scans for private data, runs
the suite and the release build once, packages, tags, publishes, checks the
server-side asset hashes and records the publication. GitHub CI (Windows and Linux)
is the clean-checkout run; do not repeat it locally. Do not rerun a passed
check without a change that affects it.


## Protocol-match admission (owner decision, 2026-10-12)

If a protocol explicitly identifies itself and HallJoy can establish with certainty
that a keyboard speaking an implemented protocol is connected, the keyboard works and
shows the yellow "Keyboard not in the list: hardware testing incomplete" notice
(protocol match, not tested). Certainty means all of: (1) a safe identity gate before
any command that could harm other devices (the vendor's official identity list for
that protocol, or the protocol's own read-only self-identification), never a bare
vendor usage page; (2) the protocol's reply proof; (3) a live analog read before the
keyboard is shown as connected; (4) no identity shared with another implemented
protocol (for example RongYuan 3151 stays out of generic SparkLink). If any condition
cannot be met, admission stays an exact list of Supported or implemented-untested
models. A device that fails the proof is remembered and not probed again until it
leaves the bus. Details: docs/current/SPARKLINK_GENERIC_ADMISSION_2026-10-12.md.


## Windows compiler CPU budget (owner decision, 2026-11-16)

Compilation must share at most90% CPU with BelowNormal priority. Standard build
entries enforce tools/build_cpu_budget.py and its shared Windows job. Run any
manual compiler/research probe through `python tools/build_cpu_budget.py --run
<compiler> <arguments>` too. Do not bypass a failed budget or substitute a90%
limit on each independent compiler. Keep the installed application and build
publisher outside this compiler job. See docs/development/BUILD_README.txt.
