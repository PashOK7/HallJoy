import copy
import json
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import support_promotion as promotion

KEY = ("MonsGeek", "FUN68 HE")
TRIAL = "Implemented; awaiting hardware testing"


def status_format(status):
    background, foreground = promotion.palette(status)
    return {"backgroundColorStyle": {"rgbColor": background},
            "textFormat": {"foregroundColorStyle": {"rgbColor": foreground}}}


def native(status):
    fmt = status_format(status)
    model = [{"formattedValue": KEY[0]},
             {"formattedValue": KEY[1], "userEnteredFormat": fmt, "effectiveFormat": fmt},
             {"formattedValue": status, "userEnteredValue": {"stringValue": status},
              "userEnteredFormat": fmt, "effectiveFormat": fmt,
              "dataValidation": {"strict": True, "condition": {"type": "ONE_OF_LIST",
                 "values": [{"userEnteredValue": "Supported"}, {"userEnteredValue": TRIAL}]}}}]
    return {"spreadsheetId": promotion.SHEET_ID, "sheets": [{
        "properties": {"title": "Main", "sheetId": 0, "gridProperties": {"rowCount": 600}},
        "data": [{"rowData": [{"values": [{"formattedValue": x} for x in ("Brand", "Model", "Support status")]}]},
                 {"startRow": 581, "rowData": [{"values": model}]}]}]}


class PromotionTests(unittest.TestCase):
    def test_ipi_uses_existing_public_brand(self):
        before = ("## Supported\n**IPI:** QBZ75  \n### Experimental support\n"
                  "**IPI:** Aurora75 PRO, Cloud98, flash68  \n## Support\n")
        after = promotion.update_readme(before, "IPI / QBZ", "Cloud98")
        self.assertIn("**IPI:** Cloud98, QBZ75  \n", after)
        self.assertIn("**IPI:** Aurora75 PRO, flash68  \n", after)
        self.assertNotIn("IPI / QBZ", after)
        self.assertEqual(promotion.update_readme(after, "IPI / QBZ", "Cloud98"), after)

    def test_shared_stream_layout_keeps_both_boards_and_one_predicate_per_pid(self):
        group = {"id": "RongYuanStream", "protocol": 22, "flag": 2, "models": []}
        data = {"groups": [group]}
        key = ("HATOR", "Skyfall 80 MAG Ultra 8K")
        route = "RongYuanStream:0884A952116B4BCF"
        ids = [f"{route}:{pid}:{board}:379A" for pid in ("1803", "1809") for board in (2853, 2856)]
        promotion.update_notices(data, key, ids, [], False)
        self.assertEqual([(r["board"], r["vid"]) for r in group["confirmed_devices"]],
                         [(2853, 0x379a), (2856, 0x379a)] * 2)
        self.assertEqual(promotion.notices.suppress_confirmed("", group).count("token=="), 2)
        with self.assertRaises(ValueError):
            promotion.update_notices(data, KEY, [route + ":1809:2857:379A"], [], False)
        with self.assertRaises(ValueError):
            promotion.notice_device(route + ":1809", key)

    def test_additional_route_suppresses_only_the_exact_pid(self):
        token = "ACC04304236981F1"
        route = {"protocol": 3, "tokens": [token]}
        group = {"id": "Stream", "protocol": 22, "flag": 2, "additional_routes": [route],
                 "models": [{"brand": "Akko", "model": "TAC75 HE", "status": TRIAL}]}
        data = {"groups": [group]}
        promotion.update_notices(data, ("Akko", "TAC75 HE"),
                                 [f"Stream/3:{token}:0016"], ["Stream:0:502D:2782"], False)
        self.assertEqual(route["confirmed_devices"][0]["pid"], 0x16)
        self.assertEqual(group["retained_trial_devices"][0]["board"], 2782)
        self.assertIn("(protocol==22u) || (protocol==3u && (token==0x" + token +
                      "ull) && !(token==0x" + token + "ull && productId==22u))",
                      promotion.notices.render(data))

    def test_scoped_promotion_and_api_readback(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            data = {"groups": [{"id": "Snapshot", "flag": 1, "protocol": 21, "models": []},
                {"id": "Stream", "flag": 2, "protocol": 22,
                 "models": [{"brand": KEY[0], "model": KEY[1], "status": TRIAL}]}]}
            initial = {promotion.LAYOUTS: '{"schema":1,"models":[]}\n',
                       promotion.NOTICES: json.dumps(data),
                       promotion.HEADER: promotion.notices.render(data),
                       promotion.README: ("## Supported\n\n**A:** Existing\n\n### Experimental support\n\n"
                                          "**MonsGeek:** FUN68 HE, FUN75\n\n## Support\n")}
            for path, contents in initial.items():
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                (root / path).write_bytes(contents.encode())
            ref = root / promotion.references.MANIFEST.relative_to(promotion.ROOT)
            ref.write_text('{"checks":{}}', encoding="utf-8")
            before, after = root / "before.json", root / "after.json"
            before.write_text(json.dumps(native(TRIAL)), encoding="utf-8")
            after.write_text(json.dumps(native("Supported")), encoding="utf-8")
            compiled = root / "layout.tsv"
            compiled.write_text("MonsGeek\tMonsGeek FUN68 HE ANSI\tMonsGeek FUN68 HE ANSI\n", encoding="utf-8")
            evidence = root / "review.md"
            evidence.write_text("Reviewed USB ANSI revision with working analog.", encoding="utf-8")
            args = SimpleNamespace(brand=KEY[0], model=KEY[1], evidence=evidence,
                sheet=[before], preset=["MonsGeek FUN68 HE ANSI"], shown_as=None, readme_name=None,
                catalog=compiled, notice=["Snapshot:58D32FE0DD99F70E:5029:3091"],
                retain_trial=["Stream:58D32FE0DD99F70E:5030:2811"], runtime_reviewed=False)
            with patch.object(promotion.project_context, "context", return_value={"errors": []}):
                packet, diff = promotion.recipe(args, root)
                args.preset = ["Missing preset"]
                with self.assertRaisesRegex(ValueError, "preset not built in"):
                    promotion.recipe(args, root)
            self.assertIn("**MonsGeek:** FUN75", diff)
            self.assertEqual(packet["row"], 582)
            sheet_requests = promotion.sheet_step(packet, [before])
            self.assertEqual([r["updateCells"]["range"]["startColumnIndex"] for r in sheet_requests], [1, 2])
            self.assertNotIn("dataValidation", sheet_requests[1]["updateCells"]["fields"])
            with self.assertRaisesRegex(ValueError, "Sheet changed"):
                promotion.sheet_step(packet, [after])
            readme = root / promotion.README
            readme.write_text("Concurrent edit\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "Changed since planning"):
                promotion.apply(packet, root, root)
            readme.write_bytes(initial[promotion.README].encode())
            promotion.apply(packet, root, root)
            self.assertEqual((root / "backup" / promotion.README).read_bytes(), initial[promotion.README].encode())
            promotion.check_packet_inputs(packet, root, applied=True)
            header = (root / promotion.HEADER).read_text(encoding="utf-8")
            self.assertIn("!(token==0x58D32FE0DD99F70Eull && productId==20521u)", header)
            self.assertIn("if(protocol==22u)result|=2u", header)
            promotion.sheet_step(packet, [after], verify=True)
            bad = copy.deepcopy(native("Supported"))
            bad["sheets"][0]["data"][1]["rowData"][0]["values"][2]["dataValidation"]["strict"] = False
            after.write_text(json.dumps(bad), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "dropdown"):
                promotion.sheet_step(packet, [after], verify=True)


if __name__ == "__main__":
    unittest.main()
