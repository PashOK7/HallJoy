"""Container and permission invariants for the two Linux distribution formats."""
import io
from pathlib import Path
import re
import struct
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import package_linux as package


def elf(machine=62):
    version = (package.ROOT / "src/HallJoyApp/VERSION").read_text(encoding="utf-8").strip()
    result = bytearray(64)
    result[:6] = b"\x7fELF\x02\x01"
    struct.pack_into("<HH", result, 16, 3, machine)
    return bytes(result) + version.encode() + b"\0GLIBC_2.9\0GLIBC_2.34\0"


def helper(machine=62):
    return elf(machine) + b"HallJoy access 70-halljoy-access-"


def members(data):
    assert data.startswith(b"!<arch>\n")
    pos = 8
    while pos < len(data):
        header = data[pos:pos + 60]
        assert header[-2:] == b"\x60\n"
        size = int(header[48:58])
        pos += 60
        yield header[:16].strip().decode(), data[pos:pos + size]
        pos += size + (size % 2)
    assert pos == len(data)


def unpack(blob):
    with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as archive:
        return {entry.name.removeprefix("./"): (archive.extractfile(entry).read(), entry.mode)
                for entry in archive if entry.isfile()}


class PackageLinuxTests(unittest.TestCase):
    def test_both_formats_are_deterministic_and_use_the_same_executable(self):
        with tempfile.TemporaryDirectory() as root:
            binary, portable, deb = [Path(root) / name for name in ("app", "hj.tar.gz", "hj.deb")]
            app = elf()
            binary.write_bytes(app)
            binary.with_name("halljoy-access").write_bytes(helper())
            package.package(binary, portable, deb)
            archives = (portable.read_bytes(), deb.read_bytes())
            package.package(binary, portable, deb)
            self.assertEqual(archives, (portable.read_bytes(), deb.read_bytes()))
            loose = unpack(archives[0])
            self.assertEqual(loose["halljoy-linux"], (app, 0o755))
            self.assertIn("LINUX_KEYBOARD_ROUTES.md", loose)
            self.assertNotIn(b"RUST_MIGRATION_PLAN.md", loose["README.md"][0])
            self.assertIn(b"](LINUX_KEYBOARD_ROUTES.md)", loose["README.md"][0])
            self.assertIn(b"](THIRD_PARTY_NOTICES.md)", loose["README.md"][0])
            for guide in ("README.md", "LINUX_KEYBOARD_ROUTES.md"):
                for target in re.findall(r"\]\((?!https?://|#)([^)]+)\)", loose[guide][0].decode()):
                    self.assertIn(target.split("#", 1)[0], loose)
            parts = dict(members(archives[1]))
            self.assertEqual(list(parts), ["debian-binary", "control.tar.gz", "data.tar.gz"])
            self.assertEqual(parts["debian-binary"], b"2.0\n")
            control = unpack(parts["control.tar.gz"])
            self.assertEqual(list(control), ["control"])
            self.assertIn(b"libc6 (>= 2.34)", control["control"][0])
            deps = next(line for line in control["control"][0].splitlines()
                        if line.startswith(b"Depends: ")).removeprefix(b"Depends: ").split(b", ")
            for dep in (b"libx11-xcb1", b"libxcb1", b"libxkbcommon-x11-0", b"libxi6", b"libxcursor1",
                        b"libwayland-client0", b"libwayland-egl1", b"libgl1", b"libegl1"):
                self.assertIn(dep, deps)
            files = unpack(parts["data.tar.gz"])
            self.assertEqual(files["usr/bin/halljoy-linux"], loose["halljoy-linux"])
            self.assertEqual(files["usr/lib/halljoy/halljoy-access"], (helper(), 0o755))
            self.assertEqual(files["usr/lib/halljoy/halljoy-access"], loose["halljoy-access"])
            self.assertFalse(any("polkit" in path or mode & 0o6000 for path, (_, mode) in files.items()))
            desktop, mode = files["usr/share/applications/halljoy.desktop"]
            self.assertEqual(mode, 0o644)
            self.assertIn(b"Exec=/usr/bin/halljoy-linux\n", desktop)
            self.assertEqual(desktop.replace(b"Exec=/usr/bin/", b"Exec="), loose["halljoy.desktop"][0])
            self.assertEqual(
                [line for line in desktop.splitlines() if line.startswith(b"X-KDE-")],
                [b"X-KDE-Wayland-Interfaces=org_kde_plasma_window_management"],
            )
            self.assertEqual(files["usr/share/doc/halljoy/THIRD_PARTY_NOTICES.md"], loose["THIRD_PARTY_NOTICES.md"])
            self.assertTrue(all(path.startswith("usr/") and ".." not in path for path in files))
            self.assertTrue(all("udev/" not in path for path in files))

    def test_both_targets_derive_artifact_names_and_debian_metadata_from_the_elf(self):
        with tempfile.TemporaryDirectory() as root:
            binary, deb = [Path(root) / name for name in ("app", "hj.deb")]
            for machine, suffix, arch in [(62, "x86_64", "amd64"), (183, "aarch64", "arm64")]:
                with self.subTest(machine=machine):
                    binary.write_bytes(elf(machine))
                    binary.with_name("halljoy-access").write_bytes(helper(machine))
                    # Inspect both outputs without writing to build/packages.
                    with patch.object(package, "publish", side_effect=lambda path, data: path) as publish:
                        result = package.package(binary, deb=deb)
                    self.assertEqual(result.name, f"HallJoy-Linux-{suffix}.tar.gz")
                    archives = dict(call.args for call in publish.call_args_list)
                    self.assertEqual(unpack(archives[result])["halljoy-linux"][0], binary.read_bytes())
                    control = unpack(dict(members(archives[deb]))["control.tar.gz"])["control"][0]
                    self.assertIn(f"Architecture: {arch}\n".encode(), control)

    def test_missing_stale_or_mixed_architecture_helper_is_rejected_before_publication(self):
        with tempfile.TemporaryDirectory() as root:
            binary, tool, dest = [Path(root) / name for name in ("app", "halljoy-access", "hj.tar.gz")]
            binary.write_bytes(elf())
            dest.write_bytes(b"untouched")
            version = package.project_version().encode()
            for image in (None, elf(), helper(183), helper().replace(version, b"0.0.0.0")):
                if image is not None:
                    tool.write_bytes(image)
                with self.assertRaises(ValueError):
                    package.package(binary, dest)
                self.assertEqual(dest.read_bytes(), b"untouched")
            tool.write_bytes(helper() + b"\0GLIBC_2.38\0")
            with self.assertRaises(ValueError):
                package.package(binary, tool)
            self.assertIn(b"libc6 (>= 2.38)", unpack(dict(members(
                package.debian_archive(package.payload(binary))))["control.tar.gz"])["control"][0])

    def test_unknown_machine_or_byte_order_does_not_replace_old_package(self):
        with tempfile.TemporaryDirectory() as root:
            binary, deb = [Path(root) / name for name in ("app", "hj.deb")]
            deb.write_bytes(b"untouched")
            for image in (elf(40), elf(0), elf(183)[:5] + b"\x02" + elf(183)[6:]):
                binary.write_bytes(image)
                with self.assertRaises(ValueError):
                    package.package(binary, deb=deb)
                self.assertEqual(deb.read_bytes(), b"untouched")

    def test_dependency_notices_are_preserved_in_both_archives(self):
        with tempfile.TemporaryDirectory() as root:
            binary, portable, deb, notices = [Path(root) / n for n in ("app", "hj.tar.gz", "hj.deb", "notices.md")]
            binary.write_bytes(elf())
            binary.with_name("halljoy-access").write_bytes(helper())
            notices.write_bytes(b"fixture notice")
            package.package(binary, portable, deb, notices)
            text = unpack(portable.read_bytes())["THIRD_PARTY_NOTICES.md"]
            self.assertTrue(text[0].endswith(b"fixture notice"))
            files = unpack(dict(members(deb.read_bytes()))["data.tar.gz"])
            self.assertEqual(text, files["usr/share/doc/halljoy/THIRD_PARTY_NOTICES.md"])
            with self.assertRaises(ValueError):
                package.package(binary, notices, deb, notices)
            self.assertEqual(notices.read_bytes(), b"fixture notice")

    def test_rpm_uses_the_debian_install_tree_and_verifies_exact_files(self):
        for machine, arch in [(62, "x86_64"), (183, "aarch64")]:
            with self.subTest(machine=machine), tempfile.TemporaryDirectory() as root:
                binary = Path(root) / "app"
                binary.write_bytes(elf(machine))
                binary.with_name("halljoy-access").write_bytes(helper(machine))
                files = package.payload(binary)
                tree = package.install_tree(files)
                expected = unpack(dict(members(package.debian_archive(files)))["data.tar.gz"])
                self.assertEqual(tree, expected)
                spec = package.package_rpm.spec(arch, "1.7.1", package.glibc_floor(files), tree)
                self.assertIn(f"ExclusiveArch: {arch}", spec)
                self.assertIn("Requires: glibc >= 2.34", spec)
                self.assertNotIn("%post", spec)
                for name in tree:
                    self.assertIn("/" + name + "\n", spec)
                with self.assertRaises(ValueError):
                    package.package_rpm.spec(arch, "1.7.1", "2.34", {"usr/../x": (b"", 0o644)})
                with self.assertRaises(ValueError):
                    package.package_rpm.metadata(arch, "1.7.1", tree, f"halljoy 1.7.1 1 {arch}\n")

    def test_failed_rpm_build_never_replaces_any_archive(self):
        with tempfile.TemporaryDirectory() as root:
            binary, portable, deb, rpm = [Path(root) / n for n in ("app", "hj.tar.gz", "hj.deb", "hj.rpm")]
            binary.write_bytes(elf())
            binary.with_name("halljoy-access").write_bytes(helper())
            for path in (portable, deb, rpm):
                path.write_bytes(b"untouched")
            with patch.object(package.package_rpm, "archive", side_effect=ValueError("test")) as pack:
                with self.assertRaises(ValueError):
                    package.package(binary, portable, deb, rpm=deb)
                pack.assert_not_called()
                with self.assertRaisesRegex(ValueError, "test"):
                    package.package(binary, portable, deb, rpm=rpm)
                pack.assert_called_once()
            self.assertTrue(all(path.read_bytes() == b"untouched" for path in (portable, deb, rpm)))

    def test_route_guide_accounts_for_the_ordinary_backend_catalog(self):
        manifest = package.ROOT / "src/HallJoyProject/HallJoy/native_analog_backends.def"
        names = re.findall(r"^HALLJOY_NATIVE_BACKEND\((\w+)\)", manifest.read_text(encoding="utf-8"), re.M)
        diagnostic = {
            "AnalogSimulator", "AulaHero84HeDiagnostic", "DrunkDeer", "MchoseAce68Diagnostic",
            "RogAzoth96HeDiagnostic", "Titan68TurboDiagnostic",
        }
        catalog = {name.removesuffix("_GetNativeBackendDescriptor") for name in names}
        routes = package.bundled_guide("LINUX_KEYBOARD_ROUTES.md").decode()
        rows = re.findall(r"^\| `([^|\s]+)` \|", routes, re.M)
        self.assertTrue(rows)
        self.assertCountEqual(rows, catalog - diagnostic)

    def test_bad_input_and_colliding_outputs_leave_source_and_old_packages_unchanged(self):
        with tempfile.TemporaryDirectory() as root:
            binary, portable, deb = [Path(root) / name for name in ("app", "hj.tar.gz", "hj.deb")]
            for path in (binary, portable, deb):
                path.write_bytes(b"untouched")
            for dest, other in ((portable, deb), (portable, binary), (binary, None), (deb, deb)):
                with self.assertRaises(ValueError):
                    package.package(binary, dest, other)
            self.assertTrue(all(path.read_bytes() == b"untouched" for path in (binary, portable, deb)))


if __name__ == "__main__":
    unittest.main()
