"""Offline checks for the AppImage assembly and its privileged boundary."""
import hashlib
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import package_appimage as ai


class PackageTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.notices = self.root / "notices"
        self.notices.write_bytes(b"Rust notices")
        self.loader = self.root / "runtime-x86_64"
        self.loader.write_bytes(b"runtime-URUNTIME_EXTRACT=3")
        self.license = self.root / "LICENSE"
        self.license.write_bytes(b"license")
        self.helper = b"small device tool"
        self.files = {
            "halljoy-linux": (b"desktop" + self.helper + hashlib.sha256(self.helper).hexdigest().encode(), 0o755),
            "halljoy-access": (self.helper, 0o755),
            "THIRD_PARTY_NOTICES.md": (b"project", 0o644),
        }

    def prepare(self):
        with patch.object(ai.linux, "payload", return_value=self.files.copy()), \
                patch.object(ai.linux, "architecture", return_value=("x86_64", "amd64")), \
                patch.object(ai, "RUNTIMES", {"x86_64": ai.digest(b"runtime-URUNTIME_EXTRACT=3")}), \
                patch.object(ai, "LICENSE_HASH", ai.digest(b"license")):
            return ai.prepare(self.root / "halljoy-linux", self.root, self.notices)

    def test_only_embedded_setup_and_notices(self):
        runtime, files = self.prepare()
        self.assertEqual(runtime, b"runtime-URUNTIME_EXTRACT=1")
        self.assertEqual(files["usr/bin/halljoy-linux"], self.files["halljoy-linux"])
        self.assertNotIn("halljoy-access", files)
        self.assertIn(b"Rust notices", files["THIRD_PARTY_NOTICES.md"][0])
        self.assertEqual(files["AppImage-LICENSE.txt"][0], b"license")

    def test_mismatch_and_missing_hash(self):
        for image in (b"plain", self.helper, ai.digest(self.helper).encode()):
            self.files["halljoy-linux"] = (image, 0o755)
            with self.assertRaisesRegex(ValueError, "embedded"):
                self.prepare()

    def test_refuse_runtime_or_license_drift(self):
        for path in (self.license, self.loader):
            old = path.read_bytes()
            path.write_bytes(b"wrong")
            with self.assertRaisesRegex(ValueError, "runtime"):
                self.prepare()
            path.write_bytes(old)

    def test_require_exact_runtime_policy_field(self):
        for value in (b"", b"URUNTIME_EXTRACT=3" * 2):
            with self.assertRaisesRegex(ValueError, "extraction policy"):
                ai.configure_runtime(value)


if __name__ == "__main__":
    unittest.main()
