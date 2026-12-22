"""macOS: python3 benchmarks/alpha.py OLD_CLI NEW_CLI from repo root."""
import csv
from pathlib import Path
import re
import subprocess
import sys
import time

old, new = map(lambda s: str(Path(s).resolve()), sys.argv[1:])
versions = {cli: subprocess.check_output([cli, "-V"], text=True).split()[-1]
            for cli in (old, new)}
writer = csv.writer(sys.stdout)
writer.writerow(["task", "version", "sample", "elapsed_ms", "peak_rss_bytes"])
for task in ["examples/hello.tai", "benchmarks/sum.tai", "benchmarks/index.tai",
             "examples/dataframe.tai examples/sales.csv"]:
    expected = None
    for i in range(12):
        for cli in ([old, new] if i % 2 == 0 else [new, old]):
            start = time.perf_counter_ns()
            result = subprocess.run(["/usr/bin/time", "-l", cli, "run", *task.split()],
                                    capture_output=True, check=True)
            elapsed = (time.perf_counter_ns() - start) / 1e6
            if expected is None:
                expected = result.stdout
            assert expected == result.stdout, task
            rss = int(re.search(rb"(\d+)\s+maximum resident set size", result.stderr)[1])
            if i:
                writer.writerow([task.split()[0], versions[cli], i,
                                 round(elapsed, 3), rss])
