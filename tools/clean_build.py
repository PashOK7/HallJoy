#!/usr/bin/env python3
"""Remove large regenerable HallJoy build data.

    python tools/clean_build.py           build intermediates (build/obj, caches)
    python tools/clean_build.py --deep    also the dependency cache (.cache), which
                                          BUILD.cmd downloads again at pinned revisions
    python tools/clean_build.py --dry-run show what would be removed

Never touched: the delivered EXEs (build/HallJoy.exe, build/HallJoy-setup.exe,
build/bin), the pinned runtime (build/runtime), packages and test evidence
(build/packages, build/evidence), sources, and personal data in .local.
"""

from __future__ import annotations

import argparse
import os
import shutil
import stat
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

# (path relative to the repo root, what it is)
STANDARD = [
    ("build/obj", "compiler intermediates and test binaries"),
    ("src/HallJoyLinux/build", "Linux build output"),
]
DEEP = [
    (".cache", "downloaded dependencies (ViGEmClient, UAP/Soup/Sun), re-fetched by BUILD.cmd"),
]


def is_link(path: Path) -> bool:
    if path.is_symlink():
        return True
    isjunction = getattr(os.path, "isjunction", None)  # Python 3.12+
    return bool(isjunction and isjunction(path))


def size_of(path: Path) -> int:
    total = 0
    for directory, _, files in os.walk(path, followlinks=False):
        for name in files:
            try:
                total += (Path(directory) / name).lstat().st_size
            except OSError:
                pass
    return total


def human(size: int) -> str:
    value = float(size)
    for unit in ("B", "KB", "MB", "GB"):
        if value < 1024 or unit == "GB":
            return f"{value:.0f} {unit}" if unit == "B" else f"{value:.1f} {unit}"
        value /= 1024
    return f"{size} B"


def make_writable_and_retry(function, path, _info):
    # Git object files are read-only on Windows; clear the flag and retry once.
    try:
        os.chmod(path, stat.S_IWRITE)
        function(path)
    except OSError as error:
        print(f"  could not remove {path}: {error}", file=sys.stderr)


def remove_tree(path: Path) -> None:
    if sys.version_info >= (3, 12):
        shutil.rmtree(path, onexc=make_writable_and_retry)
    else:
        shutil.rmtree(path, onerror=make_writable_and_retry)


def pycache_dirs() -> list[Path]:
    return sorted(p for p in (ROOT / "tools").rglob("__pycache__") if p.is_dir() and not is_link(p))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--deep", action="store_true", help="also remove the dependency cache (.cache)")
    parser.add_argument("--dry-run", action="store_true", help="only show what would be removed")
    options = parser.parse_args()

    targets = [(ROOT / rel, why) for rel, why in STANDARD + (DEEP if options.deep else [])]
    targets += [(path, "Python bytecode cache") for path in pycache_dirs()]

    freed = 0
    for path, why in targets:
        resolved = path.resolve()
        if ROOT not in resolved.parents:
            print(f"skip {path}: outside the repository", file=sys.stderr)
            continue
        if not path.exists():
            continue
        if is_link(path):
            print(f"skip {path.relative_to(ROOT)}: link or junction, not following it", file=sys.stderr)
            continue
        size = size_of(path)
        freed += size
        action = "would remove" if options.dry_run else "removing"
        print(f"{action} {path.relative_to(ROOT).as_posix():<28} {human(size):>9}  {why}")
        if not options.dry_run:
            remove_tree(path)

    verb = "would free" if options.dry_run else "freed"
    print(f"clean: {verb} {human(freed)}")
    if not options.deep:
        print("clean: add --deep (make distclean) to also drop .cache; the next BUILD.cmd downloads it again")
    return 0


if __name__ == "__main__":
    sys.exit(main())
