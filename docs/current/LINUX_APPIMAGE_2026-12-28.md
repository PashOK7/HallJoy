# HallJoy 1.7.2 AppImage test handoff · 28 December 2026

The owner wants a single Linux download with graphical device setup.
Use the local AppImage for the next desktop test. The [earlier six packages](LINUX_DISCORD_1.7.2_2026-12-28.md)
remain available. This separate packaging step changes neither the official
release process nor the Windows release. No version bump or USB writes.

## Native device setup

The owner requested a single file with no Python installation. The
first test image used a Python bootstrap for authorization and a FUSE
launcher. Both were replaced before distribution. Python remains a
developer tool for packaging. No interpreter ships with the application.
The [packager](../../tools/package_appimage.py) pins both architectures of
[uruntime v0.8.5](https://github.com/VHSgunzo/uruntime/releases/tag/v0.8.5)
and its MIT license. It sets the built-in extraction policy to 1 after
verification. Launch needs temporary storage that allows execution.
AppRun points to the normal Linux desktop binary. Login startup stores
the original AppImage path. See [user and build instructions](../development/LINUX_DESKTOP.md#appimage).

HallJoy suggests missing uinput and unambiguous supported vendor interfaces.
Keyboard and mouse event access and K4 onboard remain opt-in. The user
selects permissions and confirms the desktop [polkit prompt](https://polkit.pages.freedesktop.org/polkit/pkexec.1.html).
Grants also affect other applications in the active session.

[Device setup](../../src/HallJoyLinux/src/platform/access_setup.rs) prefers
the system helper. Otherwise it checks the embedded Rust helper against
the build digest, [seals the in-memory file](https://man7.org/linux/man-pages/man2/memfd_create.2.html)
and passes a read-only descriptor on standard input to pkexec. The
prompt can show `/proc/self/fd/0 --halljoy-access`. No privileged process
needs an interpreter or a file from the temporary extraction directory.
The digest checks consistency only. Users must trust the original download.

The [helper](../../src/HallJoyLinux/src/access_helper.rs) revalidates the
selected devices. Only the optional K4 xpad reconnect rule needs a fixed
executable after HallJoy closes. On first grant the helper retains its own
ordinary non-setuid copy in /usr/lib/halljoy without replacing an existing
file. Removing the rule leaves that executable in place. No service is added.

## Evidence and limits

* 13 packaging tests passed. Both local AppImages ran as an ordinary
  user in isolated Debian guests without Python 3 or /dev/fuse. Both
  reported 1.7.2.0 and passed diagnostics and the full catalog check.
  The local files require glibc 2.35 or later. A 700 MiB x86 guest
  could not start the extractor due to its memory check. Both guests
  passed with 1700 MiB. The minimum RAM was not measured.
* On x86-64, denied uinput access produced one setup suggestion in a
  simulated desktop session. With real D-Bus, polkitd and pkexec 122,
  the unprivileged request without an agent was refused without a grant.
  A separate administrator test used the Rust authorization path and
  sealed embedded helper to add and remove the uinput rule. A recording
  stub replaced udevadm. Three Rust checks passed including rejection
  of corrupt helper data, file seals and selector validation.
* ARM64 optimized away the original digest string in the comparison.
  Keep the digest visible via black_box so the packager can still check
  the literal and the complete helper inside both release executables.
  The shared source check passed with 275 files in common with Windows.
  The builds used one compiler job, a 25% CPU cap and a 6 GiB job limit.
* Still check a graphical prompt from a regular desktop account,
  cancellation and retry, live udev ACLs, a physical keyboard, gamepad
  output and login startup. ARM64 authorization is untested.
  No official downloads were replaced.

## Local build/packages files

```text
effb3da2e9a65000567e73c9636a569e978339b6dff8bb23ca0bc4476f1c2856  HallJoy-x86_64.AppImage
214dcba8b5d7c18f3351ea601610fdaff58e2bbabc09e9bfb0dd82da6fb28e77  HallJoy-aarch64.AppImage
```

## Tester handoff status (2026-12-30)

The owner confirmed that the Linux build was sent to testers. Feedback is pending.
