"""Contents of the AppImage and the Arch Linux package. Needs no network or build tools."""
import gzip
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import package_appimage as appimage
import package_arch as arch_package
import package_linux as package
from test_package_linux import elf, helper


class LinuxFormatTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.binary = self.root / "halljoy-linux"
        self.binary.write_bytes(elf())
        self.binary.with_name("halljoy-access").write_bytes(helper())
        self.files = package.payload(self.binary)
        self.installed = package.install_tree(self.files)

    def bundled(self, machine=62):
        for name, owner in appimage.LIBRARIES.items():
            (self.root / name).write_bytes(elf(machine))
            (self.root / owner).mkdir(exist_ok=True)
            (self.root / owner / "copyright").write_bytes(b"license")
        return appimage.libraries("x86_64", self.root, self.root)

    def test_appimage_runs_the_packaged_program_and_carries_licenses(self):
        tree = appimage.tree("x86_64", self.files, self.installed, self.bundled())
        self.assertEqual(tree["usr/bin/halljoy-linux"], self.files["halljoy-linux"])
        self.assertEqual(tree["AppRun"][1], 0o755)
        # An absolute path would start an installed copy instead of this file.
        self.assertIn(b"\nExec=halljoy-linux\n", tree["halljoy.desktop"][0])
        self.assertEqual(tree["halljoy.desktop"], tree["usr/share/applications/halljoy.desktop"])
        for owner in appimage.LIBRARIES.values():
            self.assertIn(f"usr/share/doc/{owner}/copyright", tree)
        # Files beside the program would mark it as a self-updating portable copy.
        self.assertEqual([n for n in tree if n.startswith("usr/bin/")], ["usr/bin/halljoy-linux"])

    def test_appimage_rejects_foreign_libraries_and_a_changed_runtime(self):
        with self.assertRaisesRegex(ValueError, "not built for"):
            self.bundled(183)
        appimage.check_glibc(self.bundled(), "2.34")
        with self.assertRaisesRegex(ValueError, "needs glibc 2.34"):
            appimage.check_glibc(self.bundled(), "2.31")
        with patch.object(appimage, "ROOT", self.root):
            saved = self.root / "build/obj/appimage" / f"runtime-x86_64-{appimage.RUNTIME_SHA256['x86_64'][:12]}"
            saved.parent.mkdir(parents=True)
            saved.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "Unexpected AppImage runtime"):
                appimage.runtime("x86_64")

    def test_arch_package_lists_every_file_and_the_recipe_dependencies(self):
        tree = arch_package.install_tree(self.installed)
        self.assertEqual({k: tree[k] for k in self.installed}, self.installed)
        self.assertIn("usr/lib/systemd/user/halljoy.service", tree)
        info = arch_package.package_info("x86_64", "1.7.2", "2.35", tree).decode().splitlines()
        for line in ("pkgver = 1.7.2-1", "arch = x86_64", "depend = glibc>=2.35", "depend = libxkbcommon-x11",
                     "optdepend = polkit: device access setup from the application"):
            self.assertIn(line, info)
        listed = gzip.decompress(arch_package.manifest(tree)).decode()
        for name in tree:
            self.assertIn(f"\n./{name} ", listed)

    def test_every_format_is_written_or_none(self):
        output = self.root / "out"
        with patch.object(package.package_rpm, "archive", return_value=b"rpm"), \
                patch.object(package.package_arch, "archive", return_value=b"arch"), \
                patch.object(package.package_appimage, "archive", side_effect=ValueError("test")) as image:
            with self.assertRaisesRegex(ValueError, "test"):
                package.package(self.binary, all_formats=output)
            self.assertFalse(output.exists())
            image.side_effect, image.return_value = None, b"appimage"
            package.package(self.binary, all_formats=output)
        self.assertEqual({p.name for p in output.iterdir()}, {
            "HallJoy-Linux-x86_64.tar.gz", "HallJoy-Linux-amd64.deb", "HallJoy-Linux-x86_64.rpm",
            "HallJoy-Linux-x86_64.pkg.tar.zst", "HallJoy-Linux-x86_64.AppImage"})
        self.assertTrue((output / "HallJoy-Linux-x86_64.AppImage").stat().st_mode & 0o100)


if __name__ == "__main__":
    unittest.main()
