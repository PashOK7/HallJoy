"""Build a standalone Linux AppImage with an embedded, matching setup helper."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile

if __package__:
    from . import package_linux as linux
else:
    import package_linux as linux


# VHSgunzo/uruntime v0.8.5, uruntime-appimage-squashfs-lite-{arch}.
RUNTIMES = {
    "x86_64": "95fcae18298788ee08e8fc29c4e33ac85dcd2b01fb631dda33d60b8ab8e5b4a5",
    "aarch64": "48dbb5d7ff4bdfdbfbfaf675e6ab21fa6646df693915c066a7443576967045e1",
}
LICENSE_HASH = "c4b670b0607ef626e670733093c9e4304b3bacc5076742de826d45f83e12e9d3"


def configure_runtime(runtime):
    # Use the documented fixed-width policy after verifying the upstream ELF.
    # No FUSE installation or user namespace that would separate us from polkit.
    if runtime.count(b"URUNTIME_EXTRACT=3") != 1:
        raise ValueError("Unexpected AppImage extraction policy")
    return runtime.replace(b"URUNTIME_EXTRACT=3", b"URUNTIME_EXTRACT=1")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def build(target, arch):
    triple = arch + "-unknown-linux-gnu"
    args = ["cargo", "build", "--release", "--locked", "--target", triple,
            "--target-dir", str(target), "--manifest-path", str(linux.ROOT / "src/HallJoyLinux/Cargo.toml")]
    subprocess.run([*args, "--bin", "halljoy-access"], check=True)
    directory = target / triple / "release"
    helper = directory / "halljoy-access"
    env = dict(os.environ, HALLJOY_APPIMAGE_HELPER=str(helper.resolve()),
               HALLJOY_APPIMAGE_SHA256=digest(helper.read_bytes()))
    subprocess.run([*args, "--features", "appimage", "--bin", "halljoy-linux"], env=env, check=True)
    return directory / "halljoy-linux"


def prepare(binary, runtime_dir, notices):
    files = linux.payload(binary)
    app = files["halljoy-linux"][0]
    helper = files["halljoy-access"][0]
    arch = linux.architecture(app)[0]
    runtime = (runtime_dir / ("runtime-" + arch)).read_bytes()
    license_text = (runtime_dir / "LICENSE").read_bytes()
    if digest(runtime) != RUNTIMES[arch] or digest(license_text) != LICENSE_HASH:
        raise ValueError("Unexpected AppImage runtime or license")
    if len(helper) > 4194304 or helper not in app or digest(helper).encode() not in app:
        raise ValueError("Rebuild HallJoy with the matching embedded access helper")
    # AppRun is a link to the ordinary desktop binary. Keep its basename
    # for process identity, icons and desktop activation.
    files["usr/bin/halljoy-linux"] = files.pop("halljoy-linux")
    del files["halljoy-access"]
    files["AppImage-LICENSE.txt"] = (license_text, 0o644)
    text, mode = files["THIRD_PARTY_NOTICES.md"]
    files["THIRD_PARTY_NOTICES.md"] = (text.rstrip() + b"\n\n" + notices.read_bytes(), mode)
    return configure_runtime(runtime), files


def assemble(runtime, files):
    with tempfile.TemporaryDirectory(prefix="halljoy-appimage-") as work:
        appdir = Path(work) / "HallJoy.AppDir"
        image = Path(work) / "payload.squashfs"
        for name, (data, mode) in files.items():
            dest = appdir / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            with dest.open("xb") as file:
                file.write(data)
            dest.chmod(mode)
        for folder in (appdir, appdir / "usr", appdir / "usr/bin"):
            folder.chmod(0o755)
        (appdir / "AppRun").symlink_to("usr/bin/halljoy-linux")
        (appdir / ".DirIcon").symlink_to("halljoy.png")
        subprocess.run(["mksquashfs", str(appdir), str(image), "-noappend", "-all-root",
                        "-no-xattrs", "-processors", "1", "-comp", "zstd", "-Xcompression-level", "12",
                        "-all-time", "0", "-mkfs-time", "0", "-no-progress"], check=True,
                       env={k: v for k, v in os.environ.items() if k != "SOURCE_DATE_EPOCH"})
        payload = image.read_bytes()
        if not payload.startswith(b"hsqs"):
            raise ValueError("Missing SquashFS payload")
        return runtime + payload


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--arch", choices=RUNTIMES, default="x86_64")
    parser.add_argument("--runtime-dir", type=Path, required=True)
    parser.add_argument("--notices", type=Path)
    args = parser.parse_args()
    binary = build(linux.ROOT / "build/obj/HallJoyAppImage", args.arch)
    with linux.for_package("Linux", args.notices) as notices:
        runtime, files = prepare(binary, args.runtime_dir, notices)
        data = assemble(runtime, files)
    out = linux.ROOT / "build/packages" / f"HallJoy-{args.arch}.AppImage"
    linux.publish(out, data)
    if out.is_symlink() or out.read_bytes() != data:
        raise ValueError("AppImage changed during packaging")
    out.chmod(0o755)
    print(f"{digest(data)}  {out.name}")


if __name__ == "__main__":
    main()
