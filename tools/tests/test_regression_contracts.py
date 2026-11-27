"""Prove the guard rejects lost test+caller and weakened family evidence."""
import copy
import json
from pathlib import Path
import tempfile
import unittest
from tools.check_regression_contracts import check, read_text

class RegressionContractsTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="HallJoyRegressionGuard-")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.ledger = {"schema":1,"profile_test":"profile.cpp","profile_receipts":["CREATE=PASS"],
            "contracts":[{"id":"create-enter","reason":"Independent retained obligation",
                "files":["ui.cpp"],"markers":{"runner.py":["RunCreate"],"profile.cpp":["TestCreate"]}}],
            "tester_family_minima":{"radio":{"scenarios":2,"restart":1}}}
        self.write("ui.cpp", "Enter commits; Escape cancels")
        self.write("profile.cpp", "TestCreate(); CREATE=PASS")
        self.write("runner.py", "RunCreate")
        self.catalog={"cases":[{"id":"radio","required_receipt":{"scenarios":2,"restart":1,"hardware_opened":0}}]}
        self.save_catalog()
    def write(self, name, text):
        path=self.root/name;path.parent.mkdir(parents=True,exist_ok=True)
        path.write_text(text,encoding="utf-8")
    def save_catalog(self):
        self.write("docs/development/tester_delivery_cases.json",json.dumps(self.catalog))
    def test_registered_and_executed(self):
        self.assertTrue(check(self.root,self.ledger,"CREATE=PASS")["executed_profile_checked"])
    def test_lost_function_and_caller_do_not_pass_old_suite(self):
        self.write("ui.cpp", "")
        self.write("profile.cpp", "OLD_ROUNDTRIP=PASS")
        self.write("runner.py", "OldSuite")
        with self.assertRaisesRegex(ValueError,"lost registration"):
            check(self.root,self.ledger,"OLD_ROUNDTRIP=PASS")
    def test_missing_execution_is_not_source_presence(self):
        with self.assertRaisesRegex(ValueError,"missing executed profile"):
            check(self.root,self.ledger,"OTHER=PASS")
    def test_missing_and_weakened_family_are_rejected(self):
        self.catalog["cases"]=[];self.save_catalog()
        with self.assertRaisesRegex(ValueError,"lost exact-image"):
            check(self.root,self.ledger)
        self.catalog["cases"]=[{"id":"radio","required_receipt":{"scenarios":2,"hardware_opened":0}}];self.save_catalog()
        with self.assertRaisesRegex(ValueError,"lost receipt requirement restart"):
            check(self.root,self.ledger)
    def test_missing_file_and_path_escape_are_rejected(self):
        changed=copy.deepcopy(self.ledger);changed["contracts"][0]["files"]=["absent.cpp"]
        with self.assertRaisesRegex(ValueError,"missing required regression file"):
            check(self.root,changed)
        changed["contracts"][0]["files"]=["../outside.cpp"]
        with self.assertRaisesRegex(ValueError,"escapes project"):
            check(self.root,changed)
    def test_new_family_and_more_cases_are_allowed(self):
        self.catalog["cases"][0]["required_receipt"]["scenarios"]=3
        self.catalog["cases"].append({"id":"another","required_receipt":{}});self.save_catalog()
        self.assertEqual(check(self.root,self.ledger)["families"],1)
    def test_profile_evidence_reads_utf8_and_windows_utf16(self):
        path=self.root/"evidence.txt"
        path.write_bytes("CREATE=PASS".encode("utf-16"));self.assertEqual(read_text(path),"CREATE=PASS")
        path.write_bytes(b"CREATE=PASS");self.assertEqual(read_text(path),"CREATE=PASS")

if __name__=="__main__": unittest.main()
