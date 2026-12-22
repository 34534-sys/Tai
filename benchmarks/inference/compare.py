"""From the root run python3 benchmarks/inference/compare.py ./tai"""
from pathlib import Path
import csv
import statistics
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parent
cli = Path(sys.argv[1]).resolve()
print(subprocess.check_output([cli, "-V"], text=True).strip())
source = (root.parent / "calls/calls.tai").read_text()
short = source.replace("n: Int) -> Int", "n)")
assert short != source
rows = []
with tempfile.TemporaryDirectory() as tmp:
    work = Path(tmp)
    src = work / "main.tai"
    names = ["typed", "inferred"]
    for name, code in zip(names, [source, short]):
        src.write_text(code)
        subprocess.run([cli, "build", src, "--native", "--release", "-o", work/name], check=True)
    print("Identical executables:", (work/"typed").read_bytes() == (work/"inferred").read_bytes())
    for i in range(21):
        for name in names:
            exe = work / name
            ms, value = subprocess.check_output([exe, "34"], text=True).split()
            if value != "5702887":
                raise ValueError(value)
            if i:
                rows.append([i, name, float(ms), exe.stat().st_size])
        names.reverse()
    for name in names:
        times = [t for _, n, t, _ in rows if n == name]
        print(name, "median ms", statistics.median(times), "bytes", (work/name).stat().st_size)
with (root / "raw.csv").open("w", newline="") as f:
    csv.writer(f).writerows([["round", "signature", "ms", "bytes"], *rows])
