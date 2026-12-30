"""Check the interface translations and export them for a native review.

    python tools/language_packs.py                 check catalogs and packs
    python tools/language_packs.py --export DIR    write one CSV per pack
"""
from __future__ import annotations

import argparse
import csv
import json
import re
import unicodedata
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LITERAL = r'"((?:[^"\\]|\\.)*)"'
# Flags, width, precision and length are part of the argument contract.
ARGUMENT = re.compile(r"%(?:%|[-+ #0]*\d*(?:\.\d+)?(?:hh|h|ll|l|z)?[a-zA-Z])")
# Permitted line break in scripts written without spaces.
BREAK = "\u200b"
PLACEHOLDER = re.compile(r"\{\d+\}")


def unescape(text: str) -> str:
    return re.sub(r"\\(.)", lambda m: {"n": "\n"}.get(m[1], m[1]), text, flags=re.S)


def rows(text: str, start: str) -> list[list[str]]:
    """String literals of each table line that begins with `start`."""
    return [[unescape(cell) for cell in re.findall(LITERAL, line)]
            for line in text.splitlines() if line.strip().startswith(start)]


def contract(text: str) -> tuple:
    """Everything a translation must keep: arguments in order, names, layout."""
    return (ARGUMENT.findall(text), sorted(PLACEHOLDER.findall(text)), text.count("\n"),
            len(text) - len(text.lstrip()), len(text) - len(text.rstrip()))


def translation_errors(key: str, text: str, label: str, *, strict_spaces: bool) -> list[str]:
    errors = []
    if not text.strip() or any(unicodedata.category(c) in {"Cc", "Cf", "Co"}
                               and c not in "\n\u200b\u200c\u200d" for c in text):
        errors.append(f"{label}: blank or invalid control character in {key!r}")
    # CJK labels in the original catalog sometimes omit a trailing space.
    size = 5 if strict_spaces else 3
    if not key.startswith("Help.") and contract(key)[:size] != contract(text.replace(BREAK, ""))[:size]:
        errors.append(f"{label}: arguments, line breaks or spacing differ in {key!r}")
    for token in ("HallJoy.log", "ViGEmBus", "Discord", "MIDI", "USB", ".exe"):
        if token in key and token.lower() not in text.lower():
            errors.append(f"{label}: missing {token} in {key!r}")
    return errors


def catalog_errors(native: list[list[str]], shared: list[list[str]]) -> list[str]:
    errors = []
    for name, table in (("ui_translations.inc", native), ("ui_catalog.rs", shared)):
        errors += [f"{name}: incomplete row {row[:1]}" for row in table if len(row) != 9 or not all(row)]
        keys = [row[0] for row in table if row]
        errors += [f"{name}: duplicate key {key!r}" for key in sorted({k for k in keys if keys.count(k) > 1})]
    if errors:
        return errors
    if [row[0] for row in shared] != sorted((row[0] for row in shared), key=str.encode):
        errors.append("ui_catalog.rs: keys are not sorted")
    left, right = {row[0]: row for row in native}, {row[0]: row for row in shared}
    # Strings of the Rust application may be absent from the C++ reference host.
    errors += [f"catalogs differ: {key!r}" for key in sorted(left) if left[key] != right.get(key)]
    for key, *translations in shared:
        for i, text in enumerate(translations, 1):
            errors.extend(translation_errors(key, text, f"column {i}", strict_spaces=False))
    return errors


def pack_errors(code: str, pack: list[list[str]], known: set[str]) -> list[str]:
    errors = [f"{code}: incomplete row {row[:1]}" for row in pack if len(row) != 2 or not all(row)]
    if errors:
        return errors
    keys = [key for key, _ in pack]
    if any(a.encode() >= b.encode() for a, b in zip(keys, keys[1:])):
        errors.append(f"{code}: keys are not sorted or repeat")
    for key, text in pack:
        if key not in known:
            errors.append(f"{code}: unknown key {key!r}")
        else:
            errors.extend(translation_errors(key, text, code, strict_spaces=True))
    return errors


def used_keys(root: Path, known: set[str]) -> set[str]:
    """Catalog keys that occur as a literal in the shared Rust application."""
    found = set()
    for folder in sorted((root / "src").iterdir()):
        source = folder / "src"
        if source.is_dir() and folder.name != "HallJoyProject":
            for path in source.rglob("*.rs"):
                text = re.sub(r"\\\r?\n\s*", "", path.read_text(encoding="utf-8"))
                found.update(unescape(value) for value in re.findall(LITERAL, text, re.S))
    return found & known


def read_pack(path: Path) -> list[list[str]]:
    """Rows in file order. A repeated key stays visible for the check."""
    pairs = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=lambda items: items)
    return [list(pair) for pair in pairs]


def language_codes(language: str) -> list[str]:
    listed = re.search(r"pub const LANGUAGES:.*?;\s*(\d+)\]\s*=\s*\[(.*?)\];", language, re.S)
    if not listed:
        raise ValueError("Missing Rust language table")
    codes = [cells[0] for cells in rows(listed[2], "(") if cells]
    if not codes or len(codes) != int(listed[1]) or len(set(codes)) != len(codes):
        raise ValueError("Incomplete or duplicate language codes")
    return codes


def load(root: Path):
    language = (root / "src/HallJoyRust/src/language.rs").read_text(encoding="utf-8")
    codes = language_codes(language)
    number = lambda name: int(re.search(rf"const {name}: usize = (\d+);", language)[1])
    native = rows((root / "src/HallJoyProject/HallJoy/ui_translations.inc").read_text(encoding="utf-8-sig"), "{L\"")
    shared = rows((root / "src/HallJoyRust/catalog/ui_catalog.rs").read_text(encoding="utf-8"), "[\"")
    folder = root / "src/HallJoyRust/catalog/languages"
    first = number("CATALOG_LANGUAGES")
    packs = {code: read_pack(folder / f"{code}.json") for code in codes[first:]}
    extra = {path.stem for path in folder.glob("*.json")} - packs.keys()
    return codes, native, shared, packs, extra


def check(root: Path) -> tuple[list[str], list[str]]:
    """Return errors and a status line per pack."""
    _, native, shared, packs, extra = load(root)
    errors = catalog_errors(native, shared) + [f"{code}: pack is not listed" for code in sorted(extra)]
    known = {row[0] for row in shared}
    used, status = used_keys(root, known), []
    source = (root / "src/HallJoyRust/src/language.rs").read_text(encoding="utf-8")
    ordered = re.search(r"= packs!\[(.*?)\];", source, re.S)
    if not ordered or re.findall(LITERAL, ordered[1]) != list(packs):
        errors.append("PACKS order must match LANGUAGES")
    # Include keys used indirectly by generated messages as well as Rust literals.
    used.update(key for pack in packs.values() for key, _ in pack)
    for code, pack in packs.items():
        errors += pack_errors(code, pack, known)
        missing = sorted(used - {row[0] for row in pack})
        errors += [f"{code}: missing {key!r}" for key in missing]
        status.append(f"{code}: strings={len(pack)} missing={len(missing)}")
    return errors, status


def export(root: Path, target: Path) -> None:
    _, _, shared, packs, _ = load(root)
    target.mkdir(parents=True, exist_ok=True)
    for code, pack in packs.items():
        text = dict(pack)
        with (target / f"{code}.csv").open("w", encoding="utf-8-sig", newline="") as stream:
            table = csv.writer(stream)
            table.writerow(["key", "Russian reference", code, "corrected", "reviewer decision"])
            table.writerows([row[0], row[3], text[row[0]], "", ""] for row in shared if row[0] in text)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--export", type=Path, metavar="DIR", help="write review tables to this folder")
    args = parser.parse_args()
    errors, status = check(ROOT)
    print("\n".join(status + errors))
    if args.export and not errors:
        export(ROOT, args.export)
    print(f"LANGUAGE_PACKS={'FAIL' if errors else 'PASS'}")
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main())
