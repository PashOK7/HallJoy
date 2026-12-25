"""Reject incompatible Rust libraries and broken Android host declarations."""
from pathlib import Path
import os
from unittest.mock import call, patch
import struct
import sys
import tempfile
from types import SimpleNamespace
import unittest
import xml.etree.ElementTree as ET
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import package_android as package


def elf(abi="arm64-v8a", page=16384, version=None, defined=True, flags=5):
    image = bytearray(1536)
    marker = (version or package.project_version()).encode()
    image[1380:1380+len(marker)] = marker
    struct.pack_into("<16sHHIQQQIHHHHHH", image, 0, b"\x7fELF\x02\x01\x01",
                     3, package.ABIS[abi][1], 1, 0, 64, 128, 0, 64, 56, 1, 64, 4, 0)
    struct.pack_into("<IIQQQQQQ", image, 64, 1, flags, 0, 0, 0, 1536, 1536, page)
    struct.pack_into("<IIQQQQIIQQ", image, 192, 0, 11, 0, 0, 400, 48, 2, 0, 8, 24)
    names = b"\0ANativeActivity_onCreate\0android_main\0"
    struct.pack_into("<IIQQQQIIQQ", image, 256, 0, 3, 0, 0, 500, len(names), 0, 0, 1, 0)
    image[500:500+len(names)] = names
    for pos, index in ((400, 1), (424, names.index(b"android_main"))):
        struct.pack_into("<IBBHQQ", image, pos, index, 18, 0, 3 if defined else 0, 0, 0)
    return bytes(image)


def fake_apk(path, libraries, align=True, compress=False):
    with zipfile.ZipFile(path, "x") as z:
        z.writestr("AndroidManifest.xml", b"manifest")
        z.writestr("resources.arsc", b"resources")
        z.writestr("classes.dex", b"dex\n" + b"\0".join(
            f"Lorg/halljoy/android/{name};".encode() for name in package.JAVA_CLASSES))
        z.writestr("assets/THIRD_PARTY_NOTICES.md", b"notices")
        for abi, name in package.LIBRARIES.items():
            entry = zipfile.ZipInfo(name)
            if align:
                padding = -(z.fp.tell() + 30 + len(name) + 4) % package.PAGE
                entry.extra = struct.pack("<HH", 0xD935, padding) + bytes(padding)
            z.writestr(entry, libraries[abi], zipfile.ZIP_DEFLATED if compress else zipfile.ZIP_STORED)


class AndroidPackage(unittest.TestCase):
    def test_ndk_build_is_bounded_and_signing_credentials_stay_out_of_cargo(self):
        with tempfile.TemporaryDirectory(prefix="tool chain ") as tmp:
            root = Path(tmp)
            for arch, _ in package.ABIS.values():
                triple = arch + "-linux-android"
                for tool in ("clang.exe", "clang", "llvm-ar.exe", "llvm-ar",
                             triple + "28-clang.cmd", triple + "28-clang"):
                    file = root / tool
                    if not file.exists():
                        file.touch(exist_ok=False)
                with self.assertRaisesRegex(ValueError, "Missing Rust"):
                    package.native_environment(root, root, arch, root)
                target = root / "lib/rustlib" / triple / "lib"
                target.mkdir(parents=True)
                (target / "libcore-test.rlib").touch(exist_ok=False)
                with patch.dict(os.environ, {package.PASSWORD: "test-only"}):
                    env = package.native_environment(root, root, arch, root)
                    self.assertNotIn(package.PASSWORD, package.build_environment(root))
                self.assertNotIn(package.PASSWORD, env)
                self.assertEqual(env["CARGO_BUILD_JOBS"], "2")
                self.assertEqual(env["RUST_TEST_THREADS"], "1")
                flags = env["CARGO_ENCODED_RUSTFLAGS"].split("\x1f")
                self.assertIn("--sysroot=" + root.as_posix(), flags)
                self.assertIn("-Clink-arg=--target=" + triple + "28", flags)
                self.assertIn("-Clink-arg=-Wl,-z,max-page-size=16384", flags)

    def test_build_checks_the_actual_app_library_for_both_architectures(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            args = SimpleNamespace(ndk=root, target_dir=root, rust_sysroot=None,
                                   checks_apk=root / "checks.apk")
            with (patch.object(package, "ndk_host", return_value="test"),
                  patch.object(package, "native_environment", return_value={}),
                  patch.object(package.subprocess, "run") as run,
                  patch.object(package, "shared_sources", return_value={"module"}) as check,
                  patch("builtins.print") as announce):
                package.build(args)
                self.assertEqual(len(run.call_args_list), 3)
                self.assertEqual(announce.call_count, 2)
                self.assertEqual(check.call_args_list, [
                    call(root / f"{arch}-linux-android/release/libhalljoy.d", "android")
                    for arch in ("aarch64", "x86_64")
                ])
                check.side_effect = ValueError("missing shared modules")
                run.reset_mock()
                with self.assertRaisesRegex(ValueError, "missing shared modules"):
                    package.build(args)
                self.assertEqual(len(run.call_args_list), 2)
                self.assertEqual(announce.call_count, 2)

    def test_build_rejects_missing_tools_and_unknown_target(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with self.assertRaisesRegex(ValueError, "NDK tool"):
                package.native_environment(root, root, "aarch64")
            with self.assertRaisesRegex(ValueError, "architecture"):
                package.native_environment(root, root, "armeabi-v7a")

    def test_shared_version(self):
        code = package.version_code
        self.assertLess(code("1.7.0.8"), code("1.7.0.9"))
        self.assertLess(code("1.7.0.999"), code("1.7.1.0"))
        self.assertLess(code("1.7.99.999"), code("1.8.0.0"))
        for bad in ["1.7", "0.0.0.0", "1.7.100.0", "1.7.0.1000"]:
            with self.assertRaises(ValueError):
                code(bad)

    def test_reject_stale_wrong_abi_unaligned_or_unresolved(self):
        for abi in package.ABIS:
            package.check_native(elf(abi), abi, package.project_version())
        for data in [elf("x86_64"), elf(page=4096), elf(version="stale"),
                     elf(defined=False), elf(flags=7), elf()[:456], elf()[:44],
                     elf().replace(b"android_main", b"ANDROID_MAIN")]:
            with self.assertRaises(ValueError):
                package.check_native(data, "arm64-v8a", package.project_version())

    def test_apk_direct_load_and_correspondence(self):
        libs = {abi: elf(abi) for abi in package.ABIS}
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "ok.apk"
            fake_apk(path, libs)
            package.verify_apk(path, libs, b"notices")
            with self.assertRaises(ValueError):
                package.verify_apk(path, dict(libs, x86_64=elf()), b"notices")
            for n, (align, compress) in enumerate([(False, False), (True, True)]):
                bad = Path(temp) / f"bad{n}.apk"
                fake_apk(bad, libs, align, compress)
                with self.assertRaises(ValueError):
                    package.verify_apk(bad, libs, b"notices")

    def test_no_privileged_access_and_midi_requires_system_binder(self):
        android = "{http://schemas.android.com/apk/res/android}"
        manifest = ET.parse(package.APP / "AndroidManifest.xml").getroot()
        self.assertEqual(manifest.get("package"), package.APP_ID)
        self.assertEqual({e.get(android+"name") for e in manifest.findall("uses-permission")},
                         {"android.permission.INTERNET"})
        self.assertEqual(manifest.find("application").get(android+"extractNativeLibs"), "false")
        service = manifest.find("application/service")
        self.assertEqual(service.get(android+"permission"), "android.permission.BIND_MIDI_DEVICE_SERVICE")
        metadata = service.find("meta-data")
        self.assertEqual(metadata.get(android+"resource"), "@xml/midi_device")
        ports = ET.parse(package.APP / "res/xml/midi_device.xml").getroot()
        self.assertEqual(len(ports.findall("device/output-port")), 1)
        self.assertEqual(len(ports.findall("device/input-port")), 0)


    def test_checks_run_only_in_a_separate_test_package(self):
        android = "{http://schemas.android.com/apk/res/android}"
        main = ET.parse(package.APP / "AndroidManifest.xml").getroot()
        self.assertIsNone(main.find("instrumentation"))
        check_dir = package.APP / "tests" / "instrumentation"
        tests = ET.parse(check_dir / "AndroidManifest.xml").getroot()
        self.assertEqual(tests.get("package"), "org.halljoy.tests")
        self.assertEqual(tests.find("instrumentation").get(android+"targetPackage"), package.APP_ID)
        self.assertEqual(tests.find("application").get(android+"testOnly"), "true")
        self.assertEqual(tests.findall("uses-permission"), [])
        self.assertEqual(tests.findall("application/activity"), [])
        self.assertTrue((check_dir / "HallJoyChecks.java").is_file())
        self.assertTrue((check_dir / "provider.rs").is_file())
        with self.assertRaisesRegex(ValueError, "test library"):
            package.check_native(elf(), "arm64-v8a", package.project_version(), checks=True)
        self.assertFalse(any((package.APP / "java").rglob("HallJoyChecks.java")))


if __name__ == "__main__":
    unittest.main()
