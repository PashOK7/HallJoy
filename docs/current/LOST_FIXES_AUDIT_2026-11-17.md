# Historical fixes retention audit — 2026-11-17

## Result

The confirmed lost runtime fix is the September 29 curve-preset creation repair,
including its tests and documentation. It was restored before this audit. The new
production UI test also exposed and fixed duplicate commits during EDIT destruction.
See [failure and repair](CURVE_PRESET_CREATION_2026-09-29.md).
The old November 7 snapshot already lacks the September repair; the available
files do not identify the exact overwrite operation. No additional lost runtime
fix was confirmed in this review. This conclusion from
retained evidence is not a promise that the application has no other bugs.

The missing [September build-process document](../archive/LOCAL_BUILD_PIPELINE_2026-09-28.md)
is restored as history. Its old shortcuts do not override the later mandatory
cached native suite, ordinary wrapper, atomic replacement and shared 90% CPU budget.

## Scope and method

Canonical source: HallJoy-main, without .git. Old publication clones are evidence,
not authority. No historical branch was merged wholesale. Inventory includes
hidden/ignored snapshots, encoded flat backups, archives and patches. No attached
worktrees were returned; the old external C:/github/HallJoy path was absent.
Upstream QMK bulk and dependency caches were not treated as HallJoy fixes.

- 95,612 inventoried files; 443 archive candidates, including 190 with project
  members. The 28 non-ZIP/TAR inputs are vendor archives/failed downloads,
  captured vendor JavaScript gzip and NumPy fixtures, not HallJoy source backups.
- 2,615 canonical selected source/document/tool paths; 3,685 comparison paths;
  8,645 normalized unique variants across 70,261 references including canonical.
  Directory snapshots, ZIP/TAR members and encoded flat files were mapped;
  the 44 remaining flat inputs were classified separately. Inventory errors: 0.
- 19 top-level Git roots plus 4 nested roots checked. Unpublished changes include
  the 66-path September index, 121-path November 7 readiness index and 593-path legal
  cleanup index. Dirty Python cache directories are not fixes.
- 29 distinct patches across 89 references reviewed by patch family.
- Mechanical screening found 18 format/comment-only variants, 484 variants whose
  old code lines remain in current source, and 2,181 differences. Line inclusion
  is a screening tool, not proof of behavior. Review focused on all 78 small
  high-signal alternatives, 54 implemented/final checkpoint alternatives,
  unpublished hunks, missing paths, patch intent and current tests/decisions.
  This is not line-by-line semantic verification of every historical version.

Normalization removes BOM/newline differences. Comment/whitespace stripping was
used only for candidate selection. Current replacements and later owner decisions
were checked before classifying differences as losses.

## Dispositions

| Historical area | Current evidence and disposition |
| --- | --- |
| Curve presets Create/name/Enter | Confirmed loss: alias-safe naming, separate input/output stem and direct/UI tests restored. EDIT reentrancy also fixed: Enter exactly once, Escape zero commits. |
| Pause while paused; Ctrl/Alt capture | Shared input_shortcuts engine/runtime replaces separate pause/block models. Native mixed digital/analog chord tests, Windows capture tests, production controls and profile migration/isolation remain. K4 hidden analog demand uses NeedsAnalog. |
| Global/per-key/per-action curves, thresholds and preview deselection | Current Configuration and profile tests retain independent thresholds, action identity, hidden controls, background/notch deselection, resize and persistence. |
| Bound-first batch polling | Addressed scheduler retains OnQueried, packet capacity and tests; older signatures are superseded. |
| Keydous late replies/stuck request | Current receiver replaces rev 5 with late-page publication, mailbox handoff and pending-request cases; exact-image family retains 26 positive/11 negative cases. |
| HE108 start/restart | Separate receiver bootstrap, pending-FC cleanup, feature widths and unprimed GET recovery supersede older readiness code; 12 positive/6 negative cases remain. |
| Akko/MonsGeek | Later nonce/retained-reply fences, metadata-optional admission, stale recovery and late-page cases remain. MG75S v4 retains 21 positive/15 negative cases. |
| Worker/output lifecycle and logs | Cooperative join, protected generation handles, lease neutralization and supervisor tests remain. The old callback quiescence wait moved to its proper caller; it was not simply removed. |
| Provider-v2 and routing | Authoritative broker/producer lease supersede old snapshot-shadow fields. Removing digital analog fallback and elapsed-time qualification was intentional. |
| Numeric settings/layouts | Actual-file bounded INI parsing, finite clamps, transactional save, extended key domain, notch/ABNT2 geometry and source-backed layout checks remain or expanded. |
| K4 firmware | halljoy_onboard.c/.h match the retained installed-source checkout. Descriptor code matches apart from retained legal attribution. base.patch includes Fn/layer state_notify filtering. Owner-rolled-back radio experiment stays out; no flashing performed. |
| Alumix 104, MAD68, MIDI | Alumix research remains retained with ordinary registration OFF; MAD68 limited stock remains in the ordinary catalog; ordinary MIDI image exclusion remains. Old experiments are not support claims. |
| Build/test tools | build_local_test.ps1 and pause-only wrapper were superseded by the mandatory cached suite/release process. Restoring Quick/Area/FullChecks shortcuts would weaken current gates. |
| PR11 tools | uap_runtime_session, its test, publish_windows_outputs and wizard automation were explicitly not integrated: [decision](PR11_OPTIONAL_INSTALLER_2026-11-15.md). Portable EXE and separate optional installer remain. |
| Legal cleanup | Removed vendor acquisitions stay local; embedded notices, legal-resource verification and UAP link closure remain. Do not resurrect withdrawn public inputs. |
| Other flat backups | Retired MelGeek probe, owner-withdrawn Logitech C35B, AJAZZ80B1 calibration-learning experiment, migration scripts, upstream dependencies and explicitly pre-change files were classified. No independent retained production fix identified. |

## Preventing a silent repeat

[regression_contracts.json](../development/regression_contracts.json) independently
pins 9 regression groups, 9 executed profile receipts and minimum coverage for all 14
current exact-image tester families. Expectations are explicit, not generated from
the tested catalog. Added cases/families remain allowed; intentional replacements
must update the ledger with documented equivalent coverage.

The ordinary wrapper checks registrations after Python discovery and before
compilation or installed EXE replacement. The profile wrapper checks actual emitted
receipts. The native audit runs negative fixtures: removal of test and caller,
missing execution receipts, removed families and weakened restart cases must fail.
UTF-8 and Windows UTF-16 evidence are supported. This cheap file-only coverage guard
does not replace behavioral tests or hardware testing and adds no compiler pass.

## Evidence and verification

Detailed manifests, normalized variants, unpublished hunks, patch inventory,
classified inputs and verified rollback backups remain locally under
.local/research/lost-fixes-audit-20261117/. No vendor content or correspondence is
copied into this report. before-guards.zip/json and before-storage-guard.zip preserve
changed existing files; restore individual entries only after checking for unrelated
subsequent target changes. The historical build document body is retained intact.

Verification completed:

- Cached native suite: all static and portable C++ tests PASS, including the new
  independent audit and its seven negative/positive fixture tests.
- Standard build_release.ps1: PASS; all 14 exact-image tester families, embedded
  legal/catalog checks, production profile/UI tests, layout checks and startup
  recovery (18 scenarios plus repeated startup) passed.
- Independent guard consumed all 9 actual profile receipts; both curve creation
  receipts passed. Profile evidence: HJProfileTest-6d4c9066c7e140c9bf5e5eb0b9f2cff7
  under the local Windows temporary directory.
- Production source/firmware hashes did not change during this audit. Installed
  1.6.19.0 EXE remained 12,066,304 bytes, SHA256
  8bc8843e25d7ac64d24a91ecb499fe964b75ab472d24d22dd6924187e4cd9ca1.
  Candidate matched it; the running application was left untouched.

Full logs: native.log and build.log in the local evidence directory.

No publication, support-status edit, firmware change or visual run is part of this
audit.
