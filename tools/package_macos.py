"""Build a reproducible Universal 2 app from two existing HallJoy release executables.

The archive is local build output. Distribution signing and notarization
belong to the developer's separate macOS release process.
"""
import argparse
import io
from pathlib import Path
import plistlib
import struct
import zipfile

if __package__:
    from .language_packs import language_codes
    from .rust_notices import for_package
    from .package_common import ROOT, bundled_guide, icon_png, project_version, publish
else:
    from language_packs import language_codes
    from rust_notices import for_package
    from package_common import ROOT, bundled_guide, icon_png, project_version, publish


ARM64 = 0x0100000C
X86_64 = 0x01000007
CPU_SUBTYPE_LIB64 = 0x80000000
MIN_OS = 12
BUNDLE = "org.halljoy.desktop"
CONTENTS = "HallJoy.app/Contents/"
RESOURCES = ROOT / "src/HallJoyMac/resources"
LOGIN_FILE = BUNDLE + ".login.plist"


def inspect_macho(data, arch, version):
    """Reject a wrong platform, mismatched build, CLI binary or non-system dylib."""
    if len(data) < 32 or struct.unpack_from("<II", data) != (0xFEEDFACF, arch):
        raise ValueError(f"Expected a thin Mach-O executable for CPU {arch:#x}")
    subtype, filetype, count, size = struct.unpack_from("<IIII", data, 8)
    end = 32 + size
    if filetype != 2 or not (1 <= count <= size // 8) or end > len(data):
        raise ValueError("Invalid Mach-O executable header")
    # ld64.lld may set the Intel 64-bit library capability bit. Keep it
    # intact in the fat header. The x86_64h and arm64e subtypes are distinct.
    if subtype not in {ARM64: (0,), X86_64: (3, 3 | CPU_SUBTYPE_LIB64)}[arch]:
        raise ValueError("Expected arm64 or x86_64 baseline instruction set")
    offset = 32
    entry = platform = False
    libraries = set()
    for _ in range(count):
        if offset + 8 > end:
            raise ValueError("Truncated Mach-O command")
        cmd, length = struct.unpack_from("<II", data, offset)
        if length < 8 or length % 8 or offset + length > end:
            raise ValueError("Invalid Mach-O command bounds")
        if cmd == 0x32 and length >= 24:  # LC_BUILD_VERSION
            target, minimum = struct.unpack_from("<II", data, offset + 8)
            if target != 1 or not 0 < minimum <= (MIN_OS << 16):
                raise ValueError("The executable does not target macOS 12 or earlier")
            platform = True
        elif cmd == 0x80000028 and length == 24:  # LC_MAIN
            entry = end <= struct.unpack_from("<Q", data, offset + 8)[0] < len(data)
        elif cmd & 0x7FFFFFFF in (12, 24, 31, 32, 35):  # load a dynamic library
            start = struct.unpack_from("<I", data, offset + 8)[0] if length >= 24 else 0
            if not 24 <= start < length:
                raise ValueError("Invalid load command for a library")
            path, sep, _ = data[offset + start:offset + length].partition(b"\0")
            if (not sep or b".." in path.split(b"/")
                    or not path.startswith((b"/System/Library/Frameworks/", b"/usr/lib/"))):
                raise ValueError(f"Unexpected run-time dependency {path!r}")
            libraries.add(path.rsplit(b"/", 1)[-1])
        offset += length
    if offset != end or not (platform and entry):
        raise ValueError("Missing or invalid macOS startup commands")
    if not {b"AppKit", b"IOKit", b"CoreGraphics", b"CoreText"} <= libraries:
        raise ValueError("Expected a complete HallJoy desktop build")
    if version.encode("ascii") not in data or b"--diagnose" not in data:
        raise ValueError("Incorrect application or release version")
    return subtype


def universal(arm, intel, version):
    # FAT_MAGIC and fat_arch headers use big endian, independently of CPU.
    # Preserve the input slices byte for byte, including any linker signatures.
    data = bytearray(struct.pack(">II", 0xCAFEBABE, 2) + bytes(40))
    for index, (arch, blob) in enumerate(((X86_64, intel), (ARM64, arm))):
        subtype = inspect_macho(blob, arch, version)
        align = 14
        data.extend(bytes(-len(data) % (1 << align)))
        if len(data) + len(blob) >= 1 << 32:
            raise ValueError("Executable exceeds the Universal 2 container bounds")
        struct.pack_into(">IIIII", data, 8 + 20 * index, arch, subtype, len(data), len(blob), align)
        data.extend(blob)
    return bytes(data)


def localizations():
    language = (ROOT / "src/HallJoyRust/src/language.rs").read_text(encoding="utf-8")
    scripts = {"zh-CN": "zh-Hans", "zh-TW": "zh-Hant"}
    return [scripts.get(code, code) for code in language_codes(language)]


def info_plist(version):
    short = ".".join(version.split(".")[:3])
    return plistlib.dumps({
        "CFBundleDevelopmentRegion": "en",
        "CFBundleDisplayName": "HallJoy",
        "CFBundleExecutable": "HallJoy",
        "CFBundleIdentifier": BUNDLE,
        "CFBundleIconFile": "HallJoy.icns",
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleLocalizations": localizations(),
        "CFBundleName": "HallJoy",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": short,
        "CFBundleVersion": short,
        "LSMinimumSystemVersion": f"{MIN_OS}.0",
        "LSApplicationCategoryType": "public.app-category.utilities",
        "NSHighResolutionCapable": True,
    })


def icns():
    png = icon_png()
    if struct.unpack_from(">II", png, 16) != (256, 256):
        raise ValueError("Expected a 256 pixel HallJoy logo")
    return struct.pack(">4sI4sI", b"icns", 16 + len(png), b"ic08", 8 + len(png)) + png


def login_agent():
    data = (RESOURCES / LOGIN_FILE).read_bytes()
    item = plistlib.loads(data)
    if (item.get("Label") + ".plist" != LOGIN_FILE
            or item.get("BundleProgram") != "Contents/MacOS/HallJoy"
            or item.get("ProgramArguments") != ["HallJoy", "--startup"]
            or item.get("LimitLoadToSessionType") != "Aqua"
            or item.get("RunAtLoad") is not True):
        raise ValueError("Unexpected login item definition")
    return plistlib.dumps(item)


def archive(arm, intel, notices=None):
    version = project_version()
    app = universal(arm, intel, version)
    notice = (ROOT / "THIRD_PARTY_NOTICES.md").read_bytes()
    if notices is not None:
        notice = notice.rstrip() + b"\n\n" + notices
    files = {
        "Info.plist": info_plist(version),
        "MacOS/HallJoy": app,
        "Library/LaunchAgents/" + LOGIN_FILE: login_agent(),
        "Resources/HallJoy.icns": icns(),
        "Resources/PrivacyInfo.xcprivacy": (RESOURCES / "PrivacyInfo.xcprivacy").read_bytes(),
        "Resources/LICENSE": (ROOT / "LICENSE").read_bytes(),
        "Resources/THIRD_PARTY_NOTICES.md": notice,
        "Resources/README.md": bundled_guide("MACOS_DESKTOP.md"),
    }
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", compression=zipfile.ZIP_DEFLATED) as z:
        for path, data in sorted(files.items()):
            item = zipfile.ZipInfo(CONTENTS + path, date_time=(1980, 1, 1, 0, 0, 0))
            item.create_system = 3
            mode = 0o755 if path == "MacOS/HallJoy" else 0o644
            item.external_attr = (0o100000 | mode) << 16
            z.writestr(item, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=6)
    return out.getvalue()


def package(arm, intel, output, notices=None):
    sources = [arm, intel] + ([notices] if notices else [])
    if len({p.resolve() for p in [output, *sources]}) != 1 + len(sources):
        raise ValueError("The input paths and the archive must be distinct")
    extra = notices.read_bytes() if notices else None
    data = archive(arm.read_bytes(), intel.read_bytes(), extra)
    return publish(output, data)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--arm64", type=Path, required=True)
    parser.add_argument("--intel", type=Path, required=True)
    parser.add_argument("--notices", type=Path, help="Reuse a reviewed macOS Rust notice file")
    parser.add_argument("--output", type=Path, default=ROOT / "build/packages/HallJoy-macOS-universal.zip")
    args = parser.parse_args()
    try:
        with for_package("macOS", args.notices) as appendix:
            print(package(args.arm64, args.intel, args.output, appendix))
    except (OSError, ValueError, struct.error) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
