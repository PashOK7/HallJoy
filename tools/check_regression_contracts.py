"""Retain reviewed regression coverage independently of the suite it protects.

No compiler, app, device, network or historical/private checkout is required.
This checks registration and required receipts; existing tests prove behavior.
"""
from __future__ import annotations
import argparse
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MANIFEST = "docs/development/regression_contracts.json"

def read_text(path: Path) -> str:
    raw = path.read_bytes()
    return raw.decode("utf-16" if raw.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig")

def check(root: Path, manifest=None, profile_evidence=None):
    root = root.resolve()
    data = json.loads(read_text(root / MANIFEST)) if manifest is None else manifest
    if data.get("schema") != 1 or not data.get("contracts") or not data.get("profile_receipts") or not data.get("tester_family_minima"):
        raise ValueError("Missing independent regression ledger")
    errors = []
    texts = {}
    def text(relative):
        path = (root / relative).resolve()
        if not path.is_relative_to(root):
            raise ValueError("Regression path escapes project: " + relative)
        if not path.is_file():
            errors.append("missing required regression file: " + relative)
            return ""
        if relative not in texts:
            texts[relative] = read_text(path)
        return texts[relative]
    ids = set()
    for case in data["contracts"]:
        name = case.get("id", "")
        if not name or name in ids or not case.get("reason"):
            raise ValueError("Invalid or duplicate regression identity: " + name)
        ids.add(name)
        for path in case.get("files", []):
            text(path)
        for path, markers in case.get("markers", {}).items():
            contents = text(path)
            for marker in markers:
                if marker not in contents:
                    errors.append(name + ": lost registration in " + path + ": " + marker)
    profile = text(data["profile_test"])
    for receipt in data["profile_receipts"]:
        if receipt not in profile:
            errors.append("lost profile regression writer: " + receipt)
        if profile_evidence is not None and receipt not in profile_evidence:
            errors.append("missing executed profile regression: " + receipt)
    catalog = json.loads(text("docs/development/tester_delivery_cases.json"))
    actual = {case["id"]: case for case in catalog.get("cases", [])}
    for name, minima in data["tester_family_minima"].items():
        if name not in actual:
            errors.append("lost exact-image tester family: " + name)
            continue
        fields = actual[name].get("required_receipt", {})
        if fields.get("hardware_opened") != 0:
            errors.append(name + ": regression must remain hardware-isolated")
        for field, minimum in minima.items():
            value = fields.get(field)
            if not isinstance(value, int) or value < minimum:
                errors.append(name + ": lost receipt requirement " + field)
    if errors:
        raise ValueError("\n".join(errors))
    return {"contracts": len(ids), "families": len(data["tester_family_minima"]),
            "profile_receipts": len(data["profile_receipts"]),
            "executed_profile_checked": profile_evidence is not None}

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile-evidence", type=Path)
    args = parser.parse_args()
    try:
        result = check(ROOT, profile_evidence=read_text(args.profile_evidence) if args.profile_evidence else None)
    except (ValueError, OSError, UnicodeError) as error:
        print("REGRESSION_CONTRACTS=FAIL\n" + str(error))
        return 1
    print("REGRESSION_CONTRACTS=PASS " + " ".join(f"{k}={int(v)}" for k,v in result.items()))
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
