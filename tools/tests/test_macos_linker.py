import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

SOURCE = Path(__file__).resolve().parents[1] / "macos_linker.rs"


@unittest.skipUnless(shutil.which("rustc"), "Rust is not installed")
class MacosLinker(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)

    def compile(self, *options):
        program = self.folder / ("program" + (".exe" if os.name == "nt" else ""))
        subprocess.run(["rustc", "--edition", "2021", *options, "-o", program, SOURCE], check=True)
        return program

    def test_paths_are_read_and_written(self):
        subprocess.run([self.compile("--test")], check=True, stdout=subprocess.DEVNULL)

    @unittest.skipIf(os.name == "nt", "the stand-in for the linker is a script")
    def test_the_linker_gets_one_list_and_its_failure_is_reported(self):
        program = self.compile()
        linker, seen = self.folder / "linker", self.folder / "seen"
        linker.write_text(f'#!/bin/sh\necho "$1 $2" > {seen}\ncat "${{3#@}}" >> {seen}\nexit $CODE\n')
        linker.chmod(0o755)
        given = self.folder / "arguments"
        given.write_text("a\\ b.o\n-dead_strip\n")
        for code in ("0", "1"):
            result = subprocess.run([program, "-flavor", "darwin", f"@{given}"],
                                    env={**os.environ, "HALLJOY_RUST_LLD": str(linker), "CODE": code})
            self.assertEqual(result.returncode, int(code))
            self.assertEqual(seen.read_text(), '-flavor darwin\n"a b.o"\n"-dead_strip"\n')
        self.assertEqual([path.name for path in self.folder.glob("halljoy-linker-*")], [])


if __name__ == "__main__":
    unittest.main()
