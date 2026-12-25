"""Check release version preparation entirely inside an isolated workspace."""
from pathlib import Path
import hashlib
import json
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import package_common
import release


class ReleaseVersion(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        source = release.ROOT / "src/HallJoyProject/HallJoy/version.h"
        self.header = self.root / "src/HallJoyProject/HallJoy/version.h"
        self.app = self.root / "src/HallJoyApp/VERSION"
        self.next = self.root / "docs/releases/RELEASE_NOTES_NEXT.md"
        self.index = self.next.with_name("README.md")
        for path in [self.header, self.app, self.next]:
            path.parent.mkdir(parents=True)
        self.header.write_bytes(source.read_bytes())
        self.app.write_bytes(package_common.project_version().encode() + b"\r\n")
        self.next.write_bytes(b"# Next\n")
        self.index.write_bytes(b"- [1.0.0](RELEASE_NOTES_v1.0.0.md)\n")
        for module in [release, package_common]:
            change = patch.object(module, "ROOT", self.root)
            change.start()
            self.addCleanup(change.stop)

    def test_packaging_uses_the_app_without_a_reference_checkout(self):
        full = package_common.project_version()
        self.header.rename(self.header.with_suffix(".off"))
        self.assertEqual(package_common.project_version(), full)
        for bad in ["1.7", "1.7.0", "1.7.0.0.1", "1.7.0.-1", "0.0.0.65536", "1.7.0.0\n2.1.0.0"]:
            self.app.write_text(bad, encoding="utf-8")
            with self.subTest(version=bad), self.assertRaises(ValueError):
                package_common.project_version()

    def test_png_is_the_shared_windows_icon_frame(self):
        catalog = self.app.parent / "catalog"
        catalog.mkdir()
        source = Path(__file__).resolve().parents[2] / "src/HallJoyApp/catalog"
        png = (source / "desktop_icon.png").read_bytes()
        ico = (source / "HallJoy.ico").read_bytes()
        (catalog / "HallJoy.ico").write_bytes(ico)
        (catalog / "desktop_icon.png").write_bytes(png)
        self.assertEqual(package_common.icon_png(), png)
        for icon, frame in [(b"", png), (ico[:12], png), (ico, png[:-1]),
                            (ico.replace(png, png[:-1] + bytes([png[-1] ^ 1])), png)]:
            (catalog / "HallJoy.ico").write_bytes(icon)
            (catalog / "desktop_icon.png").write_bytes(frame)
            with self.subTest(size=len(icon)), self.assertRaises(ValueError):
                package_common.icon_png()

    def test_move_plan_checks_both_files_and_skips_already_moved_sources(self):
        old = 'src/HallJoyLinux/src/desktop.rs'
        new = 'src/HallJoyApp/src/desktop.rs'
        clone = self.root / '.local/release-test'
        original = b'first version'
        for file in [clone / old, clone / new, self.root / new]:
            file.parent.mkdir(parents=True)
            file.write_bytes(original)
        plan = self.root / 'docs/development/shared_app_moves.json'
        plan.parent.mkdir()
        plan.write_text(json.dumps({'schema': 1, 'moves': [
            {'old': old, 'new': new, 'sha256': hashlib.sha256(original).hexdigest()},
        ]}), encoding='utf8')
        self.assertEqual(release.shared_app_moves(clone, {old}), [old])
        self.assertEqual(release.shared_app_moves(clone, {new}), [])
        (clone / new).write_bytes(b'different')
        with self.assertRaises(SystemExit):
            release.shared_app_moves(clone, {old})
        (clone / new).write_bytes(original)
        (clone / old).write_bytes(b'changed on main')
        with self.assertRaises(SystemExit):
            release.shared_app_moves(clone, {old})
        self.assertEqual((clone / old).read_bytes(), b'changed on main')

    def test_patch_and_hotfix_update_both_sources_preserving_eol(self):
        for version in ["1.7.3", "1.7.3.1", "1.7.3.1", "1.8.0"]:
            release.bump_version(version)
            full = release.full_version(version)
            self.assertEqual(self.app.read_bytes(), full.encode() + b"\r\n")
            self.assertEqual(package_common.project_version(), full)
            self.assertIn("HALLJOY_VERSION_TUPLE " + full.replace(".", ","), self.header.read_text())
            self.assertEqual(self.index.read_text().count(f"[{version}]"), 1)

    def test_preexisting_drift_is_detected_before_writes(self):
        old = self.header.read_bytes()
        self.app.write_bytes(b"9.9.9.9\n")
        with self.assertRaises(SystemExit):
            release.bump_version("1.8.0")
        with self.assertRaises(ValueError):
            package_common.project_version()
        self.assertEqual(self.header.read_bytes(), old)
        self.assertEqual(self.next.read_bytes(), b"# Next\n")

    def test_second_write_failure_restores_header(self):
        before = self.header.read_bytes(), self.app.read_bytes()
        replace = release._replace_checked

        def inject(path, previous, data):
            if path == self.app:
                raise OSError("no space")
            replace(path, previous, data)

        with patch.object(release, "_replace_checked", side_effect=inject):
            with self.assertRaises(OSError):
                release.bump_version("2.12.37.5")
        self.assertEqual((self.header.read_bytes(), self.app.read_bytes()), before)
        self.assertEqual(self.next.read_bytes(), b"# Next\n")

    def test_privacy_check_requires_exact_public_notice_in_index(self):
        path = 'docs/legal/rust/egui-MIT.txt'
        notice = (Path(__file__).resolve().parents[2] / path).read_bytes().replace(b"\r\n", b"\n")
        first = notice.splitlines()[0].decode()
        def scan(filename, staged, line):
            diff = f"+++ b/{filename}\n+{line}\n"
            with patch.object(release, "git", return_value=diff), \
                    patch.object(release.subprocess, "check_output", return_value=staged):
                release.scan_private(self.root)
        scan(path, notice, first)
        for args in [(path, notice + b"extra", first), ("other.txt", notice, first),
                     (path, notice, first + "extra")]:
            with self.assertRaises(SystemExit):
                scan(*args)

    def test_reject_out_of_range_resource_values(self):
        with self.assertRaises(ValueError):
            release.bump_version("1.7.3.65536")
        self.assertEqual(self.next.read_bytes(), b"# Next\n")


if __name__ == "__main__":
    unittest.main()
