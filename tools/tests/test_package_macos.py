"""Check architecture, framework and bundle invariants without running the app."""
import io
from pathlib import Path
import plistlib
import struct
import sys
import tempfile
import unittest
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import package_macos as mac


def executable(arch, libraries=("AppKit", "CoreText", "CoreGraphics", "IOKit"),
               version=None, platform=1, minimum=12):
    commands = [
        struct.pack("<6I", 0x32, 24, platform, minimum << 16, 0, 0),
        struct.pack("<IIQQ", 0x80000028, 24, 1024, 0),
    ]
    for name in libraries:
        label = f"/System/Library/Frameworks/{name}.framework/Versions/A/{name}\0".encode()
        label += bytes(-len(label) % 8)
        commands.append(struct.pack("<6I", 12, 24 + len(label), 24, 0, 0, 0) + label)
    blob = b"".join(commands)
    header = struct.pack("<8I", 0xFEEDFACF, arch, 3 if arch == mac.X86_64 else 0,
                         2, len(commands), len(blob), 0, 0)
    return (header + blob).ljust(1024, b"\0") + (version or mac.project_version()).encode() + b"--diagnose"


class MacBundle(unittest.TestCase):
    def setUp(self):
        self.arm = executable(mac.ARM64)
        self.intel = executable(mac.X86_64)

    def test_bundle_includes_all_interface_languages(self):
        info = plistlib.loads(mac.info_plist(mac.project_version()))
        self.assertEqual(info["CFBundleLocalizations"],
                         "en ko ja ru es it fr de zh-Hans uk pl pt zh-Hant ar hi id tr vi bn ur fa nl ro".split())

    def test_universal_header_and_contents(self):
        data = mac.universal(self.arm, self.intel, mac.project_version())
        self.assertEqual(struct.unpack_from(">II", data), (0xCAFEBABE, 2))
        end = 48
        for offset, cpu, subtype, expected in ((8, mac.X86_64, 3, self.intel), (28, mac.ARM64, 0, self.arm)):
            arch, sub, start, size, align = struct.unpack_from(">IIIII", data, offset)
            self.assertEqual((arch, sub, size), (cpu, subtype, len(expected)))
            self.assertGreaterEqual(start, end)
            self.assertEqual(start % (1 << align), 0)
            self.assertEqual(data[start:start+size], expected)
            end = start+size
        self.assertEqual(end, len(data))

    def test_intel_lib64_bit_is_preserved_without_admitting_other_cpu_subtypes(self):
        def changed(blob, subtype):
            return blob[:8] + struct.pack("<I", subtype) + blob[12:]

        intel = changed(self.intel, 0x80000003)
        data = mac.universal(self.arm, intel, mac.project_version())
        self.assertEqual(struct.unpack_from(">I", data, 12)[0], 0x80000003)
        self.assertEqual(data[16384:16384+len(intel)], intel)
        for arm, x86 in ((self.arm, changed(intel, 0x80000008)),
                         (self.arm, changed(intel, 0x40000003)),
                         (changed(self.arm, 0x80000000), self.intel),
                         (changed(self.arm, 2), self.intel)):
            with self.assertRaises(ValueError):
                mac.universal(arm, x86, mac.project_version())

    def test_reject_wrong_cpu_release_platform_and_cli(self):
        for bad in (self.intel, self.arm[:110], self.arm[:7],
                    executable(mac.ARM64, version="0.0.0.1"),
                    executable(mac.ARM64, libraries=("CoreGraphics", "IOKit")),
                    executable(mac.ARM64, minimum=13),
                    executable(mac.ARM64, platform=2),
                    self.arm.replace(b"/System/", b"/Users//"),
                    self.arm[:36] + bytes(4) + self.arm[40:]):
            with self.assertRaises(ValueError):
                mac.universal(bad, self.intel, mac.project_version())

    def test_bundle_layout_identity_and_rights(self):
        archive = mac.archive(self.arm, self.intel, b"extra-notice")
        self.assertEqual(archive, mac.archive(self.arm, self.intel, b"extra-notice"))
        with zipfile.ZipFile(io.BytesIO(archive)) as z:
            self.assertIsNone(z.testzip())
            self.assertEqual(len(set(z.namelist())), len(z.namelist()))
            for item in z.infolist():
                self.assertTrue(item.filename.startswith(mac.CONTENTS))
                self.assertNotIn("..", item.filename.split("/"))
                is_exe = item.filename == mac.CONTENTS + "MacOS/HallJoy"
                self.assertEqual(item.external_attr >> 16, 0o100755 if is_exe else 0o100644)
            info = plistlib.loads(z.read(mac.CONTENTS + "Info.plist"))
            self.assertEqual(info["CFBundleExecutable"], "HallJoy")
            self.assertEqual(info["CFBundleIdentifier"], mac.BUNDLE)
            self.assertEqual(info["CFBundleShortVersionString"], ".".join(mac.project_version().split(".")[:3]))
            launcher = plistlib.loads(z.read(mac.CONTENTS + "Library/LaunchAgents/" + mac.LOGIN_FILE))
            self.assertIn("HallJoy.app/" + launcher["BundleProgram"], z.namelist())
            self.assertEqual(launcher["ProgramArguments"], ["HallJoy", "--startup"])
            resources = mac.CONTENTS + "Resources/"
            icon = z.read(resources + info["CFBundleIconFile"])
            self.assertEqual(struct.unpack_from(">4sI", icon), (b"icns", len(icon)))
            self.assertEqual(icon[16:], mac.icon_png())
            self.assertFalse(plistlib.loads(z.read(resources + "PrivacyInfo.xcprivacy"))["NSPrivacyTracking"])
            self.assertIn(b"extra-notice", z.read(resources + "THIRD_PARTY_NOTICES.md"))
            guide = z.read(resources + "README.md")
            self.assertIn(b"](THIRD_PARTY_NOTICES.md)", guide)
            self.assertNotIn(b"](../", guide)
            self.assertTrue(z.read(resources + "LICENSE"))

    def test_invalid_archive_cannot_overwrite_its_input_or_a_good_package(self):
        with tempfile.TemporaryDirectory() as tmp:
            a, b, out = (Path(tmp) / s for s in ("arm", "intel", "out.zip"))
            a.write_bytes(self.arm)
            b.write_bytes(self.intel)
            mac.package(a, b, out)
            saved = out.read_bytes()
            with self.assertRaises(ValueError):
                mac.package(a, b, a)
            self.assertEqual(a.read_bytes(), self.arm)
            with self.assertRaises(ValueError):
                mac.package(b, a, out)
            self.assertEqual(out.read_bytes(), saved)


if __name__ == "__main__":
    unittest.main()
