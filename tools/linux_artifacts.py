"""Bind a complete Linux package set to its inputs for an offline release check.

Receipts are consistency checks for locally built or trusted CI artifacts.
They are local build records, not signatures or public release assets.
"""

import argparse
import hashlib
import json
from pathlib import Path
import re

if __package__:
    from . import check_shared_app as common
    from .package_common import ROOT, project_version
else:
    import check_shared_app as common
    from package_common import ROOT, project_version


ARCHES = {"x86_64": "amd64", "aarch64": "arm64"}


def names(arch):
    return [f"HallJoy-Linux-{arch}.tar.gz", f"HallJoy-Linux-{ARCHES[arch]}.deb",
            f"HallJoy-Linux-{arch}.rpm"]


def receipt_name(arch):
    return f"HallJoy-Linux-{arch}.json"


def source_paths(root=ROOT):
    paths = [
        "LICENSE", "THIRD_PARTY_NOTICES.md", "docs/development/LINUX_DESKTOP.md",
        "docs/development/LINUX_KEYBOARD_ROUTES.md", "docs/development/unsupported_keyboards.json",
        "docs/development/keyboard_support_notices.json", "tools/package_common.py",
        "tools/package_linux.py", "tools/package_rpm.py", "tools/linux_artifacts.py", "tools/rust_notices.py",
    ]
    for name in ("HallJoyApp", "HallJoyRust", "HallJoyLinux"):
        crate = root / "src" / name
        for path in crate.iterdir():
            if path.name in ("src", "catalog", "fonts"):
                paths.extend(p.relative_to(root).as_posix() for p in path.rglob("*")
                             if p.is_file() and p.suffix in (".rs", ".json", ".expr", ".html", ".ttf", ".png", ".ico"))
            elif path.name in ("Cargo.lock", "Cargo.toml", "VERSION", "build.rs", "build_notices.rs"):
                paths.append(path.relative_to(root).as_posix())
    return sorted(paths)


def source_id(root=ROOT):
    digest = hashlib.sha256()
    for name in source_paths(root):
        path = root / name
        if path.is_symlink() or not path.resolve().is_relative_to(root.resolve()):
            raise ValueError(f"Expected a local source file: {name}")
        data = path.read_bytes()
        if path.suffix not in {".ttf", ".png", ".ico"}:
            data = data.replace(b"\r\n", b"\n")
        digest.update(name.encode() + b"\0" + hashlib.sha256(data).digest())
    return digest.hexdigest()


def check_current(image):
    depfile = image.with_suffix(".d")
    target, sep, rest = depfile.read_text(encoding="utf-8").partition(": ")
    if not sep or Path(target.replace("\\ ", " ")).resolve() != image.resolve() or not rest.strip():
        raise ValueError(f"Bad Cargo depfile for {image.name}")
    stamp = image.stat().st_mtime_ns
    for part in re.split(r"(?<!\\)\s+", rest.strip()):
        path = Path(part.replace("\\ ", " "))
        if not path.is_absolute():
            path = ROOT / path
        # A build script may watch a folder, so that a new file there is noticed.
        if not (path.is_file() or path.is_dir()) or path.stat().st_mtime_ns > stamp:
            raise ValueError(f"Rebuild {image.name} for the current inputs ({path.name})")


def receipt(arch, binary, files, packages, before):
    if source_id() != before:
        raise ValueError("Linux sources changed during packaging")
    if binary.name != "halljoy-linux":
        raise ValueError("A release set requires the Cargo release image")
    modules = common.sources(binary.with_suffix(".d"), "linux")
    hashes = {p.name: hashlib.sha256(data).hexdigest() for p, data in packages.items()}
    if sorted(hashes) != sorted(names(arch)):
        raise ValueError("Incomplete Linux release set")
    binaries = {}
    for name in ("halljoy-linux", "halljoy-access"):
        content = files[name][0]
        check_current(binary.parent / name)
        if (binary.parent / name).read_bytes() != content:
            raise ValueError(f"{name} changed during packaging")
        binaries[name] = hashlib.sha256(content).hexdigest()
    result = dict(schema=1, version=project_version(), arch=arch, source=before,
                  modules=sorted(modules), binaries=binaries, assets=hashes)
    return (json.dumps(result, indent=2, sort_keys=True) + "\n").encode()


def verify(directory, arches=tuple(ARCHES), windows=None):
    if not directory.is_dir():
        raise ValueError(f"No Linux build directory: {directory}")
    version = project_version()
    source = source_id()
    modules = None
    outputs = {}
    for arch in arches:
        path = directory / receipt_name(arch)
        if path.is_symlink() or not path.is_file() or path.stat().st_size > 256 * 1024:
            raise ValueError(f"Missing or invalid package receipt: {path.name}")
        record = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(record, dict) or any(record.get(k) != v for k, v in
                dict(schema=1, version=version, arch=arch, source=source).items()):
            raise ValueError(f"Stale or incompatible Linux build: {arch}")
        items = record.get("modules")
        if not isinstance(items, list) or not items or not all(isinstance(s, str) for s in items):
            raise ValueError("Missing compiled Linux sources")
        if modules is not None and modules != items:
            raise ValueError("The two Linux builds use different Rust sources")
        modules = items
        for key, expected in (("binaries", ["halljoy-linux", "halljoy-access"]), ("assets", names(arch))):
            values = record.get(key)
            if (not isinstance(values, dict) or sorted(values) != sorted(expected)
                    or any(not isinstance(h, str) or not re.fullmatch("[a-f0-9]{64}", h) for h in values.values())):
                raise ValueError(f"Invalid {key} in {path.name}")
        for name in names(arch):
            file = directory / name
            if (file.is_symlink() or not file.is_file() or not 0 < file.stat().st_size < 256 * 1024**2
                    or hashlib.sha256(file.read_bytes()).hexdigest() != record["assets"][name]):
                raise ValueError(f"Missing or changed Linux package: {name}")
            outputs[file] = record["assets"][name]
    if windows is not None:
        common.shared_desktop({"windows": common.sources(windows, "windows"), "linux": set(modules)})
    return outputs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--arch", choices=ARCHES, help="Check just this native build in CI")
    parser.add_argument("--windows", type=Path, help="Also compare to a Windows Cargo HallJoy.d")
    args = parser.parse_args()
    try:
        common.check_architecture()
        files = verify(args.directory, [args.arch] if args.arch else tuple(ARCHES), args.windows)
    except (ValueError, OSError) as exc:
        parser.error(str(exc))
    for file, digest in files.items():
        print(f"{digest}  {file.name}")
    print(f"LINUX_PACKAGES=PASS files={len(files)}")


if __name__ == "__main__":
    main()
