#!/usr/bin/env python3
"""Times of slow.tai: `tai run` beside the same program without Rust inside.

usage: compare.py TAI MAKER [ROUNDS]    MAKER comes from KEEP=maker scripts/check_self.sh TAI
"""
import os
import pathlib
import statistics
import subprocess
import sys
import tempfile

HOME = pathlib.Path(__file__).resolve().parents[2]
TAI, MAKER = (os.path.abspath(x) for x in sys.argv[1:3])
ROUNDS = int(sys.argv[3]) if len(sys.argv) > 3 else 11
PROGRAM = str(pathlib.Path(__file__).with_name("slow.tai"))


def once(command):
    out = subprocess.run(command, capture_output=True, text=True, check=True).stdout.splitlines()
    times = [line[5:].rsplit(" ", 1) for line in out if line.startswith("time ")]
    return {name: float(x) for name, x in times}, [line for line in out if not line.startswith("time ")]


with tempfile.TemporaryDirectory() as d:
    new = f"{d}/slow"
    subprocess.run([MAKER, str(HOME / "run"), "arm64", PROGRAM, new], check=True, capture_output=True)
    os.chmod(new, 0o755)
    ways = [[TAI, "run", PROGRAM], [new]]
    seen = [[], []]
    for i in range(ROUNDS + 1):
        found = {}
        for k in (0, 1) if i % 2 else (1, 0):
            found[k] = once(ways[k])
            if i:
                seen[k].append(found[k][0])
        if found[0][1] != found[1][1]:
            sys.exit(f"the answers differ: {found[0][1]} and {found[1][1]}")
    print("ms, medians, Rust core -> without Rust")
    for name in seen[0][0]:
        a, b = (statistics.median(x[name] for x in s) for s in seen)
        print(f"{name:16} {a:8.2f} -> {b:8.2f}  x{b / a:.2f}")
