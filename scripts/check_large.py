#!/usr/bin/env python3
"""Functions with thousands of values alive at once, made by a maker without Rust inside.

Use: scripts/check_large.py TAI MAKER [CPU]
TAI is the usual program, MAKER is the third file of scripts/check_self.sh (KEEP=file keeps it).
"""
import os
import subprocess
import sys
import tempfile

HOME = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TAI, MAKER = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
CPU = sys.argv[3] if len(sys.argv) > 3 else "arm64"


def whole(n, use):
    """n whole numbers that live past the lines `use` makes."""
    all_of = "".join(f"    x{i} = a * {i + 3} + {i % 7}\n" for i in range(n))
    used = "".join(f"    print({use.replace('#', str(i))})\n" for i in range(0, n, 9))
    keep = "".join(f"        s = s + x{i}\n" for i in range(n))
    return (
        f"fn many(a: Int, b: Float64) {{\n{all_of}{used}    var s = 0\n"
        f"    for k in 0..2 {{\n{keep}    }}\n    print(s)\n}}\nmany(-7, 0.5)\nmany(3, 2.0)\n"
    )


def mixed(n):
    """Whole numbers, others and texts, a call with values on the stack, and a mistake that is caught."""
    out = [
        "fn ten(a: Int, b: Int, c: Int, d: Int, e: Int, f: Int, g: Int, h: Int, i: Int, j: Int, k: Float64) -> Float64 {"
        " return f64(a - b + c * d - e + f - g + h * i - j) + k }",
        "fn many(a: Int, b: Float64, s: String) -> Float64 {",
    ]
    for i in range(n):
        out.append(f"    x{i} = a * {i + 3} + {i % 7}\n    y{i} = b * {i}.5 - f64(x{i})")
        if i % 10 == 0:
            out.append(f"    t{i} = s + str(x{i})")
    out.append("    var all = 0.0\n    for k in 0..3 {")
    out += [f"        all = all + f64(x{i} % (k + 2)) + y{i} / 3.0" for i in range(n)]
    out.append("    }")
    out += [f"    if len(t{i}) % 2 == 0 {{ all += f64(x{i} / 5) }}" for i in range(0, n, 10)]
    out.append("    return all + ten(x0, x1, x2, x3, x4, x5, x6, x7, x8, x9, y1)\n}")
    out.append('print(many(3, 1.25, "ก"))\nprint(many(-7, 0.5, "ab"))')
    out.append('print(attempt(many(4611686018427387904, 1.0, "z")).error)')
    return "\n".join(out) + "\n"


def main():
    uses = ["x# % (a + 9)", "x# % 3", "x# / 5", "f64(x#)", "x# > -500"]
    programs = [(f"{n} whole numbers, {u}", whole(n, u)) for n in (60, 4500) for u in uses]
    programs.append(("8000 whole numbers", whole(8000, uses[1])))
    programs += [(f"{n} mixed", mixed(n)) for n in (100, 330, 340, 700, 1500)]
    wrong = 0
    with tempfile.TemporaryDirectory() as d:
        for name, src in programs:
            file, made = os.path.join(d, "p.tai"), os.path.join(d, "p")
            with open(file, "w") as f:
                f.write(src)
            o = subprocess.run([MAKER, f"{HOME}/run", CPU, file, made], capture_output=True, text=True)
            if o.returncode:
                print(f"{name}: not made: {o.stdout}{o.stderr}")
                wrong += 1
                continue
            os.chmod(made, 0o755)
            own = subprocess.run([made], capture_output=True, text=True)
            known = subprocess.run([TAI, "run", file], capture_output=True, text=True)
            if (own.stdout, own.stderr, own.returncode) != (known.stdout, known.stderr, known.returncode):
                print(f"{name}: not the same as tai run")
                wrong += 1
    print(f"{CPU}: {len(programs) - wrong} of {len(programs)} the same as tai run")
    sys.exit(wrong > 0)


main()
