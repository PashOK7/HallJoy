#!/usr/bin/env python3
"""HallJoy C/C++ style check with clang-format (.clang-format in the repo root).

Only lines changed relative to a base revision are checked by default, so new
code follows one style without reformatting the whole history in one commit.

    python tools/lint.py              check changed lines (default base: upstream/main)
    python tools/lint.py --fix        reformat the changed lines in place
    python tools/lint.py --all        report every file that differs from the style
    python tools/lint.py --base REV   compare with another revision

clang-format is taken from PATH, then from Visual Studio's bundled LLVM
(the same toolchain BUILD.cmd uses), then from C:\\Program Files\\LLVM.
Exit codes: 0 clean, 1 style issues, 2 tool or git error.
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
EXTENSIONS = {".c", ".cc", ".cpp", ".cxx", ".h", ".hh", ".hpp", ".hxx", ".inl", ".ipp"}
# Vendored or generated code keeps its upstream formatting.
EXCLUDED_PREFIXES = ("third_party/", "src/HallJoyProject/third_party/", ".cache/", "build/", ".local/", "firmware/")
BASE_CANDIDATES = ("upstream/main", "origin/main", "main")
HUNK = re.compile(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@")


def run_git(*args: str, check: bool = True) -> str:
    result = subprocess.run(["git", "-C", str(ROOT), *args], capture_output=True, text=True,
                            encoding="utf-8", errors="replace")
    if check and result.returncode != 0:
        raise RuntimeError(f"git {' '.join(args)} failed: {result.stderr.strip()}")
    return result.stdout


def find_clang_format() -> str:
    override = os.environ.get("CLANG_FORMAT")
    if override:
        return override
    found = shutil.which("clang-format")
    if found:
        return found
    if os.name == "nt":
        program_files_x86 = os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)")
        vswhere = Path(program_files_x86) / "Microsoft Visual Studio" / "Installer" / "vswhere.exe"
        if vswhere.is_file():
            result = subprocess.run([str(vswhere), "-all", "-products", "*", "-find",
                                     r"VC\Tools\Llvm\x64\bin\clang-format.exe"],
                                    capture_output=True, text=True)
            for line in result.stdout.splitlines():
                if line.strip() and Path(line.strip()).is_file():
                    return line.strip()
        program_files = os.environ.get("ProgramFiles", r"C:\Program Files")
        candidate = Path(program_files) / "LLVM" / "bin" / "clang-format.exe"
        if candidate.is_file():
            return str(candidate)
    raise RuntimeError(
        "clang-format not found. Install 'C++ Clang tools for Windows' in the Visual Studio "
        "Installer (BUILD.cmd needs it too), or run: winget install LLVM.LLVM. "
        "You can also set CLANG_FORMAT to its full path.")


def resolve_base(requested: str | None) -> str:
    candidates = [requested] if requested else list(BASE_CANDIDATES)
    for candidate in candidates:
        if run_git("rev-parse", "--verify", "--quiet", f"{candidate}^{{commit}}", check=False).strip():
            merge_base = run_git("merge-base", "HEAD", candidate, check=False).strip()
            return merge_base or candidate
    raise RuntimeError(f"base revision not found (tried {', '.join(candidates)}); use --base REV")


def is_source(path: str) -> bool:
    return Path(path).suffix.lower() in EXTENSIONS and not path.startswith(EXCLUDED_PREFIXES)


def changed_ranges(base: str) -> dict[str, list[tuple[int, int]]]:
    """Changed line ranges (1-based, inclusive) per file: committed + uncommitted + untracked."""
    ranges: dict[str, list[tuple[int, int]]] = {}
    diff = run_git("diff", "-U0", "--no-color", "--no-ext-diff", "--diff-filter=ACMR", base, "--")
    current = None
    for line in diff.splitlines():
        if line.startswith("+++ "):
            name = line[4:]
            current = name[2:] if name.startswith("b/") else None
            if current and not is_source(current):
                current = None
            continue
        match = HUNK.match(line)
        if match and current:
            start = int(match.group(1))
            count = int(match.group(2)) if match.group(2) is not None else 1
            if count > 0:
                ranges.setdefault(current, []).append((start, start + count - 1))
    for name in run_git("ls-files", "--others", "--exclude-standard").splitlines():
        if is_source(name) and (ROOT / name).is_file():
            lines = max(1, sum(1 for _ in open(ROOT / name, "rb")))
            ranges[name] = [(1, lines)]
    return ranges


def all_sources() -> list[str]:
    return sorted(name for name in run_git("ls-files").splitlines()
                  if is_source(name) and (ROOT / name).is_file())


def clang_format(tool: str, path: str, ranges: list[tuple[int, int]] | None, fix: bool) -> tuple[bool, str]:
    """Returns (clean, message)."""
    args = [tool, "--style=file", f"--assume-filename={path}"]
    for first, last in ranges or []:
        args.append(f"--lines={first}:{last}")
    if fix:
        result = subprocess.run([*args, "-i", str(ROOT / path)], capture_output=True, text=True)
        return result.returncode == 0, result.stderr.strip()
    result = subprocess.run([*args, "--dry-run", "--Werror", "--ferror-limit=5", str(ROOT / path)],
                            capture_output=True, text=True, encoding="utf-8", errors="replace")
    return result.returncode == 0, result.stderr.strip()


def whitespace_errors(base: str) -> str:
    """Trailing whitespace, space-before-tab and leftover conflict markers in changed lines."""
    # cr-at-eol: files stored with CRLF line endings are not trailing whitespace.
    result = subprocess.run(["git", "-C", str(ROOT), "-c", "core.whitespace=cr-at-eol",
                             "diff", "--check", base, "--"],
                            capture_output=True, text=True, encoding="utf-8", errors="replace")
    return result.stdout.strip()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--fix", action="store_true", help="reformat in place instead of checking")
    parser.add_argument("--all", action="store_true", help="whole files instead of changed lines")
    parser.add_argument("--base", help="revision to compare with (default: merge-base with upstream/main)")
    options = parser.parse_args()
    try:
        tool = find_clang_format()
        version = subprocess.run([tool, "--version"], capture_output=True, text=True).stdout.strip()
        if options.all:
            targets = {name: None for name in all_sources()}
            scope = "all tracked C/C++ files"
        else:
            base = resolve_base(options.base)
            targets = changed_ranges(base)
            scope = f"lines changed since {base[:12]}"
    except (RuntimeError, OSError) as error:
        print(f"lint: {error}", file=sys.stderr)
        return 2

    print(f"lint: {version or tool}")
    print(f"lint: {len(targets)} file(s), {scope}")
    failed: list[str] = []
    whitespace_issue = False
    for path, ranges in sorted(targets.items()):
        clean, message = clang_format(tool, path, ranges, options.fix)
        if not clean:
            failed.append(path)
            if message and not options.all:
                print(message)
    if not options.all and not options.fix:
        whitespace = whitespace_errors(base)
        if whitespace:
            print(whitespace)
            whitespace_issue = True

    if options.fix:
        print("lint: formatted" if not failed else f"lint: clang-format failed on {len(failed)} file(s)")
        return 0 if not failed else 2
    if failed or whitespace_issue:
        if options.all:
            for path in failed:
                print(f"  {path}")
            print(f"lint: {len(failed)} of {len(targets)} file(s) differ from .clang-format (report only)")
            return 0
        problems = [f"{len(failed)} file(s) not clang-formatted"] if failed else []
        if whitespace_issue:
            problems.append("trailing whitespace or conflict markers (see above)")
        print(f"lint: {'; '.join(problems)}; 'make format' fixes formatting")
        return 1
    print("lint: OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
