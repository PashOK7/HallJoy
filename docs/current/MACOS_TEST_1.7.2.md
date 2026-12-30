# HallJoy 1.7.2 macOS test handoff

Use build/packages/HallJoy-1.7.2-macOS-Universal-Test.dmg for the tester
(14047876 bytes, SHA-256 1f038cd0e381eb5bf04fd2dcb560a3c75cbf08df86b07036e2ddbd642d319079).
Open the disk image, drag HallJoy.app onto Applications, eject the volume,
then launch the copy in Applications. Skip ZIP extraction in the bundled guide.

The local packaging helper under .local/research/mac-dmg-172 uses
github.com/leaanthony/dmg at 3d3581c3dfa3 on the build host only.
It reads the original ZIP and preserves Unix permissions in HFS+.
The image includes a Finder layout, background arrow and HallJoy volume icon.
7-Zip passed container and filesystem checks. All eight bundle files matched
the ZIP byte for byte. Verified executable mode 0755, Applications symlink
target /Applications and both Finder icon records. Mounting and presenting
the window in Finder remain untested. Signing status below is unchanged.

The local test archive is build/packages/HallJoy-1.7.2-macOS-Universal-Test.zip (13603763 bytes).
SHA-256 f1038c06ea108c8351b7d1d4b876b124456c92fc88fb8464e6cd84844fa824e2
The unversioned universal ZIP is still the earlier 1.7.0 build.
Backups are under .local/backups/macos-test-172.
No release, upload or hardware status change.

Both release slices were cross-built from the shared desktop on Windows
with the local toolchain described in [the port notes](MACOS_PORT_2026-12-19.md).
The two dependency reports each included 280 shared files out of 301.
The source boundary check, 14 portable input tests, six macOS packaging
tests and the language pack check passed. The bundle reads the shared
Rust language list and advertises 23 localizations.

The archive passed CRC, plist, executable mode, system library path,
deployment target (12.0), architecture, embedded diagnostics and byte
comparison checks. Both new direct imports (_sysctlbyname and _getsockopt)
are present for both architectures in the macOS 11.3 libSystem export
list linked in the port notes. The arm64 linker signature passed page
hash verification. It is ad hoc. There is no Developer ID signature
or notarization for this test build.

Follow [the first-run checklist](../development/MACOS_DESKTOP.md).
Global settings → Open log is available without a warning banner.
Check macos.runtime and macos.virtual_hid alongside interface metadata.
The process architecture can differ from the physical CPU under Rosetta.
Record the actual keyboard, connection, layout, gradual key travel, stick
release and external detection separately. The tester configuration is
unknown. Native startup, OS permissions, HID, MIDI, graphics and games
still need macOS testing. Keychron onboard output remains gated as in
the port notes.

## Tester handoff status (2026-12-30)

The owner confirmed that the macOS build was sent to testers. One tester
reported a pre-launch Gatekeeper alert saying Apple could not verify HallJoy.app
was free of malware. The alert is consistent with the signing status above.
The macOS version and tester-side package hash remain unknown. Both local
package hashes still match this handoff. No new build or package was made.

For this alert only, see the [first-run instructions](../development/MACOS_DESKTOP.md#first-run).
Await the launch result or the next exact message. No startup, input or
gamepad behavior can be inferred from this screenshot.
