#!/usr/bin/env python3
"""Peak memory and time of reading, sorting and writing CSV files: `tai run` beside programs without Rust inside.

usage: peak.py TAI MAKER [ROUNDS [NAME...]]    MAKER comes from KEEP=maker scripts/check_self.sh TAI
"""
import os
import pathlib
import random
import re
import statistics
import subprocess
import sys
import tempfile

HOME = pathlib.Path(__file__).resolve().parents[2]
TAI, MAKER = (os.path.abspath(x) for x in sys.argv[1:3])
ROUNDS = int(sys.argv[3]) if len(sys.argv) > 3 else 11
ONE = 's = clock_ms()\nt = read_csv(args()[0])\nprint("read", clock_ms() - s)\nprint(nrow(t))\n'
ALL = '''path = args()[0]
s = clock_ms()
t = read_csv(path)
f = t |> filter(price > 500)
g = t |> filter(category == "toy")
a = f |> arrange(price)
b = t |> arrange(category, desc(units))
p = f.price
print("read", clock_ms() - s)
print(nrow(f), nrow(g), len(p), a |> head(2), b |> head(2))
'''
WRITE = '''t = read_csv(args()[0])
s = clock_ms()
for i in 0..3 { overwrite_csv(t, "o.csv") }
print("write", clock_ms() - s)
'''


def files(d):
    r = random.Random(5)
    c = ["food", "drink", "book", "toy", "tool", "cloth", "paper", "garden"]
    n = 600000
    yield "sales", "id,category,price,units\n", (f"{i},{r.choice(c)},{r.randrange(100, 100000) / 100},{r.randrange(1, 50)}\n" for i in range(1000000))
    yield "gaps", "a,b,c,d\n", (f'{r.choice(["", i, i])},{r.choice(["NA", round(r.random(), 3)])},{r.random()!r},{r.choice(["x", "y", ""])}\n' for i in range(n))
    yield "quoted", "id,name,city\n", (f'"{i}","user{r.randrange(10**7)}","{r.choice(["Bangkok", "เชียงใหม่", "New York, NY"])}"\n' for i in range(n // 2))
    yield "odd", "a,b\n", (f"{i},{i % 77}\n" if i % 50 else f"{i},{i % 77}e0\n" for i in range(n))
    yield "qi", "a,b\n", (f'"{i}","{i % 99}"\n' for i in range(n))
    yield "pt", "a\n", (f"user{r.randrange(10**7)}\n" for i in range(n))


def once(command, where):
    o = subprocess.run(["/usr/bin/time", "-l"] + command, cwd=where, capture_output=True, text=True)
    if o.returncode:
        sys.exit(o.stdout + o.stderr)
    size = [int(re.search(r"(\d+)\s+" + k, o.stderr)[1]) / 1048576 for k in ("maximum resident", "peak memory")]
    return size + [float(re.search(r"(?:read|write) (\S+)", o.stdout)[1])]


with tempfile.TemporaryDirectory() as d:
    for name, first, lines in files(d):
        with open(f"{d}/{name}.csv", "w") as f:
            f.write(first)
            f.writelines(lines)
    jobs = [("read " + n, "one", n) for n in ("sales", "gaps", "quoted", "odd", "qi", "pt")] + [("read, filter, sort", "all", "sales"), ("write", "write", "sales")]
    for name, text in (("one", ONE), ("all", ALL), ("write", WRITE)):
        pathlib.Path(d, name + ".tai").write_text(text)
        subprocess.run([MAKER, str(HOME / "run"), "arm64", name + ".tai", name], cwd=d, check=True, capture_output=True)
        os.chmod(f"{d}/{name}", 0o755)
    print("MB and ms, medians, Rust core -> without Rust")
    for title, program, data in jobs:
        if sys.argv[4:] and not any(x in title for x in sys.argv[4:]):
            continue
        ways = [[TAI, "run", program + ".tai", data + ".csv"], ["./" + program, data + ".csv"]]
        seen = [[], []]
        for i in range(ROUNDS + 1):
            for k in (0, 1) if i % 2 else (1, 0):
                x = once(ways[k], d)
                if i:
                    seen[k].append(x)
        a, b = ([statistics.median(x) for x in zip(*s)] for s in seen)
        print(f"{title:20}" + "".join(f"  {what} {x:6.1f} -> {y:6.1f} x{y / x:.2f}" for what, x, y in zip(("resident", "footprint", "time"), a, b)), flush=True)
