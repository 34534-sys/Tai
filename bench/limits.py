"""python3 limits.py OLD NEW TIMED : where short programs spend their time, and what the limits for
making machine code change. TIMED prints its compile times and reads HOT and HOTN."""
import os, statistics as st, subprocess, sys, tempfile, time
from pathlib import Path

here = Path(__file__).resolve().parent / "beginner"
old, new, timed = (str(Path(p).resolve()) for p in sys.argv[1:4])
work = Path(tempfile.mkdtemp())
N = int(os.environ.get("N", "21"))
ways = {"old": (old, {}), "new": (new, {}), "50k/400k": (timed, {"HOT": "50000", "HOTN": "400000"}),
        "20k/400k": (timed, {"HOT": "20000", "HOTN": "400000"}), "50k/50k": (timed, {"HOT": "50000", "HOTN": "50000"}),
        "20k/50k": (timed, {"HOT": "20000", "HOTN": "50000"}), "off": (new, {"TAI_JIT": "off"})}


def table(files, ways, rounds):
    print(f"{'ms':14}" + "".join(f"{w:>10}" for w in ways), flush=True)
    for f in files:
        got = {w: [] for w in ways}
        for i in range(rounds + 1):
            k = i % len(ways)
            for w in list(ways)[k:] + list(ways)[:k]:
                b, env = ways[w]
                t = time.perf_counter()
                p = subprocess.run([b, "run", str(f)], capture_output=True, env={**os.environ, **env})
                if i:
                    got[w].append((time.perf_counter() - t) * 1e3)
                assert p.returncode == 0, p.stderr[-300:]
        print(f"{f.stem:14}" + "".join(f"{st.median(g):10.2f}" for g in got.values()), flush=True)


table(sorted(here.glob("*.tai")), {w: v for w, v in ways.items() if w != "off"}, N)
print("\nlonger runs of the same loops")
longer = {"sort": ("0..1500", "0..6000"), "collatz": ("1..30000", "1..300000"),
          "primes": ("2..100000", "2..600000"), "isprime": ("2..100000", "2..600000")}
files = []
for n, change in longer.items():
    text = (here / f"{n}.tai").read_text(encoding="utf-8")
    assert change[0] in text
    text = text.replace(*change)
    p = work / f"{n}.tai"
    p.write_text(text, encoding="utf-8")
    files.append(p)
table(files, {w: ways[w] for w in ("old", "new")}, max(N // 3, 1))
print("\ncompile times of the third run")
for f in ("sort", "collatz", "primes", "isprime", "matrix", "words"):
    for _ in range(3):
        p = subprocess.run([timed, "run", str(here / f"{f}.tai")], capture_output=True, text=True)
    print("--", f)
    print(p.stderr.strip())
