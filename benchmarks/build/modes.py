"""macOS. Compare build time, execution and size. Writes CSV to stdout only.

python3 benchmarks/build/modes.py ./target/release/tai > modes.csv
"""
import csv
from pathlib import Path
import re
import statistics
import subprocess as sp
import sys
import tempfile
import time


def measure(cmd, cwd):
    start = time.perf_counter_ns()
    p = sp.run(["/usr/bin/time", "-l", *cmd], cwd=cwd, capture_output=True,
               text=True, timeout=90, check=True)
    elapsed = (time.perf_counter_ns() - start) / 1e6
    peak = re.search(r"(\d+)\s+maximum resident set size", p.stderr)
    if not peak:
        raise RuntimeError(p.stderr)
    return p.stdout, elapsed, int(peak[1]) / 2**20


def main():
    cli = Path(sys.argv[1]).resolve()
    modes = {"embedded": [], "native": ["--native", "--release"]}
    if "--native" not in sp.check_output([cli, "--help"], text=True):
        raise SystemExit("This comparison requires Tai with both build modes.")
    writer = csv.writer(sys.stdout)
    writer.writerow(["mode", "trial", "step", "wall_ms", "peak_MiB", "exe_bytes"])
    samples = {}
    with tempfile.TemporaryDirectory() as tmp:
        for mode in modes:
            sp.run([cli, "new", mode], cwd=tmp, stdout=sp.DEVNULL, check=True)
        for trial in range(-1, 7):
            for mode in list(modes)[::(-1 if trial % 2 else 1)]:
                root = Path(tmp) / mode
                exe = root / "build" / ("release" if mode == "native" else "debug") / mode
                # Change the loop bound to force a real rebuild in each pair.
                n = 1000001 + trial
                (root / "src/main.tai").write_text(
                    f"var s = 0\nfor i in 0..{n} {{ s += i }}\nprint(s)\n")
                build = [cli, "build", *modes[mode]]
                for step, cmd in [("built", build), ("fresh", build), ("first_run", [exe]), ("repeat_run", [exe])]:
                    output, elapsed, rss = measure(cmd, root)
                    if step.endswith("_run"):
                        assert output == f"{n*(n-1)//2}\n", (mode, output)
                    else:
                        assert output.startswith(step + " "), output
                    if trial >= 0:
                        size = exe.stat().st_size
                        writer.writerow([mode, trial, step, elapsed, rss, size])
                        samples.setdefault((mode, step), []).append((elapsed, rss, size))
    for key, rows in samples.items():
        print(*key, *(round(statistics.median(col), 3) for col in zip(*rows)), file=sys.stderr)


if __name__ == "__main__":
    main()
