"""macOS. python3 benchmarks/stream/compare.py ./tai"""
import csv
import math
from pathlib import Path
import re
from statistics import median
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parent
tai = Path(sys.argv[1]).resolve()
print(subprocess.check_output([tai, "-V"], text=True).strip())
rows = []
summary = []
with tempfile.TemporaryDirectory() as tmp:
    work = Path(tmp)
    data = work / "sales.csv"
    modes = {}
    for name, src in [("read_csv", root.parent/"dataframe/sales.tai"),
                      ("scan_csv", root/"sales.tai")]:
        app = work/name
        subprocess.run([tai, "build", src, "--native", "--release", "-o", app], check=True)
        modes[name] = [app, data]
    modes["scan_csv run"] = [tai, "run", root/"sales.tai", data]
    for size in [50000, 500000, 5000000]:
        totals = {}
        with data.open("w", encoding="ascii") as out:
            out.write("id,category,price,units\n")
            for i in range(size):
                key = f"G{(i*19+i//113)%64:02d}"
                price = (i*73+i//11)%1000+1
                out.write(f"{i},{key},{price},{i%9+1}\n")
                if price > 500:
                    pair = totals.setdefault(key, [0, 0])
                    pair[0] += price
                    pair[1] += 1
        order = list(modes)
        for run in range(7):
            for name in order:
                p = subprocess.run(["/usr/bin/time","-l",*modes[name]],
                                   text=True, capture_output=True, check=True)
                lines = p.stdout.strip().splitlines()
                if len(lines) != len(totals)+1:
                    raise ValueError(lines[:3])
                for line, key in zip(lines[1:], sorted(totals)):
                    k, amount, count, avg = line.split()
                    a, b = totals[key]
                    if (k != key or int(amount)!=a or int(count)!=b
                            or not math.isclose(float(avg),a/b,rel_tol=1e-12)):
                        raise ValueError(line)
                peak = int(re.search(r"(\d+)\s+maximum resident set size", p.stderr)[1])
                if run:
                    rows.append([size,name,run,float(lines[0]),peak])
            order = order[1:]+order[:1]
        for name in modes:
            t,m = zip(*(r[3:] for r in rows if r[:2]==[size,name]))
            result = [size,name,round(median(t),3),round(median(m)/1048576,3)]
            summary.append(result)
            print(*result,flush=True)
for filename,header,records in [
    ("raw.csv", ["rows","mode","round","ms","peak_bytes"], rows),
    ("summary.csv", ["rows","mode","median_ms","median_peak_MiB"], summary)
]:
    with (root/filename).open("w",newline="") as file:
        csv.writer(file).writerows([header,*records])
