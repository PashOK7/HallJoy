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
        "desktop_layout_picker", "desktop_midi", "desktop_overlay", "desktop_panels",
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
    selected = {k: v for k, v in vars(parser.parse_args()).items() if v}
    if not selected:
        parser.error("Pass one or more local binary depfiles")
    try:
        for line in report(selected):
            print(line)
    except (OSError, ValueError) as err:
        parser.error(str(err))
    print("SHARED_RUST_SOURCES=PASS")


if __name__ == "__main__":
    main()
