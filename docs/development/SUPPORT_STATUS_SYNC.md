> Before any Sheet edit, read [keyboard Sheet rules](KEYBOARD_SHEET_RULES.md). Owner prohibits cell comments and notes; evidence belongs in project docs.

# Required support-status synchronization

This is an internal completion requirement, not a user support-report guide.
Owner instruction, 2026-09-21: do not forget to update the keyboard spreadsheet
when a support decision changes. Authorization covers corresponding status edits.

Use [Supported promotion tool](SUPPORT_PROMOTION_TOOL.md) for an existing Sheet
row. It prepares exact local edits and a narrow Sheet update and detects stale
inputs before the full suite or a live write.

## Destinations

- **Before any Supported status:** a built-in layout and an entry in
  `docs/development/supported_layouts.json`. `tools/check_supported_layouts.py`
  must pass both against the compiled catalog and with `--sheet`. This is an
  owner rule from 2026-10-01; see KEYBOARD_SHEET_RULES.md.

- Runtime admission, relevant feature flags and testing notices.
- README.md has two brand-grouped lists of model names, Supported and Experimental. Use revision names to distinguish variants. Keep individual firmware, USB, tester and compatibility notes in docs/SUPPORTED_HARDWARE.md or its linked model reports.
- Current implementation/research document and OWNER_CONTEXT.md where decisions change.
- Google Sheet: https://docs.google.com/spreadsheets/d/1ueQ4labXpuBOmGjCkUcJllNJ68Jzx4py2MuQm-p-R7c/edit
  Spreadsheet ID: 1ueQ4labXpuBOmGjCkUcJllNJ68Jzx4py2MuQm-p-R7c.
  Tab Main, sheetId 0; A brand, B model, C support status. Verify live metadata.

## Completion procedure

1. List exact affected models and the latest decision/evidence, including model
   aliases, transport, custom firmware and regional scope. Older audits do not
   override later owner decisions. Do not extend one model's result to a brand.
2. Reconcile runtime behavior and maintained public documentation. Distinguish
   locally implemented support from published builds and actual physical tests.
3. Read live Sheet metadata, locate rows by brand AND model (row numbers move),
   inspect current values and validation. Compare against the latest decision.
4. Apply only necessary status changes with a narrow field mask, preserving
   dropdowns, formatting and neighboring data. Remove obsolete pending-retest
   qualifiers when the corresponding decision has already been superseded.
5. Read back model/status pairs, validation and effective conditional colors.
   Record date, exact models/ranges, old/new status and readback result in the
   current task document. A successful write response alone is insufficient.
6. After row insertions, also run the mandatory native structure audit from
   `KEYBOARD_SHEET_RULES.md` (borders, heights and blank-row dropdowns).
   Cell values/validation/colors alone are insufficient.

7. Reconcile ALL yellow rows with `keyboard_support_notices.json` and runtime notices, not only changed models. Generate with `python tools/support_notice_catalog.py --write`; compare a freshly read Sheet export with `--sheet <snapshot.json>`. Release builds reject a stale generated header. Yellow means a complete enabled input path with specific remaining uncertainties; neither a disabled backend nor unfinished integration qualifies. A physical tester is NOT a prerequisite.
8. Before release publication, repeat this reconciliation for ALL support
   decisions since the previous release, not just the last edited model.

A support task is not fully synchronized until these checks are done. If the
connector is unavailable, retain a specific pending item in OWNER_CONTEXT.md
with model, desired status and reason, and disclose it in the final response.
Do not silently skip the Sheet or claim synchronization succeeded. Resolve any
pending items at the next support/release task with restored access.

Physical-device testing is not an automatic prerequisite for Supported when the
known protocol and implementation are established. Keep technical uncertainty
specific; do not claim that source review was a hardware test.

## Correction verified on 2026-09-21

Missed release decision: X65 Pro ordinary support was already approved and
published in v1.6.0; only the Sheet retained an obsolete Block Bound Keys retest.
Source: docs/current/PRERELEASE_2026-09-21.md and
RELEASE_1.6.0_PUBLICATION_2026-09-21.md.

Inspected ATTACK SHARK rows 74..104. Changed only Main!C93, model X65 Pro HE:
Supported; Block Bound Keys retest pending -> Supported.
Readback Main!A92:C94 confirms exact model, new status, preserved dropdown and
green B93:C93 (RGB .65882355/.8666667/.70980394); neighbors unchanged.
Other family statuses remain consistent with the retained per-model notices.
No runtime change or build was necessary. No automatic background monitoring
was installed; this is a mandatory agent workflow loaded through AGENTS.md.

## Visual layout coverage alongside analog support

After a model batch, run the production-linked profile suite and inspect its
`yellow-layout-coverage.json` (tools/audit_yellow_layouts.py). Reconcile ALL yellow
models, not only the latest brand. If a tester has a known target keyboard,
include its exact built-in layout and verified automatic selection in the first
EXE sent for that test, including Experimental builds. Follow the
[layout pipeline](../current/LAYOUT_PIPELINE.md). For catalog entries without a
targeted test build, record missing and partial geometry explicitly. Use exact
geometry evidence and verify variant coverage independently of support status.
Layout-only edits do not change the Sheet's analog-status column.

## Cross-catalog USB identities

For new/updated RY catalogs, run `python tools/audit_keyboard_identities.py --scan-local <new-json-path>` and review differences against the pinned disposition ledger. Default audit is a Release prerequisite. A matching board number alone cannot authorize an alias: check exact class, full physical map, transport/capability and retail scope. Preserve known working tuples; never replace one merely because a newer catalog differs. Protocol/map conflicts remain explicit holds. See current USB_IDENTITY_AUDIT_2026-09-24.md.
