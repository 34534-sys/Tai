"""Run python3 scripts/stats/compare.py target/release/tai [reference.txt]."""
from pathlib import Path
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parent
cli = Path(sys.argv[1]).resolve()
if len(sys.argv) == 3:
    ref = Path(sys.argv[2]).read_text()
else:
    ref = subprocess.check_output(["Rscript", "--vanilla", root/"cases.R"], text=True)
expected = list(map(float, ref.split()))
src = root/"cases.tai"
with tempfile.TemporaryDirectory() as tmp:
    exe = Path(tmp)/"stats"
    subprocess.run([cli,"build",src,"--native", "--release","-o",exe],check=True)
    for name,cmd in [("run",[cli,"run",src]),("native",[exe])]:
        actual = list(map(float,subprocess.check_output(cmd,text=True).split()))
        if len(expected)!=900 or len(actual)!=900:
            raise ValueError("Expected 100 datasets with nine results each")
        errors = [abs(a-b) for a,b in zip(actual,expected)]
        for j,error in enumerate(errors):
            if not error < 1e-12:
                raise ValueError((name, j//9+1,j%9+1,actual[j],expected[j]))
        print(name, "900 values matched. Max absolute error", max(errors))
