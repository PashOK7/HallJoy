# Release notes

Public patch notes, newest first. Published downloads are on
[GitHub Releases](https://github.com/PashOK7/HallJoy/releases).

## Versioning and roadmap

HallJoy uses a new minor version for a substantial feature release.
Between milestones, cumulative updates keep the same minor version and
increment the patch number. Each update includes earlier fixes in that series.

| Series | Focus |
| --- | --- |
| 1.7.x | MIDI and mouse controls shipped in 1.7.0. Updates such as 1.7.1 and 1.7.2 add keyboards and deliver targeted fixes to input, individual controls and other existing features. |
| 1.8.0 | Ship a Linux build alongside Windows. Use the shared Rust core, native keyboard protocols and the same interface and behavior on both platforms. |
| 1.9.0 | Improve startup, responsiveness and resource use on both platforms. Reduce binary and package sizes while preserving features, input accuracy and visual quality. |

The same patch numbering applies after each milestone, for example 1.8.1
and 1.8.2. The fourth component in a Windows file version such as
`1.7.0.0` is a build number. Earlier four-part hotfix tags remain valid.

Work on a future milestone can proceed during a maintenance series. Keep
the current version during development and collect changes in the
[unreleased notes](RELEASE_NOTES_NEXT.md). Assign the next number when
preparing that release. A roadmap entry does not indicate availability.

## Official update policy

Official HallJoy builds on every platform may check for and download updates
only from [PashOK7/HallJoy releases](https://github.com/PashOK7/HallJoy/releases).
If that source is unavailable, stop the check. Never consult forks, mirrors
or fallback feeds. Changes to update sources, update handling or publication
require separate explicit approval from the project owner.

Future in-app updates must verify a signature under the project owner's
trusted public key before executing any downloaded program, including a
version probe, or installing a package. Reject missing or invalid signatures.
Only the owner controls the private signing key. The existing
[portable helper](../PORTABLE.md) checks the published SHA-256 digest.
Owner signature verification is planned and has not shipped.

## Preparing the Linux and Windows packages

For a release with Linux downloads, prepare the release notes first.
`tools/release.py VERSION TITLE --prepare-linux` updates the shared version
and release index locally. It stops before the clone and publication steps.
Use the same prepared sources on both Linux architectures. See the [build
instructions](../development/LINUX_DESKTOP.md#build-and-package) for the
toolchain and locked targets.

On each Linux runner, build **both** release binaries, run the native tests
and use the Cargo target directory from the build. With RPM build tools
installed, run

```sh
python3 tools/package_linux.py "$CARGO_TARGET_DIR/release/halljoy-linux" --release-set build/packages
python3 tools/linux_artifacts.py build/packages --arch "$(uname -m)"
```

Keep the three packages and JSON receipt from each trusted build together
in `build/packages` or pass their shared directory to `--linux-packages`.
The receipt catches stale or mixed inputs. It does not authenticate a
download. Use only locally built packages or outputs of the trusted workflow.
After the Windows build the offline comparison is

```sh
python tools/linux_artifacts.py build/packages --windows build/obj/HallJoyWindows/x86_64-pc-windows-msvc/release/HallJoy.d
```

Starting with 1.8, the release command requires both Linux sets. For 1.7.x
the default remains Windows only. A multi-platform release keeps the same
Windows downloads and adds the six Linux packages. The combined
`SHA256SUMS.txt` covers the executable, license, notices and Linux downloads.
The Windows portable ZIP retains its own checksum. Build receipts stay local.
The ordinary dry run omits `--publish`.

## Published releases

- [1.7.3](RELEASE_NOTES_v1.7.3.md)
- [1.7.2](RELEASE_NOTES_v1.7.2.md)
- [1.7.1](RELEASE_NOTES_v1.7.1.md)
- [1.7.0](RELEASE_NOTES_v1.7.0.md)
- [1.6.19.1](RELEASE_NOTES_v1.6.19.1.md)
- [1.6.19](RELEASE_NOTES_v1.6.19.md)
- [1.6.16](RELEASE_NOTES_v1.6.16.md)
- [1.6.15](RELEASE_NOTES_v1.6.15.md)
- [1.6.14](RELEASE_NOTES_v1.6.14.md)
- [1.6.13](RELEASE_NOTES_v1.6.13.md)
- [1.6.12](RELEASE_NOTES_v1.6.12.md)
- [1.6.11](RELEASE_NOTES_v1.6.11.md)
- [1.6.10](RELEASE_NOTES_v1.6.10.md)
- [1.6.9.1](RELEASE_NOTES_v1.6.9.1.md)
- [1.6.9](RELEASE_NOTES_v1.6.9.md)
- [1.6.8](RELEASE_NOTES_v1.6.8.md)
- [1.6.7](RELEASE_NOTES_v1.6.7.md)
- [1.6.6](RELEASE_NOTES_v1.6.6.md)
- [1.6.5](RELEASE_NOTES_v1.6.5.md)
- [1.6.4](RELEASE_NOTES_v1.6.4.md)
- [1.6.3](RELEASE_NOTES_v1.6.3.md)
- [1.6.2](RELEASE_NOTES_v1.6.2.md)
- [1.6.1](RELEASE_NOTES_v1.6.1.md)
- [1.6.0](RELEASE_NOTES_v1.6.0.md)
- [1.5.3](RELEASE_NOTES_v1.5.3.md)
- [1.5.2](RELEASE_NOTES_v1.5.2.md)
- [1.5.1](RELEASE_NOTES_v1.5.1.md)
- [1.5](RELEASE_NOTES_v1.5.md)
- [1.4](RELEASE_NOTES_v1.4.md)
