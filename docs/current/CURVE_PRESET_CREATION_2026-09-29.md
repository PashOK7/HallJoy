# Configuration curve preset creation — 2026-09-29

The owner reported that the name field appeared, but Enter only closed the
combo box and did not create a curve preset. An isolated production-linked UI
test reproduced this: the inline editor received the typed name, the message
pump admitted Enter, and Configuration received the commit, but no file was
created. Existing `SavePreset` read/write roundtrip still passed.

Root cause: `KeyboardProfiles::CreatePreset` passed `safeName` to
`FileNamePolicy_MakeUniqueChildPath` as both its input and output stem. The
function cleared the output before normalizing the input; because they were
the same object, the requested name became empty and the function returned
false. The combo box and name commit were working. This was already present
in the published 1.6.5 source; the owner has now reported the UI symptom.

The caller now uses separate input/output strings. The filename helper also
copies its input before clearing outputs, so an aliasing caller cannot erase
its own request. No curve value or analog computation was changed.

Regression coverage uses an isolated data root and private desktop. Before
the fix, the UI test reached `curve_preset_ui_stage=12` (creation failure);
after the fix it reaches stage 0, finds the new file, confirms the active
preset and selected combo row. A direct persistence test creates a preset
twice, verifies the collision suffix ` (1)`, and checks the aliased helper
call. The production-linked quick transaction suite passed. Its first run
after the fix hit an unrelated intermittent overlay UI gate; rerunning the
already-built simulator passed the full quick suite, including the new test.
The ordinary local Release build and its linked-image/catalog/diagnostic gates
passed; EXE SHA256
`2BB11784F910CEE2F8DAC196B460128DC340E18121B8084511A52EFDC6F96556`.
The verified EXE was copied to the owner's normal
`build/bin/Release/x64/HallJoy.exe`; its predecessor was backed up locally.

The owner confirmed the preceding Pause/Resume shortcut repair. Physical
confirmation of curve preset creation on this new EXE is pending. No keyboard
support status or Sheet change, and no GitHub publication.


## Recurrence repaired,2026-11-17

The owner reported the same Create/name/Enter failure in ordinary1.6.19.
Comparison with the retained September29 publication workspace shows the same
repair missing from BOTH the canonical caller and filename helper. The direct
creation tests, production UI test and this document were also absent. The
November7 readiness snapshot already has the old helper, so this predates the
latest MG75S transport change. No protocol, hardware or keyboard-bind cause is
needed to explain the failure.

Read-only Git status in .local/release166-publication shows the corrected files
and tests staged, with this document staged as added. That establishes the old
publication workspace retained the repair while the canonical working tree did
not. There is no operation-level history for the non-Git working tree proving
exactly which copy/restore lost it; do not invent that timestamp or attribute it
to a recent keyboard change. No old clone was modified or published in this task.

A small Windows executable compiled against the actual current filename helper
reproduces ALIAS_PROBE=FAIL returned=0 stem_empty=1. After the repair the same probe
reports PASS returned=1 stem_empty=0. Both compiler invocations used the shared90%
CPU/BelowNormal job. This is a real helper execution, not a source-only assertion.

Restored separate input/output strings in CreatePreset and input normalization
before clearing helper outputs. Restored creation/collision/aliased-input tests
alongside the existing SavePreset roundtrip; reload both created files and verify
all non-default curve fields. Restored the isolated private-desktop test using
the production Configuration page, inline EDIT, main-input policy, Enter dispatch,
posted commit, actual file, active preset and selected combo row. It also checks
that one Enter produces one commit and that the new file can be loaded.

The ordinary profile runner now requires curve_preset_create_collision_alias=PASS
and curve_preset_creation_ui=PASS in addition to the broad transaction PASS. The
independent storage audit requires the executable UI/direct test registration and
both consumed receipts. A later accidental removal of test+caller cannot silently
pass the unchanged release runner merely through old curve roundtrip coverage.

Verified pre-change rollback ZIP/hash manifest and helper probes:
.local/research/curve-preset-regression-20261117/. Restore only compared paths;
do not overwrite later source/test changes. All runtime tests use isolated data
roots and private desktop; no user presets are edited. Native/build receipts and
final ordinary image follow below. No support status, firmware or GitHub change.


The restored production UI test exposed a second issue, not covered by the old
September test: UI stage16 detects two posted commits for one Enter. Destroying
the EDIT host synchronously delivered WM_KILLFOCUS while the combo still marked
that EDIT as active, re-entering EndInlineEdit. State is now detached before native
window destruction. One Enter must produce exactly one commit; Escape must produce
none and leave the preset count unchanged. The first ordinary build correctly
refused installation at this new check; its candidate was not delivered. The
follow-up build is necessary for this demonstrated shared-control change.


### Final verification,2026-11-17

Installed ordinary HallJoy1.6.19.0, 12066304 bytes, SHA256
`8bc8843e25d7ac64d24a91ecb499fe964b75ab472d24d22dd6924187e4cd9ca1`. Final source hashes match the files reviewed before compilation.

Native suite passes once (native.log); the final shared-control change is covered
by the production-linked Windows UI suite in build-final.log. Helper before/after
execution demonstrates the original regression. Final creation receipts pass:
curve_preset_create_collision_alias=PASS, curve_preset_ui_stage=0 and
curve_preset_creation_ui=PASS. The latter includes exactly one Enter commit,
actual file reload/active selection, and no Escape commit/file creation.
The profile test receipts are kept with the local evidence.

The final standard release wrapper passes all14 exact-image keyboard families
(including the retained MG75S v4 path), full catalog/dependencies/licenses,
profile/layout tests,285 yellow-layout entries,94 Supported-layout requirements
and18 startup recovery scenarios. It installs the verified EXE and restores the
previous window. The earlier failed candidate remains superseded; no failed
candidate was installed. No manual visual evaluation or GitHub publication.

The independent runner requires both creation receipts; it cannot silently accept
the older read/write-only suite if the creation test disappears. Receipts/source
hashes/backups: .local/research/curve-preset-regression-20261117/.
