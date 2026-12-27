"""Release-set consistency and stale source checks without a compiler or network."""
import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import linux_artifacts as linux
import package_linux
import release


class LinuxBuildCheck(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        for k, result in [("source_id", "tree"), ("project_version", "1.8.0.0")]:
            p = patch.object(linux, k, return_value=result)
            p.start()
            self.addCleanup(p.stop)
        self.cli = self.root / "halljoy-linux"
        self.helper = self.root / "halljoy-access"
        self.binary = {"halljoy-linux": (b"APP", 0o755), "halljoy-access": (b"HELPER", 0o755)}
        self.input = self.root / "in put.rs"
        self.input.write_bytes(b"source")
        for path in (self.cli, self.helper):
            path.write_bytes(self.binary[path.name][0])
            escaped = str(self.input.resolve()).replace(" ", "\\ ")
            path.with_suffix(".d").write_text(f"{path.resolve()}: {escaped}\n", encoding="utf-8")
        with patch.object(linux.common, "sources", return_value={"app", "core"}):
            for arch in linux.ARCHES:
                paths = {self.root / name: name.encode() for name in linux.names(arch)}
                for path, data in paths.items():
                    path.write_bytes(data)
                info = linux.receipt(arch, self.cli, self.binary, paths, "tree")
                (self.root / linux.receipt_name(arch)).write_bytes(info)

    def test_require_both_architectures_and_match_their_actual_bytes(self):
        self.assertEqual(len(linux.verify(self.root)), 6)
        self.assertEqual(len(linux.verify(self.root, ["x86_64"])), 3)
        file = self.root / linux.names("aarch64")[0]
        self.assertEqual(linux.verify(self.root)[file], hashlib.sha256(file.read_bytes()).hexdigest())
        file.write_bytes(b"replaced")
        with self.assertRaisesRegex(ValueError, "changed Linux"):
            linux.verify(self.root)

    def test_stale_stamp_or_mismatched_application_rejected(self):
        path = self.root / linux.receipt_name("aarch64")
        data = json.loads(path.read_bytes())
        for k, v in [("version", "1.7.1.0"), ("source", "different"), ("arch", "x86_64"),
                     ("assets", {}), ("modules", ["core"]), ("modules", {}), ("schema", 0)]:
            with self.subTest(field=k):
                path.write_bytes(json.dumps({**data, k:v}).encode())
                with self.assertRaises(ValueError):
                    linux.verify(self.root)
        path.unlink()
        with self.assertRaisesRegex(ValueError, "Missing"):
            linux.verify(self.root)

    def test_no_packaging_with_stale_inputs_or_output_overlaps(self):
        with self.assertRaisesRegex(ValueError, "standard paths"):
            package_linux.package(self.cli, self.input, release_set=self.root)
        with self.assertRaisesRegex(ValueError, "sources changed"):
            linux.receipt("x86_64", self.cli, self.binary, {}, "old")
        moment = self.cli.stat().st_mtime + 5
        os.utime(self.input, (moment, moment))
        with self.assertRaisesRegex(ValueError, "Rebuild"):
            linux.check_current(self.cli)
        self.assertEqual(self.input.read_bytes(), b"source")

    def test_windows_only_release_line_and_required_multiplatform_sets(self):
        self.assertIsNone(release.linux_directory("1.7.12.2", None))
        self.assertEqual(release.linux_directory("1.7.1", self.root), self.root)
        for version in ("1.8.0", "1.8.0.1", "1.10.0", "2.0.0"):
            self.assertEqual(release.linux_directory(version, None), release.ROOT / "build/packages")
        with patch.object(linux.common, "sources", return_value={"app", "core"}), \
                patch.object(linux.common, "shared_desktop") as check:
            windows = self.root / "HallJoy.d"
            linux.verify(self.root, windows=windows)
            check.assert_called_once_with({"windows":{"app", "core"}, "linux":{"app", "core"}})

    def test_release_checksums_cover_all_files_without_changing_windows_packaging(self):
        dest = self.root / "HallJoy"
        dest.mkdir()
        for name in release.ASSETS:
            (dest / name).write_bytes(name.encode())
        original = (dest / "SHA256SUMS.txt").read_bytes()
        files = release.release_files(dest, {})
        self.assertEqual(files, [dest / name for name in release.ASSETS])
        files = release.release_files(dest, linux.verify(self.root))
        self.assertEqual(len(files), 10)
        hashes = next(p for p in files if p.name == "SHA256SUMS.txt")
        self.assertEqual((dest / "SHA256SUMS.txt").read_bytes(), original)
        self.assertEqual(set(hashes.read_text().splitlines()),
                         {hashlib.sha256(p.read_bytes()).hexdigest() + "  " + p.name
                          for p in files if p != hashes})


if __name__ == "__main__":
    unittest.main()
