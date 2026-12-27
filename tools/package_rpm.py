"""Optional rpmbuild adapter for HallJoy's shared Linux installation tree."""

import hashlib
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import tempfile


def spec(arch, version, glibc, files):
    if arch not in {"x86_64", "aarch64"} or not re.fullmatch(r"\d+\.\d+\.\d+(?:\.\d+)?", version):
        raise ValueError("Invalid HallJoy RPM architecture or version")
    if not re.fullmatch(r"\d+(?:\.\d+)+", glibc):
        raise ValueError("Invalid glibc requirement")
    entries = []
    for name in sorted(files):
        if not re.fullmatch(r"usr/(?:[A-Za-z0-9_-]+/)*[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)*", name):
            raise ValueError("Invalid installation path")
        entries.append("/" + name)
    # The same cross-built binaries must reach the user byte for byte.
    # No RPM install hooks, automatic stripping, debug extraction or rule grants.
    return f"""%global debug_package %{{nil}}
%global __os_install_post %{{nil}}
%global _build_id_links none
%global _binary_filedigest_algorithm 8
%global _binary_payload w6.gzdio
Name: halljoy
Version: {version}
Release: 1
Summary: Analog keyboard mapper for virtual gamepads and MIDI
License: AGPL-3.0-only
URL: https://github.com/PashOK7/HallJoy
ExclusiveArch: {arch}
AutoReqProv: no
Requires: glibc >= {glibc}
Requires: libgcc_s.so.1()(64bit), libxkbcommon.so.0()(64bit), libxkbcommon-x11.so.0()(64bit)
Requires: libX11.so.6()(64bit), libX11-xcb.so.1()(64bit), libxcb.so.1()(64bit)
Requires: libXcursor.so.1()(64bit), libXi.so.6()(64bit), libGL.so.1()(64bit), libEGL.so.1()(64bit)
Requires: libwayland-client.so.0()(64bit), libwayland-egl.so.1()(64bit)
Recommends: xdg-utils, fontconfig, alsa-lib, xdg-desktop-portal, polkit, systemd-udev, kmod
%description
Map key travel and mouse input to gamepad controls or MIDI notes.
See /usr/share/doc/halljoy/README.md for device permissions.

%install
mkdir -p "%{{buildroot}}"
cp -R "%{{_sourcedir}}/usr" "%{{buildroot}}/"
%files
%defattr(-,root,root,-)
%dir /usr/lib/halljoy
%dir /usr/share/doc/halljoy
""" + "\n".join(entries) + "\n"


def metadata(arch, version, files, raw):
    lines = raw.splitlines()
    if not lines or lines[0] != f"halljoy {version} 1 {arch}":
        raise ValueError("RPM version or architecture mismatch")
    expected = {
        "/usr/lib/halljoy": (stat.S_IFDIR | 0o755, ""),
        "/usr/share/doc/halljoy": (stat.S_IFDIR | 0o755, ""),
    }
    for name, (payload, mode) in files.items():
        expected["/" + name] = (stat.S_IFREG | mode, hashlib.sha256(payload).hexdigest())
    for line in lines[1:]:
        name, owner, group, mode, digest = line.split("\t")
        if (owner, group) != ("root", "root") or expected.pop(name, None) != (int(mode), digest):
            raise ValueError(f"Unexpected RPM path, owner, mode or hash: {name}")
    if expected:
        raise ValueError(f"Missing RPM files: {sorted(expected)}")


def archive(arch, version, glibc, files):
    definition = spec(arch, version, glibc, files)
    build, rpm = shutil.which("rpmbuild"), shutil.which("rpm")
    if not build or not rpm or os.name != "posix":
        raise ValueError("The optional RPM output requires rpmbuild and rpm on Linux")
    # Keep paths interpolated by RPM macros independent of the caller's
    # workspace, HOME, filenames and output location.
    with tempfile.TemporaryDirectory(prefix="halljoy-rpm-", dir="/tmp") as work:
        root = Path(work)
        for folder in ("SOURCES", "SPECS", "RPMS", "SRPMS", "BUILD", "BUILDROOT"):
            (root / folder).mkdir()
        for name, (payload, mode) in files.items():
            dest = root / "SOURCES" / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            with dest.open("xb") as f:
                f.write(payload)
            dest.chmod(mode)
        source = root / "SPECS/halljoy.spec"
        with source.open("x", encoding="utf-8") as f:
            f.write(definition)

        def run(*cmd):
            result = subprocess.run(cmd, check=False, cwd=root, capture_output=True,
                                    env=dict(os.environ, HOME=work, LC_ALL="C", SOURCE_DATE_EPOCH="1"),
                                    text=True, errors="replace", timeout=180, umask=0o022)
            if result.returncode:
                raise ValueError(f"{Path(cmd[0]).name} failed: {(result.stderr or result.stdout)[-1500:]}")
            return result.stdout

        run(build, "-bb", "--target", arch + "-linux", "--define", "_topdir " + work,
            "--define", "_tmppath " + work, "--define", "_buildhost halljoy",
            "--define", "use_source_date_epoch_as_buildtime 1",
            "--define", "clamp_mtime_to_source_date_epoch 1", "--define", "_smp_build_ncpus 1", str(source))
        results = list((root / "RPMS").rglob("*.rpm"))
        if len(results) != 1 or results[0].is_symlink():
            raise ValueError("Expected one RPM archive")
        output = results[0]
        run(rpm, "-K", str(output))
        fmt = r"%{NAME} %{VERSION} %{RELEASE} %{ARCH}\n[%{FILENAMES}\t%{FILEUSERNAME}\t%{FILEGROUPNAME}\t%{FILEMODES}\t%{FILEDIGESTS}\n]"
        metadata(arch, version, files, run(rpm, "-qp", "--qf", fmt, str(output)))
        return output.read_bytes()
