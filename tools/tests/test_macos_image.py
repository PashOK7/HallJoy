"""Check the local signature, the disk image and the linker names without a Mac."""
import hashlib
from pathlib import Path
import plistlib
import struct
import sys
import tempfile
import unittest
import zlib

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import macos_image as image
import macos_sdk
import package_macos as mac


def program(arch, signature=True):
    """A small program with the commands that the packager and the signer read."""
    def segment(name, offset, size):
        return struct.pack("<II16s4Q4I", 0x19, 72, name, offset, size, offset, size, 1, 1, 0, 0)

    end = 0x6000
    commands = [segment(b"__TEXT", 0, 0x4000), segment(b"__LINKEDIT", 0x4000, end - 0x4000 + 32),
                struct.pack("<6I", 0x32, 24, 1, 12 << 16, 0, 0), struct.pack("<IIQQ", 0x80000028, 24, 1024, 0)]
    for name in ("AppKit", "CoreText", "CoreGraphics", "IOKit"):
        label = f"/System/Library/Frameworks/{name}.framework/Versions/A/{name}\0".encode()
        label += bytes(-len(label) % 8)
        commands.append(struct.pack("<6I", 12, 24 + len(label), 24, 0, 0, 0) + label)
    if signature:
        commands.append(struct.pack("<4I", 0x1D, 16, end, 32))
    body = b"".join(commands)
    data = struct.pack("<8I", 0xFEEDFACF, arch, 3 if arch == mac.X86_64 else 0, 2, len(commands), len(body), 0, 0) + body
    return data.ljust(2048, b"\0").ljust(end, b"x")[:end - 64] + (mac.project_version().encode() + b"--diagnose").ljust(96, b"\0")


def blobs(data):
    """The parts of the signature of a thin program, by their type."""
    offset = 32
    for _ in range(struct.unpack_from("<I", data, 16)[0]):
        command, size = struct.unpack_from("<II", data, offset)
        if command == 0x1D:
            start, length = struct.unpack_from("<II", data, offset + 8)
        offset += size
    signature = data[start:start + length]
    magic, total, count = struct.unpack_from(">3I", signature)
    assert magic == 0xFADE0CC0 and total <= length and start + length == len(data)
    index = [struct.unpack_from(">II", signature, 12 + 8 * i) for i in range(count)]
    return start, {kind: signature[at:at + struct.unpack_from(">I", signature, at + 4)[0]] for kind, at in index}


class MacImage(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.archive = mac.archive(program(mac.ARM64), program(mac.X86_64), b"extra-notice")
        cls.files = image.signed(cls.archive)

    def test_the_signature_covers_the_program_and_every_file(self):
        app, sealed = self.files[image.EXECUTABLE], self.files[image.SEAL]
        for index in range(2):
            _, _, start, size, _ = struct.unpack_from(">5I", app, 8 + 20 * index)
            data = app[start:start + size]
            limit, parts = blobs(data)
            directory = parts[0]
            version, flags, hashes, name, special, pages, code = struct.unpack_from(">7I", directory, 8)
            self.assertEqual((version, flags, special, code), (0x20400, 2, 3, limit))
            self.assertTrue(directory[name:].startswith(mac.BUNDLE.encode() + b"\0"))
            slot = lambda i: directory[hashes + 32 * i:hashes + 32 * (i + 1)]
            for i in range(pages):
                self.assertEqual(slot(i), hashlib.sha256(data[i * 4096:min(limit, (i + 1) * 4096)]).digest())
            for i, part in ((-1, self.files["Info.plist"]), (-2, parts[2]), (-3, sealed)):
                self.assertEqual(slot(i), hashlib.sha256(part).digest())
        listed = plistlib.loads(sealed)["files2"]
        self.assertEqual(set(listed), set(self.files) - {"Info.plist", image.EXECUTABLE, image.SEAL})
        for name, entry in listed.items():
            self.assertEqual(entry["hash2"], hashlib.sha256(self.files[name]).digest())

    def test_each_variant_has_the_code_for_its_processor(self):
        for suffix, cpu in image.VARIANTS.items():
            app = image.signed(self.archive, cpu)[image.EXECUTABLE]
            if suffix:
                self.assertEqual(struct.unpack_from("<II", app), (0xFEEDFACF, cpu), suffix)
                blobs(app)
            else:
                cpus = {struct.unpack_from(">I", app, 8 + 20 * i)[0] for i in range(2)}
                self.assertEqual(cpus, {mac.ARM64, mac.X86_64})

    def test_a_program_without_room_for_a_signature_is_refused(self):
        with self.assertRaises(ValueError):
            image.sign_slice(program(mac.ARM64, signature=False), b"", b"")

    def test_the_image_contains_the_volume_and_correct_checksums(self):
        raw = bytes(range(256)) * 2500
        data = image.compress(raw)
        trailer = data[-512:]
        self.assertEqual(trailer[:4], b"koly")
        length = struct.unpack_from(">Q", trailer, 32)[0]
        start, size = struct.unpack_from(">2Q", trailer, 216)
        self.assertEqual((start, start + size), (length, len(data) - 512))
        self.assertEqual(struct.unpack_from(">I", trailer, 88)[0], zlib.crc32(data[:length]))
        table = plistlib.loads(data[start:start + size])["resource-fork"]["blkx"][0]["Data"]
        out = b""
        for i in range(struct.unpack_from(">I", table, 200)[0]):
            kind, _, first, count, at, packed = struct.unpack_from(">2I4Q", table, 204 + 40 * i)
            if kind == 0x80000005:
                part = zlib.decompress(data[at:at + packed])
                self.assertEqual((len(out), len(part)), (first * 512, count * 512))
                out += part
        self.assertEqual(out, raw.ljust(len(out), b"\0"))
        self.assertEqual(struct.unpack_from(">I", table, 72)[0], zlib.crc32(out))

    def test_the_linker_names_cover_every_framework(self):
        with tempfile.TemporaryDirectory() as tmp:
            zig = Path(tmp) / "zig"
            (zig / "lib/libc/darwin").mkdir(parents=True)
            (zig / "lib/libc/darwin/libSystem.tbd").write_text("targets: [ x86_64-macos, arm64e-macos, arm64e.x1-macos ]")
            sdk = macos_sdk.write(Path(tmp) / "sdk", zig)
            self.assertIn("arm64-macos", (sdk / "usr/lib/libSystem.tbd").read_text())
            self.assertNotIn("arm64e", (sdk / "usr/lib/libSystem.tbd").read_text())
            appkit = (sdk / "System/Library/Frameworks/AppKit.framework/AppKit.tbd").read_text()
            self.assertIn("'_NSApp'", appkit)
            self.assertIn("ColorSync", (sdk / "System/Library/Frameworks/ApplicationServices.framework/"
                                       "ApplicationServices.tbd").read_text())
            self.assertTrue((sdk / "usr/lib/libobjc.tbd").is_file())


if __name__ == "__main__":
    unittest.main()
