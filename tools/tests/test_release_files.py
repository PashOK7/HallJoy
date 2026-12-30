"""Check the download table without building anything."""
from pathlib import Path
import re
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import release_files as release


class ReleaseFiles(unittest.TestCase):
    def test_every_built_file_is_in_the_table_once_with_link_and_hash(self):
        names = [name for _, _, files in release.FILES for name, _ in files]
        self.assertEqual(len(names), len(set(names)))
        with tempfile.TemporaryDirectory() as tmp:
            for name in names:
                (Path(tmp) / name).write_bytes(b"x" * 1_500_000)
            text = release.page(Path(tmp), {name: "0" * 64 for name in names}, "owner/project", "v1")
        for name in names:
            self.assertEqual(text.count(f"(https://github.com/owner/project/releases/download/v1/{name})"), 1)
            self.assertIn(f"{'0' * 64}  {name}\n", text)
        self.assertIn("| 1.5 MB |", text)

    def test_the_build_and_the_table_name_the_same_files(self):
        table = {name for _, _, files in release.FILES for name, _ in files}
        source = (release.ROOT / "tools/build_packages.py").read_text(encoding="utf-8")
        for name in re.findall(r'"(HallJoy-Windows-arm64[\w.-]*)"', source):
            self.assertIn(name, table)
        script = (release.ROOT / "tools/build.ps1").read_text(encoding="utf-8")
        for name in re.findall(r"'build\\(HallJoy[\w.-]*\.(?:exe|zip))'", script):
            self.assertIn(name, table)


if __name__ == "__main__":
    unittest.main()
