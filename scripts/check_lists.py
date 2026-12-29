#!/usr/bin/env python3
"""Random loops that change or fill an Array: a program made by Tai answers what `tai run` answers.

usage: check_lists.py TAI [FIRST_SEED [COUNT]]    TAI_CPU, TAI_GUARD and TAI_MAKER as in check_lower.py
"""
import random

import check_lower

LARGE = "4611686018427387904"


class Lists:
    any_mistake = True

    def __init__(self, seed):
        self.r = random.Random(seed)
        self.made = 0
        out = []
        for f in range(4):
            self.kinds = {n: self.r.choice(["Int", "Int", "Float64", "Bool"]) for n in ("xs", "ys")}
            self.typed = {n: self.r.random() < 0.7 for n in self.kinds}
            out.append(self.function(f))
            for _ in range(3):
                out.append(f"print(attempt(f{f}({self.list('xs')}, {self.r.choice([0, 1, 2, 3, 5, 8])})))")
        self.text = "\n".join(out) + "\n"

    def one(self, kind, names=()):
        r = self.r
        if kind == "Bool":
            return r.choice(["true", "false"] + [f"{n} > 2" for n in names])
        if kind == "Float64":
            return r.choice(["0.5", "-2.25", "1e300"] + [f"f64({n})" for n in names])
        return r.choice(["7", "-3", "0", *names, *names])

    def list(self, name):
        return "[" + ", ".join(self.one(self.kinds[name]) for _ in range(self.r.choice([0, 1, 3, 3, 6]))) + "]"

    def at(self, names):
        r = self.r
        k = r.random()
        if k < 0.25:
            # Whether it is an Int is known only while the program runs.
            return f"any[{r.choice([0, 1, 2, *(f'{n} % 3' for n in names)])}]"
        if k < 0.55:
            return r.choice(names)
        if k < 0.75:
            return f"{r.choice(names)} % 3"
        if k < 0.9:
            return f"len({r.choice(['xs', 'ys'])}) - {r.choice([1, 1, 2])}"
        if k < 0.97:
            return str(r.randint(-1, 4))
        return f"{r.choice(names)} * {LARGE}"

    def value(self, kind, names):
        r = self.r
        same = [n for n in self.kinds if self.kinds[n] == kind]
        if same and r.random() < 0.5:
            x = f"{r.choice(same)}[{self.at(names)}]"
            if kind == "Bool":
                return r.choice([x, f"!{x}", f"{x} && {self.one(kind, names)}"])
            return r.choice([x, f"{x} + {self.one(kind, names)}", f"{x} * 2" if kind == "Int" else f"{x} * 0.5"])
        if kind == "Int" and r.random() < 0.3:
            return f"len({r.choice(['xs', 'ys'])})"
        return self.one(kind, names)

    def change(self, name, names):
        r = self.r
        k = r.random()
        value = self.value(self.kinds[name], names)
        if r.random() < 0.02:
            value = r.choice(['"no"', "1.5", "[1]"])
        if k < 0.45:
            return f"{name} = push({name}, {value})"
        if k < 0.85:
            return f"{name}[{self.at(names)}] = {value}"
        return f"{name} = set_at({name}, {self.at(names)}, {value})"

    def block(self, names, depth, inside):
        r = self.r
        out = []
        for _ in range(r.choice([1, 1, 2, 3])):
            k = r.random()
            name = r.choice(["xs", "xs", "ys"])
            if k < 0.5:
                out.append(self.change(name, names))
            elif k < 0.6 and depth < 3:
                out += [f"if {self.value('Bool', names)} {{", *self.block(names, depth + 1, inside), "}"]
                if r.random() < 0.4:
                    out[-1:] = ["} else {", *self.block(names, depth + 1, inside), "}"]
            elif k < 0.78 and depth < 3:
                out += self.loop(names, depth)
            elif k < 0.84:
                # Another owner, inside or between the loops.
                out.append(r.choice([f"seen = push(seen, {name})", "other = xs", f"seen = push(seen, slice({name}, 0, 0))", f"seen = push(seen, push({name}, {self.one(self.kinds[name])}))"]))
            elif k < 0.9:
                out.append(f"sum += len({name})")
            elif k < 0.93 and inside:
                out.append(f"if sum % 5 == {r.randrange(5)} {{ {r.choice(['break', 'continue'])} }}")
            elif k < 0.95:
                out.append(f"if sum > {r.randrange(60)} {{ return f\"early {{xs}} {{ys}}\" }}")
            elif k < 0.97:
                out.append(f"{name} = {self.list(name)}")
            else:
                out.append("sum += 1")
        return out

    def loop(self, names, depth):
        r = self.r
        self.made += 1
        i = f"i{self.made}"
        k = r.random()
        if k < 0.6:
            end = r.choice(["n", "n", "len(xs)", "len(ys)", "3"])
            return [f"for {i} in {r.choice(['0', '0', '1'])}..{end} {{", *self.block([*names, i], depth + 1, True), "}"]
        if k < 0.75:
            j = r.choice(["xs", "ys", "[1, 2, 3]"])
            inner = [*names, i] if j[0] == "[" or self.kinds[j] == "Int" else names
            return [f"for {i} in {j} {{", *self.block(inner, depth + 1, True), "}"]
        test = r.choice([f"{i} < n", f"{i} < n && len(xs) < 40", f"{i} < n && {i} < len(xs)"])
        return [f"var {i} = 0", f"while {test} {{", f"{i} += 1", *self.block([*names, i], depth + 1, True), "}"]

    def function(self, f):
        def kind(n):
            return f"Array<{self.kinds[n]}>" if self.typed[n] else "Array"

        out = [f"fn f{f}(start: {kind('xs')}, n: Int) -> String {{", "var xs = start" if self.r.random() < 0.5 else f"var xs: {kind('xs')} = {self.list('xs')}",
               f"var ys: {kind('ys')} = {self.list('ys')}", "var seen: Array = []", "any: Array = [0, 1, 2]", "var other = start", "var sum = 0"]
        for _ in range(3):
            out += self.loop(["n"], 0)
        return "\n".join([*out, 'return f"{start} {xs} {ys} {seen} {other} {sum}"', "}"])


if __name__ == "__main__":
    check_lower.Program = Lists
    check_lower.main()
