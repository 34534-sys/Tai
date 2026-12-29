#!/usr/bin/env python3
"""Random programs with parameters, gradients and networks, checked as check_lower.py does.

usage: check_training.py TAI [FIRST_SEED [SEEDS]]    with the same TAI_CPU, TAI_GUARD and TAI_ONLY
"""
import os
import random
import sys

import check_lower

if sys.platform == "darwin" and os.environ.get("TAI_CPU", "").endswith("x86_64") and not os.environ.get("ROSETTA_ADVERTISE_AVX"):
    # Rosetta does not say that it can add and multiply with one rounding.
    os.environ["TAI_FUSED"] = "off"


class Program:
    any_mistake = True

    def __init__(self, seed):
        self.r, self.seed = random.Random(seed), seed
        out = [f"seed({seed})"]
        if self.r.random() < 0.3:
            out.append(f"set_workers({self.r.choice([1, 2, 3])})")
        out += self.network() if self.r.random() < 0.45 else self.graph()
        self.text = "\n".join(out) + "\n"

    def number(self):
        r = self.r
        return r.choice(["0.0", "1.0", "-1.0", f"{r.uniform(-2, 2):.4f}", f"{r.uniform(-2, 2):.4f}", f"{r.uniform(-30, 30):.2f}"])

    def nested(self, shape):
        if not shape:
            return self.number()
        return "[" + ", ".join(self.nested(shape[1:]) for _ in range(shape[0])) + "]"

    # ---- one graph ----

    def graph(self):
        r = self.r
        out, self.known, self.leaves = [], {}, []
        for i in range(r.randrange(1, 4)):
            shape = [r.choice([1, 2, 2, 3, 4, 7]) for _ in range(r.choice([1, 2, 2, 2, 3]))]
            out.append(f"w{i} = parameter({self.nested(shape)})")
            self.known[f"w{i}"] = shape
            self.leaves.append(f"w{i}")
        for i in range(r.randrange(0, 3)):
            shape = [r.choice([1, 2, 3, 4]) for _ in range(r.choice([1, 2, 2]))]
            out.append(f"c{i} = tensor({self.nested(shape)})")
            self.known[f"c{i}"] = shape
        for i in range(r.randrange(1, 9)):
            made, shape = self.one()
            out.append(f"v{i} = {made}")
            self.known[f"v{i}"] = shape
            if r.random() < 0.3:
                out.append(f"print(v{i})")
        last = r.choice([n for n in self.known])
        out.append(f"loss = {r.choice(['tensor_sum', 'tensor_mean'])}({last})")
        out.append("print(loss)")
        for n in range(r.choice([1, 1, 2])):
            out.append("print(attempt(backward(loss)))")
            out += [f"print(attempt(grad({w})))" for w in self.leaves]
        if r.random() < 0.3:
            out.append(f"zero_grad({r.choice(self.leaves)})")
        out += [f"print(attempt(update({w}, {r.choice(['0.1', '0.01', '1'])})), {w}, attempt(grad({w})))" for w in self.leaves]
        if r.random() < 0.3:
            out.append(f"print(attempt(step(loss, 0.1)), detach({last}), {', '.join(self.leaves)})")
        return out

    def one(self):
        r = self.r
        a = r.choice(list(self.known)[-4:] + self.leaves)
        s = self.known[a]
        way = r.randrange(12)
        if way < 4:
            fits = [b for b in self.known if self.wide(s, self.known[b])]
            b = r.choice(fits)
            op = r.choice("+-*/")
            if op == "/":
                return f"{a} / ({b} * {b} + 1.5)", self.wide(s, self.known[b])
            return f"{a} {op} {b}", self.wide(s, self.known[b])
        if way < 6:
            fits = [b for b in self.known if len(s) == 2 and len(self.known[b]) == 2 and self.known[b][0] == s[1]]
            if fits:
                b = r.choice(fits)
                return f"{a} @ {b}", [s[0], self.known[b][1]]
        if way == 6:
            count = 1
            for d in s:
                count *= d
            return r.choice([(f"flatten({a})", [count] if len(s) == 1 else None), (f"reshape({a}, [1, {count}])", [1, count])]) if len(s) == 1 else (f"reshape({a}, [{count}])", [count])
        if way == 7 and len(s) >= 2:
            return f"transpose({a})", s[:-2] + [s[-1], s[-2]]
        if way == 8:
            return f"{r.choice(['tensor_sum', 'tensor_mean'])}({a})", []
        if way == 9:
            return f"mse({a}, {a} * 0.5 + {self.number()})", []
        if way == 10:
            return r.choice([f"{a} * {self.number()}", f"{self.number()} - {a}", f"-{a}", f"detach({a}) + {a}"]), s
        return f"{r.choice(['relu', 'sigmoid', 'tanh', 'softmax' if s else 'tanh'])}({a})", s

    @staticmethod
    def wide(a, b):
        out = []
        for i in range(max(len(a), len(b))):
            x = a[-1 - i] if i < len(a) else 1
            y = b[-1 - i] if i < len(b) else 1
            if x != y and x != 1 and y != 1:
                return None
            out.insert(0, max(x, y))
        return out if len(out) <= 16 else None

    # ---- a network ----

    def network(self):
        r = self.r
        rows = r.randrange(1, 9)
        picture = r.random() < 0.4
        layers = []
        if picture:
            c, h, w = r.randrange(1, 4), r.randrange(4, 10), r.randrange(4, 10)
            shape = [rows, c, h, w]
            for _ in range(r.randrange(1, 3)):
                size, by, pad = r.randrange(1, 4), r.randrange(1, 3), r.randrange(0, 2)
                pad = min(pad, size - 1)
                if min(h, w) + 2 * pad < size:
                    break
                d = r.randrange(1, 5)
                layers.append(f"conv({c}, {d}, {size}, {by}, {pad})")
                c, h, w = d, (h + 2 * pad - size) // by + 1, (w + 2 * pad - size) // by + 1
                if r.random() < 0.4:
                    layers.append(f"batch_norm({c})")
                layers += r.choice([[], ["relu()"], ["tanh()"]])
                if r.random() < 0.4 and min(h, w) >= 2:
                    layers.append("max_pool(2)")
                    h, w = h // 2, w // 2
            layers.append("flatten()")
            wide = c * h * w
        else:
            wide = r.randrange(1, 9)
            shape = [rows, wide]
        for _ in range(r.randrange(0, 3)):
            to = r.randrange(1, 9)
            layers += [f"dense({wide}, {to})", r.choice(["relu()", "tanh()", "sigmoid()", "dropout(0.3)", f"batch_norm({to})"])]
            wide = to
        to = r.randrange(1, 4)
        layers.append(f"dense({wide + (r.random() < 0.03)}, {to})")
        if to > 1 and r.random() < 0.5:
            layers.append("softmax()")
            goal = [[int(k == r.randrange(to)) for k in range(to)] for _ in range(rows)]
            goal = [g if sum(g) == 1 else [1] + [0] * (to - 1) for g in goal]
        elif r.random() < 0.5:
            layers.append("sigmoid()")
            goal = [[r.randrange(2) for _ in range(to)] for _ in range(rows)]
        else:
            goal = [[round(r.uniform(-1, 1), 2) for _ in range(to)] for _ in range(rows)]
        out = [f"x = tensor({self.nested(shape)})", f"y = tensor({goal})", f"m = attempt(sequential([{', '.join(layers)}]))", "print(m)", "if m.ok {", "    m = m.value"]
        out[-1] = "    n = m.value"
        for _ in range(r.randrange(1, 3)):
            option = {"epochs": r.randrange(1, 9), "lr": r.choice([0.01, 0.1, 0.5])}
            text = ", ".join([f'"{k}": {v}' for k, v in option.items()] + r.sample(['"optimizer": "sgd"', f'"batch_size": {r.randrange(1, 5)}', '"shuffle": false'], r.randrange(0, 3)))
            out += [f"    print(attempt(train(n, x, y, {{{text}}})))", "    print(attempt(predict(n, x)))"]
        out += [f'    overwrite_model(n, "{self.seed}.net")', f'    k = load("{self.seed}.net")', f'    print(k == n, k, attempt(predict(k, x)), sum(read_bytes("{self.seed}.net")))', "    print(attempt(accuracy(predict(n, x), y)))", "}"]
        return out


if __name__ == "__main__":
    check_lower.Program = Program
    check_lower.main()
