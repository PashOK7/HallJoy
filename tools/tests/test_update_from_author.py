import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "update_from_author.ps1"
SHELL = shutil.which("powershell") or shutil.which("pwsh")
URL = "https://github.com/PashOK7/HallJoy.git"


@unittest.skipUnless(SHELL and shutil.which("git"), "needs PowerShell and Git")
class UpdateFromAuthorTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        self.addCleanup(folder.cleanup)
        base = Path(folder.name).resolve()
        self.author, self.work = base / "author", base / "work"
        # Ignore the settings of the computer, such as pull.rebase or signing.
        self.env = {**os.environ, "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"}
        for role in ("AUTHOR", "COMMITTER"):
            self.env |= {f"GIT_{role}_NAME": "Test", f"GIT_{role}_EMAIL": "test@example.com"}
        self.author.mkdir()
        self.git(self.author, "init", "-q", "-b", "main")
        self.commit(self.author, "shared.txt", "one\n")
        self.git(base, "clone", "-q", str(self.author), str(self.work))
        self.git(self.work, "checkout", "-q", "-b", "mine")
        self.git(self.work, "remote", "add", "upstream", URL)
        # The script sees the real address, and Git reads the local folder.
        self.git(self.work, "config", f"url.{self.author.as_uri()}.insteadOf", URL)
        (self.work / "tools").mkdir()
        shutil.copy(SCRIPT, self.work / "tools")
        self.commit(self.work, "own.txt", "own\n")

    def git(self, folder, *args):
        return subprocess.run(["git", *args], cwd=folder, env=self.env, check=True,
                              capture_output=True, text=True).stdout.strip()

    def commit(self, folder, name, text):
        (folder / name).write_text(text)
        self.git(folder, "add", "-A")
        self.git(folder, "commit", "-q", "-m", f"change {name}")

    def update(self, *args):
        result = subprocess.run(
            [SHELL, "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
             str(self.work / "tools" / SCRIPT.name), *args],
            env=self.env, capture_output=True, text=True)
        return result.returncode, result.stdout + result.stderr

    def head(self):
        return self.git(self.work, "rev-parse", "HEAD")

    def test_new_commits_are_merged_and_own_work_stays(self):
        self.commit(self.author, "new.txt", "new\n")
        before = self.head()
        code, text = self.update("-CheckOnly")
        self.assertEqual((code, self.head()), (0, before), text)
        code, text = self.update()
        self.assertEqual(code, 0, text)
        self.assertEqual(self.git(self.work, "rev-parse", "HEAD^1"), before)
        self.assertTrue((self.work / "new.txt").exists() and (self.work / "own.txt").exists())
        code, text = self.update()
        self.assertEqual(code, 0, text)
        self.assertIn("already contains", text)

    def test_a_conflict_leaves_the_branch_unchanged(self):
        self.commit(self.author, "shared.txt", "author\n")
        self.commit(self.work, "shared.txt", "mine\n")
        before = self.head()
        code, text = self.update()
        self.assertEqual(code, 1, text)
        self.assertIn("shared.txt", text)
        self.assertEqual(self.head(), before)
        self.assertEqual(self.git(self.work, "status", "--porcelain"), "")
        self.assertEqual((self.work / "shared.txt").read_text(), "mine\n")

    def test_unsafe_states_are_refused(self):
        self.commit(self.author, "new.txt", "new\n")
        before = self.head()
        (self.work / "own.txt").write_text("unsaved\n")
        code, text = self.update()
        self.assertEqual((code, self.head()), (1, before), text)
        self.assertIn("uncommitted", text)
        self.assertEqual((self.work / "own.txt").read_text(), "unsaved\n")
        self.git(self.work, "checkout", "-q", "--", "own.txt")
        self.git(self.work, "remote", "set-url", "upstream", "https://github.com/other/HallJoy.git")
        code, text = self.update()
        self.assertEqual((code, self.head()), (1, before), text)
        self.assertIn("expected", text)


if __name__ == "__main__":
    unittest.main()
