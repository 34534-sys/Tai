#!/usr/bin/env python3
"""Random loops over nested Arrays: a program made by Tai answers what `tai run` answers.

usage: check_rows.py TAI [FIRST_SEED [COUNT]]    TAI_CPU, TAI_GUARD and TAI_MAKER as in check_lower.py
"""
import random

import check_lower


class Rows:
    any_mistake = True

    def __init__(self, seed):
        self.r = random.Random(seed)
        out = []
        for f in range(4):
            out.append(self.function(f))
        for f in range(4):
            for _ in range(4):
                out.append(f"print(attempt(f{f}({self.grid()}, {self.grid()}, {self.r.choice([0, 1, 1, 2, -1])}, {self.r.choice([1, 2, 3, 3, 4])})))")
        self.text = "\n".join(out) + "\n"

    def row(self, kind):
        r = self.r
        n = r.choice([3, 3, 3, 3, 4, 2, 0])
        one = {
            "int": lambda: str(r.choice([r.randint(-9, 9), r.randint(0, 3), 9223372036854775807 if r.random() < 0.2 else 5])),
            "real": lambda: r.choice(["1.5", "-0.0", "2.0", "1e300", "0.25"]),
            "text": lambda: r.choice(['"a"', '"ข"']),
            "mixed": lambda: r.choice(["1", "2.5", "true", '"x"', "[1, 2]"]),
        }[kind]
        return "[" + ", ".join(one() for _ in range(n)) + "]"

    def grid(self):
        r = self.r
        main = r.choice(["int", "int", "int", "real", "real", "mixed", "text"])
        rows = [self.row(main if r.random() < 0.85 else r.choice(["int", "real", "mixed"])) for _ in range(r.choice([2, 3, 3, 3, 1]))]
        if r.random() < 0.05:
            rows[r.randrange(len(rows))] = r.choice(["7", '"abc"'])
        return "[" + ", ".join(rows) + "]"

    def at(self, names):
        r = self.r
        k = r.random()
        if k < 0.75:
            return r.choice(names)
        if k < 0.85:
            return str(r.randint(0, 3))
        if k < 0.97:
            return f"({r.choice(names)} {r.choice('+-*')} {r.choice(names + ['1', '2'])})"
        return f"({r.choice(names)} * 4611686018427387904)"

    def read(self, names):
        return f"{self.r.choice('gh')}[{self.at(names)}][{self.at(names)}]"

    def value(self, names, deep=2):
        r = self.r
        k = r.random()
        if deep == 0 or k < 0.45:
            return self.read(names)
        if k < 0.55:
            return r.choice(names + ["2", "0.5", "total"])
        return f"({self.value(names, deep - 1)} {r.choice('+-*+-*/%')} {self.value(names, deep - 1)})"

    def body(self, names, depth, changing):
        r = self.r
        pad = "    " * depth
        out = []
        for _ in range(r.choice([1, 1, 2, 3])):
            k = r.random()
            if k < 0.4:
                out.append(f"{pad}total = total {r.choice('+-*+')} {self.value(names)}")
            elif k < 0.5:
                out.append(f"{pad}s = s + str({self.read(names)}) + \",\"")
            elif k < 0.6 and changing:
                out.append(f"{pad}{r.choice('gh')}[{self.at(names)}][{self.at(names)}] = {self.value(names, 1)}")
            elif k < 0.65 and changing:
                out.append(f"{pad}{r.choice(['g = h', 'h = g', 'i = 1 - i', 'g = push(g, h[0])', 'g[0] = h[i]'])}")
            elif k < 0.75:
                out.append(f"{pad}if {self.read(names)} {r.choice(['<', '==', '>=', '!='])} {self.value(names, 0)} {{ {r.choice(['total = total + 1', 'break', 'continue', 'return s'])} }}")
            elif depth < 4:
                out.append(self.loop(names, depth, changing))
            else:
                out.append(f"{pad}total = total + {self.read(names)}")
        return "\n".join(out)

    def loop(self, names, depth, changing):
        r = self.r
        pad = "    " * depth
        n = f"{r.choice('jk')}{depth}"
        k = r.random()
        if k < 0.75:
            return f"{pad}for {n} in {r.choice(['0', '0', '0', '1', '-1'])}..{r.choice(['n', 'n', '2', '3'])} {{\n{self.body(names + [n], depth + 1, changing)}\n{pad}}}"
        if k < 0.88:
            return f"{pad}for {n} in {r.choice(['[0, 1, 2]', '[1]', 'g[i]'])} {{\n{self.body(names + [n], depth + 1, changing)}\n{pad}}}"
        return f"{pad}var {n} = 0\n{pad}while {n} < {r.choice(['n', '2'])} {{\n{pad}    {n} = {n} + 1\n{self.body(names + [n], depth + 1, changing)}\n{pad}}}"

    def function(self, f):
        changing = self.r.random() < 0.4
        start = self.r.choice(["0", "0", "0.0", "0.0", "g[0][0]"])
        loops = "\n".join(self.loop(["i", "n"], 1, changing) for _ in range(self.r.choice([1, 2])))
        return f"fn f{f}(a: Array, b: Array, first: Int, n: Int) -> String {{\n    var g = a\n    var h = b\n    var i = first\n    var total = {start}\n    var s = \"\"\n{loops}\n    return s + str(total) + str(g) + str(h) + str(i)\n}}"


check_lower.Program = Rows
if __name__ == "__main__":
    check_lower.main()
