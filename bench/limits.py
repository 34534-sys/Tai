"""python3 limits.py OLD NEW : short programs, and longer runs of the same loops."""
import os, statistics as st, subprocess, sys, tempfile, time
from pathlib import Path

here = Path(__file__).resolve().parent / "beginner"
old, new = (str(Path(p).resolve()) for p in sys.argv[1:3])
work = Path(tempfile.mkdtemp())
N = int(os.environ.get("N", "21"))
ways = {"old": (old, {}), "new": (new, {})}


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


table(sorted(here.glob("*.tai")), ways, N)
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
table(files, ways, max(N // 3, 1))
