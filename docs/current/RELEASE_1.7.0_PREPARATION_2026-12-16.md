# Windows 1.7.0 preparation

On 2026-12-16 the owner chose 1.7 with MIDI. This supersedes the
November gamepad-only review. The file version is 1.7.0.0. The portable
release uses Rust mapping, Rust UI defaults and optional MIDI. No GitHub
publication before owner review. [Public notes](../releases/RELEASE_NOTES_v1.7.0.md)
and [pull request review](GITHUB_ISSUES_2026-12-16.md).

## Scope

- Keep the selected output and held voices during velocity curve edits.
  When the profile snapshot has not changed, skip repeated key-map comparisons.
  Continue to reset voices on a routing change. The fake-driver test covers a
  held note, independent release and reattack under the new curve.
- Require WinMM output imports and the exact-image MIDI replay in release
  verification. Compile the isolated profile simulator with the Rust slider
  editor. The previous simulator had no operational number editor. Allow
  180 seconds for the entire profile suite, including full layout enumeration.
- Backup .local/backups/release-170-midi-20261216. The exact support status
  transaction has its own backup under .local/crithit170-plan. Local logs and
  PR snapshots are under .local/research/release-170-midi-20261216.
- MIDI output verification includes an isolated driver and a live WinMM
  neutral control message. No claim of DAW recording or physical performance.

## Local delivery, December 16

The owner selected compound bindings from tvvoty's PR #18 and asked to
leave #15, #17 and #18 open. No remote action. The shared Rust mapping
averages Ctrl group members after their curves and compares the result
with the strongest independent input. Shift adds independent keys.
The K4 onboard protocol cannot represent these groups. Use software output.
See [behavior and profile compatibility](AXIS_MULTIKEY_2026-10-09.md).

- Native tests and static audits passed. Rust default 296 passed, portable
  HID catalog 359 passed. The two suites overlap. Each skips a benchmark
  and a real-port test. A separate local WinMM run sent neutral sustain.
  Rust/C++ parity passed 73,736 frames. Five Rust-linked MIDI fixtures passed.
- The corrected group test uses distinct sets of keys for LX+, LT and RT
  because a plain drop replaces the target. Verified half/full travel,
  release, Shift, copy, swap, profile reload and invalid mask rejection.
- Linux desktop cargo check passed for x86_64-unknown-linux-gnu with warnings.
  Verified both Akko 5075 and HATOR Skyfall 80 layout aliases in the generated
  catalog. No Linux hardware or visual run. Windows compiled catalog passed
  for 109 Supported models against verified.json and 287 notice entries.
- Release image tests passed 47 checks with MIDI, 49 tester cases, embedded
  license and overlay checks. Profile transactions, layouts and isolated
  MIDI-only persistence passed. The final startup recovery test originally
  failed because first-language selection adds window preferences to an
  unlocalized legacy file. Separated that case from byte-preserving startup
  with an explicit language. All 19 recovery cases passed on the unchanged
  simulator, including repeated startup. The full script stopped at that
  final test. Verified all receipts and hashes, then completed the remaining
  local publication step with publish_halljoy_build.ps1 on the same candidate.
- Windows x64 build/bin/Release/x64/HallJoy.exe (15,053,312 bytes)
  SHA-256 6982885a99ec49e8ed12daf599eedd7b8e485fb68dc699b72887a20b836524a0.
  Archive build/packages/HallJoy-1.7.0-Windows-x64/HallJoy-1.7.0-Windows-x64.zip
  SHA-256 77ca80fc39dd0b6c957505ebd4575254e5925631c16bd3d46e899f3306467089.
  ZIP contents and exact EXE verified. Previous EXE preserved under
  build/obj/replacement-backups/HallJoy-26f3e910b3b946af952ee6750d2a06a8.exe.

## Build memory

The first parallel simulator compilation ended before per-process sampling.
Its exact peak is unknown. The release ran with process-local /MP2.
Two MSVC workers plus their coordinator peaked at a sampled 5,621 MiB
summed working set. Minimum available RAM during the measured build
was 17,025 MiB. This measures the compiler phase and includes shared pages.
No global toolchain or OS setting changed. Prefer /MP2 here for later builds.

## Final candidate and live compatibility review

The owner approved the December 16 Windows x64 candidate after the Mouse
to bind animation and window-origin fixes. Its SHA-256 is
`4c7e0896d6a26c009bd4c9b911eeb14e0a63ebbf14621fe96c7088d16b7de23e`.
The native suite, 47 Windows image checks with MIDI, 49 tester cases,
profile transactions and 19 startup recovery scenarios passed. Earlier
hashes in the local delivery section describe the superseded candidate.
The publication command checks the packaged EXE against the approved hash.
Both Rust target directories stay outside the publication transfer.

Read Main!A1:C1316 on December 16. All 680 brand/model/status/color rows
matched the verified snapshot including the CritHit change. Model and
status colors agreed and every model had a status dropdown. The compiled
layout check passed for 109 Supported entries and the notice catalog
matched all 287 entries. No Sheet edits were needed. Local evidence and
rollback copies are in .local/research/publish170-20261216 and
.local/backups/publish170-20261216 respectively.
