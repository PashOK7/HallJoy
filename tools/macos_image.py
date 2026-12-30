"""Sign HallJoy.app for local use and put it into a disk image, on any system.

The signature is ad hoc: it has no publisher. Apple Silicon does not start
programs without one. The image is a compressed disk image with a file system
that macOS reads, a background picture and a link to Applications.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import io
from pathlib import Path
import plistlib
import struct
import zipfile
import zlib

if __package__:
    from . import package_macos as mac
    from .package_common import ROOT, project_version, publish
else:
    import package_macos as mac
    from package_common import ROOT, project_version, publish

PAGE = 4096
SECTOR = 512
EXECUTABLE = "MacOS/HallJoy"
SEAL = "_CodeSignature/CodeResources"
# One file for every Mac, and a smaller one for each processor.
VARIANTS = {"": None, "-arm64": mac.ARM64, "-x64": mac.X86_64}
WINDOW = ROOT / "src/HallJoyMac/resources/dmg-window.tiff"
# macOS blocks the first start of a program without an Apple signature.
GUIDE = ROOT / "src/HallJoyMac/resources/How to open.txt"
# A fixed time keeps two builds of the same program identical.
TIME = datetime(2026, 1, 1, tzinfo=timezone.utc)

# The rules that codesign writes for an application.
RULES = {
    "^Resources/": True,
    "^Resources/.*\\.lproj/": {"optional": True, "weight": 1000.0},
    "^Resources/.*\\.lproj/locversion.plist$": {"omit": True, "weight": 1100.0},
    "^Resources/Base\\.lproj/": {"weight": 1010.0},
    "^version.plist$": True,
}
RULES2 = {
    ".*\\.dSYM($|/)": {"weight": 11.0},
    "^(.*/)?\\.DS_Store$": {"omit": True, "weight": 2000.0},
    "^(Frameworks|SharedFrameworks|PlugIns|Plug-ins|XPCServices|Helpers|MacOS|Library/(Automator|Spotlight|LoginItems))/":
        {"nested": True, "weight": 10.0},
    "^.*": True,
    "^Info\\.plist$": {"omit": True, "weight": 20.0},
    "^PkgInfo$": {"omit": True, "weight": 20.0},
    "^Resources/": {"weight": 20.0},
    "^Resources/.*\\.lproj/": {"optional": True, "weight": 1000.0},
    "^Resources/.*\\.lproj/locversion.plist$": {"omit": True, "weight": 1100.0},
    "^Resources/Base\\.lproj/": {"weight": 1010.0},
    "^[^/]+$": {"nested": True, "weight": 10.0},
    "^embedded\\.provisionprofile$": {"weight": 20.0},
    "^version\\.plist$": {"weight": 20.0},
}


def seal(files):
    """List the hash of every file except the program and Info.plist."""
    listed = {name: data for name, data in files.items() if name not in ("Info.plist", EXECUTABLE)}
    return plistlib.dumps({
        "files": {n: hashlib.sha1(d).digest() for n, d in listed.items() if n.startswith("Resources/")},
        "files2": {n: {"hash2": hashlib.sha256(d).digest()} for n, d in listed.items()},
        "rules": RULES, "rules2": RULES2,
    })


def blob(magic, body):
    return struct.pack(">II", magic, 8 + len(body)) + body


def sign_slice(data, info, resources):
    """Replace the signature that the linker made with one for the whole app."""
    data = bytearray(data)
    count = struct.unpack_from("<I", data, 16)[0]
    offset, found = 32, {}
    for _ in range(count):
        command, size = struct.unpack_from("<II", data, offset)
        if command == 0x1D:
            found["signature"] = offset
        elif command == 0x19:
            found[bytes(data[offset + 8:offset + 24]).rstrip(b"\0").decode("ascii")] = offset
        offset += size
    if not {"signature", "__TEXT", "__LINKEDIT"} <= found.keys():
        raise ValueError("Link the macOS program with -adhoc_codesign")
    limit, _ = struct.unpack_from("<II", data, found["signature"] + 8)
    text_size = struct.unpack_from("<Q", data, found["__TEXT"] + 48)[0]
    link_offset = struct.unpack_from("<Q", data, found["__LINKEDIT"] + 40)[0]
    if limit % 16 or not link_offset < limit <= len(data):
        raise ValueError("Unexpected signature position")
    identifier = mac.BUNDLE.encode("ascii") + b"\0"
    pages = -(-limit // PAGE)
    requirements = blob(0xFADE0C01, struct.pack(">I", 0))
    special = [resources, requirements, info]
    head = 88
    hashes = head + len(identifier) + 32 * len(special)
    directory_size = hashes + 32 * pages
    start = 12 + 8 * 3
    total = start + directory_size + len(requirements) + 8
    size = -(-total // 16) * 16
    # The hashes cover these header fields, so set them first.
    struct.pack_into("<I", data, found["signature"] + 12, size)
    length = limit + size - link_offset
    struct.pack_into("<Q", data, found["__LINKEDIT"] + 48, length)
    struct.pack_into("<Q", data, found["__LINKEDIT"] + 32, -(-length // 0x4000) * 0x4000)
    del data[limit:]
    directory = struct.pack(">9I4B2I", 0xFADE0C02, directory_size, 0x20400, 2, hashes, head, len(special), pages,
                            limit, 32, 2, 0, 12, 0, 0)
    # No team and no 64-bit size; the program segment of a main executable.
    directory += struct.pack(">2I4Q", 0, 0, 0, 0, text_size, 1)
    directory += identifier + b"".join(hashlib.sha256(part).digest() for part in special)
    directory += b"".join(hashlib.sha256(data[i:i + PAGE]).digest() for i in range(0, limit, PAGE))
    if len(directory) != directory_size:
        raise ValueError("Unexpected code directory size")
    index = struct.pack(">3I", 0xFADE0CC0, total, 3)
    position = start
    for kind, part in ((0, directory), (2, requirements), (0x10000, blob(0xFADE0B01, b""))):
        index += struct.pack(">II", kind, position)
        position += len(part)
    data += (index + directory + requirements + blob(0xFADE0B01, b"")).ljust(size, b"\0")
    return bytes(data)


def signed(archive, only=None):
    """Return the files of the packaged app, signed, by their path in Contents.

    With `only` the program keeps only the code for this processor.
    """
    with zipfile.ZipFile(io.BytesIO(archive)) as z:
        files = {name.removeprefix(mac.CONTENTS): z.read(name) for name in z.namelist()}
    app = files[EXECUTABLE]
    magic, count = struct.unpack_from(">II", app)
    if (magic, count) != (0xCAFEBABE, 2):
        raise ValueError("Expected the Universal 2 program of package_macos.py")
    files[SEAL] = seal(files)
    slices = {}
    for index in range(count):
        cpu, _, start, size, _ = struct.unpack_from(">5I", app, 8 + 20 * index)
        slices[cpu] = sign_slice(app[start:start + size], files["Info.plist"], files[SEAL])
    files[EXECUTABLE] = slices[only] if only else mac.universal(slices[mac.ARM64], slices[mac.X86_64], project_version())
    return files


def app_zip(files):
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", compression=zipfile.ZIP_DEFLATED) as z:
        for path, data in sorted(files.items()):
            item = zipfile.ZipInfo(mac.CONTENTS + path, date_time=(1980, 1, 1, 0, 0, 0))
            item.create_system = 3
            item.external_attr = (0o100000 | (0o755 if path == EXECUTABLE else 0o644)) << 16
            z.writestr(item, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=6)
    return out.getvalue()


def finder_layout(folder):
    """The window that Finder opens: the app, an arrow and Applications."""
    from ds_store import DSStore
    from mac_alias import Alias
    from mac_alias.alias import TargetInfo, VolumeInfo

    volume = VolumeInfo("HallJoy", TIME, b"H+", 5, 0, b"\0\0")
    volume.posix_path = "/Volumes/HallJoy"
    target = TargetInfo(0, "window.tiff", 0, 0, TIME, b"\0" * 4, b"\0" * 4)
    target.folder_name = ".background"
    target.posix_path = "/.background/window.tiff"
    target.carbon_path = "HallJoy:.background:\0window.tiff"
    path = folder / "layout"
    with DSStore.open(str(path), "w+") as store:
        store["."]["vSrn"] = ("long", 1)
        store["."]["bwsp"] = {
            "ShowStatusBar": False, "ShowSidebar": False, "ShowToolbar": False, "ShowTabView": False,
            "ContainerShowSidebar": False, "PreviewPaneVisibility": False, "SidebarWidth": 180,
            "WindowBounds": "{{200, 160}, {660, 468}}",
        }
        store["."]["icvp"] = {
            "viewOptionsVersion": 1, "backgroundType": 2,
            "backgroundImageAlias": Alias(volume=volume, target=target).to_bytes(),
            "backgroundColorRed": 1.0, "backgroundColorGreen": 1.0, "backgroundColorBlue": 1.0,
            "gridOffsetX": 0.0, "gridOffsetY": 0.0, "gridSpacing": 100.0, "arrangeBy": "none",
            "showIconPreview": False, "showItemInfo": False, "labelOnBottom": True,
            "textSize": 13.0, "iconSize": 104.0, "scrollPositionX": 0.0, "scrollPositionY": 0.0,
        }
        store["HallJoy.app"]["Iloc"] = (170, 190)
        store["Applications"]["Iloc"] = (490, 190)
        store[GUIDE.name]["Iloc"] = (330, 330)
    return path.read_bytes()


def volume(files):
    """An ISO 9660 volume with Unix names, rights and the Applications link."""
    import pycdlib

    iso = pycdlib.PyCdlib()
    iso.new(interchange_level=3, rock_ridge="1.09", vol_ident="HallJoy")
    folders = {"": ""}

    def folder(path):
        if path not in folders:
            parent, _, name = path.rpartition("/")
            folders[path] = f"{folder(parent)}/D{len(folders)}"
            iso.add_directory(folders[path], rr_name=name, file_mode=0o040755)
        return folders[path]

    for number, (path, data) in enumerate(sorted(files.items())):
        parent, _, name = path.rpartition("/")
        mode = 0o100755 if path.endswith("/" + EXECUTABLE) else 0o100644
        iso.add_fp(io.BytesIO(data), len(data), f"{folder(parent)}/F{number}.;1", rr_name=name, file_mode=mode)
    iso.add_symlink("/APPS.;1", rr_symlink_name="Applications", rr_path="/Applications")
    out = io.BytesIO()
    iso.write_fp(out)
    iso.close()
    return out.getvalue()


def compress(raw):
    """Wrap a volume in the compressed format of macOS disk images (UDZO)."""
    raw += bytes(-len(raw) % SECTOR)
    sectors, chunk = len(raw) // SECTOR, 512
    data, runs = bytearray(), []
    for first in range(0, sectors, chunk):
        part = raw[first * SECTOR:(first + chunk) * SECTOR]
        packed = zlib.compress(part, 9)
        runs.append((0x80000005, 0, first, len(part) // SECTOR, len(data), len(packed)))
        data += packed
    runs.append((0xFFFFFFFF, 0, sectors, 0, len(data), 0))

    def crc(content):
        return struct.pack(">3I", 2, 32, zlib.crc32(content)) + bytes(124)

    table = struct.pack(">4sI3Q2I", b"mish", 1, 0, sectors, 0, chunk + 8, 0) + bytes(24) + crc(raw)
    table += struct.pack(">I", len(runs)) + b"".join(struct.pack(">2I4Q", *run) for run in runs)
    listing = plistlib.dumps({"resource-fork": {
        "blkx": [{"Attributes": "0x0050", "CFName": "whole disk (HallJoy : 0)", "Data": table, "ID": "0",
                  "Name": "whole disk (HallJoy : 0)"}],
        "plst": [{"Attributes": "0x0050", "Data": bytes(1032), "ID": "0", "Name": ""}],
    }})
    # The checksum of the image covers the checksums of its parts.
    master = crc(struct.pack(">I", zlib.crc32(raw)))
    trailer = struct.pack(">4s3I5Q2I", b"koly", 4, SECTOR, 1, 0, 0, len(data), 0, 0, 1, 1)
    trailer += hashlib.md5(raw).digest() + crc(bytes(data)) + struct.pack(">2Q", len(data), len(listing))
    trailer += bytes(120) + master + struct.pack(">IQ", 1, sectors) + bytes(12)
    if len(trailer) != SECTOR:
        raise ValueError("Unexpected disk image trailer")
    return bytes(data) + listing + trailer


def image(files, folder):
    content = {"HallJoy.app/Contents/" + name: data for name, data in files.items()}
    content[".background/window.tiff"] = WINDOW.read_bytes()
    # With this mark TextEdit does not have to guess the encoding.
    content[GUIDE.name] = b"\xef\xbb\xbf" + GUIDE.read_bytes()
    content[".DS_Store"] = finder_layout(folder)
    return compress(volume(content))


def main():
    import tempfile

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path, help="HallJoy-macOS-universal.zip of package_macos.py")
    parser.add_argument("--output", type=Path, required=True, help="Folder for the disk images and ZIP archives")
    args = parser.parse_args()
    archive = args.archive.read_bytes()
    for suffix, cpu in VARIANTS.items():
        files = signed(archive, cpu)
        publish(args.output / f"HallJoy-macOS{suffix}.zip", app_zip(files))
        with tempfile.TemporaryDirectory(prefix="halljoy-dmg-") as folder:
            publish(args.output / f"HallJoy-macOS{suffix}.dmg", image(files, Path(folder)))
    print(f"MACOS_IMAGE=PASS variants={len(VARIANTS)}")


if __name__ == "__main__":
    main()
