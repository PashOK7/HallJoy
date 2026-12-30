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

## How to install

| File | Install | First start |
| --- | --- | --- |
| Windows `.exe` | Nothing to install, open it | SmartScreen may warn: **More info**, **Run anyway** |
| Windows `-setup.exe` | Open it and follow the steps | The same warning, once for the setup |
| Windows `-portable.zip` | Extract the folder and open `HallJoy.exe` in it | The same warning |
| macOS `.dmg` | Open it, drag HallJoy to **Applications** | See below |
| macOS `.zip` | Extract it, move HallJoy to **Applications** | See below |
| Linux `.AppImage` | `chmod +x HallJoy-Linux-*.AppImage` | Open it. Without FUSE add `--appimage-extract-and-run` |
| Linux `.deb` | `sudo apt install ./HallJoy-Linux-amd64.deb` | HallJoy is in the application menu |
| Linux `.rpm` | `sudo dnf install ./HallJoy-Linux-x86_64.rpm` | HallJoy is in the application menu |
| Linux `.pkg.tar.zst` | `sudo pacman -U HallJoy-Linux-x86_64.pkg.tar.zst` | HallJoy is in the application menu |
| Linux `.tar.gz` | Extract it | Run `./halljoy-linux` in the folder |

**macOS says "Apple could not verify HallJoy".** Click **Done**, not *Move to Trash*. Open
System Settings, **Privacy & Security**, scroll down to Security and click **Open
Anyway**. The button is there for about an hour after the message, and this is needed
once. macOS blocks every program without a paid Apple signature this way. Only allow it
if the file comes from this project.

**Gamepad.** Windows needs ViGEmBus, which HallJoy offers to install. Linux asks once for
access to the devices. macOS does not let HallJoy create a gamepad yet, so there it is a
test version for key travel, Input Overlay and MIDI. Linux needs glibc 2.35 or newer, for
example Ubuntu 22.04.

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
