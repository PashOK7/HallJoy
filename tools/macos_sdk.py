"""Give the linker the names of the macOS functions that HallJoy uses.

A Windows or Linux computer has no macOS SDK. The linker only needs to know
which system library owns each imported name. macos_imports.json lists them for
the frameworks, and the libSystem list comes with Zig. Add a name to the JSON
file when the linker reports it as undefined.
"""
import json
from pathlib import Path
import re

IMPORTS = Path(__file__).with_name("macos_imports.json")
TARGETS = "[ arm64-macos, x86_64-macos ]"
SHORT = {"libobjc.A": ("libobjc",), "libiconv.2": ("libiconv",)}


def stub(library, versions, symbols, reexports=()):
    compatibility, current = versions
    lines = ["--- !tapi-tbd", "tbd-version: 4", f"targets: {TARGETS}", f"install-name: '{library}'",
             f"current-version: {current}", f"compatibility-version: {compatibility}"]
    if reexports:
        names = ", ".join(f"'{name}'" for name in reexports)
        lines += ["reexported-libraries:", f"  - targets: {TARGETS}", f"    libraries: [ {names} ]"]
    if symbols:
        names = ", ".join(f"'{name}'" for name in symbols)
        lines += ["exports:", f"  - targets: {TARGETS}", f"    symbols: [ {names} ]"]
    return "\n".join([*lines, "...", ""])


def write(folder, zig):
    """Write an SDK folder for the linker and return it."""
    imports = json.loads(IMPORTS.read_text(encoding="utf-8"))
    frameworks = "/System/Library/Frameworks/"
    for library, entry in imports.items():
        text = stub(library, entry["versions"], entry["symbols"])
        if library.startswith(frameworks):
            name = library.rsplit("/", 1)[1]
            if name == "ApplicationServices":
                # The bindings ask this framework for functions of two others.
                text = stub(library, entry["versions"], entry["symbols"],
                            [f"{frameworks}{n}.framework/Versions/A/{n}" for n in ("ColorSync", "CoreServices")])
            files = [f"{frameworks}{name}.framework/{name}.tbd", library + ".tbd"]
        else:
            stem = library.rsplit("/", 1)[1].removesuffix(".dylib")
            files = [f"/usr/lib/{n}.tbd" for n in (stem, *SHORT.get(stem, ()))]
        for name in files:
            path = folder / name.lstrip("/")
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8", newline="\n")
    system = (zig / "lib/libc/darwin/libSystem.tbd").read_text(encoding="utf-8")
    # Zig lists arm64e, which has the same functions as the arm64 that Rust builds.
    # A linker rejects the whole file if one name, such as arm64e.x1, is new to it.
    system = re.sub(r"\barm64e(?:\.\w+)?-", "arm64-", system)
    for name in ("libSystem", "libSystem.B", "libc", "libm"):
        (folder / f"usr/lib/{name}.tbd").write_text(system, encoding="utf-8", newline="\n")
    return folder
