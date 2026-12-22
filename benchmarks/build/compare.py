"""Run with python3 benchmarks/build/compare.py ./target/release/tai"""
import csv
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

tai = Path(sys.argv[1]).resolve()
out = Path(__file__).resolve().parent
rows = []
print(subprocess.check_output([tai, "-V"], text=True))
with tempfile.TemporaryDirectory() as tmp:
    subprocess.run([tai, "new", "demo"], cwd=tmp, check=True)
    root = Path(tmp) / "demo"
    for i in range(8):
        (root / "src/lib.tai").write_text(
            f"fn demo_double(x:Int)->Int {{return x*2+{i}}}\n")
        for status in ["built", "fresh"]:
            start = time.perf_counter_ns()
            msg = subprocess.check_output([tai, "build", "--native", "--release"], cwd=root, text=True)
            ms = (time.perf_counter_ns()-start)/1e6
            assert msg.startswith(status + " "), msg
            result = subprocess.check_output([root / "build/release/demo"], text=True)
            assert result == f"Hello Tai {42+i}\n", result
            if i:
                rows.append((i, status, ms))
with (out / "raw.csv").open("w", newline="") as f:
    writer = csv.writer(f)
    writer.writerow(["trial", "status", "wall_ms"])
    writer.writerows(rows)
for status in ["built", "fresh"]:
    print(status, statistics.median(t for _, s, t in rows if s == status), "ms")
