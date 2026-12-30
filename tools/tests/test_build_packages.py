from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from tools import build_packages


class BuildPackages(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        folder = Path(folder.name) / "logs"
        for name in ("LOG", "PROBLEMS"):
            place = patch.object(build_packages, name, folder / name)
            place.start()
            self.addCleanup(place.stop)

    def test_the_reason_of_a_failure_is_kept(self):
        program = "import sys; print('error: linking failed: ' + 'x' * 999); print('rust-lld: error: no such file'); sys.exit(3)"
        with self.assertRaises(build_packages.Failed) as failure:
            build_packages.run(sys.executable, "-c", program)
        first, second = str(failure.exception).splitlines()
        self.assertEqual((first[:22], len(first), second), ("error: linking failed:", 300, "rust-lld: error: no such file"))
        self.assertIn("rust-lld: error", build_packages.LOG.read_text())

    def test_a_silent_failure_names_the_program(self):
        with self.assertRaisesRegex(build_packages.Failed, "ended with code 3"):
            build_packages.run(sys.executable, "-c", "raise SystemExit(3)")

    def test_other_output_is_not_a_reason(self):
        self.assertEqual(build_packages.reason(["warning: 2 warnings", "Compiling error v1.0", "ValueError: Cargo metadata failed"]),
                         "ValueError: Cargo metadata failed")


if __name__ == "__main__":
    unittest.main()
