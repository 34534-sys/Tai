#!/usr/bin/env python3
"""Random loops over Arrays of structs with short functions, divisions by constants and
overflow: a program made by Tai answers what `tai run` answers.

usage: check_loops.py TAI [FIRST_SEED [COUNT]]    TAI_CPU, TAI_GUARD and TAI_MAKER as in check_lower.py
"""
import random

import check_lower

BY = [1, 2, 3, 5, 7, 8, 10, 13, 31, 64, 100, 101, 641, 1000, 4096, 10007, 65537, 1000000007,
      4611686018427387904, 9223372036854775807]
BIG = [4611686018427387904, 9223372036854775807, 3037000500, 1000000000000]


class Loops:
    any_mistake = True

    def __init__(self, seed):
        self.r = r = random.Random(seed)
        out = ["struct Dot { a: Int, b: Int, c: Int }"]
        self.shorts = []
        for k in range(3):
            names = ["p", "q"]
            out.append(f"fn s{k}(p: Int, q: Int) -> Int {{ return {self.number(names, 3)} }}")
            self.shorts.append(f"s{k}")
        out.append(f"fn next(d: Dot, i: Int) -> Dot {{ return Dot({', '.join(self.number(['d.a', 'd.b', 'd.c', 'i'], 3, False) for _ in range(3))}) }}")
        for k in range(3):
            out.append(self.loop(k))
            for n in [0, 1, r.randint(2, 9), r.randint(10, 200)]:
                out.append(f"print(attempt(f{k}({n}, {r.choice([0, 1, -5, 77, r.choice(BIG)])})))")
        self.text = "\n".join(out) + "\n"

    def number(self, names, deep, calls=True):
        r = self.r
        if deep == 0 or r.random() < 0.15:
            return r.choice(names) if r.random() < 0.8 else str(r.choice([0, 1, 2, 5, 31, 100] + BIG[:1]))
        a = self.number(names, deep - 1, calls)
        kind = r.random()
        if kind < 0.45:
            return f"({a} {r.choice(['%', '%', '/'])} {r.choice(BY)})"
        if kind < 0.5:
            return f"({a} {r.choice(['%', '/'])} {self.number(names, 1, calls)})"
        if kind < 0.6 and calls and self.shorts:
            return f"{r.choice(self.shorts)}({a}, {self.number(names, 1, calls)})"
        return f"({a} {r.choice(['+', '+', '-', '*'])} {self.number(names, deep - 1, calls)})"

    def loop(self, k):
        r = self.r
        size = r.randint(1, 6)
        names = ["i", "x", "sum", "d.a", "d.b", "d.c"]
        at = r.choice([f"i % {size}", f"i % {size}", f"(i * 7) % {size}", "i", f"(i + x) % {size}"])
        lines = [f"fn f{k}(n: Int, x: Int) -> String {{", "    var sum = 0", "    var dots: Array<Dot> = []",
                 f"    for i in 0..{size} {{ dots = push(dots, Dot(i, i * 2 - 3, x % 1000)) }}"]
        if r.random() < 0.6:
            lines.append("    before = dots")
        else:
            lines.append("    before = 0")
        lines.append("    var kept = dots[0]")
        lines.append(f"    for i in {r.choice(['0', '0', '0', '1', '-3', 'x % 5'])}..n {{")
        lines.append(f"        at_now = {at}")
        lines.append("        d = dots[at_now]")
        body = [
            f"        if {self.number(names, 1)} {r.choice(['<', '==', '>'])} {self.number(names, 1)} {{ sum = {self.number(names, 2)} }}",
            f"        sum = {self.number(names, 2)}",
            f"        sum = (sum + {self.number(names, 2)}) % {r.choice(BY)}",
            "        dots = set_at(dots, at_now, next(d, i))",
            f"        dots[at_now] = Dot({self.number(names, 1)}, d.b, dots[at_now].c)",
            "        if i == 3 { kept = dots[at_now] }",
            "        sum += dots[at_now].a % 100 + d.b % 7",
        ]
        r.shuffle(body)
        lines += body[: r.randint(3, 7)]
        lines += ["    }", '    return f"{sum} {dots} {kept} {before}"', "}"]
        return "\n".join(lines)


if __name__ == "__main__":
    check_lower.Program = Loops
    check_lower.main()
