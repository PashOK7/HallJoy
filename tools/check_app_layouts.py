"""Check the exact application image without touching external layouts or devices."""

import argparse
from pathlib import Path
import subprocess
import tempfile

import audit_layout_catalog
import audit_yellow_layouts
import check_supported_layouts


def check(executable, destination):
    catalog = destination / "layout-catalog.tsv"
    with catalog.open("xb") as stream:
        subprocess.run(
            [str(executable.resolve(strict=True)), "--halljoy-test-layout-catalog"],
            check=True, stdout=stream, timeout=90,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
    audit = audit_layout_catalog.audit(catalog)
    supported = check_supported_layouts.listed()
    missing = check_supported_layouts.check_catalog(supported, catalog)
    if missing:
        raise RuntimeError("\n".join(missing))
    experimental = audit_yellow_layouts.audit(catalog)
    print(
        f"APP_LAYOUTS=PASS sources={audit['sourceVariants']} "
        f"visible={audit['visibleVariants']} supported={len(supported)} "
        f"experimental={len(experimental['models'])}"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True, type=Path)
    parser.add_argument("--evidence", type=Path, help="New empty output directory")
    args = parser.parse_args()
    if args.evidence:
        args.evidence.mkdir(exist_ok=False)
        check(args.exe, args.evidence)
    else:
        with tempfile.TemporaryDirectory(prefix="HallJoy-layout-check-") as directory:
            check(args.exe, Path(directory))


if __name__ == "__main__":
    main()
