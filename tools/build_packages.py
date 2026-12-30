"""Build the Windows ARM64, Linux and macOS files of HallJoy on this computer.

BUILD.cmd runs it after the Windows program. It works on Windows, Linux and
macOS, but only Windows can build Windows ARM64. It needs the internet the first time,
to download the Rust targets and the tools listed in build_packages.txt.
"""
import argparse
from collections import deque
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import venv
import zipfile

if __package__:
    from .package_common import ROOT
else:
    from package_common import ROOT

OBJECTS = ROOT / "build/obj"
TOOLS = OBJECTS / "package-tools"
REQUIREMENTS = ROOT / "tools/build_packages.txt"
LOG = ROOT / "build/test-logs/build-packages.log"
# Why files were not updated. BUILD.cmd shows it below its table.
PROBLEMS = LOG.with_name("build-packages-problems.txt")
MAC_CPUS = {"aarch64-apple-darwin": "--arm64", "x86_64-apple-darwin": "--intel"}
# Target and its Debian name.
LINUX = {"x86_64-unknown-linux-gnu": "amd64", "aarch64-unknown-linux-gnu": "arm64"}
# Ubuntu 22.04, Debian 12 and newer systems.
GLIBC = "2.35"
WINDOWS_ARM = "aarch64-pc-windows-gnullvm"
WINDOWS = os.name == "nt"


def run(*command, env=None, budget=False):
    command = [str(part) for part in command]
    LOG.parent.mkdir(parents=True, exist_ok=True)
    if budget and WINDOWS and not os.environ.get("HALLJOY_BUILD_CPU_JOB"):
        command = [sys.executable, "-B", str(ROOT / "tools/build_cpu_budget.py"), "--run", *command]
    # Show the output and keep it, so that a failure can be read later.
    tail = deque(maxlen=400)
    with LOG.open("ab") as log:
        log.write(("\n> " + " ".join(command) + "\n").encode())
        process = subprocess.Popen(command, cwd=ROOT, env={**os.environ, **(env or {})},
                                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        for line in process.stdout:
            log.write(line)
            tail.append(line.decode("utf-8", "replace").rstrip())
            sys.stdout.buffer.write(line)
            sys.stdout.buffer.flush()
        if process.wait():
            raise Failed(reason(tail) or f"{command[0]} ended with code {process.returncode}")


class Failed(Exception):
    """A program of the build ended with an error."""


def reason(lines):
    """The lines that say what went wrong, without the long command of a linker."""
    found = [line.strip() for line in lines if re.match(r"\s*(\S+: )?(fatal )?error(\[\w+\])?:|\w*(Error|Exception):", line)]
    return "\n".join(line[:300] for line in found[:3])


def problem(text):
    print(text, flush=True)
    with PROBLEMS.open("a", encoding="utf-8") as file:
        file.write(text + "\n")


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


def fetch(project):
    """Download the libraries for every system: the list of licenses reads them all."""
    manifest = ROOT / "src" / project / "Cargo.toml"
    run("cargo", "fetch", "--locked", "--manifest-path", manifest)
    return manifest


def macos_linker():
    """Build the small program that hands the arguments of rustc to the linker of Rust."""
    query = lambda *arguments: subprocess.run(["rustc", *arguments], cwd=ROOT, check=True, capture_output=True,
                                              text=True).stdout
    host = next(line.split()[1] for line in query("-vV").splitlines() if line.startswith("host:"))
    suffix = ".exe" if WINDOWS else ""
    linker = Path(query("--print", "sysroot").strip()) / "lib/rustlib" / host / "bin" / ("rust-lld" + suffix)
    program = TOOLS / ("macos-linker" + suffix)
    run("rustc", "--edition", "2021", "-O", "-o", program, "tools/macos_linker.rs")
    return program, linker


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
        problem("AppImage, RPM and Arch packages were not updated. They need a Linux system with some tools.\n"
              + ("If WSL is missing, run once: wsl --install\n" if WINDOWS else "") + f"Then run once: {how}")
        return
    name = lambda path: path.relative_to(ROOT).as_posix()
    for target in LINUX:
        run(*shell, "python3", "-B", "tools/package_linux.py", name(objects / target / "release/halljoy-linux"),
            "--all-formats", name(packages), "--notices", name(notices))
        publish(*(packages / f"HallJoy-Linux-{target.split('-')[0]}.{kind}" for kind in ("AppImage", "rpm", "pkg.tar.zst")))


def zigbuild(zig, target, project, objects, *options):
    builder = Path(sys.executable).with_name("cargo-zigbuild" + (".exe" if WINDOWS else ""))
    run(builder, "zigbuild", "--locked", "--release", *options, "--target", target, "--target-dir", objects,
        "--manifest-path", ROOT / "src" / project / "Cargo.toml", budget=True,
        env={"CARGO_ZIGBUILD_ZIG_PATH": str(zig / ("zig.exe" if WINDOWS else "zig")),
             # The build script of the Windows program starts `python`.
             "PATH": str(Path(sys.executable).parent) + os.pathsep + os.environ["PATH"]})


def windows(zig):
    fetch("HallJoyWindows")
    objects = OBJECTS / "HallJoyWindowsArm"
    zigbuild(zig, WINDOWS_ARM, "HallJoyWindows", objects, "--bin", "HallJoy")
    program = objects / WINDOWS_ARM / "release/HallJoy.exe"
    run(sys.executable, "-B", "tools/check_shared_app.py", "--windows", program.with_suffix(".d"))
    packages = ROOT / "build/packages"
    packages.mkdir(parents=True, exist_ok=True)
    copy, archive = packages / "HallJoy-Windows-arm64.exe", packages / "HallJoy-Windows-arm64-portable.zip"
    shutil.copyfile(program, copy)
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as output:
        output.write(program, "HallJoy/HallJoy.exe")
        for name in ("LICENSE", "THIRD_PARTY_NOTICES.md"):
            output.write(ROOT / name, "HallJoy/" + name)
        # Settings and profiles stay beside a program with this empty file.
        output.writestr("HallJoy/HallJoy.portable", b"")
    publish(copy, archive)


def linux(zig):
    fetch("HallJoyLinux")
    objects = OBJECTS / "HallJoyLinuxCross"
    notices = objects / "rust-notices.md"
    run(sys.executable, "-B", "tools/rust_notices.py", "Linux", "--output", notices)
    for target, debian in LINUX.items():
        zigbuild(zig, f"{target}.{GLIBC}", "HallJoyLinux", objects, "--bins")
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
    manifest = fetch("HallJoyMac")
    objects = OBJECTS / "HallJoyMacCross"
    sdk = macos_sdk.write(OBJECTS / "macos-sdk/MacOSX.sdk", zig)
    program, linker = macos_linker()
    env = {"MACOSX_DEPLOYMENT_TARGET": "12.0", "SDKROOT": str(sdk), "HALLJOY_RUST_LLD": str(linker)}
    for target in MAC_CPUS:
        name = "CARGO_TARGET_" + target.upper().replace("-", "_")
        env[name + "_LINKER"] = str(program)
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
    run(sys.executable, "-B", "tools/macos_image.py", unsigned, "--output", packages)
    publish(*(packages / f"HallJoy-macOS{cpu}.{kind}" for cpu in ("", "-arm64", "-x64") for kind in ("dmg", "zip")))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("systems", nargs="*", choices=["windows", "linux", "macos", []], help="default: all")
    systems = parser.parse_args().systems or [*(["windows"] if WINDOWS else []), "linux", "macos"]
    for path in (LOG, PROBLEMS):
        path.unlink(missing_ok=True)
    LOG.parent.mkdir(parents=True, exist_ok=True)
    python = tools_python()
    if Path(sys.prefix).resolve() != TOOLS.resolve():
        # Continue inside the environment that has the tools.
        return subprocess.run([str(python), "-B", str(Path(__file__).resolve()), *systems], cwd=ROOT).returncode
    import ziglang

    zig = Path(ziglang.__file__).parent
    targets = {"windows": [WINDOWS_ARM], "linux": list(LINUX), "macos": list(MAC_CPUS)}
    run("rustup", "target", "add", *(target for system in systems for target in targets[system]))
    failed = []
    for system in systems:
        print(f"\nBuilding for {system}...", flush=True)
        try:
            {"windows": windows, "linux": linux, "macos": macos}[system](zig)
        except (OSError, StopIteration, Failed, subprocess.CalledProcessError) as error:
            # One system must not keep the other one from being built.
            problem(f"The {system} build failed: {error}")
            failed.append(system)
    if failed:
        problem(f"Full output: {LOG}")
    print("OTHER_SYSTEMS=" + ("FAIL " + " ".join(failed) if failed else "PASS"))
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
