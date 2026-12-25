"""Offline checks for the Windows resource appendix, independent of Win32."""
from pathlib import Path
import sys
import unittest
import zlib

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from verify_embedded_licenses import decode_notices


class AppendixTests(unittest.TestCase):
    def setUp(self):
        self.body = b"# HallJoy Rust dependencies on Windows\n\n* egui v1\n\n## 1. egui v1\n\nTerms\n"
        self.valid = zlib.compress(self.body)

    def test_roundtrip(self):
        self.assertEqual(decode_notices(self.valid), self.body)

    def test_reject_incomplete_or_concatenated_streams(self):
        for blob in (b"", b"not compressed", self.valid[:-1], self.valid + b"\0",
                     self.valid * 2, zlib.compress(self.body + b"!" * (4 << 20))):
            with self.subTest(length=len(blob)), self.assertRaises(RuntimeError):
                decode_notices(blob)

    def test_reject_other_platform_incomplete_and_invalid_text(self):
        for body in (self.body.replace(b"Windows", b"Android"), self.body.split(b"##")[0],
                     self.body.replace(b"* egui", b"* other"), self.body + b"\0"):
            with self.assertRaises(RuntimeError):
                decode_notices(zlib.compress(body))
        with self.assertRaises(UnicodeDecodeError):
            decode_notices(zlib.compress(self.body + b"\xff"))


if __name__ == "__main__":
    unittest.main()
