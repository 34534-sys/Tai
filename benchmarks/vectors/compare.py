"""python3 benchmarks/vectors/compare.py /path/to/old/tai ./tai"""
import csv
from pathlib import Path
import re
import statistics
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tai_build import native_flags

base = Path(__file__).resolve().parent
src = base / "vector.tai"
with tempfile.TemporaryDirectory() as tmp:
    commands = {}
    for cli in sys.argv[1:]:
        name = subprocess.check_output([cli, "-V"], text=True).strip()
        binary = Path(tmp) / name
        subprocess.run([cli, "build", src, *native_flags(cli), "-o", binary], check=True)
        commands[name + " run"] = [cli, "run", src]
        commands[name + " native"] = [binary]
    rust = Path(tmp) / "rust"
    subprocess.run(["rustc", "--edition=2024", "-O", "-Cpanic=abort",
                    "-Coverflow-checks=yes", base/"vector.rs", "-o", rust], check=True)
    commands["Rust"] = [rust]
    order = list(commands)
    rows = []
    for i in range(11):
        for name in order:
            start = time.perf_counter_ns()
            run = subprocess.run(["/usr/bin/time", "-l", *commands[name]],
                                 text=True, capture_output=True, check=True)
            ms = (time.perf_counter_ns() - start) / 1e6
            if run.stdout.strip() != "2000000 99000000 198000000 26268000000":
                raise ValueError(run.stdout)
            rss = int(re.search(r"(\d+)\s+maximum resident set size", run.stderr)[1])
            if i:
                rows.append([name, i, ms, rss])
        order = order[1:] + order[:1]
    with (base / "raw.csv").open("w", newline="") as f:
        csv.writer(f).writerows([["name", "round", "wall_ms", "peak_bytes"], *rows])
    with (base / "summary.csv").open("w", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["name", "median_ms", "median_peak_MiB"])
        for name in commands:
            ms, rss = zip(*[(t, r) for k, _, t, r in rows if k == name])
            summary = [name, round(statistics.median(ms), 3),
                       round(statistics.median(rss) / 1048576, 3)]
            print(*summary)
            writer.writerow(summary)
