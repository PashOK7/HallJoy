#!/usr/bin/env python3
"""Build the portable Rust mapping pilot and compare it with the native builder."""

import argparse
import os
from pathlib import Path
import shlex
import shutil
import subprocess

from build_cpu_budget import apply_current
from run_native_backend_checks import find_cxx


ROOT = Path(__file__).resolve().parents[1]
RUST_ROOT = ROOT / "src" / "HallJoyRust"
CPP_ROOT = ROOT / "src" / "HallJoyProject"
TARGET = ROOT / "build" / "obj" / "rust-mapping"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--benchmark", action="store_true", help="compare per-frame mapping cost after parity")
    parser.add_argument("--midi", action="store_true", help="run existing MIDI fixtures against the linked Rust core")
    parser.add_argument("--midi-only", action="store_true", help="skip C++ gamepad parity and run the MIDI fixtures")
    parser.add_argument("--runtime-only", action="store_true", help="run the lifecycle fixtures with both implementations")
    parser.add_argument("--profiles-only", action="store_true", help="run the game profile policy fixture with both implementations")
    parser.add_argument("--input-only", action="store_true", help="verify shortcut, blocking, and Raw Input parity")
    parser.add_argument("--vigem-only", action="store_true", help="verify ViGEm output scheduling, lease and SDK transport parity")
    parser.add_argument("--support-only", action="store_true", help="run the Windows support writer with both implementations")
    parser.add_argument("--hid-rounds-only", action="store_true",
                        help="compare Windows RM 6x21, K4 onboard, RAPID and MAD68 Pro R fixtures with both cores")
    args = parser.parse_args()
    if args.hid_rounds_only and os.name != "nt":
        raise SystemExit("The Windows HID bridge fixtures require Windows.")
    if args.support_only and os.name != "nt":
        raise SystemExit("The support writer fixture requires Windows.")
    # The Windows Rust toolchain links against the MSVC runtime.
    cxx = shutil.which("clang++") if os.name == "nt" else find_cxx()
    cargo = shutil.which("cargo")
    if not cxx or not cargo:
        raise SystemExit("The mapping check needs Cargo and a C++20 compiler (MSVC clang++ on Windows).")
    apply_current()

    options = ["--locked", "--offline", "--release", "--jobs", "2", "--target-dir", str(TARGET)]
    subprocess.run([cargo, "test", *options], cwd=RUST_ROOT, check=True, timeout=120)
    # Match the ordinary HallJoy project's static MSVC runtime.
    rust_flags = ["-Ctarget-feature=+crt-static"] if os.name == "nt" else []
    build = subprocess.run(
        [cargo, "rustc", *options, "--lib", "--", *rust_flags, "--print", "native-static-libs"],
        cwd=RUST_ROOT, capture_output=True, text=True, timeout=120,
    )
    if build.returncode != 0:
        raise SystemExit(build.stderr)
    prefix = "note: native-static-libs: "
    native_libs = next((line[len(prefix):] for line in build.stderr.splitlines() if line.startswith(prefix)), None)
    if native_libs is None:
        raise SystemExit("Rust did not report native libraries for the parity test.\n" + build.stderr)
    link_flags = shlex.split(native_libs)
    compile_flags = []
    if os.name == "nt":
        compile_flags.append("-fms-runtime-lib=static")
        windows_flags = []
        for item in link_flags:
            if item.endswith(".lib"):
                windows_flags.append(f"-l{item[:-4]}")
            else:
                windows_flags.extend(["-Xlinker", item])
        link_flags = windows_flags
    rust_lib = TARGET / "release" / ("halljoy_mapping.lib" if os.name == "nt" else "libhalljoy_mapping.a")
    parity_exe = TARGET / ("mapping_parity.exe" if os.name == "nt" else "mapping_parity")
    if args.midi or args.midi_only:
        check_midi(cxx, compile_flags, rust_lib, link_flags)
    if args.midi_only:
        return
    if args.profiles_only:
        check_dual(cxx, compile_flags, rust_lib, link_flags, ("game_profile_rules",))
        return
    if args.input_only:
        names = ("input_shortcuts", "block_keys_policy", "raw_input_packet_size")
        input_flags = [f"-I{ROOT / 'third_party' / 'UniversalAnalogPluginFixed'}"]
        input_libraries = []
        if os.name == "nt":
            names += ("pause_hotkeys_windows", "block_keys_hotkey_windows")
            input_flags.append("-DHALLJOY_DISABLE_MIDI")
            input_libraries = ["-luser32"]
        check_dual(cxx, compile_flags + input_flags, rust_lib, link_flags, names, input_libraries)
        return
    if args.hid_rounds_only:
        headers = ROOT / "third_party" / "UniversalAnalogPluginFixed"
        sources = CPP_ROOT / "HallJoy"
        check_dual(cxx, compile_flags + [f"-I{headers}"], rust_lib, link_flags,
                   ("aula_win60he_protocol", "aula_win60he_oracle", "aula_win60he_end_to_end"),
                   extra_sources=(sources / "aula_win60he_protocol.cpp", sources / "aula_win60he_client.cpp"))
        check_dual(cxx, compile_flags, rust_lib, link_flags, ("mad68pr_protocol",),
                   extra_sources=(sources / "mad68pr_protocol.cpp",))
        check_dual(cxx, compile_flags, rust_lib, link_flags,
                   ("keychron_onboard_client", "keychron_onboard_stray_report", "logitech_rapid_protocol"))
        return
    if args.support_only:
        headers = ROOT / "third_party" / "UniversalAnalogPluginFixed"
        sdk = CPP_ROOT / "third_party" / "ViGEmClient" / "include"
        check_dual(cxx, compile_flags + [f"-I{headers}", f"-I{sdk}"], rust_lib, link_flags, ("support_log_windows",),
                   ["-lsetupapi", "-lcfgmgr32", "-lhid", "-lshell32", "-lole32", "-luuid", "-luser32"],
                   extra_sources=(CPP_ROOT / "HallJoy" / "support_log.cpp",), timeout=80)
        return
    if args.vigem_only:
        names = ("vigem_output_scheduler", "vigem_output_producer_lease")
        check_dual(cxx, compile_flags, rust_lib, link_flags, names)
        hall = CPP_ROOT / "HallJoy"
        analog_headers = ROOT / "third_party" / "UniversalAnalogPluginFixed"
        check_dual(cxx, compile_flags + [f"-I{analog_headers}"], rust_lib, link_flags,
                   ("configured_xusb_builder",),
                   extra_sources=(hall / "configured_xusb_builder.cpp", hall / "xusb_output_adapter.cpp"))
        if os.name == "nt":
            sdk = CPP_ROOT / "third_party" / "ViGEmClient" / "include"
            check_dual(cxx, compile_flags + [f"-I{sdk}", "-DHALLJOY_VIGEM_TRANSPORT_FAKE_ONLY"],
                       rust_lib, link_flags, ("vigem_child_transport",),
                       extra_sources=(hall / "vigem_child_transport.cpp",))
        return
    check_dual(cxx, compile_flags, rust_lib, link_flags, ("runtime_command_state", "engine_runtime_transaction"))
    if args.runtime_only:
        if os.name == "nt":
            check_instance_guard(cxx, compile_flags, rust_lib, link_flags)
        return
    subprocess.run([
        cxx, "-std=c++20", "-O2", "-Wall", "-Wextra", "-pedantic", *compile_flags,
        f"-I{CPP_ROOT / 'HallJoy'}", f"-I{RUST_ROOT / 'include'}",
        f"-I{ROOT / 'third_party' / 'UniversalAnalogPluginFixed'}",
        str(RUST_ROOT / "tests" / "mapping_parity.cpp"),
        str(CPP_ROOT / "HallJoy" / "configured_xusb_builder.cpp"),
        str(rust_lib), *link_flags, "-o", str(parity_exe),
    ], check=True, timeout=120)
    subprocess.run([str(parity_exe)], check=True, timeout=30)
    if args.benchmark:
        subprocess.run([str(parity_exe), "--benchmark"], check=True, timeout=30)


def check_instance_guard(cxx: str, compile_flags: list[str], rust_lib: Path, link_flags: list[str]) -> None:
    sources = [CPP_ROOT / "tests" / "instance_guard_windows_test.cpp",
               CPP_ROOT / "HallJoy" / "instance_guard.cpp"]
    for variant in ("cpp", "rust"):
        exe = TARGET / f"instance_guard_{variant}.exe"
        flags = ["-DHALLJOY_INSTANCE_GUARD_TEST", f"-I{CPP_ROOT / 'HallJoy'}"]
        libraries = ["-ladvapi32", "-lshell32"]
        if variant == "rust":
            flags += ["-DHALLJOY_RUST_MAPPING", f"-I{RUST_ROOT / 'include'}"]
            libraries = [str(rust_lib), *link_flags, *libraries]
        subprocess.run([cxx, "-std=c++20", "-O2", *compile_flags, *flags, *map(str, sources),
                        *libraries, "-o", str(exe)], check=True, timeout=120)
        subprocess.run([str(exe)], check=True, timeout=30)
        print(f"instance_guard ({variant}): PASS", flush=True)


def check_dual(cxx: str, compile_flags: list[str], rust_lib: Path, link_flags: list[str],
               names: tuple[str, ...], extra_libraries: list[str] | None = None,
               extra_sources: tuple[Path, ...] = (), timeout: int = 30) -> None:
    for name in names:
        source = CPP_ROOT / "tests" / f"{name}_test.cpp"
        for variant in ("cpp", "rust"):
            suffix = ".exe" if os.name == "nt" else ""
            exe = TARGET / f"{name}_{variant}{suffix}"
            flags = []
            libraries = []
            if variant == "rust":
                flags = ["-DHALLJOY_RUST_MAPPING", f"-I{RUST_ROOT / 'include'}"]
                libraries = [str(rust_lib), *link_flags]
            subprocess.run([cxx, "-std=c++20", "-O2", *compile_flags, *flags,
                            f"-I{CPP_ROOT / 'HallJoy'}", str(source), *map(str, extra_sources),
                            *libraries, *(extra_libraries or ()), "-o", str(exe)], check=True, timeout=120)
            subprocess.run([str(exe)], check=True, timeout=timeout)
            print(f"{name} ({variant}): PASS", flush=True)


def check_midi(cxx: str, compile_flags: list[str], rust_lib: Path, link_flags: list[str]) -> None:
    fixtures = {
        "midi_touch": [],
        "midi_engine": [],
        "midi_observation": [],
        "midi_observation_stream": [],
    }
    hall = CPP_ROOT / "HallJoy"
    if os.name == "nt":
        fixtures["midi_output_windows"] = [
            "-DHALLJOY_MIDI_OUTPUT_TEST", str(hall / "midi_output.cpp"), "-lwinmm", "-lsynchronization",
        ]
    for name, options in fixtures.items():
        exe = TARGET / (name + (".exe" if os.name == "nt" else ""))
        print(f"Rust-linked fixture: {name}", flush=True)
        subprocess.run([
            cxx, "-std=c++20", "-O2", *compile_flags, "-DHALLJOY_RUST_MAPPING",
            f"-I{RUST_ROOT / 'include'}", f"-I{ROOT / 'third_party' / 'UniversalAnalogPluginFixed'}",
            str(CPP_ROOT / "tests" / f"{name}_test.cpp"), *options,
            str(rust_lib), *link_flags, "-o", str(exe),
        ], check=True, timeout=120)
        subprocess.run([str(exe)], check=True, timeout=30)


if __name__ == "__main__":
    main()
