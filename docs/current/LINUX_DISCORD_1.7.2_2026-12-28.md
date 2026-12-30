# Linux test packages from v1.7.2 and macOS build status, 2026-12-28

The local test handoff uses [v1.7.2](https://github.com/PashOK7/HallJoy/tree/v1.7.2)
at `0dd5f0f12e94e8499187ee468e5648409f178b85`. Windows 1.7.2 remains the
published release. No changes to application code, version, USB media or
release assets. The owner handles Discord distribution.

## Linux

The [x86-64](https://github.com/PashOK7/HallJoy/actions/runs/52354179524/job/161929247770)
and [ARM64](https://github.com/PashOK7/HallJoy/actions/runs/52354179524/job/161929248516)
jobs passed. Both ran 796 successful Rust test cases across the invoked
suites, including the selected private session checks. Other ignored tests
are outside this count. Catalog, UI, MIDI, typing guard, transition and
overlay checks ran on the packaged application.

* The six unmodified packages, renamed for testers, and SHA256SUMS.txt are
  under `build/packages/HallJoy-1.7.2-Linux-test/Discord/`. The sibling
  `Discord-post.txt` is the proposed English message. Keep `ci/` with the
  original names and two JSON receipts for local verification only.
* Compared each downloaded ZIP with the Actions artifact digest, then checked
  the ELF hashes and executable modes inside both portable archives. Source
  ID `8cde8ce49fba54eb5b211b56c7ed67893f5a6c60dcf1991a6485ccaa23532279`
  matches the workspace and the publication clone. The Linux receipts
  agree on 303 modules. The Windows depfile and both Linux builds have
  the same 275 application and core files outside platform adapters.
  This checks source membership. It does not measure runtime parity.
* Both executables on both architectures require glibc 2.39. Check with
  `getconf GNU_LIBC_VERSION`. DEB and RPM include installed device setup.
  Portable users may have to review and install device rules manually.
  See [Linux desktop](../development/LINUX_DESKTOP.md#device-access).

```sh
python tools/linux_artifacts.py build/packages/HallJoy-1.7.2-Linux-test/ci --windows build/obj/HallJoyWindows/x86_64-pc-windows-msvc/release/HallJoy.d
```

The optional [Windows job](https://github.com/PashOK7/HallJoy/actions/runs/52354179524/job/161929248359)
in the same manual workflow failed before compilation. Its tools/build.ps1
preflight still requires ProbeCandidate in the Hex80 C++ reference while
the reference uses ProveProtocol and ProveAndClaim. Align hosted Windows
packaging with the maintained Rust release path before relying on that job.
The [published Windows build](RELEASE_1.7.2_PUBLICATION_2026-12-28.md) came
from the local release pipeline.

## Before 1.8

* Test fresh package installation, access grants, input and controller
  detection in a real game with and without Steam/Proton. Include partial
  travel, simultaneous directions, neutral on release and disconnection.
* Check X11 and Wayland access separately. Exercise Mouse to Stick, blocking,
  shortcuts, automatic profiles where the desktop exposes active windows,
  OBS overlay latency, suspend/resume and settings persistence.
* Recheck [wired K4 HJO1 transitions](LINUX_READINESS_2026-12-26.md#third-live-session-2026-12-27--k4-and-mouse-to-stick)
  with and without an open game, including changing bindings. Check mouse
  motion separately with software output. The earlier physical session
  predates the latest changes. No new physical results in this handoff.
* Decide on a release glibc baseline. Earlier local cross-builds targeted
  2.35. Rebuild Windows and all six packages from the final shared 1.8.0
  sources following the [release procedure](../releases/README.md#preparing-the-linux-and-windows-packages).

## macOS

The existing local Universal 2 ZIP is **1.7.0**. Its Info.plist says macOS
12.0 minimum. The [previous link report](MACOS_PORT_2026-12-19.md) covers
that earlier build. On 1.7.2, locked offline cargo check succeeded for
aarch64-apple-darwin and x86_64-apple-darwin using the existing private
Rust 1.94.0 sysroot, one job, peak commit 791.2 MiB. There were unused-code
warnings. No new linked app, signature, notarization or native run.

Follow the [Mac build guide](../development/MACOS_DESKTOP.md) with an Apple
SDK. Test IOHIDUserDevice creation and actual game detection first.
[Apple warns that virtual input may be ignored](https://developer.apple.com/forums/thread/812774).
Check USB depth, input permissions, blocking, CoreMIDI and the menu bar.
K4 onboard is gated off because there is no verified XInput presence check.
For standard external distribution use [Developer ID](https://developer.apple.com/macos/distribution/),
Hardened Runtime and [notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution/).
