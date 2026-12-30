"""Package the verified Linux release binary for x86-64 or AArch64."""

import argparse
import gzip
import io
import re
from pathlib import Path
import struct
import tarfile


if __package__:
    from . import linux_artifacts, package_appimage, package_arch, package_rpm, rpm_file
    from .rust_notices import for_package
    from .package_common import ROOT, bundled_guide, icon_png, project_version, publish
else:
    import linux_artifacts, package_appimage, package_arch, package_rpm, rpm_file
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


def payload(binary, helper=None):
    app = binary.read_bytes()
    arch = architecture(app)
    helper = helper or binary.with_name("halljoy-access")
    if helper.is_symlink() or not helper.is_file():
        raise ValueError("Build both the application and halljoy-access with cargo build --bins")
    tool = helper.read_bytes()
    version = project_version().encode()
    if (architecture(tool) != arch or tool == app or version not in app or version not in tool
            or b"HallJoy access " not in tool or b"70-halljoy-access-" not in tool):
        raise ValueError("Expected the matching HallJoy application and access helper for this version and architecture")

    return {
        "halljoy-linux": (app, 0o755),
        "halljoy-access": (tool, 0o755),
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


def glibc_floor(files):
    app = files["halljoy-linux"][0]
    # Use the actual dynamic symbol requirements of this ELF. A build on a
    # newer CI host can require a newer glibc than the local cross-build.
    versions = []
    for image in [app, files["halljoy-access"][0]]:
        symbols = re.findall(rb"(?<=\0)GLIBC_(\d+(?:\.\d+)+)(?=\0)", image)
        if not symbols:
            raise ValueError("Missing versioned libc symbols")
        versions.extend(symbols)
    return ".".join(map(str, max(tuple(map(int, v.split(b"."))) for v in versions)))


def install_tree(files):
    """All native packages use one tree. Rules are examples until there is explicit consent."""
    data = {
        "usr/bin/halljoy-linux": files["halljoy-linux"],
        "usr/lib/halljoy/halljoy-access": files["halljoy-access"],
        # Plasma 5 compares the canonical first Exec argument with /proc/PID/exe.
        "usr/share/applications/halljoy.desktop": (
            DESKTOP_ENTRY.replace(b"Exec=halljoy-linux\n", b"Exec=/usr/bin/halljoy-linux\n"), 0o644,
        ),
        "usr/share/icons/hicolor/256x256/apps/halljoy.png": files["halljoy.png"],
        "usr/share/doc/halljoy/copyright": files["LICENSE"],
    }
    for name in ("README.md", "60-halljoy-uinput.rules", "THIRD_PARTY_NOTICES.md", "LINUX_KEYBOARD_ROUTES.md"):
        data[f"usr/share/doc/halljoy/{name}"] = files[name]
    return data


def debian_archive(files):
    """Emit the three standard deb(5) members. No maintainer scripts or device grants."""
    app = files["halljoy-linux"][0]
    _, deb_arch = architecture(app)
    version = project_version()
    if version.encode() not in app:
        raise ValueError("The ELF does not contain the current HallJoy version")
    release = version.removesuffix(".0")
    floor = glibc_floor(files)
    data = install_tree(files)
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
        "Recommends: xdg-utils, fontconfig, libasound2t64 | libasound2, xdg-desktop-portal, pkexec | policykit-1, udev, kmod\n"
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


def package(binary, output=None, deb=None, notices=None, helper=None, rpm=None, release_set=None,
            all_formats=None):
    if all_formats is not None and any(p is not None for p in (output, deb, rpm, release_set)):
        raise ValueError("--all-formats selects the standard paths")
    if release_set is not None and any(p is not None for p in (output, deb, helper, rpm)):
        raise ValueError("--release-set selects the standard paths and both executables")
    before = linux_artifacts.source_id() if release_set is not None else None
    helper = helper or binary.with_name("halljoy-access")
    files = payload(binary, helper)
    arch, _ = architecture(files["halljoy-linux"][0])
    stamp = pacman = appimage = None
    if all_formats is not None:
        output, deb, rpm = (all_formats / name for name in linux_artifacts.names(arch))
        pacman = all_formats / f"HallJoy-Linux-{arch}.pkg.tar.zst"
        appimage = all_formats / f"HallJoy-Linux-{arch}.AppImage"
    if release_set is not None:
        output, deb, rpm = (release_set / name for name in linux_artifacts.names(arch))
        stamp = release_set / linux_artifacts.receipt_name(arch)
    if output is None:
        output = ROOT / f"build/packages/HallJoy-Linux-{arch}.tar.gz"
    paths = [p for p in (binary, helper, output, deb, rpm, pacman, appimage, stamp, notices) if p is not None]
    if len({p.resolve() for p in paths}) != len(paths):
        raise ValueError("Sources and output archives must differ")
    for dest in (output, deb, rpm, pacman, appimage, stamp):
        if dest and (dest.is_symlink() or (dest.exists() and not dest.is_file())):
            raise ValueError(f"Expected a regular archive file at {dest}")
    if notices is not None:
        text, mode = files["THIRD_PARTY_NOTICES.md"]
        files["THIRD_PARTY_NOTICES.md"] = (text.rstrip() + b"\n\n" + notices.read_bytes(), mode)
    packages = {output: tar_gz(files)}
    if deb:
        packages[deb] = debian_archive(files)
    if rpm:
        # All formats together must not need a Linux system.
        writer = rpm_file if all_formats is not None else package_rpm
        packages[rpm] = writer.archive(arch, project_version().removesuffix(".0"),
                                       glibc_floor(files), install_tree(files))
    if pacman:
        packages[pacman] = package_arch.archive(arch, project_version().removesuffix(".0"),
                                                glibc_floor(files), install_tree(files))
    if appimage:
        packages[appimage] = package_appimage.archive(arch, glibc_floor(files), files, install_tree(files))
    if stamp:
        packages[stamp] = linux_artifacts.receipt(arch, binary, files, packages, before)
    # Finish all packaging and checks before replacing any output.
    for path, data in packages.items():
        publish(path, data)
    if appimage:
        appimage.chmod(0o755)
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument(
        "--output", type=Path, help="Override build/packages/HallJoy-Linux-<architecture>.tar.gz"
    )
    parser.add_argument("--release-set", type=Path, metavar="DIR",
                        help="Write tar.gz, DEB, RPM and a build receipt from the two Cargo release images")
    parser.add_argument("--all-formats", type=Path, metavar="DIR",
                        help="Write tar.gz, DEB, RPM, Arch Linux package and AppImage")
    parser.add_argument("--helper", type=Path, help="Override the sibling halljoy-access executable")
    parser.add_argument("--rpm", type=Path, help="Also write a Fedora desktop package (requires rpmbuild)")
    parser.add_argument("--deb", type=Path, help="Also write a Debian/Ubuntu desktop package")
    parser.add_argument("--notices", type=Path, help="Reuse a reviewed Linux Rust notice file")
    args = parser.parse_args()
    try:
        with for_package("Linux", args.notices) as appendix:
            print(package(args.binary, args.output, args.deb, appendix, args.helper, args.rpm, args.release_set,
                          args.all_formats))
        if args.deb:
            print(args.deb)
        if args.rpm:
            print(args.rpm)
    except (OSError, ValueError) as error:
        parser.exit(1, f"Could not package HallJoy: {error}\n")


if __name__ == "__main__":
    main()
