"""AppImage: one file that runs on most desktop distributions without installation."""

import hashlib
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import urllib.request

if __package__:
    from .package_common import ROOT, publish
else:
    from package_common import ROOT, publish


# The official loader placed before the file system image. A dated release and
# its hash: the "continuous" file on the same page changes without notice.
RUNTIME = "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-"
RUNTIME_SHA256 = {
    "x86_64": "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d",
    "aarch64": "00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444",
}
MACHINES = {"x86_64": 62, "aarch64": 183}
# Desktops usually have the other X11, Wayland and GL libraries. These are often
# missing, and the window does not open without them on X11.
LIBRARIES = {
    "libxkbcommon.so.0": "libxkbcommon0",
    "libxkbcommon-x11.so.0": "libxkbcommon-x11-0",
    "libxcb-xkb.so.1": "libxcb-xkb1",
}
# Their builds from Ubuntu 22.04. Newer ones would need a newer glibc than HallJoy,
# and a fixed copy allows packaging on another system or processor.
UBUNTU = {
    "x86_64": ("http://archive.ubuntu.com/ubuntu/pool/main/libx/", "amd64", {
        "libxkbcommon/libxkbcommon0_1.4.0-1": "a0470edb237d52b71ad41f755c043164abed01423585ed5ea19525b3baaf84f7",
        "libxkbcommon/libxkbcommon-x11-0_1.4.0-1": "e29c40fab6e0f055218aee4c7e60cd61ea82283229d7ac7ac02e226e92a5b0d5",
        "libxcb/libxcb-xkb1_1.14-3ubuntu3": "4cf69af3ff6a60b63f9f6ea6e7d27471114c6bcbcf3f981f7b88f361029e5eb8",
    }),
    "aarch64": ("http://ports.ubuntu.com/ubuntu-ports/pool/main/libx/", "arm64", {
        "libxkbcommon/libxkbcommon0_1.4.0-1": "451be798e301077cde9d34afe00886e6c77699b1734985c2191a7a4ba783911d",
        "libxkbcommon/libxkbcommon-x11-0_1.4.0-1": "a11f15cd8ecaf166f545acc2dccb0026378e467f841f1dd19248ead79f237162",
        "libxcb/libxcb-xkb1_1.14-3ubuntu3": "2ab72c0e6ca4ace102f330a83055a7655d2ef9b00ff8abc2c217c0aed2980628",
    }),
}
# The system copy wins, so programs that HallJoy starts keep their own libraries.
APP_RUN = b"""#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
if ! PATH="$PATH:/sbin:/usr/sbin" ldconfig -p 2>/dev/null | grep -q 'libxkbcommon-x11\\.so\\.0 (.*64)'; then
    export LD_LIBRARY_PATH="$here/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
exec "$here/usr/bin/halljoy-linux" "$@"
"""


def download(url, name, sha256, what):
    """Fetch a file once and accept only the expected content."""
    saved = ROOT / "build/obj/appimage" / f"{name}-{sha256[:12]}"
    if saved.is_file():
        data = saved.read_bytes()
    else:
        with urllib.request.urlopen(url, timeout=60) as response:
            data = response.read(8 * 1024 * 1024)
    if hashlib.sha256(data).hexdigest() != sha256:
        raise ValueError(f"Unexpected {what}")
    publish(saved, data)
    return saved


def runtime(arch):
    return download(RUNTIME + arch, f"runtime-{arch}", RUNTIME_SHA256[arch],
                    f"AppImage runtime for {arch}").read_bytes()


def ubuntu_libraries(arch):
    tool = shutil.which("dpkg-deb")
    if not tool:
        raise ValueError("The AppImage needs dpkg-deb. Run: sudo apt-get install dpkg")
    site, debian, packages = UBUNTU[arch]
    with tempfile.TemporaryDirectory(prefix="halljoy-appimage-") as work:
        for name, sha256 in packages.items():
            file = f"{name}_{debian}.deb"
            deb = download(site + file, Path(file).name, sha256, f"library package {Path(file).name}")
            subprocess.run([tool, "-x", str(deb), work], check=True, timeout=60)
        root = Path(work)
        return libraries(arch, root / f"usr/lib/{arch}-linux-gnu", root / "usr/share/doc")


def libraries(arch, folder, docs):
    """Read the bundled libraries and their licenses from an unpacked Debian or Ubuntu tree."""
    files = {}
    for name, package in LIBRARIES.items():
        path, license_file = folder / name, docs / package / "copyright"
        if not path.is_file() or not license_file.is_file():
            raise ValueError(f"The library package {package} has no {name} or no license")
        data = path.read_bytes()
        if data[:6] != b"\x7fELF\x02\x01" or struct.unpack_from("<H", data, 18)[0] != MACHINES[arch]:
            raise ValueError(f"{name} is not built for {arch}")
        files[f"usr/lib/{name}"] = (data, 0o644)
        files[f"usr/share/doc/{package}/copyright"] = (license_file.read_bytes(), 0o644)
    return files


def check_glibc(bundled, floor):
    """A newer library would silently raise the required system version."""
    newest = tuple(map(int, floor.split(".")))
    for name, (data, _) in bundled.items():
        for found in re.findall(rb"(?<=\0)GLIBC_(\d+(?:\.\d+)+)(?=\0)", data):
            if tuple(map(int, found.split(b"."))) > newest:
                raise ValueError(f"{name} needs glibc {found.decode()}, HallJoy only {floor}.")


def tree(arch, files, installed, bundled):
    """Add the AppImage entry points to the installation tree shared by all packages."""
    note = (f"This AppImage starts with the runtime of the AppImage project (MIT):\n{RUNTIME}{arch}\n"
            "Source and licenses: https://github.com/AppImage/type2-runtime\n\n"
            "Bundled libraries have their licenses in usr/share/doc.\n").encode()
    return {
        **installed,
        **bundled,
        "usr/share/applications/halljoy.desktop": files["halljoy.desktop"],
        "usr/share/doc/halljoy/APPIMAGE.txt": (note, 0o644),
        "AppRun": (APP_RUN, 0o755),
        "halljoy.desktop": files["halljoy.desktop"],
        "halljoy.png": files["halljoy.png"],
        ".DirIcon": files["halljoy.png"],
    }


def archive(arch, glibc, files, installed):
    tool = shutil.which("mksquashfs")
    if not tool:
        raise ValueError("The AppImage needs mksquashfs. Run: sudo apt-get install squashfs-tools")
    bundled = ubuntu_libraries(arch)
    check_glibc(bundled, glibc)
    contents = tree(arch, files, installed, bundled)
    loader = runtime(arch)
    with tempfile.TemporaryDirectory(prefix="halljoy-appimage-") as work:
        root, image = Path(work) / "AppDir", Path(work) / "image"
        root.mkdir(mode=0o755)
        for name, (data, mode) in contents.items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
            path.chmod(mode)
        for folder in [root, *(p for p in root.rglob("*") if p.is_dir())]:
            folder.chmod(0o755)
        environment = {k: v for k, v in os.environ.items() if k != "SOURCE_DATE_EPOCH"}
        result = subprocess.run(
            [tool, str(root), str(image), "-root-owned", "-noappend", "-no-xattrs", "-quiet", "-no-progress",
             "-comp", "zstd", "-mkfs-time", "0", "-all-time", "0"],
            check=False, capture_output=True, text=True, errors="replace", env=environment, timeout=180)
        if result.returncode:
            raise ValueError(f"mksquashfs failed: {(result.stderr or result.stdout)[-1500:]}")
        return loader + image.read_bytes()
