#!/usr/bin/env python3
"""Prepare and verify one HallJoy Supported promotion with the existing catalogs."""
from __future__ import annotations

import argparse
import base64
import difflib
import hashlib
import json
import os
import re
import subprocess
import tempfile
from pathlib import Path

import analyze_support_log as log_analysis
import check_supported_layouts as layouts
import project_context
import research_reference_checks as references
import support_notice_catalog as notices
from check_keyboard_sheet_presentation import color, palette, same
from check_keyboard_sheet_structure import unpack

ROOT = Path(__file__).resolve().parents[1]
LAYOUTS = Path(layouts.LIST.relative_to(ROOT))
NOTICES = Path(notices.CATALOG.relative_to(ROOT))
HEADER = Path(notices.HEADER.relative_to(ROOT))
README = Path("README.md")
EDITABLE = {LAYOUTS, NOTICES, HEADER, README}
SHEET_ID = "1ueQ4labXpuBOmGjCkUcJllNJ68Jzx4py2MuQm-p-R7c"
FORMAT_FIELDS = ("userEnteredFormat.backgroundColor,userEnteredFormat.backgroundColorStyle,"
                 "userEnteredFormat.textFormat.foregroundColor,userEnteredFormat.textFormat.foregroundColorStyle")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def load(path):
    return json.loads(path.read_bytes())


def save(path, data):
    with path.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(data, stream, ensure_ascii=False, indent=2)
        stream.write("\n")


def model_key(row):
    return row["brand"], row["model"]


def merge_fields(existing, incoming, location):
    for field, value in incoming.items():
        if field not in existing:
            existing[field] = value
        elif isinstance(existing[field], dict) and isinstance(value, dict):
            merge_fields(existing[field], value, location)
        else:
            require(existing[field] == value, f"Conflicting reads at {location}: {field}")


def parse_sheet(paths):
    """Merge native A:C reads, including a separate detailed read if needed."""
    grid_rows = {}
    count = None
    for path in paths:
        raw = load(path)
        native = unpack(raw.get("structuredContent", raw))
        require(native.get("spreadsheetId", SHEET_ID) == SHEET_ID, "Wrong spreadsheet")
        sheets = [s for s in native["sheets"] if s["properties"]["title"] == "Main"]
        require(len(sheets) == 1, "Expected exactly one Main tab")
        sheet = sheets[0]
        props = sheet["properties"]
        require(props["sheetId"] == 0, "Wrong Main sheetId")
        bound = props["gridProperties"]["rowCount"]
        require(count is None or bound == count, "Sheet bounds changed between reads")
        count = bound
        for grid in sheet["data"]:
            for offset, row in enumerate(grid.get("rowData", [])):
                index = grid.get("startRow", 0) + offset
                require(0 <= index < count, "Row outside live sheet bounds")
                cells = grid_rows.setdefault(index, [{}, {}, {}])
                for column, cell in enumerate(row.get("values", []), grid.get("startColumn", 0)):
                    if column < 3:
                        merge_fields(cells[column], cell, f"row {index + 1}, column {column + 1}")
    header = [c.get("formattedValue") for c in grid_rows.get(0, [])]
    require(header == ["Brand", "Model", "Support status"], "Include the Main!A1:C1 headers")
    models = []
    for index, cells in sorted(grid_rows.items()):
        if not index:
            continue
        values = [c.get("formattedValue", "") for c in cells]
        if any(values):
            require(all(values), f"Incomplete model row {index + 1}; read all of Main A:C")
            effective = color(cells[2].get("effectiveFormat", {}))
            require(bool(effective), f"Missing effective status color at row {index + 1}")
            models.append({"row": index + 1, "brand": values[0], "model": values[1],
                           "status": values[2], "color": effective})
    require(len({model_key(row) for row in models}) == len(models), "Duplicate exact brand/model in Main")
    return models, grid_rows, count


def notice_device(value, key):
    group, token, pid, *board = value.split(":")
    require(len(board) <= 2 and re.fullmatch("[0-9a-fA-F]{1,16}", token)
            and re.fullmatch("[0-9a-fA-F]{4}", pid)
            and (not board or board[0].isdecimal())
            and (len(board) < 2 or re.fullmatch("[0-9a-fA-F]{4}", board[1])),
            "Use GROUP:TOKEN:HEX_PID[:DECIMAL_BOARD[:HEX_VID]]")
    if group == "RongYuanStream":
        require(board, "RongYuanStream needs a verified board number")
    device = dict(token=f"{int(token,16):016X}", pid=int(pid, 16), brand=key[0], model=key[1])
    if board:
        device["board"] = int(board[0])
    if len(board) == 2:
        device["vid"] = int(board[1], 16)
    return group, device


def update_notices(data, key, confirmed, trials, reviewed):
    owners = [group for group in data["groups"] if any(model_key(row) == key for row in group["models"])]
    require(len(owners) <= 1, "Model has multiple notice owners")
    require(not owners or confirmed or reviewed, "Specify --notice or --runtime-reviewed for the existing notice")
    require(not reviewed or not (confirmed or trials), "Choose structured routes or a reviewed manual route")
    for values, field in ((confirmed, "confirmed_devices"), (trials, "retained_trial_devices")):
        for value in values:
            route_name, device = notice_device(value, key)
            name, delimiter, protocol = route_name.partition("/")
            groups = [group for group in data["groups"] if group["id"] == name]
            require(len(groups) == 1 and groups[0].get("runtime") != "generic-telemetry",
                    f"Notice {name} is unknown or owned by backend telemetry")
            group = groups[0]
            route = group
            if delimiter:
                require(field == "confirmed_devices" and protocol.isdecimal(),
                        "Use GROUP/PROTOCOL only for a confirmed additional route")
                routes = [r for r in group.get("additional_routes", [])
                          if r["protocol"] == int(protocol) and device["token"] in r["tokens"]]
                require(len(routes) == 1, f"Token does not match an exact additional route of {name}")
                route = routes[0]
            if field == "confirmed_devices":
                require(not route.get("tokens") or device["token"] in route["tokens"],
                        f"Token does not match the selected route of {name}")
                require(device["token"] != route.get("exclude"), f"Token already excluded by {name}")
            require(not any(other["protocol"] == route["protocol"] and device["token"] in other["tokens"]
                            for candidate in data["groups"] for other in candidate.get("additional_routes", [])
                            if other is not route), "Another additional-route notice matches; review this case manually")
            other_field = "retained_trial_devices" if field == "confirmed_devices" else "confirmed_devices"
            require(not any((old["token"], old["pid"]) == (device["token"], device["pid"])
                            for old in route.get(other_field, [])), "The same route cannot be both Supported and a trial")
            entries = route.setdefault(field, [])
            matches = [old for old in entries if (old["token"], old["pid"]) == (device["token"], device["pid"])]
            # Revisions can share a runtime predicate. Keep each reviewed
            # identity for the profile audit without crossing model boundaries.
            if device in matches:
                continue
            require(not matches or (name == "RongYuanStream" and "vid" in device and
                    all(model_key(old) == key and old.get("vid") == device["vid"] and
                        old.get("board") is not None and old["board"] != device["board"]
                        for old in matches)), f"Notice route already belongs to another entry: {value}")
            entries.append(device)
    for group in owners:
        group["models"] = [row for row in group["models"] if model_key(row) != key]
    return sorted({group["id"] for group in owners} | {value.split(":", 1)[0].split("/", 1)[0] for value in confirmed + trials})


def update_readme(text, brand, name):
    # The Sheet groups IPI and QBZ under the public README label IPI.
    if brand == "IPI / QBZ":
        brand = "IPI"
    lines = text.splitlines(keepends=True)
    supported = lines.index("## Supported\n")
    experimental = lines.index("### Experimental support\n")
    end = lines.index("## Support\n")
    require(not any(ch in name for ch in ",\n\r") and name.strip() == name, "Invalid README model name")
    pattern = re.compile(r"\*\*([^*\n]+):\*\* (.*)")
    def edit_section(begin, stop, add):
        for i in range(begin + 1, stop):
            match = pattern.fullmatch(lines[i].rstrip("\n").rstrip())
            if not match:
                continue
            label, remainder = match.groups()
            if label.casefold() == brand.casefold():
                models = remainder.split(", ")
                if add and name not in models:
                    next_model = next((j for j, m in enumerate(models) if m.casefold() > name.casefold()), len(models))
                    models.insert(next_model, name)
                if not add and name in models:
                    models.remove(name)
                ending = lines[i][len(lines[i].rstrip()):]
                lines[i:i + 1] = [f"**{label}:** {', '.join(models)}{ending}"] if models else []
                return
            if add and label.casefold() > brand.casefold():
                lines.insert(i, f"**{brand}:** {name}  \n")
                return
        if add:
            i = stop
            while i > begin and not lines[i - 1].strip():
                i -= 1
            if i > begin and pattern.fullmatch(lines[i - 1].rstrip()):
                lines[i - 1] = lines[i - 1].rstrip() + "  \n"
            lines.insert(i, f"**{brand}:** {name}\n")
    edit_section(experimental, end, False)
    edit_section(supported, experimental, True)
    return "".join(lines)


def catalog_summary(models, data, rows, compiled):
    pairs = [(r["brand"], r["model"], r["status"]) for r in rows]
    failures = layouts.check_catalog(models, compiled) + layouts.check_sheet_models(models, pairs)
    require(not failures, "; ".join(failures[:10]))
    notices.check_sheet(data, rows)


def tester_notice_checks(root, key):
    contract = root / "docs/development/tester_delivery_cases.json"
    if not contract.is_file():
        return []
    wanted = layouts.normalized(" ".join(key))
    checked = set()
    for case in load(contract)["cases"]:
        if wanted not in layouts.normalized(case["model"]):
            continue
        for name in case["files"]:
            path = root / name
            if not path.is_file() or path.suffix not in (".h", ".cpp"):
                continue
            for i, line in enumerate(path.read_text(encoding="utf-8-sig").splitlines(), 1):
                if "NativeNotice(" in line:
                    checked.add((case["id"], name, i))
    return [f"{case} {file}:{line}" for case, file, line in sorted(checked)]


def recipe(args, root):
    key = (args.brand, args.model)
    require(args.evidence.is_file(), "Use a reviewed model report as --evidence")
    context = project_context.context(root)
    require(not context["errors"], "; ".join(context["errors"]))
    rows, grid, bounds = parse_sheet(args.sheet)
    matches = [r for r in rows if model_key(r) == key]
    require(len(matches) == 1, "Model absent from Main or ambiguous; use the exact brand and model")
    target = matches[0]
    require(target["status"].startswith(("Implemented;", "Supported", "Known protocol;"))
            or target["status"] in ("Not investigated", "Research incomplete"),
            "This status requires an explicit review of the unsupported catalog")
    row = grid[target["row"] - 1]
    require(not any("formulaValue" in c.get("userEnteredValue", {}) for c in row),
            "Target row contains a formula; review it manually")
    rule = row[2].get("dataValidation", {}).get("condition", {})
    require(rule.get("type") == "ONE_OF_LIST" and
            "Supported" in [v.get("userEnteredValue") for v in rule.get("values", [])],
            "Read the target's native dataValidation with an allowed Supported option")
    require(all("userEnteredFormat" in c and "effectiveFormat" in c for c in row[1:3]),
            "Read target columns B:C with native base and effective formatting")
    files = {path: (root / path).read_bytes() for path in sorted(EDITABLE)}
    data, layout_doc = json.loads(files[NOTICES]), json.loads(files[LAYOUTS])
    require(files[HEADER] == notices.render(data).encode(), "The generated notice header is already stale")
    existing = [r for r in layout_doc["models"] if model_key(r) == key]
    require(len(existing) <= 1, "Duplicate Supported layout entry")
    if args.preset or not existing:
        require(args.preset and len(set(args.preset)) == len(args.preset), "Select unique compiled --preset names")
        entry = dict(brand=key[0], model=key[1], presets=args.preset)
        if args.shown_as:
            entry["shownAs"] = args.shown_as
        if existing:
            layout_doc["models"][layout_doc["models"].index(existing[0])] = entry
        else:
            entries = layout_doc["models"]
            i = next((i for i, r in enumerate(entries)
                      if tuple(v.casefold() for v in model_key(r)) > tuple(v.casefold() for v in key)), len(entries))
            entries.insert(i, entry)
    groups = update_notices(data, key, args.notice, args.retain_trial, args.runtime_reviewed)
    expected_rows = [dict(r, status="Supported", color=palette("Supported")[0])
                     if r is target else r for r in rows]
    catalog_summary(layout_doc["models"], data, expected_rows, args.catalog)
    readme = files[README].decode("utf-8-sig").replace("\r\n", "\n")
    updated = {LAYOUTS: json.dumps(layout_doc, ensure_ascii=False, indent=1) + "\n",
               NOTICES: json.dumps(data, ensure_ascii=False, indent=2) + "\n",
               HEADER: notices.render(data),
               README: update_readme(readme, key[0], args.readme_name or key[1])}
    updates = {}
    for path, after in updated.items():
        original = files[path]
        payload = after.replace("\n", "\r\n" if b"\r\n" in original else "\n").encode(
            "utf-8-sig" if original.startswith(b"\xef\xbb\xbf") else "utf-8")
        if payload != original:
            updates[path.as_posix()] = {"before": digest(original), "after": base64.b64encode(payload).decode()}
    affected = references.changed_checks(root, load(root / references.MANIFEST.relative_to(ROOT))["checks"],
                                         paths=set(updates))
    packet = {"schema": 1, "brand": key[0], "model": key[1], "evidence": str(args.evidence.resolve()),
              "catalog": str(args.catalog.resolve()), "catalog_sha256": digest(args.catalog.read_bytes()),
              "evidence_sha256": digest(args.evidence.read_bytes()), "row": target["row"],
              "bounds": bounds, "rows_before": rows, "expected_rows": expected_rows,
              "target_before": row, "neighbors": {str(i): grid.get(i) for i in (target["row"] - 2, target["row"])},
              "updates": updates, "reference_replays": affected, "notice_groups": groups,
              "tester_notice_checks": tester_notice_checks(root, key)}
    patch = "".join("".join(difflib.unified_diff(files[Path(name)].decode("utf-8-sig").splitlines(keepends=True),
                    base64.b64decode(update["after"]).decode("utf-8-sig").splitlines(keepends=True),
                    "a/" + name, "b/" + name)) for name, update in updates.items())
    return packet, patch


def change_file(path, expected, payload):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as stream:
        pending = Path(stream.name)
        stream.write(payload)
    try:
        require(path.read_bytes() == expected, f"Changed since review: {path}")
        os.replace(pending, path)
    finally:
        pending.unlink(missing_ok=True)


def apply(packet, folder, root):
    require(set(map(Path, packet["updates"])) <= EDITABLE, "Packet contains a file outside the promotion")
    updates = [(root / name, spec, base64.b64decode(spec["after"])) for name, spec in packet["updates"].items()]
    originals = {path: path.read_bytes() for path, _, _ in updates}
    for path, spec, _ in updates:
        require(digest(originals[path]) == spec["before"], f"Changed since planning: {path}")
    if not updates:
        return
    backup = folder / "backup"
    backup.mkdir()
    for path, data in originals.items():
        target = backup / path.relative_to(root)
        target.parent.mkdir(parents=True, exist_ok=True)
        with target.open("xb") as stream:
            stream.write(data)
        require(target.read_bytes() == data, f"Backup verification failed: {target}")
    applied = []
    try:
        for path, _, payload in updates:
            change_file(path, originals[path], payload)
            applied.append((path, payload))
    except BaseException:
        for path, payload in reversed(applied):
            change_file(path, payload, originals[path])
        raise


def check_packet_inputs(packet, root, *, applied=False):
    require(packet.get("schema") == 1, "Unknown promotion packet schema")
    for field in ("catalog", "evidence"):
        require(digest(Path(packet[field]).read_bytes()) == packet[field + "_sha256"],
                f"{field} changed since planning")
    if applied:
        for name, spec in packet["updates"].items():
            require(Path(name) in EDITABLE and (root / name).read_bytes() == base64.b64decode(spec["after"]),
                    f"Apply and review the local plan first: {name}")
        compiled = Path(packet["catalog"])
        catalog = load(root / NOTICES)
        require((root / HEADER).read_bytes() == notices.render(catalog).encode(), "Generated notice header is stale")
        catalog_summary(load(root / LAYOUTS)["models"], catalog, packet["expected_rows"], compiled)


def preflight(packet, root):
    require(not project_context.context(root)["errors"], "Run project_context.py --check for details")
    data = load(root / NOTICES)
    require((root / HEADER).read_bytes() == notices.render(data).encode(), "Generated notice header is stale")
    changed = references.changed_checks(root, load(root / references.MANIFEST.relative_to(ROOT))["checks"])
    require(not changed, "Run research_reference_checks.py --record --changed: " + ", ".join(changed))
    if HEADER.as_posix() in packet["updates"]:
        from run_native_backend_checks import compile_and_run_many, find_cxx
        compiler = find_cxx()
        require(compiler, "A C++20 compiler is required for notice regression checks")
        hall = root / HEADER.parent
        tests = hall.parent / "tests"
        builders = ["keyboard_support_status"]
        if {"RongYuan", "RongYuanStream"} & set(packet["notice_groups"]):
            builders += ["three_keyboard_protocol", "rongyuan_stream_protocol"]
        task = [(name, [tests / (name + "_test.cpp"), hall / "keyboard_support_status.cpp"]) for name in builders]
        scratch = root / "build/obj/portable-tests"
        scratch.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="promotion-", dir=scratch) as directory:
            compile_and_run_many(compiler, Path(directory), task, hall)
    print("SUPPORTED_PREFLIGHT=PASS")


def sheet_step(packet, paths, verify=False):
    rows, grid, bounds = parse_sheet(paths)
    index = packet["row"] - 1
    target = grid.get(index)
    require(bounds == packet["bounds"], "Main bounds changed; replan")
    for key, previous in packet["neighbors"].items():
        require(grid.get(int(key)) == previous, "A neighbor changed; re-read and review")
    if not verify:
        require(rows == packet["rows_before"] and target == packet["target_before"], "Sheet changed; replan")
    else:
        require(rows == packet["expected_rows"], "Sheet readback differs from planned statuses or colors")
        require(target is not None and target[0] == packet["target_before"][0] and
                target[2].get("dataValidation") == packet["target_before"][2]["dataValidation"],
                "Sheet readback changed brand or dropdown")
    background, foreground = palette("Supported")
    desired = {"backgroundColor": background, "backgroundColorStyle": {"rgbColor": background},
               "textFormat": {"foregroundColor": foreground, "foregroundColorStyle": {"rgbColor": foreground}}}
    if verify:
        for cell in target[1:]:
            for prop in ("userEnteredFormat", "effectiveFormat"):
                fmt = cell.get(prop, {})
                require(same(color(fmt), background) and same(color(fmt, True), foreground), f"Wrong {prop} color")
        return
    if packet["expected_rows"] == rows and all(
        same(color(cell[prop]), background) and same(color(cell[prop], True), foreground)
        for cell in target[1:] for prop in ("userEnteredFormat", "effectiveFormat")
    ):
        return []
    requests = []
    for col in (1, 2):
        values = {"userEnteredFormat": desired}
        fields = FORMAT_FIELDS
        if col == 2:
            values["userEnteredValue"] = {"stringValue": "Supported"}
            fields += ",userEnteredValue"
        requests.append({"updateCells": {"range": {"sheetId": 0, "startRowIndex": index,
                        "endRowIndex": index + 1, "startColumnIndex": col, "endColumnIndex": col + 1},
                        "rows": [{"values": [values]}], "fields": fields}})
    return requests


def inspect(args, root):
    key = (args.brand, args.model)
    data = load(root / NOTICES)
    groups = []
    for group in data["groups"]:
        members = {kind: [r for r in group.get(kind, []) if (r.get("brand"), r.get("model")) == key]
                   for kind in ("models", "confirmed_devices", "retained_trial_devices")}
        extra = []
        for route in group.get("additional_routes", []):
            confirmed = [r for r in route.get("confirmed_devices", [])
                         if (r.get("brand"), r.get("model")) == key]
            if confirmed:
                extra.append({"protocol": route["protocol"], "confirmed_devices": confirmed})
        if extra:
            members["additional_routes"] = extra
        if any(members.values()):
            groups.append({"id": group["id"], "protocol": group["protocol"],
                           **{kind: values for kind, values in members.items() if values}})
    report = {"model": list(key), "notice_groups": groups,
              "supported_layout": next((r for r in load(root / LAYOUTS)["models"] if model_key(r) == key), None)}
    if args.catalog:
        report["candidate_presets"] = sorted({p[1] for line in args.catalog.read_text(encoding="utf-8").splitlines()
            if len(p := line.split("\t")) >= 3 and p[0].casefold() == key[0].casefold()
            and layouts.normalized(key[1]) in layouts.normalized(p[2])})
    if args.log:
        text = args.log.read_text(encoding="utf-8-sig", errors="replace")
        result = log_analysis.analyze(text)
        providers = (result["latest"] or {}).get("providers", [])
        report["log"] = {"snapshots": result["snapshots"], "latest_complete": bool(
            (result["latest"] or {}).get("telemetry_complete")), "connected": [
            {k: p.get(k) for k in ("id", "vid", "pid", "mapped_keys", "updates", "failures")}
            for p in providers if p.get("connected") == "1"]}
        aggregate = {}
        for line in text.splitlines():
            match = re.search(r"\bevidence\.([a-z0-9_]+)\.(current|travel|coverage) ", line)
            if match:
                aggregate[match.groups()] = line
        report["log"]["last_aggregate_records"] = list(aggregate.values())[-9:]
        report["log"]["interpretation"] = "Match the device identity and verify analog evidence before planning."
    return report


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    query = sub.add_parser("inspect", help="show compact catalog and optional log facts")
    plan = sub.add_parser("plan", help="create a reviewed offline promotion packet")
    for mode in (query, plan):
        mode.add_argument("brand")
        mode.add_argument("model")
        mode.add_argument("--catalog", type=Path, required=mode is plan)
    query.add_argument("--log", type=Path)
    plan.add_argument("--sheet", type=Path, action="append", required=True)
    plan.add_argument("--evidence", type=Path, required=True)
    plan.add_argument("--preset", action="append")
    plan.add_argument("--shown-as")
    plan.add_argument("--readme-name")
    plan.add_argument("--notice", action="append", default=[])
    plan.add_argument("--retain-trial", action="append", default=[])
    plan.add_argument("--runtime-reviewed", action="store_true", help="use deliberate edits to a backend-owned notice")
    plan.add_argument("--out", type=Path, required=True)
    for name in ("apply", "preflight", "sheet-request", "verify"):
        mode = sub.add_parser(name)
        mode.add_argument("packet", type=Path)
        if name in ("sheet-request", "verify"):
            mode.add_argument("--sheet", type=Path, action="append", required=True)
    args = parser.parse_args(argv)
    try:
        if args.action == "inspect":
            print(json.dumps(inspect(args, ROOT), ensure_ascii=False, indent=2))
        elif args.action == "plan":
            packet, patch = recipe(args, ROOT)
            args.out.mkdir(parents=True)
            save(args.out / "plan.json", packet)
            with (args.out / "local.diff").open("x", encoding="utf-8", newline="") as stream:
                stream.write(patch)
            print(f"PLAN=PASS model={args.brand} {args.model} row=Main!C{packet['row']} edits={len(packet['updates'])}")
            if packet["reference_replays"]:
                print("Refresh affected evidence: " + ", ".join(packet["reference_replays"]))
            for check in packet["tester_notice_checks"]:
                print("Review exact-EXE notice assertion: " + check)
        else:
            folder = args.packet.resolve()
            packet = load(folder / "plan.json")
            check_packet_inputs(packet, ROOT, applied=args.action != "apply")
            if args.action == "apply":
                apply(packet, folder, ROOT)
                print("LOCAL_PROMOTION=PASS")
            elif args.action == "preflight":
                preflight(packet, ROOT)
            elif args.action == "sheet-request":
                changed = references.changed_checks(ROOT, load(references.MANIFEST)["checks"])
                require(not changed, "Refresh pinned reference checks first: " + ", ".join(changed))
                print(json.dumps({"spreadsheet_id": SHEET_ID, "requests": sheet_step(packet, args.sheet)}))
            else:
                sheet_step(packet, args.sheet, verify=True)
                print(f"SUPPORTED_PROMOTION=PASS Main!C{packet['row']} values, dropdown, base/effective colors")
    except (OSError, ValueError, KeyError, AssertionError, subprocess.CalledProcessError) as exc:
        parser.exit(1, f"SUPPORT_PROMOTION=FAIL {exc}\n")


if __name__ == "__main__":
    main()
