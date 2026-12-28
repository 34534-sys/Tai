#!/usr/bin/env python3
"""Random functions that call themselves: a program made by Tai answers what `tai run` answers.

usage: check_calls.py TAI [FIRST_SEED [COUNT]]    TAI_CPU, TAI_GUARD and TAI_MAKER as in check_lower.py
"""
import random

import check_lower

KINDS = ["Int", "Int", "Int", "Float64", "Bool", "String", "Array", ""]


class Calls:
    any_mistake = True

    def __init__(self, seed):
        self.r = random.Random(seed)
        out = []
        for f in range(4):
            out.append(self.function(f))
            for _ in range(4):
                args = [str(self.r.choice([0, 1, 2, 3, 5, 8, 9, -1, 9223372036854775807 if self.r.random() < 0.2 else 4]))]
                args += [self.fixed(k) for k in self.kinds[1:]]
                out.append(f"print(attempt(f{f}({', '.join(args)})))")
        self.text = "\n".join(out) + "\n"

    def fixed(self, kind):
        r = self.r
        kind = kind or r.choice(["Int", "Float64", "String"])
        return {"Int": str(r.randint(-3, 9)), "Float64": r.choice(["0.5", "-0.0", "2.0"]), "Bool": r.choice(["true", "false"]),
                "String": r.choice(['""', '"ab"']), "Array": r.choice(["[1, 2]", "[]", '["x", 3]'])}[kind]

    def of(self, kind):
        return [n for n, k in zip(self.names, self.kinds) if k == kind]

    def one(self, kind):
        """No call and nearly nothing that fails."""
        r = self.r
        have = self.of(kind)
        if have and r.random() < 0.6:
            x = r.choice(have)
            if kind == "Int" and r.random() < 0.4:
                return f"{x} {r.choice(['+', '-', '%', '/'])} {r.randint(1, 3)}"
            if kind == "Float64" and r.random() < 0.4:
                return f"{x} * 0.5"
            if kind == "String" and r.random() < 0.5:
                return f"{x} + str(n)"
            if kind == "Array" and r.random() < 0.5:
                return f"push({x}, n)"
            return x
        if kind == "Bool":
            return self.test()
        return self.fixed(kind) if kind else r.choice([*have, "n"]) if have else "n"

    def test(self, deep=1):
        r = self.r
        if deep and r.random() < 0.3:
            return f"{self.test(0)} {r.choice(['&&', '||'])} {self.test(0)}"
        k = r.random()
        if k < 0.1 and self.of("Bool"):
            return r.choice(["", "!"]) + r.choice(self.of("Bool"))
        if k < 0.2 and self.of("Float64"):
            return f"{r.choice(self.of('Float64'))} {r.choice(['<', '>=', '=='])} {r.choice(['0.1', '1.5'])}"
        left = r.choice(self.of("Int"))
        right = r.choice([str(r.randint(-1, 4)), r.choice(self.of("Int"))])
        if r.random() < 0.1:
            left = f"{left} / {right}"
        return f"{left} {r.choice(['<', '<=', '==', '>', '!='])} {right}"

    def again(self, f, deep=1):
        args = [f"n - {self.r.choice([1, 1, 1, 2, 3])}"]
        for k in self.kinds[1:]:
            if k == self.gives and k in ("Int", "Float64", "Bool") and deep and self.r.random() < 0.12:
                args.append(self.again(f, 0))
            else:
                args.append(self.one(k))
        return f"f{f}({', '.join(args)})"

    def answer(self, f):
        r = self.r
        k = r.random()
        x = self.again(f)
        if k < 0.5:
            return x
        y = self.again(f) if r.random() < 0.4 else self.one(self.gives)
        if self.gives in ("Int", "Float64"):
            return f"{x} {r.choice(['+', '-', '*'])} {y}"
        if self.gives == "Bool":
            return f"{r.choice(['', '!'])}{x} {r.choice(['&&', '||', '=='])} {y}"
        if self.gives == "String":
            return f"{x} + {y}"
        return x

    def function(self, f):
        r = self.r
        self.kinds = ["Int"] + [r.choice(KINDS) for _ in range(r.randrange(4))]
        self.names = ["n", "a", "b", "c"][: len(self.kinds)]
        self.gives = r.choice([k for k in self.kinds if k] + ["Int"])
        params = ", ".join(f"{n}: {k}" if k and r.random() < 0.85 else n for n, k in zip(self.names, self.kinds))
        out = [f"fn f{f}({params})" + (f" -> {self.gives}" if r.random() < 0.8 else "") + " {"]
        # Most stop at a small n, and some never do.
        first = r.choice(["n <= 0", "n < 1", "n < 2", "n <= 0", self.test(), f"n < 1 || {self.test(0)}"])
        if r.random() < 0.1:
            out.append(f"print({r.choice(self.names)})")
        out += [f"if {first} {{", f"return {self.one(self.gives)}", "}"]
        if first != "n <= 0" and r.random() < 0.8:
            out.append(f"if n < 0 {{ return {self.fixed(self.gives)} }}")
        for _ in range(r.randrange(3)):
            k = r.random()
            if k < 0.35:
                out.append(f"if {self.test()} {{ return {self.answer(f)} }}")
            elif k < 0.6:
                out.append(f"for i in 0..{r.randint(1, 3)} {{ if {self.test()} {{ return {self.answer(f)} }} }}")
            elif k < 0.8:
                out += [f"var v{len(out)} = {self.one(r.choice(['Int', 'String', 'Array']))}", f"print(v{len(out)})"]
            else:
                out += [f"if {self.test()} {{", f"return {self.answer(f)}", "} else {", f"print({r.choice(self.names)})", "}"]
        out.append(f"return {self.answer(f)}")
        return "\n".join([*out, "}"])


if __name__ == "__main__":
    check_lower.Program = Calls
    check_lower.main()
