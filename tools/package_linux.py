"""Package the verified Linux release binary as a reproducible x86-64 archive."""

import argparse
import gzip
import io
import os
from pathlib import Path
import struct
import tarfile
import tempfile


ROOT = Path(__file__).resolve().parents[1]
DESKTOP_ENTRY = b"""[Desktop Entry]
Type=Application
Name=HallJoy
Comment=Use analog keyboard input as a gamepad
Exec=halljoy-linux
Icon=halljoy
Terminal=false
Categories=Game;Utility;
"""
UINPUT_RULE = b'SUBSYSTEM=="misc", KERNEL=="uinput", TAG+="uaccess"\n'


def icon_png():
    icon = (ROOT / "src/HallJoyProject/HallJoy/HallJoy.ico").read_bytes()
    reserved, kind, count = struct.unpack_from("<HHH", icon)
    if reserved or kind != 1:
        raise ValueError("Invalid HallJoy ICO file")
    for index in range(count):
        width, height, _, _, _, _, size, offset = struct.unpack_from(
            "<BBBBHHII", icon, 6 + 16 * index
        )
        png = icon[offset : offset + size]
        if width == height == 0 and png.startswith(b"\x89PNG\r\n\x1a\n"):
            return png
    raise ValueError("HallJoy icon has no 256x256 PNG frame")


def package(binary, output):
    app = binary.read_bytes()
    if (
        len(app) < 64
        or app[:6] != b"\x7fELF\x02\x01"
        or struct.unpack_from("<H", app, 16)[0] not in (2, 3)
        or struct.unpack_from("<H", app, 18)[0] != 62
    ):
        raise ValueError("Expected a little-endian x86-64 Linux ELF executable")

    files = {
        "halljoy-linux": (app, 0o755),
        "halljoy.desktop": (DESKTOP_ENTRY, 0o644),
        "halljoy.png": (icon_png(), 0o644),
        "60-halljoy-uinput.rules": (UINPUT_RULE, 0o644),
        "README.md": ((ROOT / "docs/development/LINUX_DESKTOP.md").read_bytes(), 0o644),
        "LICENSE": ((ROOT / "LICENSE").read_bytes(), 0o644),
        "THIRD_PARTY_NOTICES.md": ((ROOT / "THIRD_PARTY_NOTICES.md").read_bytes(), 0o644),
    }
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=output.parent, delete=False) as temporary:
        temp_path = Path(temporary.name)
        try:
            with gzip.GzipFile(filename="", mode="wb", fileobj=temporary, mtime=0) as compressed:
                with tarfile.open(fileobj=compressed, mode="w", format=tarfile.USTAR_FORMAT) as archive:
                    for name, (payload, mode) in sorted(files.items()):
                        entry = tarfile.TarInfo(name)
                        entry.size = len(payload)
                        entry.mode = mode
                        archive.addfile(entry, io.BytesIO(payload))
            temporary.close()
            os.replace(temp_path, output)
        finally:
            temporary.close()
            temp_path.unlink(missing_ok=True)
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument(
        "--output", type=Path, default=ROOT / "build/packages/HallJoy-Linux-x86_64.tar.gz"
    )
    args = parser.parse_args()
    if args.binary.resolve() == args.output.resolve():
        parser.error("the source executable and output archive must differ")
    try:
        print(package(args.binary, args.output))
    except (OSError, ValueError) as error:
        parser.exit(1, f"Could not package HallJoy: {error}\n")


if __name__ == "__main__":
    main()
