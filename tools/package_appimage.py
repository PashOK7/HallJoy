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
# The system copy wins, so programs that HallJoy starts keep their own libraries.
APP_RUN = b"""#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
if ! PATH="$PATH:/sbin:/usr/sbin" ldconfig -p 2>/dev/null | grep -q 'libxkbcommon-x11\\.so\\.0 (.*64)'; then
    export LD_LIBRARY_PATH="$here/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
exec "$here/usr/bin/halljoy-linux" "$@"
"""


def runtime(arch):
    saved = ROOT / "build/obj/appimage" / f"runtime-{arch}-{RUNTIME_SHA256[arch][:12]}"
    if saved.is_file():
        data = saved.read_bytes()
    else:
        with urllib.request.urlopen(RUNTIME + arch, timeout=60) as response:
            data = response.read(8 * 1024 * 1024)
    if hashlib.sha256(data).hexdigest() != RUNTIME_SHA256[arch]:
        raise ValueError(f"Unexpected AppImage runtime for {arch}")
    publish(saved, data)
    return data


def libraries(arch, folder=None, docs=Path("/usr/share/doc")):
    """Read the bundled libraries and their licenses from a Debian or Ubuntu build host."""
    folder = folder or Path(f"/usr/lib/{arch}-linux-gnu")
    files = {}
    for name, package in LIBRARIES.items():
        path, license_file = folder / name, docs / package / "copyright"
        if not path.is_file() or not license_file.is_file():
            raise ValueError(f"The AppImage needs {name}. Run: sudo apt-get install {package}")
        data = path.read_bytes()
        if data[:6] != b"\x7fELF\x02\x01" or struct.unpack_from("<H", data, 18)[0] != MACHINES[arch]:
            raise ValueError(f"{name} is not built for {arch}")
        files[f"usr/lib/{name}"] = (data, 0o644)
        files[f"usr/share/doc/{package}/copyright"] = (license_file.read_bytes(), 0o644)
    return files


def check_glibc(bundled, floor):
    """Libraries of a newer build host would silently raise the required system version."""
    newest = tuple(map(int, floor.split(".")))
    for name, (data, _) in bundled.items():
        for found in re.findall(rb"(?<=\0)GLIBC_(\d+(?:\.\d+)+)(?=\0)", data):
            if tuple(map(int, found.split(b"."))) > newest:
                raise ValueError(f"{name} needs glibc {found.decode()}, HallJoy only {floor}. "
                                 "Package on the system that built HallJoy.")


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
    bundled = libraries(arch)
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
