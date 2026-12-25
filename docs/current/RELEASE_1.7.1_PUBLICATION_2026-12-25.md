# HallJoy 1.7.1 publication — 2026-12-25

Title: v1.7.1: Rust migration, input responsiveness and more keyboard support. Published with `tools/release.py`.

- Release commit be8e9a6, tag `v1.7.1`, https://github.com/PashOK7/HallJoy/releases/tag/v1.7.1 (latest).
- Transfer: 579 files written, 0 normalised to main's line endings;
  denied, local and local-only paths skipped. Private-data scan and check_publication_inputs: PASS.
- Native suite and build_release.ps1: PASS. Workspace = clone for every tracked file.
- EXE SHA-256 `b7afaa8f72d945938b7b48f6aaaa95c7bf342facd59383cd077b99ba54bde017`, version 1.7.1.0. Server-side SHA-256 of HallJoy.exe, LICENSE, SHA256SUMS.txt, THIRD_PARTY_NOTICES.md equals the package.
- Clean-checkout tests: GitHub CI (Windows and Linux) on be8e9a6.

## Post-release checks

The [tag workflow](https://github.com/PashOK7/HallJoy/actions/runs/51833871350) built the Linux application on x86-64 and ARM64, then failed to compile five Linux test call sites. The follow-up on main updates X11 and Wayland window expectations, the relay policy fixture, ALSA worker lifecycle and the USB tester snapshot. No production code, tag or published Windows asset changed in this follow-up.

The Windows tag job passed, including MIDI output recovery and localization. A parallel main run of the same commit timed out in the legacy C++ fake MIDI driver at line 148. The Rust executable uses its own MIDI worker.

[Linux retest](https://github.com/PashOK7/HallJoy/actions/runs/51834783965) compiled the updated fixtures on both architectures. Each runner passed 187 tests and failed the overlay short-tap HTTP check. The follow-up buffers each test request into one write and disables Nagle on the local test client to avoid delayed ACKs. It keeps the production 40 ms age limit and expected packet unchanged. The targeted Windows Rust loopback test passed.

The [next run](https://github.com/PashOK7/HallJoy/actions/runs/51835473403) passed the overlay check on ARM64 and exposed a Wayland test teardown race. Keep the fixture connection alive through the peer's final delete_id event and still require Unsupported. The prior Windows job on 387e667 passed the MIDI test but failed an intermittent child containment assertion in the legacy supervisor harness. Both checks passed on the published tag.
