"""Package the verified Linux release binary for x86-64 or AArch64."""

import argparse
import gzip
import io
import re
from pathlib import Path
import struct
import tarfile


if __package__:
    from .rust_notices import for_package
    from .package_common import ROOT, bundled_guide, icon_png, project_version, publish
else:
    from rust_notices import for_package
    from package_common import ROOT, bundled_guide, icon_png, project_version, publish


DESKTOP_ENTRY = b"""[Desktop Entry]
Type=Application
Name=HallJoy
Comment=Control virtual gamepads and MIDI instruments with an analog keyboard
Exec=halljoy-linux
Icon=halljoy
Terminal=false
Categories=Utility;
StartupWMClass=halljoy
X-KDE-Wayland-Interfaces=org_kde_plasma_window_management
"""
UINPUT_RULE = b'SUBSYSTEM=="misc", KERNEL=="uinput", TAG+="uaccess"\n'


# e_machine -> (portable artifact suffix, Debian architecture). The host
# running the packager may have a completely different CPU and OS.
ELF_TARGETS = {62: ("x86_64", "amd64"), 183: ("aarch64", "arm64")}


def architecture(app):
    if (
        len(app) < 64
        or app[:6] != b"\x7fELF\x02\x01"
        or struct.unpack_from("<H", app, 16)[0] not in (2, 3)
        or struct.unpack_from("<H", app, 18)[0] not in ELF_TARGETS
    ):
        raise ValueError("Expected a little-endian x86-64 or AArch64 Linux ELF executable")
    return ELF_TARGETS[struct.unpack_from("<H", app, 18)[0]]


def payload(binary):
    app = binary.read_bytes()
    architecture(app)

    return {
        "halljoy-linux": (app, 0o755),
        "halljoy.desktop": (DESKTOP_ENTRY, 0o644),
        "halljoy.png": (icon_png(), 0o644),
        "60-halljoy-uinput.rules": (UINPUT_RULE, 0o644),
        "README.md": (bundled_guide("LINUX_DESKTOP.md", {"LINUX_KEYBOARD_ROUTES.md"}), 0o644),
        "LINUX_KEYBOARD_ROUTES.md": (bundled_guide("LINUX_KEYBOARD_ROUTES.md"), 0o644),
        "LICENSE": ((ROOT / "LICENSE").read_bytes(), 0o644),
        "THIRD_PARTY_NOTICES.md": ((ROOT / "THIRD_PARTY_NOTICES.md").read_bytes(), 0o644),
    }


def tar_gz(files, directories=False):
    buffer = io.BytesIO()
    with gzip.GzipFile(filename="", mode="wb", fileobj=buffer, mtime=0) as compressed:
        with tarfile.open(fileobj=compressed, mode="w", format=tarfile.USTAR_FORMAT) as archive:
            if directories:
                parents = {p.as_posix() for name in files for p in Path(name).parents}
                for name in sorted(parents - {"."}):
                    entry = tarfile.TarInfo(f"./{name}/")
                    entry.type = tarfile.DIRTYPE
                    entry.mode = 0o755
                    archive.addfile(entry)
            for name, (payload, mode) in sorted(files.items()):
                entry = tarfile.TarInfo(("./" if directories else "") + name)
                entry.size = len(payload)
                entry.mode = mode
                archive.addfile(entry, io.BytesIO(payload))
    return buffer.getvalue()


def debian_archive(files):
    """Emit the three standard deb(5) members. No maintainer scripts or device grants."""
    app = files["halljoy-linux"][0]
    _, deb_arch = architecture(app)
    version = project_version()
    if version.encode() not in app:
        raise ValueError("The ELF does not contain the current HallJoy version")
    release = version.removesuffix(".0")
    # Use the actual dynamic symbol requirements of this ELF. A build on a
    # newer CI host can require a newer glibc than the local cross-build.
    versions = re.findall(rb"(?<=\0)GLIBC_(\d+(?:\.\d+)+)(?=\0)", app)
    if not versions:
        raise ValueError("Cannot determine the glibc requirement")
    floor = ".".join(map(str, max(tuple(map(int, v.split(b"."))) for v in versions)))
    data = {
        "usr/bin/halljoy-linux": files["halljoy-linux"],
        # Plasma 5 compares the canonical first Exec argument with /proc/PID/exe.
        "usr/share/applications/halljoy.desktop": (
            DESKTOP_ENTRY.replace(b"Exec=halljoy-linux\n", b"Exec=/usr/bin/halljoy-linux\n"), 0o644,
        ),
        "usr/share/icons/hicolor/256x256/apps/halljoy.png": files["halljoy.png"],
        "usr/share/doc/halljoy/copyright": files["LICENSE"],
    }
    for name in ("README.md", "60-halljoy-uinput.rules", "THIRD_PARTY_NOTICES.md", "LINUX_KEYBOARD_ROUTES.md"):
        data[f"usr/share/doc/halljoy/{name}"] = files[name]
    size = sum((len(content) + 1023) // 1024 for content, _ in data.values())
    control = (
        "Package: halljoy\n"
        f"Version: {release}\n"
        f"Architecture: {deb_arch}\n"
        "Section: games\n"
        "Priority: optional\n"
        "Maintainer: HallJoy local builds <halljoy@build.invalid>\n"
        "Homepage: https://github.com/PashOK7/HallJoy\n"
        f"Installed-Size: {size}\n"
        f"Depends: libc6 (>= {floor}), libgcc-s1, libxkbcommon0, libgl1, libegl1, "
        # winit, xkbcommon-dl and glutin load these with dlopen. They
        # are not listed in the binary's DT_NEEDED entries.
        "libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxkbcommon-x11-0, "
        "libwayland-client0, libwayland-egl1\n"
        "Recommends: xdg-utils, fontconfig, libasound2t64 | libasound2\n"
        "Description: Analog keyboard mapper for virtual gamepads and MIDI\n"
        " HallJoy maps key travel and mouse input to gamepad controls or MIDI notes.\n"
        " See /usr/share/doc/halljoy/README.md for device permissions.\n"
    ).encode()

    def member(name, content):
        fields = f"{name:<16}{0:<12}{0:<6}{0:<6}{'100644':<8}{len(content):<10}\x60\n".encode()
        if len(fields) != 60:
            raise ValueError("Invalid archive member")
        return fields + content + (b"\n" if len(content) % 2 else b"")

    return b"".join((
        b"!<arch>\n",
        member("debian-binary", b"2.0\n"),
        member("control.tar.gz", tar_gz({"control": (control, 0o644)})),
        member("data.tar.gz", tar_gz(data, directories=True)),
    ))


def package(binary, output=None, deb=None, notices=None):
    files = payload(binary)
    if output is None:
        arch, _ = architecture(files["halljoy-linux"][0])
        output = ROOT / f"build/packages/HallJoy-Linux-{arch}.tar.gz"
    paths = [p for p in (binary, output, deb, notices) if p is not None]
    if len({p.resolve() for p in paths}) != len(paths):
        raise ValueError("Sources and output archives must differ")
    if notices is not None:
        text, mode = files["THIRD_PARTY_NOTICES.md"]
        files["THIRD_PARTY_NOTICES.md"] = (text.rstrip() + b"\n\n" + notices.read_bytes(), mode)
    if deb:
        publish(deb, debian_archive(files))
    return publish(output, tar_gz(files))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument(
        "--output", type=Path, help="Override build/packages/HallJoy-Linux-<architecture>.tar.gz"
    )
    parser.add_argument("--deb", type=Path, help="Also write a Debian/Ubuntu desktop package")
    parser.add_argument("--notices", type=Path, help="Reuse a reviewed Linux Rust notice file")
    args = parser.parse_args()
    try:
        with for_package("Linux", args.notices) as appendix:
            print(package(args.binary, args.output, args.deb, appendix))
        if args.deb:
            print(args.deb)
    except (OSError, ValueError) as error:
        parser.exit(1, f"Could not package HallJoy: {error}\n")


if __name__ == "__main__":
    main()
