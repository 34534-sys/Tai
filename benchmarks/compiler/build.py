"""Run with candidate and baseline Tai binaries on macOS."""
import csv, re, statistics, subprocess as sp, sys, tempfile, time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tai_build import native_flags

here = Path(__file__).resolve().parent
bins = [Path(p).resolve() for p in sys.argv[1:]]
assert len(bins) == 2
flags = [native_flags(exe) for exe in bins]
rows = []
with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    for i, exe in enumerate(bins):
        sp.run([exe, "new", f"app{i}"], cwd=root, check=True)
    for trial in range(5):
        for i in ([0, 1] if trial % 2 else [1, 0]):
            cwd = root / f"app{i}"
            main = cwd / "src/main.tai"
            main.write_text(f"print({trial})\n")
            for task in ["rebuild"] + ["fresh"] * 4:
                start = time.perf_counter_ns()
                p = sp.run(["/usr/bin/time","-l",bins[i],"build",*flags[i]],
                           cwd=cwd, text=True, capture_output=True, check=True)
                ms = (time.perf_counter_ns() - start) / 1e6
                assert p.stdout.startswith("built " if task=="rebuild" else "fresh "), p
                rss = int(re.search(r"(\d+)\s+maximum resident set size",p.stderr)[1])/2**20
                assert sp.check_output([cwd/f"build/release/app{i}"],text=True)==f"{trial}\n"
                rows.append(["baseline" if i else "candidate",task,trial,ms,rss])
with (here/"build.csv").open("w") as out:
    w=csv.writer(out)
    w.writerow(["version","operation","trial","wall_ms","peak_MiB"])
    w.writerows(rows)
for key in sorted(set(tuple(r[:2]) for r in rows)):
    group = [r for r in rows if tuple(r[:2])==key]
    print(*key,len(group),*[round(statistics.median(r[j] for r in group),3) for j in (3,4)])
