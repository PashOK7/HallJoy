"""Artwork, release identity and safe publication shared by desktop packages."""
import os
from pathlib import Path
import re
import struct
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def project_version():
    """The app owns the version. Detect a stale reference in a full checkout."""
    version = (ROOT / "src/HallJoyApp/VERSION").read_text(encoding="utf-8").strip()
    if not re.fullmatch(r"[0-9]{1,5}(?:\.[0-9]{1,5}){3}", version) or any(
        int(part) > 65535 for part in version.split(".")
    ):
        raise ValueError("Invalid shared HallJoy version")
    reference = ROOT / "src/HallJoyProject/HallJoy/version.h"
    if reference.is_file():
        header = reference.read_text(encoding="utf-8")
        declared = re.findall(r'^#define HALLJOY_VERSION_STRING_FULL "([^"]+)"$', header, re.M)
        if declared != [version]:
            raise ValueError("Shared Rust application version differs from version.h")
    return version


def bundled_guide(name, included=()):
    """Keep local links usable when the application is extracted without its sources."""
    text = (ROOT / "docs/development" / name).read_text(encoding="utf-8")

    def rewrite(link):
        label, target = link.groups()
        if target == "../legal/rust/README.md":
            return "[Bundled Rust dependency notices](THIRD_PARTY_NOTICES.md)"
        if target.startswith(("https://", "http://", "#")) or target.partition("#")[0] in included:
            return link[0]
        return label

    return re.sub(r"\[([^\]\n]+)\]\(([^)\n]+)\)", rewrite, text).encode("utf-8")


def icon_png():
    catalog = ROOT / "src/HallJoyApp/catalog"
    icon = (catalog / "HallJoy.ico").read_bytes()
    if len(icon) < 6:
        raise ValueError("Truncated HallJoy icon")
    reserved, kind, count = struct.unpack_from("<HHH", icon)
    if reserved or kind != 1 or 6 + 16 * count > len(icon):
        raise ValueError("Invalid HallJoy ICO file")
    for index in range(count):
        width, height, _, _, _, _, size, offset = struct.unpack_from(
            "<BBBBHHII", icon, 6 + 16 * index
        )
        if width or height:
            continue
        png = (catalog / "desktop_icon.png").read_bytes()
        if (len(png) != size or offset < 6 + count * 16 or png != icon[offset : offset + size]
                or not png.startswith(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR" + struct.pack(">II", 256, 256))):
            raise ValueError("Shared PNG differs from the 256x256 HallJoy icon")
        return png
    raise ValueError("HallJoy icon has no 256x256 PNG frame")


def publish(output, data):
    if output.is_symlink():
        raise ValueError("Refusing to overwrite an archive symlink")
    prior = output.read_bytes() if output.exists() else None
    if prior == data:
        return output
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=output.parent, delete=False) as temporary:
        temp_path = Path(temporary.name)
        try:
            temporary.write(data)
            temporary.close()
            if output.is_symlink() or (output.read_bytes() if output.exists() else None) != prior:
                raise ValueError("Archive changed during publication")
            os.replace(temp_path, output)
        finally:
            temporary.close()
            temp_path.unlink(missing_ok=True)
    return output
