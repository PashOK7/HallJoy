"""Ready Arch Linux package with the same files as the PKGBUILD, without makepkg."""

import gzip
import hashlib
import io
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import tarfile

if __package__:
    from .package_common import ROOT
else:
    from package_common import ROOT


PACKAGING = ROOT / "src/HallJoyLinux/packaging/arch"


def recipe():
    """The PKGBUILD stays the only list of dependencies."""
    text = (PACKAGING / "PKGBUILD").read_text(encoding="utf-8")

    def items(name):
        block = re.search(rf"^{name}=\((.*?)\)$", text, re.M | re.S)
        if not block:
            raise ValueError(f"The PKGBUILD has no {name}")
        return shlex.split(block[1])

    summary = re.search(r"^pkgdesc='([^']+)'$", text, re.M)
    if not summary:
        raise ValueError("The PKGBUILD has no pkgdesc")
    return summary[1], items("depends"), items("optdepends")


def install_tree(installed):
    return {
        **installed,
        "usr/share/licenses/halljoy/LICENSE": installed["usr/share/doc/halljoy/copyright"],
        "usr/lib/systemd/user/halljoy.service": ((PACKAGING / "halljoy.service").read_bytes(), 0o644),
    }


def folders(files):
    return sorted({p.as_posix() for name in files for p in Path(name).parents} - {"."})


def package_info(arch, version, glibc, files):
    summary, depends, optional = recipe()
    lines = [
        "pkgname = halljoy", "pkgbase = halljoy", "xdata = pkgtype=pkg", f"pkgver = {version}-1",
        f"pkgdesc = {summary}", "url = https://github.com/PashOK7/HallJoy", "builddate = 0",
        "packager = HallJoy local builds <halljoy@build.invalid>",
        f"size = {sum(len(data) for data, _ in files.values())}", f"arch = {arch}", "license = AGPL-3.0-only",
        *(f"depend = {name}" + (f">={glibc}" if name == "glibc" else "") for name in depends),
        *(f"optdepend = {name}" for name in optional),
    ]
    return ("\n".join(lines) + "\n").encode()


def manifest(files):
    """The file list that `pacman -Qkk` compares with the installed files."""
    lines = ["#mtree", "/set type=file uid=0 gid=0 mode=644"]
    lines += [f"./{name} time=0.0 mode=755 type=dir" for name in folders(files)]
    # pacman compares MD5 here, so makepkg writes both hashes too.
    lines += [f"./{name} time=0.0 mode={mode:o} size={len(data)} md5digest={hashlib.md5(data).hexdigest()} "
              f"sha256digest={hashlib.sha256(data).hexdigest()}"
              for name, (data, mode) in sorted(files.items())]
    return gzip.compress(("\n".join(lines) + "\n").encode(), mtime=0)


def archive(arch, version, glibc, installed):
    tool = shutil.which("zstd")
    if not tool:
        raise ValueError("The Arch Linux package needs zstd. Run: sudo apt-get install zstd")
    files = install_tree(installed)
    info = {".PKGINFO": (package_info(arch, version, glibc, files), 0o644)}
    info[".MTREE"] = (manifest({**info, **files}), 0o644)
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w", format=tarfile.USTAR_FORMAT) as output:
        def add(name, data=None, mode=0o755):
            entry = tarfile.TarInfo(name)
            entry.mode, entry.uname, entry.gname = mode, "root", "root"
            if data is None:
                entry.type = tarfile.DIRTYPE
                output.addfile(entry)
            else:
                entry.size = len(data)
                output.addfile(entry, io.BytesIO(data))

        for name, (data, mode) in info.items():
            add(name, data, mode)
        for name in folders(files):
            add(name + "/")
        for name, (data, mode) in sorted(files.items()):
            add(name, data, mode)
    result = subprocess.run([tool, "-19", "--quiet", "--stdout"], input=buffer.getvalue(),
                            check=False, capture_output=True, timeout=180)
    if result.returncode:
        raise ValueError(f"zstd failed: {result.stderr.decode(errors='replace')[-1500:]}")
    return result.stdout
