"""Run the translation checks with the other source audits before a build."""
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
raise SystemExit(subprocess.run([sys.executable, str(ROOT / "tools/language_packs.py")]).returncode)
