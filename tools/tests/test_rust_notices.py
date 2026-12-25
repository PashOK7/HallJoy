"""Verify the offline runtime attribution path without fetching crates."""
import hashlib
import json
from pathlib import Path
import tempfile
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import rust_notices as notices


class NoticeTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.reviewed = self.root / "reviewed"
        self.reviewed.mkdir()
        self.terms = "Copyright Test Developer\n" + "Sample terms. " * 4
        self.record = {
            "texts": {"grant.txt": hashlib.sha256(self.terms.encode()).hexdigest()},
            "sources": {"123": {
                "packages": ["epaint_default_fonts v0.1.0"],
                "include": ["grant.txt"],
            }},
        }
        (self.reviewed / "sources.json").write_text(json.dumps(self.record), encoding="utf-8")
        (self.reviewed / "grant.txt").write_text(self.terms, encoding="utf-8")

    def crate(self, name):
        path = self.root / (name + "-0.1.0")
        path.mkdir()
        (path / ".cargo_vcs_info.json").write_text('{"git":{"sha1":"123"}}', encoding="utf-8")
        return {"name": name, "version": "0.1.0", "license": "MIT", "id": name,
                "source": notices.CRATES_IO, "manifest_path": str(path / "Cargo.toml")}

    def test_graph_uses_union_of_both_shipped_architectures(self):
        ui, arm, x86, unused = (self.crate(n) for n in ("ui", "arm", "x86", "unused"))

        def cargo(manifest, operation, *params):
            if operation == "metadata":
                return json.dumps({"packages": [ui, arm, x86, unused]})
            self.assertIn("normal,no-proc-macro", params)
            target = params[params.index("--target") + 1]
            return "ui v0.1.0\nui v0.1.0 (*)\n" + ("arm" if "aarch64" in target else "x86") + " v0.1.0"

        with patch.object(notices, "cargo", cargo):
            result = notices.collect("Android")
        self.assertEqual(set(result), {"ui v0.1.0", "arm v0.1.0", "x86 v0.1.0"})

    def test_fallback_is_revision_and_name_specific_and_fonts_are_additional(self):
        good = self.crate("epaint_default_fonts")
        fonts = Path(good["manifest_path"]).parent / "fonts"
        fonts.mkdir()
        (fonts / "test.txt").write_text("Separate font license", encoding="utf-8")
        selected = {"epaint_default_fonts v0.1.0": good}
        out = notices.render("Linux", selected, self.reviewed).decode()
        self.assertIn(self.terms.strip(), out)
        self.assertIn("Separate font license", out)
        with self.assertRaisesRegex(ValueError, "No reviewed"):
            notices.render("Linux", {"other v0.1.0": self.crate("other")}, self.reviewed)
        (self.reviewed / "grant.txt").write_text("changed", encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "Notice changed"):
            notices.render("Linux", selected, self.reviewed)

    def test_normalize_line_endings_deduplicate_and_preserve_every_author(self):
        selected = {}
        for name in ("b", "a"):
            package = self.crate(name)
            path = Path(package["manifest_path"]).parent
            data = self.terms if name == "a" else self.terms.replace("\n", "\r\n")
            (path / "LICENSE-MIT").write_bytes(data.encode())
            selected[name + " v0.1.0"] = package
        out = notices.render("macOS", selected, self.reviewed).decode()
        self.assertEqual(out.count(self.terms.strip()), 1)
        self.assertIn("a v0.1.0, b v0.1.0", out)
        self.assertNotIn(str(self.root), out)
        self.assertEqual(out.encode(), notices.render("macOS", dict(reversed(selected.items())),
                                                    self.reviewed))

    def test_wrong_platform_appendix_stops_packaging(self):
        wrong = self.root / "wrong.md"
        wrong.write_text("# HallJoy Rust dependencies on Linux\n", encoding="utf-8")
        with self.assertRaises(ValueError):
            with notices.for_package("Android", wrong):
                self.fail("mismatched notice accepted")

    def test_all_reviewed_files_have_stable_text_and_public_sources(self):
        location = notices.FALLBACKS
        catalog = json.loads(notices.read_text(location / "sources.json"))
        for revision, meta in catalog["sources"].items():
            self.assertIn("/blob/" + revision + "/", meta["origin"])
            self.assertTrue(meta["origin"].startswith("https://github.com/"))
            self.assertTrue(meta["packages"])
            for name in meta["include"]:
                data = notices.read_text(location / name).encode()
                self.assertEqual(hashlib.sha256(data).hexdigest(), catalog["texts"][name])


if __name__ == "__main__":
    unittest.main()
