#!/usr/bin/env python3
"""Decimals read by made programs against Python: ties, the edges of Float64, long and wrong forms.

usage: check_reals.py MAKER [SEED [COUNT]]    TAI_CPU chooses the machine, as arm64-guard or x86_64

MAKER is a maker without Rust inside. Each text goes through parse_float, json_decode and read_csv.
"""
from decimal import Decimal, getcontext
import os
from pathlib import Path
import random
import re
import struct
import subprocess
import sys
import tempfile

getcontext().prec = 2000
HOME = Path(__file__).resolve().parent.parent
FIXED = """0 -0 -0.0 0e999999999999999999999 1e400 -1e400 1e-400 1e99999999999999999999 1e-99999999999999999999 4.9e-324
2.4703282292062327e-324 2.4703282292062328e-324 2.47032822920623272088284396434110686182e-324 1.7976931348623157e308
1.7976931348623158e308 1.7976931348623159e308 2.2250738585072011e-308 2.2250738585072014e-308 9007199254740993
9007199254740992.5 9007199254740993.0 .5 5. +5.e2 1E5 1e22 1e23 1e27 1e28 000000000000000000000000001.5
0.000000000000000000000000000000000000001e39 91788866182253567018329480971445022823266981.45022823266981
-92233111516000178297227297227203685477547758.07201634896408 . e5 1e 1e+ 1.5e- - + 1..2 1.2.3 1e5.0 --1 0x10 nan inf 1_0""".split()
PROGRAM = """
for t in split(read_text("texts"), "\\n") {
    x = attempt(parse_float(t))
    y = attempt(json_decode("[" + t + "]"))
    if x.ok { print(json_encode(x.value)) } else { print("x") }
    if y.ok { print(json_encode(f64(y.value[0]))) } else { print("x") }
}
for v in read_csv("table.csv")["a"] { print(json_encode(v)) }
"""


def real(bits):
    return struct.unpack("<d", struct.pack("<Q", bits))[0]


def middle(bits):
    """Exactly between a value and the next one, which may be past the largest."""
    here, after = Decimal(real(bits)), real(bits + 1)
    return (here + Decimal(after)) / 2 if after != float("inf") else here + (here - Decimal(real(bits - 1))) / 2


def one(r):
    kind = r.randrange(9)
    if kind < 3:
        bits = r.randrange(0x7FF0000000000000) if kind else r.choice(
            [r.randrange(1 << r.randrange(1, 54)), 0x7FEFFFFFFFFFFFFF - r.randrange(5), 0x10000000000000 - r.randrange(5)])
        text = format(middle(bits), r.choice("fe"))
        way = r.randrange(5)
        head, _, tail = text.partition("e")
        if way == 1:
            text = head + ("" if "." in head else ".") + "0" * r.randrange(900) + "1" + ("e" + tail if tail else "")
        if way == 2:
            i = max(i for i, c in enumerate(head) if c in "123456789")
            text = head[:i] + str(int(head[i]) - 1) + "999" * ("." in head[:i]) + text[i + 1:]
        if way == 3:
            text = format(Decimal(real(bits)), "e")
        if way == 4:
            text = repr(real(bits))
    elif kind < 6:
        text = str(r.randrange(10 ** r.randrange(1, 60)))
        if r.random() < 0.7:
            i = r.randrange(len(text) + 1)
            text = text[:i] + "." + text[i:]
        if r.random() < 0.6:
            text += "e" + r.choice(["", "-", "+"]) + str(r.randrange(r.choice([30, 330, 400])))
    elif kind == 6:
        text = f"{r.randrange(10 ** r.randrange(1, 45))}.{r.randrange(10 ** 14)}"
    elif kind == 7:
        text = f"{r.randrange(1 << 62)}e{r.randrange(-345, 310)}"
    else:
        text = "0." + "0" * r.randrange(300) + str(r.randrange(1, 10 ** r.randrange(1, 30)))
    return ("-" if r.random() < 0.3 else "") + text


def bits(text):
    return "x" if text == "x" else struct.pack("<d", float(text))


def wanted(text):
    if not re.fullmatch(r"[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?", text) or abs(float(text)) == float("inf"):
        return "x"
    return bits(text)


def main():
    maker, seed = Path(sys.argv[1]).resolve(), int(sys.argv[2]) if len(sys.argv) > 2 else 1
    r = random.Random(seed)
    texts = FIXED + [one(r) for _ in range(int(sys.argv[3]) if len(sys.argv) > 3 else 20000)]
    # A whole number is an Int in JSON unless it has a point or a power, and a table keeps no -0 of one.
    cells = [t for t in texts if wanted(t) != "x" and re.search("[.eE]", t)]
    with tempfile.TemporaryDirectory() as d:
        d = Path(d)
        (d / "texts").write_bytes("\n".join(texts).encode())
        (d / "table.csv").write_bytes(("a\n" + "\n".join(cells) + "\n").encode())
        (d / "main.tai").write_bytes(PROGRAM.encode())
        subprocess.run([maker, HOME / "run", os.environ.get("TAI_CPU", "arm64"), d / "main.tai", d / "own"], check=True, capture_output=True)
        os.chmod(d / "own", 0o755)
        o = subprocess.run([d / "own"], cwd=d, capture_output=True, text=True)
        if o.returncode:
            sys.exit(f"seed {seed}: ended with {o.returncode} {o.stderr[-500:]}")
        got = o.stdout.split("\n")[:-1]
    wrong = []
    for i, t in enumerate(texts):
        want = wanted(t)
        if bits(got[2 * i]) != want:
            wrong.append(("parse_float", t, got[2 * i]))
        if re.fullmatch(r"-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?", t) and re.search("[.eE]", t) and bits(got[2 * i + 1]) != want:
            wrong.append(("json", t, got[2 * i + 1]))
    left = got[2 * len(texts):]
    wrong += [("csv", t, x) for t, x in zip(cells, left) if bits(x) != bits(t)]
    if len(left) != len(cells):
        wrong.append(("csv", "rows", len(left)))
    print(f"seed {seed}: {len(texts)} texts, {len(cells)} cells, {len(wrong)} wrong")
    for how, t, x in wrong[:10]:
        print(f"  {how} {t[:120]} gave {x}")
    sys.exit(bool(wrong))


main()
