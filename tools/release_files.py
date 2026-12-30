"""List the finished files in build/ and describe them for a release.

BUILD.cmd runs it last. It writes build/SHA256SUMS.txt and build/DOWNLOADS.md, a
table of every file with a link, ready to be the text of a GitHub release.
"""
import argparse
from datetime import datetime
import hashlib
from pathlib import Path
import re
import subprocess

if __package__:
    from .package_common import ROOT, project_version, publish
else:
    from package_common import ROOT, project_version, publish

BUILD = ROOT / "build"
# System, computer, and the files with what each of them is.
FILES = (
    ("Windows 10 and 11", "x64: Intel and AMD", (
        ("HallJoy.exe", "Program, no installation"),
        ("HallJoy-setup.exe", "Installer"),
        ("HallJoy-portable.zip", "Portable: settings stay beside the program"),
    )),
    ("Windows 11", "ARM64: Snapdragon", (
        ("HallJoy-Windows-arm64.exe", "Program, no installation"),
        ("HallJoy-Windows-arm64-setup.exe", "Installer"),
        ("HallJoy-Windows-arm64-portable.zip", "Portable: settings stay beside the program"),
    )),
    ("macOS 12 or newer", "Apple Silicon: M1 and newer", (
        ("HallJoy-macOS-arm64.dmg", "Disk image"),
        ("HallJoy-macOS-arm64.zip", "Application in an archive"),
    )),
    ("macOS 12 or newer", "Intel", (
        ("HallJoy-macOS-x64.dmg", "Disk image"),
        ("HallJoy-macOS-x64.zip", "Application in an archive"),
    )),
    ("macOS 12 or newer", "Both, if you are not sure", (
        ("HallJoy-macOS.dmg", "Disk image"),
        ("HallJoy-macOS.zip", "Application in an archive"),
    )),
    ("Linux", "x86-64: Intel and AMD", (
        ("HallJoy-Linux-x86_64.AppImage", "Any distribution, one file"),
        ("HallJoy-Linux-amd64.deb", "Ubuntu, Debian, Mint"),
        ("HallJoy-Linux-x86_64.rpm", "Fedora"),
        ("HallJoy-Linux-x86_64.pkg.tar.zst", "Arch Linux"),
        ("HallJoy-Linux-x86_64.tar.gz", "Archive, no installation"),
    )),
    ("Linux", "ARM64", (
        ("HallJoy-Linux-aarch64.AppImage", "Any distribution, one file"),
        ("HallJoy-Linux-arm64.deb", "Ubuntu, Debian"),
        ("HallJoy-Linux-aarch64.rpm", "Fedora"),
        ("HallJoy-Linux-aarch64.pkg.tar.zst", "Arch Linux ARM"),
        ("HallJoy-Linux-aarch64.tar.gz", "Archive, no installation"),
    )),
)
NOTES = """## Before you start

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
"""


def origin():
    """The GitHub project that this checkout publishes to."""
    try:
        url = subprocess.run(["git", "config", "--get", "remote.origin.url"], cwd=ROOT, capture_output=True,
                             text=True, check=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        return None
    match = re.search(r"github\.com[/:]([\w.-]+/[\w.-]+?)(?:\.git)?$", url)
    return match and match[1]


def size(number):
    return f"{number / 1_000_000:.1f} MB"


def page(folder, hashes, repository, tag):
    version = project_version().removesuffix(".0")
    lines = [f"# HallJoy {version}", "", "| System | Computer | File | What it is | Size |", "| --- | --- | --- | --- | --- |"]
    for system, computer, files in FILES:
        for name, what in files:
            if name in hashes:
                link = f"[{name}](https://github.com/{repository}/releases/download/{tag}/{name})" if repository else f"`{name}`"
                lines.append(f"| {system} | {computer} | {link} | {what} | {size((folder / name).stat().st_size)} |")
    lines += ["", NOTES, "<details><summary>SHA-256 of every file</summary>", "", "```text",
              *(f"{digest}  {name}" for name, digest in hashes.items()), "```", "", "</details>", ""]
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--since", type=float, default=0, help="Unix time: older files are not part of this build")
    parser.add_argument("--tag", default=f"v{project_version().removesuffix('.0')}-fork", help="Release tag for the links")
    args = parser.parse_args()
    hashes, stale = {}, 0
    for _, _, files in FILES:
        for name, _ in files:
            path = BUILD / name
            if not path.is_file():
                print(f"  missing  {name}")
            elif path.stat().st_mtime < args.since:
                print(f"  old      {name}  {datetime.fromtimestamp(path.stat().st_mtime):%d.%m.%Y %H:%M}")
            else:
                print(f"  new      {name}" if args.since else f"           {name}")
                hashes[name] = hashlib.sha256(path.read_bytes()).hexdigest()
                continue
            stale += 1
    sums = "".join(f"{digest}  {name}\n" for name, digest in hashes.items())
    publish(BUILD / "SHA256SUMS.txt", sums.encode())
    publish(BUILD / "DOWNLOADS.md", page(BUILD, hashes, origin(), args.tag).encode())
    print(f"RELEASE_FILES={'PASS' if not stale else 'INCOMPLETE'} ready={len(hashes)} missing_or_old={stale}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
