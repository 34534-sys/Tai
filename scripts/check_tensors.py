#!/usr/bin/env python3
"""Random programs with Tensor, Matrix and Float32, checked as check_lower.py does.

usage: check_tensors.py TAI [FIRST_SEED [SEEDS]]    with the same TAI_CPU, TAI_GUARD and TAI_ONLY

A product adds with one rounding (fused) where the processor can. The core written in Rust does that here,
but Rosetta has no such instruction, so for x86_64 the core is told not to (TAI_FUSED=off). The library
of the system, which does large products unless workers are set, adds in another order for each kind of
processor, so for x86_64 workers are always set. A real x86-64 processor has fused, so it is on there.
With ROSETTA_ADVERTISE_AVX=1 Rosetta says that it has fused, which a program for Linux or Windows then uses.
"""
import os
import random
import sys

import check_lower

SPLIT = os.environ.get("TAI_CPU", "").endswith("x86_64")
if SPLIT and sys.platform == "darwin" and not os.environ.get("ROSETTA_ADVERTISE_AVX"):
    os.environ["TAI_FUSED"] = "off"


class Program:
    any_mistake = True

    def __init__(self, seed):
        r = self.r = random.Random(seed)
        self.shapes = {}
        self.whole = set()
        text = ["fn any(v) = [v, 1][0]", "fn mark(t: Tensor) -> Float64 {", "    var s = 0.0", "    for i, x in flatten(t) { s = s * 0.75 + x * f64(i % 7 + 1) }", "    return s", "}",
                "fn work(op: Int, a, b) {", "    if op == 0 { return a + b }", "    if op == 1 { return a - b }", "    if op == 2 { return a * b }", "    if op == 3 { return a / b }", "    if op == 4 { return a @ b }", "    return a % b", "}",
                "fn rough(dims: Array<Int>, count: Int, from: Int) -> Tensor {", "    var all: Array<Float64> = []", "    var x = from", "    for i in 0..count {", "        x = (x * 1103515245 + 12345) % 2147483648",
                "        all = push(all, f64(x) / 1073741824.0 - 1.0)", "    }", "    return reshape(tensor(all), dims)", "}"]
        if SPLIT or r.random() < 0.5:
            text.append(f"set_workers({r.choice([0, 1, 2, 3, 5][SPLIT:])})")
        for i in range(r.randrange(2, 5)):
            shape = [r.choice([1, 1, 2, 3, 4, 5, 8]) for _ in range(r.randrange(0, 5))]
            text.append(f"t{i} = {self.made(shape)}")
            self.shapes[f"t{i}"] = shape
        for i in range(r.randrange(3, 10)):
            way = r.randrange(14)
            if way < 4:
                n, made, shape = self.pair(i)
                if shape is not None:
                    text.append(f"{n} = {made}")
                    self.shapes[n] = shape
                    text.append(self.show(n))
                else:
                    text.append(f"print(attempt({made}))")
            elif way < 6:
                text += self.product(i)
            elif way == 6:
                text += self.matrix(i)
            elif way == 7:
                a = self.pick()
                text.append(f"print(attempt({r.choice(['transpose', 'relu', 'shape', 'flatten', 'sum', 'len', 'str', 'sqrt'])}({a if r.random() < 0.02 else f'any({a})'})))")
            elif way == 8:
                a = self.pick()
                dims = [r.randrange(0, max(1, d + (r.random() < 0.05))) for d in self.shapes[a]] + [0] * (r.random() < 0.05)
                text.append(f"print(attempt(tensor_at({a}, {dims})))")
            elif way == 9:
                a, b = self.pick(), self.pick()
                text.append(f"print({a} == {b}, {a} != {a}, [{a}] == [{b}], attempt(any({a}) < any({b})), attempt(any({a})[0]), attempt(json_encode({r.choice([a, '[' + a + ']'])})), f\"{{{a}}}\")")
            elif way == 10:
                text.append(f"print(attempt(tensor(any({self.odd(0)}))))")
            elif way == 11:
                text.append(f"print(attempt(tensor_fill(any({r.choice(['[2, 0]', '[-1]', '[1.5]', '3', '[70000000]', '[8192, 8193]', str([1] * 17), '[]', '[2, 3]'])}), {self.number()})))")
            elif way == 12:
                a = self.pick()
                count = 1
                for d in self.shapes[a]:
                    count *= d
                to = r.choice([[count], [1, count], [count, 1, 1], [count + 1], [-1, count], [2, count // 2]])
                text.append(f"print(attempt(reshape({a}, {to})))")
            else:
                m, n = r.randrange(1, 90), r.randrange(1, 90)
                k = r.choice([1, 2, 3, 5, 16, 40, 65])
                turned = r.random() < 0.3
                text.append(f"p{i} = rough([{m}, {k}], {m * k}, {r.randrange(9999)}) @ rough([{k}, {n}], {k * n}, {r.randrange(9999)})")
                text.append(f"print(shape(p{i}), mark(p{i}), sum(p{i}){f', mark(transpose(p{i}))' if turned else ''})")
        self.text = "\n".join(text) + "\n"

    def number(self):
        r = self.r
        if r.random() < 0.5:
            return str(r.randrange(-9, 10))
        return r.choice([f"{r.uniform(-9, 9):.3f}", f"{r.uniform(-1, 1) * 10 ** r.randrange(-12, 12):.6f}", "0.0", "-0.0", "f32(0.1)", "f32(16777217)", "1000000000000000000000.0", "16777217"])

    def nested(self, shape):
        if not shape:
            return self.number()
        return "[" + ", ".join(self.nested(shape[1:]) for _ in range(shape[0])) + "]"

    def made(self, shape):
        r = self.r
        count = 1
        for d in shape:
            count *= d
        if not shape or r.random() < 0.2:
            return f"tensor_fill({shape}, {self.number()})"
        if count > 40 or r.random() < 0.2:
            return f"rough({shape}, {count}, {r.randrange(9999)})"
        return f"tensor({self.nested(shape)})"

    def odd(self, deep):
        r = self.r
        if deep > 3 or r.random() < 0.4:
            return r.choice(["1", "2.5", "true", '"a"', "na()", "[]", "{}", "[1]", "[1, 2]", "[1.5, 2]", "[true]", "f32(2)", "3"])
        one = self.odd(deep + 1)
        return "[" + ", ".join(one if r.random() < 0.8 else self.odd(deep + 1) for _ in range(r.randrange(0, 4))) + "]"

    def pick(self):
        return self.r.choice(list(self.shapes))

    def show(self, n):
        return self.r.choice([f"print({n})", f"print(shape({n}), sum({n}), mark({n}))"])

    def pair(self, i):
        r = self.r
        a = self.pick()
        if r.random() < 0.3:
            x = self.number()
            x = f"({x})"
            op = r.choice("+-*/")
            if r.random() < 0.5:
                return f"u{i}", f"{a} {op} {x}", None if op == "/" else self.shapes[a]
            return f"u{i}", f"{x} {op} {a}", None if op == "/" else self.shapes[a]
        b = self.pick()
        op = r.randrange(6)
        shape = None
        if op < 3:
            x, y = self.shapes[a], self.shapes[b]
            deep = max(len(x), len(y))
            both = list(zip([1] * (deep - len(x)) + x, [1] * (deep - len(y)) + y))
            if all(p == q or 1 in (p, q) for p, q in both):
                shape = [max(p) for p in both]
                size = 1
                for d in shape:
                    size *= d
                if size > 5000:
                    shape = None
        # ค่าที่ไม่รู้ชนิดต้องไปทางเดียวกัน
        if r.random() < 0.4:
            return f"u{i}", f"work({op}, {a}, {b})", None
        return f"u{i}", f"{a} {['+', '-', '*', '/', '@', '%'][op]} {b}" if op != 5 else f"work(5, {a}, {b})", shape

    def product(self, i):
        r = self.r
        m, k, n = (r.choice([1, 2, 3, 4, 5, 9, 17]) for _ in range(3))
        batch = r.choice([[], [], [2], [3, 1], [1, 2]])
        far = r.choice([[], [], [2], [1], [3, 2]])
        left = batch + [m, k] if r.random() < 0.8 or batch else [k]
        right = far + [k + (r.random() < 0.05), n] if r.random() < 0.8 or far else [k]
        out = []
        for name, shape in ((f"a{i}", left), (f"b{i}", right)):
            count = 1
            for d in shape:
                count *= d
            out.append(f"{name} = rough({shape}, {count}, {r.randrange(9999)})")
        return out + [f"print(attempt({r.choice([f'matmul(a{i}, b{i})', f'a{i} @ b{i}', f'work(4, a{i}, b{i})'])}))"]

    def matrix(self, i):
        r = self.r
        m, n, k = r.randrange(1, 6), r.randrange(1, 6), r.randrange(1, 6)
        x = f"m{i}"
        out = [f"{x} = matrix({self.nested([m, n])})", f"y{i} = matrix({self.nested([n + (r.random() < 0.1), k])})", f"print({x}, {x} == y{i}, sum({x}), at({x}, {r.randrange(m)}, {r.randrange(n)}))",
               f"print(attempt(at({x} @ y{i}, {r.randrange(m)}, {r.randrange(k)})), attempt(sum(matmul({x}, y{i}))))"]
        if r.random() < 0.4:
            t = self.pick()
            out.append("print(" + r.choice([f"attempt(any({x}) + 1)", f"attempt(matmul({x}, any({t})))", f"attempt(any({x})[0])", f"attempt(matrix(any({self.odd(0)})))" if r.random() < 0.1 else "attempt(matrix([[1, 2], [3]]))",
                                            f"attempt(zeros({r.randrange(-1, 3)}, 2))", f"attempt(fill(2, 2, {self.number()}) == zeros(2, 2))", f"attempt(at({x}, {r.randrange(-1, 7)}, 0))", f"attempt(work({r.randrange(6)}, {x}, {t}))"]) + ")")
        return out


if __name__ == "__main__":
    check_lower.Program = Program
    check_lower.main()
