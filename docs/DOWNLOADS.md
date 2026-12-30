# Downloads

Every file is on the **Releases** page of the GitHub project. Pick the row of your computer.

| System | Computer | Easiest | Other files |
| --- | --- | --- | --- |
| Windows 10 and 11 | x64: Intel and AMD | `HallJoy.exe` | `HallJoy-setup.exe`, `HallJoy-portable.zip` |
| Windows 11 | ARM64: Snapdragon | `HallJoy-Windows-arm64.exe` | `HallJoy-Windows-arm64-setup.exe`, `HallJoy-Windows-arm64-portable.zip` |
| macOS 12 or newer | Apple Silicon: M1 and newer | `HallJoy-macOS-arm64.dmg` | `HallJoy-macOS-arm64.zip` |
| macOS 12 or newer | Intel | `HallJoy-macOS-x64.dmg` | `HallJoy-macOS-x64.zip` |
| Linux | x86-64: Intel and AMD | `HallJoy-Linux-x86_64.AppImage` | `HallJoy-Linux-amd64.deb`, `HallJoy-Linux-x86_64.rpm`, `HallJoy-Linux-x86_64.pkg.tar.zst`, `HallJoy-Linux-x86_64.tar.gz` |
| Linux | ARM64 | `HallJoy-Linux-aarch64.AppImage` | `HallJoy-Linux-arm64.deb`, `HallJoy-Linux-aarch64.rpm`, `HallJoy-Linux-aarch64.pkg.tar.zst`, `HallJoy-Linux-aarch64.tar.gz` |

`HallJoy-macOS.dmg` works on both kinds of Mac.

## Which one do I have?

- **Windows:** Settings, System, About, System type. *ARM-based processor* means ARM64.
- **macOS:** Apple menu, About This Mac. *Chip Apple M1* or newer is Apple Silicon.
- **Linux:** run `uname -m`. `aarch64` means ARM64.

## Before you start

- **Windows:** the files are not signed, so SmartScreen may warn. The virtual gamepad
  needs ViGEmBus, which HallJoy offers to install.
- **macOS:** a test version without an Apple signature. Allow it under System Settings,
  Privacy & Security, Open Anyway. macOS does not let it create a gamepad yet.
  Key travel, Input Overlay and MIDI are there to try.
- **Linux:** glibc 2.35 or newer, for example Ubuntu 22.04. Make the AppImage
  executable first: `chmod +x HallJoy-Linux-*.AppImage`.

## Check a download

Compare the SHA-256 with the table or with `SHA256SUMS.txt`. It shows that the file was
not damaged, not who published it.

```text
Windows: certutil -hashfile HallJoy.exe SHA256
macOS:   shasum -a 256 HallJoy-macOS.dmg
Linux:   sha256sum HallJoy-Linux-x86_64.AppImage
```

## Make these files

`BUILD.cmd` builds all of them on one Windows computer and writes `build/SHA256SUMS.txt`
and `build/DOWNLOADS.md`, a table with links for the text of a GitHub release. The AppImage,
RPM and Arch packages need WSL with `python3 rpm squashfs-tools zstd`.
