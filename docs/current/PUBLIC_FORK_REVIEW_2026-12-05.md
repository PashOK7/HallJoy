# HallJoy public fork review (2026-12-05)

Compared all 10 public branches in seven GitHub forks against upstream main
`2cb26712b3f3de644b1e8b30b6117bd23e7c8f26` using GitHub compare and exact source
revisions. GitHub lists no forks of these forks, tags, or releases in the
forks. Compared the relevant changes with the current Rust workspace. Source
review only. No fork builds or hardware runs.

| Fork | Unique changes |
|---|---|
| [tvvoty/HallJoy](https://github.com/tvvoty/HallJoy) | main equals upstream main. |
| [stalebread1/HallJoyHE80](https://github.com/stalebread1/HallJoyHE80) | Two commits, a reported HE80 probe and a Sonix C++ patch. |
| [RoverBot-Dev/BallerJoy](https://github.com/RoverBot-Dev/BallerJoy) | Older upstream snapshot, zero unique commits. |
| [DarkRevenge-Hacking/HallJoy](https://github.com/DarkRevenge-Hacking/HallJoy) | Same older upstream snapshot, zero unique commits. |
| [d9911/HallJoy](https://github.com/d9911/HallJoy) | Three unique commits on `feat/linux-build`. Main, installer, and language branches are ancestors of upstream main. |
| [BoneDrk/HallJoy](https://github.com/BoneDrk/HallJoy) | Five commits add a workflow that patches 1.6.7 for FUN60 Pro board 2304. The board and its full layout already have an upstream implementation. |
| [penkinho/HallJoy-directinput](https://github.com/penkinho/HallJoy-directinput) | Older upstream snapshot, zero unique commits. The DirectInput description has no corresponding branch or release change. |

## EPOMAKER HE80

The [fork's report](https://github.com/stalebread1/HallJoyHE80/blob/61785b1f25754180100872ad7f38033ffb733cbe/docs/current/EPOMAKER_HE80_2026-11-22.md)
describes USB firmware 1.17 on `0C45:8092`, collection `FF68:0061`, with
65-byte input and output reports. Its probe reports normal analog samples
after stream start, repeating samples while held, and independent movement
and release for two keys. It supplies the Sonix session commands and the
packet shape. The raw capture is absent from the published tree. The author
reports that the HallJoy patch was never built or tested on their keyboard.

Compared the 126-slot fork table with the
[official HE80 geometry and mapping](../research/epomaker-layouts/epomaker_he80_ansi.json).
All 82 official position-to-HID entries match. The only fork addition is
slot 107, HID 77 (End), inferred from the AK820 table and absent from the
official HE80 map. Use the existing dedicated HE80 layout. The C++ patch
reuses the AK820 token and admits a USB ID echo. The official registry
shares `0C45:8092` with C60 and VM87HE, so the exact model and interface
must be established before a model-specific session. The probe report
provides a concrete path to verify for a native Rust implementation.
[Local HE80 investigation](EPOMAKER_HE80_2026-12-04.md).

## Linux and Windows build changes

[PR #15](https://github.com/PashOK7/HallJoy/pull/15) at
`8b6e4366d13c1ddad9ead01d3b766528cc307214` adds a headless C++ Linux app.
Its useful references for the Rust migration are the Xbox pad event mapping
via `/dev/uinput`, the device permissions, Arch packaging, the systemd user unit,
and fake-SDK regression cases. It reads a subset of the Windows INI settings
and gets analog input through the Wooting SDK and its plugins. The UI, native
HallJoy keyboard protocols, MIDI, overlay, and per-binding curves are absent.
The author reports synthetic validation. Linux hardware and Steam/game
behavior remain unverified. The green upstream GitHub check is a Windows
job. [Linux prototype](https://github.com/d9911/HallJoy/tree/8b6e4366d13c1ddad9ead01d3b766528cc307214/src/HallJoyLinux).

Review the Windows maintenance changes independently if those problems
recur. Memory-based MSVC worker sizing and the MIDI queue overflow test are
specific useful ideas. The PR's final commit adds root copies of the EXE
and installer on every build, conflicting with HallJoy's single working
build and optional installer rules. The clang-format, lint, cleanup and
retired UAP build changes are separate from Linux I/O.
[Windows build commit](https://github.com/d9911/HallJoy/commit/8b6e4366d13c1ddad9ead01d3b766528cc307214).

The optional installer is already merged in PR #11. The reviewed UI and
translations from PR #12 are already integrated through the owner's
integration branch. [Integration record](PR12_REVIEW_2026-11-26.md).
The FUN60 Pro board 2304 route was independently verified from the vendor
registry and retains all 61 physical positions.
[FUN60 Pro record](FUN60_PRO_2304_2026-10-07.md).

## Detailed Linux-port review

PR #15 is open and GitHub reports merge conflicts. Compared the exact PR head
`8b6e4366d13c1ddad9ead01d3b766528cc307214` with upstream main
`2cb26712b3f3de644b1e8b30b6117bd23e7c8f26`, using the full trees and their
common ancestor `a1d3a17df2f292f8770f94b757a409b168dfc343`. Local three-way
text checks across the seven files edited differently on both sides found
conflicts in `HallJoy.vcxproj` and `profiles_page.cpp`. Both are Windows files.
The Linux sources are isolated in the PR's first commit.

### Issues to address before offering a Linux build

- **Disconnect and inverted bindings.** SDK failure becomes an empty key
  buffer. The SDK's NoDevices result also becomes zero keys. The mapper
  evaluates inverted curves at raw zero, producing full output with the
  default output cap. Represent source loss independently of a released key
  and publish a neutral controller frame on loss.
  [Input loop](https://github.com/d9911/HallJoy/blob/8b6e4366d13c1ddad9ead01d3b766528cc307214/src/HallJoyLinux/src/main.cpp#L282-L302),
  [SDK wrapper](https://github.com/d9911/HallJoy/blob/8b6e4366d13c1ddad9ead01d3b766528cc307214/src/HallJoyLinux/src/wooting_sdk.cpp#L139-L145),
  [curve evaluation](https://github.com/d9911/HallJoy/blob/8b6e4366d13c1ddad9ead01d3b766528cc307214/src/HallJoyLinux/src/input_curve.cpp#L104-L111).
- **Output error exits successfully.** A failed `Submit` sets the stop
  flag, then `main` returns 0. The installed user unit has
  `Restart=on-failure`, so it does not restart this fault.
  [Failure and return path](https://github.com/d9911/HallJoy/blob/8b6e4366d13c1ddad9ead01d3b766528cc307214/src/HallJoyLinux/src/main.cpp#L312-L326),
  [user unit](https://github.com/d9911/HallJoy/blob/8b6e4366d13c1ddad9ead01d3b766528cc307214/src/HallJoyLinux/packaging/systemd/halljoy.service).
- **Arch recipe needs a ref.** The README and default PKGBUILD obtain
  upstream main, whose current tree has no `src/HallJoyLinux` directory.
  The PR or an explicitly supplied checkout is required to build the
  prototype today. A candidate package should pin the revision it builds.
  [Package source](https://github.com/d9911/HallJoy/blob/8b6e4366d13c1ddad9ead01d3b766528cc307214/src/HallJoyLinux/packaging/arch/PKGBUILD#L19-L33).
- **Reload is partial on invalid config.** `LoadAll` clears the config and
  bindings before all files are validated. If loading fails, the running
  mapping engine keeps its last compiled settings, while the loop uses
  the changed polling config. Parse and validate a candidate before
  committing settings or replacing a virtual device.
  [LoadAll](https://github.com/d9911/HallJoy/blob/8b6e4366d13c1ddad9ead01d3b766528cc307214/src/HallJoyLinux/src/main.cpp#L117-L141),
  [reload and polling](https://github.com/d9911/HallJoy/blob/8b6e4366d13c1ddad9ead01d3b766528cc307214/src/HallJoyLinux/src/main.cpp#L270-L320).

### Rust implementation direction

Start with the existing portable Rust mapper and a Linux `uinput` output
adapter. Use the PR's Xbox axis/button mapping and test vectors as references.
Drive the adapter with synthetic frames first and verify neutral state,
several pads, lost writes and teardown through a Linux evdev reader. Next
attach one native `hidraw` transport to an existing Rust protocol decoder,
including disconnect and independent release tests before expanding hardware
coverage. Keep the optional Wooting SDK path distinct from native protocol
support. Apply the same profile/curve code to Windows and Linux when the
platform-neutral profile layer is available. Verify the initial Linux path
in Steam and a game before packaging; GUI work follows the cross-platform
migration plan.

The current green PR check is Windows-only. Its `make e2e` test uses a mock
SDK and `--print`, so it never opens `/dev/uinput`. This was a source review
with merge checks. No configured Linux distro was available on the host.
