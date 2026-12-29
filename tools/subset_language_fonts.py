"""Recreate compact OFL fonts from a local Google Fonts checkout.

Run with fonttools 4.60.1. Outputs go to a new directory for review.
"""
import argparse
import hashlib
from pathlib import Path
import re

import language_packs

SOURCES = {
    "arabic": ("notosansarabic", "63111b5b2e074dd48cc67692e0a2726d86ee94c1c37fe8598257b7b4e87e869e"),
    "bengali": ("notosansbengali", "dcd42978094e584a849c84a51450eeac40c8826057d566ea6d4b9627a403a05a"),
    "devanagari": ("notosansdevanagari", "14ec4af41f27482216d1c2229f417ff9b1425e1babb014e57d1d40d03229853e"),
    "jp": ("notosansjp", "c2f3b4d463500a2ddcd3849cded1fceeb9fd6d1c32e6cbecd568453ba50fc68f"),
    "kr": ("notosanskr", "194018e6b2b293a7964f037b25c0249ce1418bc9ab3c971060a03aa57861e252"),
    "latin": ("notosans", "bfb7bb691513f12e734dc346c03a03f784912432d7e3fa8e56efcf906fe86b3d"),
    "sc": ("notosanssc", "a3041811a78c361b1de50f953c805e0244951c21c5bd412f7232ef0d899af0da"),
    "tc": ("notosanstc", "864727d210d54f2537bbe23b3a839436c3992af72de9322af5270897246bd44f"),
}


def main():
    from fontTools import subset
    from fontTools.ttLib import TTFont
    from fontTools.varLib.instancer import instantiateVariableFont

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ofl", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    root = language_packs.ROOT
    codes, _, catalog, packs, _ = language_packs.load(root)
    source = (root / "src/HallJoyRust/src/language.rs").read_text(encoding="utf-8")
    names = dict(re.findall(r'\("([^"]+)", "([^"]+)"\)', source.split("];")[0]))
    keys = {key for key, _ in packs["uk"]}
    strings = {c: "".join(row[i] for row in catalog if row[0] in keys)
               for i, c in enumerate(codes[:9])}
    strings.update({c: "".join(text for _, text in pairs) for c, pairs in packs.items()})
    groups = {"arabic": ["ar", "fa", "ur"], "bengali": ["bn"], "devanagari": ["hi"],
              "latin": codes, "tc": ["zh-TW"], "sc": ["zh-CN"], "jp": ["ja"], "kr": ["ko"]}
    args.output.mkdir(parents=True, exist_ok=False)
    for kind, langs in groups.items():
        directory, expected = SOURCES[kind]
        candidates = [p for p in (args.ofl / directory).glob("*.ttf")
                      if hashlib.sha256(p.read_bytes()).hexdigest() == expected]
        if len(candidates) != 1:
            raise ValueError(f"{directory}: need original TTF with SHA-256 {expected}")
        font = TTFont(candidates[0], recalcTimestamp=False)
        required = set(map(ord, "".join(strings[c] for c in langs) + "".join(names.values())))
        options = subset.Options()
        options.hinting = False
        options.layout_features = []
        if kind == "latin":
            required = {i for i in required if i < 0x3000}
        elif kind in ("tc", "sc", "kr", "jp"):
            required = {i for i in required if i >= 0x3000}
            if kind == "jp":
                required.add(0x2192)  # Menu path separator absent from the Latin font.
        else:
            required = {i for i in required if 0x590 <= i <= 0x10ff or i in (0x200c, 0x200d)}
            options.layout_features = ["*"]
        builder = subset.Subsetter(options)
        builder.populate(unicodes=required)
        builder.subset(font)
        if "fvar" in font:
            defaults = {axis.axisTag: axis.defaultValue for axis in font["fvar"].axes}
            instantiateVariableFont(font, defaults, inplace=True)
        for record in font["name"].names:
            if record.nameID in (1, 3, 4, 6, 16):
                record.string = ("HallJoyFallback-" + kind).encode(record.getEncoding())
        with (args.output / (kind + ".ttf")).open("xb") as stream:
            font.save(stream)


if __name__ == "__main__":
    main()
