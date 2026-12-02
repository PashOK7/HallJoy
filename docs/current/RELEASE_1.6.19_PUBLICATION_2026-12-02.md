# HallJoy 1.6.19 publication — 2026-12-02

Title: v1.6.19: Interface languages, gamepad controls, and keyboard support. Published with `tools/release.py`.

- Release commit c781cb9, tag `v1.6.19`, https://github.com/PashOK7/HallJoy/releases/tag/v1.6.19 (latest).
- The release staged seven files. The private-data scan and publication-input checks passed.
- Native tests and the release image checks passed. The Windows PowerShell
  profile job needed its host modules loaded explicitly. The profile and startup
  recovery gates passed with the already built simulator, and packaging reused
  the verified release EXE. The publication clone matched the tracked workspace.
- EXE SHA-256 `4224267b9ffabb07de429b9a8a4ef2ce403f5fc92df93fa68703d656c5683fee`, version 1.6.19.0. Server-side SHA-256 of HallJoy.exe, LICENSE, SHA256SUMS.txt, THIRD_PARTY_NOTICES.md equals the package.
- Windows CI passed on release commit `c781cb9` for both
  [main](https://github.com/PashOK7/HallJoy/actions/runs/46875826634) and
  [tag v1.6.19](https://github.com/PashOK7/HallJoy/actions/runs/46875834212).
