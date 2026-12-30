"""Build the Linux and macOS files of HallJoy on this computer.

BUILD.cmd runs it after the Windows program. It works on Windows, Linux and
macOS and needs the internet the first time, to download the Rust targets and
the tools listed in build_packages.txt.
"""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import venv

if __package__:
    from .package_common import ROOT
else:
    from package_common import ROOT

OBJECTS = ROOT / "build/obj"
TOOLS = OBJECTS / "package-tools"
REQUIREMENTS = ROOT / "tools/build_packages.txt"
MAC_CPUS = {"aarch64-apple-darwin": "--arm64", "x86_64-apple-darwin": "--intel"}
# Target and its Debian name.
LINUX = {"x86_64-unknown-linux-gnu": "amd64", "aarch64-unknown-linux-gnu": "arm64"}
# Ubuntu 22.04, Debian 12 and newer systems.
GLIBC = "2.35"
WINDOWS = os.name == "nt"


def run(*command, env=None, budget=False):
    command = [str(part) for part in command]
    if budget and WINDOWS and not os.environ.get("HALLJOY_BUILD_CPU_JOB"):
        command = [sys.executable, "-B", str(ROOT / "tools/build_cpu_budget.py"), "--run", *command]
    subprocess.run(command, cwd=ROOT, env={**os.environ, **(env or {})}, check=True)


def tools_python():
    """Install the exact tools once, apart from the Python of the user."""
    python = TOOLS / ("Scripts/python.exe" if WINDOWS else "bin/python")
    ready = TOOLS / "installed.txt"
    wanted = REQUIREMENTS.read_text(encoding="utf-8")
    if not (python.is_file() and ready.is_file() and ready.read_text(encoding="utf-8") == wanted):
        print("Downloading the package tools, about 110 MB, once...", flush=True)
        venv.create(TOOLS, with_pip=True, clear=True)
        run(python, "-m", "pip", "install", "--quiet", "--disable-pip-version-check", "--require-hashes",
            "--only-binary", ":all:", "-r", REQUIREMENTS)
        ready.write_text(wanted, encoding="utf-8", newline="")
    return python


def fetch(project, *targets):
    manifest = ROOT / "src" / project / "Cargo.toml"
    run("cargo", "fetch", "--locked", *(f"--target={target}" for target in targets), "--manifest-path", manifest)
    return manifest


def publish(*files):
    for file in files:
        target = ROOT / "build" / file.name
        pending = target.with_name(target.name + ".pending")
        # A new time: BUILD.cmd shows which files belong to this build.
        shutil.copy(file, pending)
        os.replace(pending, target)
        print(f"Updated: build/{file.name}", flush=True)


# These programs make the AppImage, RPM and Arch packages. They exist only on Linux.
LINUX_TOOLS = ("python3", "rpmbuild", "mksquashfs", "zstd", "dpkg-deb")
INSTALL = "apt-get install -y python3 rpm squashfs-tools zstd"


def more_linux_formats(objects, notices):
    """Write every format on Linux, or in WSL on Windows."""
    packages = ROOT / "build/packages"
    shell = ["wsl.exe", "--cd", str(ROOT), "--exec"] if WINDOWS else []
    test = " && ".join(f"command -v {name} >/dev/null" for name in LINUX_TOOLS)
    try:
        ready = subprocess.run([*shell, "sh", "-c", test], cwd=ROOT, stdout=subprocess.DEVNULL,
                               stderr=subprocess.DEVNULL, timeout=60).returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        ready = False
    if not ready:
        how = f"wsl -u root {INSTALL}" if WINDOWS else f"sudo {INSTALL}"
        print("AppImage, RPM and Arch packages were not updated. They need a Linux system with some tools.\n"
              + ("If WSL is missing, run once: wsl --install\n" if WINDOWS else "") + f"Then run once: {how}", flush=True)
        return
    name = lambda path: path.relative_to(ROOT).as_posix()
    for target in LINUX:
        run(*shell, "python3", "-B", "tools/package_linux.py", name(objects / target / "release/halljoy-linux"),
            "--all-formats", name(packages), "--notices", name(notices))
        publish(*(packages / f"HallJoy-Linux-{target.split('-')[0]}.{kind}" for kind in ("AppImage", "rpm", "pkg.tar.zst")))


def linux(zig):
    manifest = fetch("HallJoyLinux", *LINUX)
    objects = OBJECTS / "HallJoyLinuxCross"
    builder = Path(sys.executable).with_name("cargo-zigbuild" + (".exe" if WINDOWS else ""))
    notices = objects / "rust-notices.md"
    run(sys.executable, "-B", "tools/rust_notices.py", "Linux", "--output", notices)
    for target, debian in LINUX.items():
        run(builder, "zigbuild", "--locked", "--release", "--bins", "--target", f"{target}.{GLIBC}",
            "--target-dir", objects, "--manifest-path", manifest, budget=True,
            env={"CARGO_ZIGBUILD_ZIG_PATH": str(zig / ("zig.exe" if WINDOWS else "zig"))})
        packages = ROOT / "build/packages"
        archive = packages / f"HallJoy-Linux-{target.split('-')[0]}.tar.gz"
        deb = packages / f"HallJoy-Linux-{debian}.deb"
        run(sys.executable, "-B", "tools/package_linux.py", objects / target / "release/halljoy-linux",
            "--output", archive, "--deb", deb, "--notices", notices)
        publish(archive, deb)
    more_linux_formats(objects, notices)


def macos(zig):
    if __package__:
        from . import macos_sdk
    else:
        import macos_sdk
    manifest = fetch("HallJoyMac", *MAC_CPUS)
    objects = OBJECTS / "HallJoyMacCross"
    sdk = macos_sdk.write(OBJECTS / "macos-sdk/MacOSX.sdk", zig)
    env = {"MACOSX_DEPLOYMENT_TARGET": "12.0", "SDKROOT": str(sdk)}
    for target in MAC_CPUS:
        name = "CARGO_TARGET_" + target.upper().replace("-", "_")
        env[name + "_LINKER"] = "rust-lld"
        env[name + "_RUSTFLAGS"] = "-Clinker-flavor=ld64.lld -Clink-arg=-adhoc_codesign"
    programs = []
    for target, option in MAC_CPUS.items():
        run("cargo", "build", "--locked", "--release", "--target", target, "--target-dir", objects,
            "--manifest-path", manifest, env=env, budget=True)
        program = objects / target / "release/HallJoy"
        run(sys.executable, "-B", "tools/check_shared_app.py", "--macos", program.with_suffix(".d"))
        programs += [option, program]
    unsigned = objects / "HallJoy-macOS-universal.zip"
    run(sys.executable, "-B", "tools/package_macos.py", *programs, "--output", unsigned)
    packages = ROOT / "build/packages"
    image, archive = packages / "HallJoy-macOS.dmg", packages / "HallJoy-macOS.zip"
    run(sys.executable, "-B", "tools/macos_image.py", unsigned, "--dmg", image, "--zip", archive)
    publish(image, archive)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("systems", nargs="*", choices=["linux", "macos", []], help="default: both")
    systems = parser.parse_args().systems or ["linux", "macos"]
    python = tools_python()
    if Path(sys.prefix).resolve() != TOOLS.resolve():
        # Continue inside the environment that has the tools.
        return subprocess.run([str(python), "-B", str(Path(__file__).resolve()), *systems], cwd=ROOT).returncode
    import ziglang

    zig = Path(ziglang.__file__).parent
    targets = {"linux": list(LINUX), "macos": list(MAC_CPUS)}
    run("rustup", "target", "add", *(target for system in systems for target in targets[system]))
    failed = []
    for system in systems:
        print(f"\nBuilding for {system}...", flush=True)
        try:
            {"linux": linux, "macos": macos}[system](zig)
        except (OSError, subprocess.CalledProcessError) as error:
            # One system must not keep the other one from being built.
            print(f"The {system} build failed: {error}", file=sys.stderr, flush=True)
            failed.append(system)
    print("OTHER_SYSTEMS=" + ("FAIL " + " ".join(failed) if failed else "PASS"))
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
