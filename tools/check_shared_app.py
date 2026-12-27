"""Measure first-party source file overlap from local Cargo binary depfiles.

Use the .d beside each freshly built artifact. A common file can contain
conditional code and tests. The counts measure source overlap only. They
are not compiled byte percentages, UI or hardware coverage.
"""
import argparse
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
APP = "src/HallJoyApp/src/"
CORE = "src/HallJoyRust/src/"
ADAPTERS = {
    "windows": ("HallJoyWindows", "HallJoy.exe"),
    "linux": ("HallJoyLinux", "halljoy-linux"),
    "macos": ("HallJoyMac", "HallJoy"),
    "android": ("HallJoyAndroid", "libhalljoy.so"),
}
WIN32_REFERENCE = {
    CORE + name + ".rs" for name in (
        "backend_lifecycle", "hid_discovery", "keyboard_hook", "windows_ui_preview",
        "windows_ui_surface", "windows_page_cache", "windows_ui_compositor",
        "windows_tab_strip", "windows_messages", "windows_frame_pacer", "windows_display_pacer",
    )
}
CONTROL_FONTS = {"src/HallJoyApp/fonts/selawk.ttf", "src/HallJoyApp/fonts/selawkb.ttf"}
REQUIRED = {
    APP + name + ".rs" for name in (
        "desktop", "desktop_blur", "desktop_editor", "desktop_fields", "desktop_fonts",
        "desktop_image", "desktop_language_fonts", "desktop_lettering",
        "desktop_layout_picker", "desktop_layout_actions", "desktop_layout_catalog",
        "desktop_midi", "desktop_overlay", "desktop_panels",
        "desktop_plot", "desktop_presets", "desktop_profiles", "desktop_viewport",
        "desktop_widgets", "layouts", "profiles", "store", "platform/desktop",
        "platform/mouse_pipeline", "platform/midi", "platform/release_catalog",
    )
} | {
    CORE + name + ".rs" for name in (
        "lib", "curve_graph", "curve_history", "curve_presets", "midi", "midi_delivery",
        "mouse_preview", "mouse_wheel", "mouse_speed", "profile_storage", "tab_transition",
        "ui_text",
    )
}



# Host backends may implement the OS interaction, never a second mapping or UI.
# This list is for the full Windows/Linux desktop. Mobile builds share REQUIRED
# but have different entry points and no desktop capture, startup or tray.
FULL_DESKTOP = {"windows", "linux"}
DESKTOP_REQUIRED = {
    APP + name + ".rs" for name in (
        "desktop_app_icons", "desktop_curve_transition", "desktop_dialogs", "desktop_factory",
        "desktop_field_menu", "desktop_input", "desktop_legal", "desktop_prompts",
        "desktop_shell", "desktop_shortcuts", "desktop_threshold", "focus_events",
        "profile_recovery", "profile_host", "desktop_screen", "overlay", "overlay_stream", "platform/commands",
        "platform/communication", "platform/diagnostics", "platform/diagnostics_overlay",
        "platform/diagnostics_pads", "platform/diagnostics_tester", "platform/digital_preview",
        "platform/filter_policy", "platform/hidraw", "platform/lifecycle", "platform/logitech",
        "platform/midi_controls", "platform/mod", "platform/onboard", "platform/otiim",
        "platform/overlay_updates", "platform/pointer_worker", "platform/rongyuan_poll",
        "platform/vendor", "platform/w669", "platform/waiting",
    )
} | {
    CORE + name + ".rs" for name in (
        "game_profiles", "gamepad_profile", "hid_registry", "input_shortcuts",
        "io_status", "keyboard_paint", "midi_settings", "output_plan", "overlay_http", "overlay_state",
        "physical_binding", "profile_autosave", "profile_files", "qualification",
        "remap_edit", "route", "runtime_command", "support_advisory", "system_input",
        "tester_view", "tray", "vendor_hid", "verified_layout",
    )
}
# These are OS adapters located in shared crates because they are also used by
# non-desktop targets or the standalone mapping library. Everything else in
# HallJoyApp and HallJoyRust, including new protocol files, must match by path.
HOST_FILES = {
    "windows": {
        APP + "desktop_driver.rs", APP + "platform/passive_interfaces.rs",
        APP + "platform/pointer_hook.rs", CORE + "windows_host.rs",
        CORE + "windows_hid_io.rs", CORE + "winmm_midi.rs",
    },
    "linux": {
        APP + "desktop_eframe.rs", APP + "desktop_blur_gl.rs", APP + "overlay_accept_unix.rs",
    },
}


def shared_desktop(groups: dict[str, set[str]]) -> set[str]:
    def product(host):
        return {p for p in groups[host] if p.startswith((APP, CORE))} - HOST_FILES[host]

    windows, linux = product("windows"), product("linux")
    if windows != linux:
        def describe(items):
            return ", ".join(sorted(items)) or "-"
        raise ValueError(f"Desktop application mismatch. Windows only: {describe(windows - linux)}. "
                         f"Linux only: {describe(linux - windows)}")
    return windows



# Cargo's common file list cannot detect a cfg inside one file. This narrowly
# scoped source check complements it. Keep native imports, OS calls and driver
# shims at explicit boundaries. It is not a Rust parser or a coverage metric.
HOST_BOUNDARIES = {
    APP + name + ".rs" for name in (
        "main", "desktop_blur", "desktop_crash", "desktop_fonts", "desktop_language_fonts",
        "desktop_host", "desktop_hotkeys", "desktop_isolated", "desktop_links", "desktop_prompts",
        "desktop_resources", "desktop_screen", "desktop_shell", "profile_host",
        "platform/host", "platform/typing", "platform/vendor_transport",
    )
} | {CORE + name + ".rs" for name in ("lib", "io_status", "profile_files")} | (
    WIN32_REFERENCE | set.union(*HOST_FILES.values())
)
# Do not exclude a production "any(windows, test)" item. Tests must not
# silently enable a cross-platform feature missing from the release image.
TEST_MODULE = re.compile(r"(?ms)^#\[cfg\(test\)\]\s*mod\s+\w+\s*\{.*?^\}")
CONDITION = re.compile(r'\bcfg\s*(!?)\s*\(((?:[^()]|\((?:[^()]|\([^()]*\))*\))*)\)')
DESKTOP_OS = re.compile(r'\b(?:windows|halljoy_windows|unix)\b|target_os\s*=\s*"linux"')
BOTH = re.compile(r'any\((?:target_os="linux",windows|windows,target_os="linux"),?\)')
NATIVE_ITEM = re.compile(
    r'(?:#\[(?:path|cfg_attr)[^\]]+\]\s*)*(?:#\[test\]|#\[unsafe\(no_mangle\)\]'
    r'|mod (?:bridge|snapshot|windows)\s*\{)'
)


# Route attributes can select completely different Rust files without an
# explicit cfg block. Limit them to the host wiring instead of allowing an
# alternate settings page, mapping loop or parser to be silently selected.
HOST_WIRING = {APP + name for name in ("desktop.rs", "overlay.rs", "platform/mod.rs")}
HOST_PATH = re.compile(
    r'\bpath\s*=\s*"(?:(?:\.\./)+HallJoy(?:Windows|Linux|Mac|Android)/src/[\w/]+'
    r'|desktop_driver|desktop_eframe|overlay_accept_unix)\.rs"\s*\)\s*$'
)
ROUTE = re.compile(r'#\s*\[\s*cfg_attr\s*\(([^]]+)\]')
OS_BINDING = re.compile(r'\b(?:windows_sys::|std::os::(?:linux|windows|unix)::|std::env::consts::OS\b)')


def check_source(path: str, text: str):
    if path in HOST_BOUNDARIES:
        return
    code = TEST_MODULE.sub(lambda m: "\n" * m[0].count("\n"), text)
    for match in ROUTE.finditer(code):
        if not DESKTOP_OS.search(match[1]) or (path in HOST_WIRING and HOST_PATH.search(match[1])):
            continue
        raise ValueError(f"{path}: desktop cfg_attr outside host wiring")
    for number, line in enumerate(code.splitlines(), 1):
        if line.lstrip().startswith("//") or not OS_BINDING.search(line):
            continue
        if path == APP + "platform/diagnostics.rs" and line.strip() == "let scope = match std::env::consts::OS {":
            continue  # OS label of the compatibility log, not runtime policy
        raise ValueError(f"{path}:{number}: native API in shared code")
    for match in CONDITION.finditer(code):
        expression = re.sub(r"\s+", "", match[2])
        if not DESKTOP_OS.search(expression) or BOTH.fullmatch(expression):
            continue
        # Both release manifests enable this exact feature. The core also
        # serves a legacy Windows ABI and standalone library test runners.
        if path.startswith(CORE) and expression == 'any(windows,test,feature="portable-hid-catalog")':
            continue
        if expression.startswith("all(test,"):
            continue
        prefix = code[code.rfind("\n", 0, match.start()) + 1:match.start()].strip()
        if prefix.startswith("//"):
            continue
        following = code[match.end():].lstrip("] \t\r\n")
        if not match[1] and NATIVE_ITEM.match(following):
            continue
        if path in (APP + "platform/mod.rs", APP + "platform/midi.rs") and not match[1]:
            # Driver module declarations and imports only, never a worker or
            # a gameplay branch. The depfile comparison checks the target.
            if re.match(r'(?:#\[(?:path|cfg_attr)[^\]]+\]\s*)*(?:pub(?:\(crate\))?\s+)?(?:mod|use)\s', following):
                continue
        if path == APP + "desktop.rs" and following.startswith("pub(crate) fn activate_existing("):
            continue
        line = code.count("\n", 0, match.start()) + 1
        raise ValueError(f"{path}:{line}: desktop logic branches by OS ({expression}). "
                         "Move native work to a host adapter.")


def check_architecture(root: Path = ROOT):
    for platform in sorted(FULL_DESKTOP):
        manifest = root / "src" / ADAPTERS[platform][0] / "Cargo.toml"
        spec = manifest.read_text(encoding="utf-8")
        if not re.search(r'(?m)^halljoy-mapping\s*=\s*\{[^}]*features\s*=\s*\[[^]]*"portable-hid-catalog"', spec):
            raise ValueError(f"{platform}: desktop must include the portable HID catalog")
    count = 0
    for tree in (APP, CORE):
        if not (root / tree).is_dir():
            raise ValueError(f"Missing Rust source tree: {tree}")
        for file in sorted((root / tree).rglob("*.rs")):
            name = file.relative_to(root).as_posix()
            if name in HOST_BOUNDARIES:
                continue
            check_source(name, file.read_text(encoding="utf-8"))
            count += 1
    return count


def sources(depfile: Path, platform: str, root: Path = ROOT) -> set[str]:
    adapter, binary = ADAPTERS[platform]
    root = root.resolve()
    target, sep, deps = depfile.read_text(encoding="utf-8").partition(": ")
    exe = depfile.parent / binary
    if not sep or Path(target.replace("\\ ", " ")).resolve() != exe.resolve() or not exe.is_file():
        raise ValueError(f"{platform}: expected a binary depfile beside {binary}")
    inputs = set()
    fonts = set()
    for word in re.split(r"(?<!\\)\s+", deps.strip()):
        path = Path(word.replace("\\ ", " "))
        if not path.is_absolute():
            path = root / path
        path = path.resolve()
        if not path.is_relative_to(root / "src"):
            continue
        name = path.relative_to(root).as_posix()
        if path.suffix.lower() in {".c", ".cpp", ".cxx", ".cc", ".h", ".hpp", ".lib", ".dll"}:
            raise ValueError(f"{platform}: unexpected native source or link input {name}")
        # The two original text assets must follow the common renderer into
        # every package. Keep them out of source line counts.
        if name in CONTROL_FONTS and path.is_file():
            fonts.add(name)
        # Exclude build scripts and generated catalogs. Count modules from
        # each crate's src directory once, including inline tests and cfgs.
        if path.suffix == ".rs" and re.match(r"src/HallJoy\w+/src/", name):
            if not path.is_file():
                raise ValueError(f"{platform}: stale dependency path {name}")
            inputs.add(name)
    required = REQUIRED if platform == "android" else REQUIRED | {APP + "main.rs"}
    if platform in FULL_DESKTOP:
        required = required | DESKTOP_REQUIRED
        if foreign := sorted(p for p in inputs if not p.startswith((APP, CORE, f"src/{adapter}/src/"))):
            raise ValueError(f"{platform}: unexpected adapter sources {', '.join(foreign)}")
    if legacy := sorted(WIN32_REFERENCE & inputs):
        raise ValueError(f"{platform}: Win32 reference modules in application: {', '.join(legacy)}")
    if missing := sorted(required - inputs):
        raise ValueError(f"{platform}: missing shared modules {', '.join(missing)}")
    if missing := sorted(CONTROL_FONTS - fonts):
        raise ValueError(f"{platform}: missing embedded control fonts {', '.join(missing)}")
    image = exe.read_bytes()
    for name in sorted(CONTROL_FONTS):
        data = (root / name).read_bytes()
        copies = image.count(data) if data else 0
        if copies != 1:
            raise ValueError(f"{platform}: expected one copy of {name} in {binary}, found {copies}")
    if not any(path.startswith(f"src/{adapter}/src/") for path in inputs):
        raise ValueError(f"{platform}: no {adapter} source")
    return inputs


def report(selected, root: Path = ROOT):
    groups = {os: sources(file, os, root) for os, file in selected.items()}
    if not groups:
        raise ValueError("Select at least one built application")
    if len(groups) == 1:
        # A single-platform build can prove the entry points are present.
        # It cannot establish a cross-platform percentage.
        platform, paths = next(iter(groups.items()))
        count = sum(p.startswith((APP, CORE)) for p in paths)
        return [f"{platform} first_party_files={len(paths)} app_and_core_files={count}"]
    if FULL_DESKTOP <= groups.keys():
        shared_desktop(groups)
    common = set.intersection(*groups.values())
    lines = {p: len((root / p).read_bytes().splitlines()) for p in set.union(*groups.values())}
    overlap = sum(lines[p] for p in common)
    result = []
    for os, paths in groups.items():
        total = sum(lines[p] for p in paths)
        result.append(f"{os} shared_files={len(common)}/{len(paths)} shared_lines={overlap}/{total} "
                      f"source_overlap={100 * overlap / total:.1f}%")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ADAPTERS:
        parser.add_argument("--" + name, type=Path, metavar="BINARY.d")
    parser.add_argument("--check-architecture", action="store_true",
                        help="Check shared desktop source boundaries without compiling.")
    args = parser.parse_args()
    selected = {k: getattr(args, k) for k in ADAPTERS if getattr(args, k)}
    if not selected and not args.check_architecture:
        parser.error("Pass one or more local binary depfiles")
    try:
        if args.check_architecture or FULL_DESKTOP.intersection(selected):
            print(f"DESKTOP_BOUNDARY_SOURCES={check_architecture()}")
        if selected:
            for line in report(selected):
                print(line)
    except (OSError, ValueError) as err:
        parser.error(str(err))
    print("SHARED_RUST_SOURCES=PASS")


if __name__ == "__main__":
    main()
