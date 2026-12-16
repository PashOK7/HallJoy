# Promote an existing keyboard to Supported

Start with a concise local review. The log can show the device, working analog,
release and mapping. Verify the exact board, USB identity, transport and layout in
the existing model report. The software does not decide support from a tester
message or an empty log. Known implementation evidence can justify support under
the [support rules](SUPPORT_STATUS_SYNC.md).

    python tools/support_promotion.py inspect MonsGeek "FUN68 HE" --log <HallJoy.log> --catalog <layout-catalog.tsv>

## Prepare the same update across the repository and Sheet

Use the layout catalog exported by a passing production-linked profile test.
Read a fresh native Main A:C snapshot using the Sheets connector. Include
formattedValue and effectiveFormat(backgroundColor,backgroundColorStyle) on
all rows. For the target and adjacent rows also read userEnteredValue,
dataValidation, userEnteredFormat and effectiveFormat. Keep sheet properties
and grid start offsets in both responses. Pass the full and detailed responses
as repeated --sheet arguments. Snapshots can contain the native object or the
connector's structuredContent wrapper. Use the same field masks for readback.
The tool needs actual native metadata from the connector to check validation
and formatting.

The agent can capture both inputs without printing the full grid. After
selecting the connected account from the live tool schema, use this one
functions.exec call, with a fresh output directory for each read.

```javascript
const workspace = "W:/github/HallJoy/HallJoy-main";
const source = await tools.exec_command({
    cmd: "Get-Content -Raw -LiteralPath tools/read_support_sheet.js",
    workdir: workspace,
    max_output_tokens: 3500,
});
if (source.exit_code !== 0) throw Error(source.output);
const readSupportSheet = eval(source.output);
text(await readSupportSheet({
    tools, workspace, linkId: "<connected link_id>",
    brand: "MonsGeek", model: "FUN68 HE", snapshotDir: ".local/fun68-before",
}));
```

Use the two returned files as --sheet inputs. Capture again before issuing the
request and after applying it. All connector writes stay in the existing
Sheets tool.

Example from the 3091 promotion. Review routes on each task. The shared layout
token in this example does not identify both boards as Supported.

    python tools/support_promotion.py plan MonsGeek "FUN68 HE" --catalog <layout-catalog.tsv> --sheet <Main.json> --sheet <target.json> --evidence <reviewed-model.md> --preset "MonsGeek FUN68 HE ANSI" --notice RongYuan:58D32FE0DD99F70E:5029:3091 --retain-trial RongYuanStream:58D32FE0DD99F70E:5030:2811 --out .local/fun68-promotion

The packet contains a readable local.diff, exact old file hashes and the expected
Sheet readback. It stages the Supported layout manifest, README brand lists,
notice catalog and generated notice header. Provide --readme-name and --shown-as
for reviewed display aliases. Use --notice GROUP:TOKEN:HEX_PID[:DECIMAL_BOARD[:HEX_VID]]
for each confirmed primary route. RongYuanStream requires a board number.
For revisions of the same model sharing a token and PID, supply the same
verified VID on every route. The catalog retains each board for auditing
and emits the matching runtime predicate once per token and PID. For an exact additional route, use
GROUP/PROTOCOL:TOKEN:HEX_PID with the numeric protocol from its notice entry.
Use --retain-trial for another board on the same retail row. A trial with no
built-in preset has token 0. For backend-owned notices, review and edit the
runtime path explicitly and use --runtime-reviewed. Keep variant and physical test
details in SUPPORTED_HARDWARE.md and the model report. Record the current
decision in OWNER_CONTEXT where it affects future work.

    python tools/support_promotion.py apply .local/fun68-promotion
    python tools/research_reference_checks.py --record --changed
    python tools/support_promotion.py preflight .local/fun68-promotion

The second command is only needed if the plan reports a stale reference. It
replays only affected pinned audits and leaves unaffected records intact.
Apply verifies all original hashes and backs them up in the packet folder before
writing. Preflight checks the startup context budget, pinned references, compiled
layout and relevant existing notice tests. It catches the old yellow assertion
for FUN68 before the full suite. Review the exact-EXE notice assertions shown
by the plan as well. TAC75 BY shares its notice predicate between the portable
test and the exact-EXE replay. Preflight exercises it for the three verified UUIDs.
Put new exact-image notice expectations in their portable preflight tests too.
If preflight reports an error, update the expectation and rerun it. After
changing runtime behavior, run the combined verification and build once.

    powershell -NoProfile -ExecutionPolicy Bypass -File ./tools/build_release.ps1 -RunNativeChecks

The native suite covers the shared support diagnostics gate in that invocation. If
runtime already matches and the work only reconciles documentation and the
Sheet, use the existing exact-image/layout evidence.

## Send and verify the narrow Sheets request

Read Main A:C and the target metadata again with the same masks. Generate
requests only from the current snapshots and use the connected Sheets
batch_update_spreadsheet tool with the emitted requests. This workflow works
on an existing row and preserves its validation and adjacent rows. Insertions
use the [batch planner](KEYBOARD_BATCH_PIPELINE.md).

    python tools/support_promotion.py sheet-request .local/fun68-promotion --sheet <fresh-Main.json> --sheet <fresh-target.json>
    python tools/support_promotion.py verify .local/fun68-promotion --sheet <readback-Main.json> --sheet <readback-target.json>

A stale snapshot requires a fresh review and replan. Verify uses all Supported
and yellow rows, the intended exact model and status, unchanged neighbors,
the existing dropdown, and base/effective colors on B:C. Append that readback
and the built EXE hash to the model report to close the task.

## Verification in the tooling change

The saved FUN68 report and pre-promotion catalogs reproduced four local
changes and two Sheet requests on a temporary copy, followed by the recorded
live readback. The offline replay took 0.19 seconds with ready inputs.
The normal build validated all 21 exact-image cases and every profile/startup
check. On the already compiled local candidate, exact image checks took 29.24 s
and the profile gate took 23.96 s. The overlap completed both in 29.27 s.
These measurements describe that incremental build with its existing cache.

The combined workflow verification ran all seven shared diagnostics once.
A timing-output error occurred after the native pass and before compilation.
The corrected switch formatting was tested in both modes before continuing
with the original compile and candidate gates. All 21 exact-image cases,
including TAC75 BY, and the profile and recovery gates passed. The new
post-link gate elapsed time was 37.76 seconds. Logs and the verified
pre-change backup are local in .local/research/single-supported-build-20261125/.
