"""Collect the notices for the normal Cargo graph in each shipped architecture.

Works offline after a build or cargo fetch. Only read crate roots and the
reviewed upstream files next to docs/legal/rust/sources.json. Fail if a
crate lacks a notice or an audited fallback, even if it declares SPDX.
"""
import argparse
from collections import defaultdict
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

if __package__:
    from .package_common import ROOT, publish
else:
    from package_common import ROOT, publish

FALLBACKS = ROOT / "docs/legal/rust"
PLATFORMS = {
    "Windows": ("HallJoyWindows", ("x86_64-pc-windows-msvc",)),
    "Linux": ("HallJoyLinux", ("x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu")),
    "macOS": ("HallJoyMac", ("aarch64-apple-darwin", "x86_64-apple-darwin")),
    "Android": ("HallJoyAndroid", ("aarch64-linux-android", "x86_64-linux-android")),
}
BASENAMES = ("license", "licence", "notice", "copying", "copyright", "unlicense")
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"


def cargo(manifest, *params):
    cmd = [os.environ.get("CARGO", "cargo"), *params, "--locked", "--offline", "--manifest-path", str(manifest)]
    if os.name == "nt" and not os.environ.get("HALLJOY_BUILD_CPU_JOB"):
        cmd = [sys.executable, "-B", str(ROOT / "tools/build_cpu_budget.py"), "--run", *cmd]
    env = os.environ.copy()
    env.pop("HALLJOY_ANDROID_KEYSTORE_PASSWORD", None)
    result = subprocess.run(cmd, cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if result.returncode:
        reason = result.stderr.decode("utf-8", "replace")
        raise ValueError(f"Cargo {params[0]} failed for {manifest.parent.name}. "
                         f"Fetch locked dependencies first.\n{reason[-750:]}")
    return result.stdout.decode("utf-8-sig")


def collect(platform):
    project, targets = PLATFORMS[platform]
    manifest = ROOT / "src" / project / "Cargo.toml"
    dependencies = {}
    for target in targets:
        output = cargo(manifest, "metadata", "--format-version", "1", "--filter-platform", target)
        metadata = next((json.loads(s) for s in output.splitlines() if s.startswith("{")), None)
        if not metadata or not metadata.get("packages"):
            raise ValueError(f"Cargo metadata empty for {target}")
        names = {p["name"] + " v" + p["version"]: p for p in metadata["packages"]}
        tree = cargo(manifest, "tree", "--target", target, "--edges", "normal,no-proc-macro",
                     "--prefix", "none", "--format", "{p}")
        count = 0
        for line in tree.splitlines():
            match = re.match(r"^([a-zA-Z0-9_-]+ v\S+)", line)
            if not match:
                continue
            name = match[1]
            crate = names.get(name)
            if not crate:
                raise ValueError(f"Unknown package {name} in the {target} dependency tree")
            if crate["source"] is None:
                if not Path(crate["manifest_path"]).resolve().is_relative_to((ROOT / "src").resolve()):
                    raise ValueError(f"Unattributed local dependency {name}")
                continue
            if crate["source"] != CRATES_IO:
                raise ValueError(f"Review non-registry crate {name} before packaging")
            prior = dependencies.setdefault(name, crate)
            if prior["id"] != crate["id"]:
                raise ValueError(f"Multiple sources for {name}")
            count += 1
        if not count:
            raise ValueError(f"No non-local dependencies found for {target}")
    return dependencies


def read_text(file):
    if file.is_symlink() or not file.is_file() or file.stat().st_size > 200_000:
        raise ValueError(f"Invalid notice file {file.name}")
    text = file.read_text(encoding="utf-8-sig")
    if not text.strip() or "\0" in text:
        raise ValueError(f"Empty or invalid notice {file.name}")
    return text


def fallback(name, root, catalog, directory):
    info = root / ".cargo_vcs_info.json"
    rev = json.loads(read_text(info))["git"]["sha1"] if info.is_file() else ""
    record = catalog["sources"].get(rev)
    if not record or name not in record["packages"] or not record["include"]:
        raise ValueError(f"No reviewed notice for {name}")
    texts = []
    for leaf in record["include"]:
        if Path(leaf).name != leaf or "/" in leaf or "\\" in leaf:
            raise ValueError("Invalid notice filename")
        text = read_text(directory / leaf)
        if hashlib.sha256(text.encode()).hexdigest() != catalog["texts"].get(leaf):
            raise ValueError(f"Notice changed for {name}")
        texts.append(text)
    return texts


def license_texts(name, crate, catalog, directory):
    root = Path(crate["manifest_path"]).parent
    if root.name != crate["name"] + "-" + crate["version"] or root.is_symlink():
        raise ValueError(f"Unexpected crate root for {name}")
    paths = {f for f in root.iterdir()
             if f.is_file() and f.name.lower().startswith(BASENAMES)}
    if crate.get("license_file"):
        explicit = Path(crate["license_file"])
        if not explicit.is_absolute():
            explicit = root / explicit
        if not explicit.resolve().is_relative_to(root.resolve()):
            raise ValueError(f"Unexpected license path in {name}")
        paths.add(explicit)
    texts = [read_text(p) for p in sorted(paths)]
    if not texts:
        texts = fallback(name, root, catalog, directory)
    if crate["name"] == "epaint_default_fonts":
        fonts = root / "fonts"
        if fonts.is_symlink() or not any(fonts.glob("*.txt")):
            raise ValueError("Missing embedded font notices")
        texts.extend(read_text(path) for path in sorted(fonts.glob("*.txt")))
    if not any(len(t.strip()) >= 30 for t in texts):
        raise ValueError(f"Missing license terms for {name}")
    return texts


def render(platform, dependencies, directory=FALLBACKS):
    if not dependencies:
        raise ValueError("Cannot create an empty license appendix")
    catalog = json.loads(read_text(directory / "sources.json"))
    sections = defaultdict(set)
    target = "Android target" if platform == "Android" else "desktop target"
    lines = [f"# HallJoy Rust dependencies on {platform}", "",
             f"The following list covers normal dependencies selected for the {target}.",
             "It includes the built-in epaint font notices. Identical texts appear once.", ""]
    for name, crate in sorted(dependencies.items()):
        url = f"https://crates.io/crates/{crate['name']}/{crate['version']}"
        spdx = crate.get("license") or "see included license"
        lines.append(f"* {name} — {spdx} — {url}")
        for text in license_texts(name, crate, catalog, directory):
            sections[text.strip()].add(name)
    ordered = sorted(sections.items(), key=lambda item: (sorted(item[1]), item[0]))
    for number, (text, names) in enumerate(ordered, 1):
        lines.extend(["", f"## {number}. {', '.join(sorted(names))}", "", text])
    appendix = "\n".join(lines) + "\n"
    if any(fragment in appendix for fragment in
           (str(ROOT.resolve()), str(Path.home()), "file:///", "\0")):
        raise ValueError("Local path or invalid data in dependency notices")
    return appendix.encode("utf-8")


@contextmanager
def for_package(platform, supplied):
    """Provide an existing reviewed appendix or build it from Cargo."""
    if supplied is not None:
        header = f"# HallJoy Rust dependencies on {platform}\n"
        if not read_text_header(supplied).startswith(header):
            raise ValueError(f"Select the {platform} dependency notice file")
        yield supplied
        return
    with tempfile.TemporaryDirectory(prefix="halljoy-notices-") as work:
        path = Path(work) / "notices.md"
        with path.open("xb") as file:
            file.write(render(platform, collect(platform)))
        yield path


def read_text_header(path):
    if not path.is_file() or path.is_symlink():
        raise ValueError("Expected a dependency notice file")
    with path.open("r", encoding="utf-8") as file:
        return file.readline(100)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=PLATFORMS)
    target = parser.add_mutually_exclusive_group()
    target.add_argument("--output", type=Path)
    target.add_argument("--zlib-stdout", action="store_true", help="Emit the compressed PE appendix")
    args = parser.parse_args()
    if args.zlib_stdout:
        import zlib
        appendix = render(args.platform, collect(args.platform))
        if len(appendix) > 4 * 1024 * 1024:
            parser.error("Dependency notices exceed the viewer's decompression limit")
        sys.stdout.buffer.write(zlib.compress(appendix, 9))
        return
    output = args.output or ROOT / "build/obj" / PLATFORMS[args.platform][0] / "rust-notices.md"
    if output.suffix.lower() != ".md" or (
        output.exists() and not read_text_header(output).startswith(
            f"# HallJoy Rust dependencies on {args.platform}\n")
    ):
        parser.error("Choose a new Markdown file or a previous notice for this platform")
    deps = collect(args.platform)
    publish(output, render(args.platform, deps))
    print(f"RUST_NOTICES_CHECK=PASS platform={args.platform} crates={len(deps)}")


if __name__ == "__main__":
    main()
