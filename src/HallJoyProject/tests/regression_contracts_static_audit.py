"""Independent required regression registration and guard negative tests."""
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT))
from tools.check_regression_contracts import check

result = check(ROOT)
subprocess.run([sys.executable,"-m","unittest","tools.tests.test_regression_contracts"],cwd=ROOT,check=True,timeout=30)
print("REGRESSION_CONTRACTS_STATIC_AUDIT=PASS", result)
