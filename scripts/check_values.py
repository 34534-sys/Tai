#!/usr/bin/env python3
"""Random programs with Array, Dict, struct, enum and values of unknown type, checked as check_lower.py does.

usage: check_values.py TAI [FIRST_SEED [SEEDS]]    with the same TAI_CPU, TAI_GUARD and TAI_ONLY
"""
import random

import check_lower

HEAD = """struct P { x: Int, y: Float64, ok: Bool }
struct Q { name: String, p: P, all: Array }
enum E { A, B(v: Int), C(t: String, more: Array<Int>) }
fn same(v) { return v }
fn loose(v, n: Int) { return [v, 1, "a", [2]][n] }
fn add(a, b) { return a + b }
fn total(all) {
    var s = 0
    for x in all { s = s + x }
    return s
}
fn move(p: P, n: Int) -> P = P(p.x + n, p.y * 0.5, !p.ok)
fn grow(all: Array<Int>, n: Int) -> Array<Int> {
    var out = all
    for i in 0..n { out = push(out, i * n) }
    return out
}
fn tell(e: E) -> String {
    match e {
        A { return "a" }
        B(v) { return "b" + str(v) }
        C(t, more) { return t + str(more) }
    }
}
fn twice(h: fn, x) { return h(h(x)) }
fn once(h, x) { return h(x) }
fn both(h, x, y) { return h(x, y) }
fn join_on(k) { return fn(x) = [x, k] }
fn must(v, n: Int) {
    if len(str(v)) % 5 == n { return fail("no " + str(v)) }
    return v
}
"""
# What a variable holds. "any" may be everything.
KINDS = ["Int", "Float64", "Float32", "Array<Float32>", "Bool", "String", "P", "Q", "E", "Array<Int>", "Array<Float64>", "Array<Bool>",
         "Array<String>", "Array<P>", "Array", "Dict<Int>", "Dict", "any"]
# Functions of one value and of two.
ONE = ["same", "f32", "upper", "len", "str", "tell", "total", "B", "trim", "keys", "sort", "max", "int", "abs", "hex", "parse_hex", "mean", "median", "sd", "summary", "zscore"]
TWO = ["add", "add", "contains", "has", "push", "split", "max", "move", "grow", "hex", "fixed", "quantile", "lm", "cor", "predict", "column", "dot", "vadd"]


class Program:
    # Its mistakes of kinds are found by the checker or when it runs.
    any_mistake = True

    def __init__(self, seed):
        self.r = random.Random(seed)
        # Some programs use a wrong kind here and there, and stop with a mistake.
        self.wild = 0.02 if seed % 3 == 0 else 0
        self.names = {}
        self.count = 0
        # Half of them fail at any place and go on, which is where memory is lost most easily.
        self.fails = 0.05 if seed % 2 else 0
        self.works = 0
        self.text = HEAD
        for i in range(3 if self.fails else 0):
            self.names = {"a": ("any", False), "b": ("Array<String>", False), "c": ("Dict", False)}
            body = self.inner(0)
            self.text += f"fn work{i}(a, b: Array<String>, c: Dict) {{\n" + "\n".join(body) + f"\n    return {self.value(self.r.choice(KINDS))}\n}}\n"
            self.works = i + 1
        self.names = {}
        self.text += "\n".join(self.block(0, 14)) + "\n"
        for n in self.names:
            self.text += f"print({n})\n"

    def pick(self, *all):
        return self.r.choice(all)

    def known(self, kind):
        return [n for n, (k, _) in self.names.items() if k == kind]

    def value(self, kind, deep=0):
        r = self.r
        if r.random() < self.wild:
            kind = r.choice(KINDS)
        if deep < 4 and r.random() < self.fails:
            return f"must({self.value(kind, deep + 1)}, {r.randrange(5)})"
        if deep < 4 and r.random() < self.fails * 2:
            # Of a kind that only shows when it runs, and now and then the wrong one.
            return f"loose({self.value(kind, deep + 1)}, {r.choice([0, 0, 0, 0, 0, 0, 0, 1, 2, 3])})"
        if r.random() < 0.45 and self.known(kind):
            return r.choice(self.known(kind))
        if deep > 2:
            simple = {"Int": "4", "Float64": "2.5", "Float32": "f32(0.1)", "Bool": "true", "String": '"s"', "P": "P(1, 1.0, true)", "E": "B(3)",
                      "Q": 'Q("q", P(2, 2.0, false), [])', "Dict": '{"a": 1}', "Dict<Int>": '{"a": 1}', "any": "same(7)"}
            return simple.get(kind) or {"Array": '[1, "m"]'}.get(kind) or \
                {"Int": "[5, 6]", "Float64": "[0.5]", "Float32": "[f32(0.7)]", "Bool": "[true]", "String": '["t"]', "P": "[P(3, 3.0, true)]"}[kind[6:-1]]
        v = lambda k: self.value(k, deep + 1)
        if r.random() < 0.12:
            made = self.called(kind, v)
            if made:
                return made
        some = lambda k: "[" + ", ".join(v(k) for _ in range(r.randrange(1, 5))) + "]"
        if kind == "Int":
            return self.pick(str(r.randrange(-9, 99)), f"len({v(self.pick('Array', 'Array<Int>', 'Dict', 'String'))})", f"{v('P')}.x",
                             f"{v('Array<Int>')}[0]", f"({v('Int')} {self.pick('+', '-', '*')} {v('Int')}) % 1000", f"total({v('Array<Int>')}) % 1000",
                             f"parse_int(str({v('Int')}))", f"len(split({v('String')}, {v('String')}))")
        if kind == "Float64":
            return self.pick(f"{r.randrange(99)}.5", f"{v('P')}.y", f"{v('Array<Float64>')}[0]", f"{v('Float64')} * 0.5", f"f64({v('Int')})", f"parse_float(str({v('Float64')}))")
        if kind == "Float32":
            return self.pick(f"f32({v('Float64')})", f"f32({v('Int')})", f"f32({v('any')})", f"{v('Array<Float32>')}[0]", f"({v(kind)} {self.pick(*'+-*/%')} {v(self.pick(kind, 'Int'))})", f"f32(1e{r.randrange(-50, 45)})")
        if kind == "Bool":
            k = r.choice(KINDS)
            return self.pick("true", "false", f"{v('P')}.ok", f"{v(k)} == {v(k)}", f"{v('Int')} < {v('Int')}", f"!{v('Bool')}",
                             f'has({v("Dict")}, {v("String")})', f"contains({v('Array<Int>')}, {v('Int')})", f"{v('any')} == {v('any')}")
        if kind == "String":
            return self.pick('"a"', '"ก"', f"str({v(r.choice(KINDS))})", f"tell({v('E')})", f'"x" + {v("String")}', f"{v('Q')}.name", f"{v('Array<String>')}[0]",
                             f"{self.pick('trim', 'upper', 'lower')}({v('String')})", f"join({v('Array<String>')}, {v('String')})",
                             f'replace({v("String")}, "a", {v("String")})', f"from_codes(codes({v('String')}))", f"from_bytes(to_bytes({v('String')}))",
                             self.pick('" ab é "', '"Σaß, b"', '"12"', '"-3.5e2 "'))
        if kind == "P":
            return self.pick(f"P({v('Int')}, {v('Float64')}, {v('Bool')})", f"move({v('P')}, {v('Int')})", f"{v('Q')}.p", f"{v('Array<P>')}[0]")
        if kind == "Q":
            return f"Q({v('String')}, {v('P')}, {v(self.pick('Array', 'Array<Int>', 'Array<P>'))})"
        if kind == "E":
            return self.pick("A", f"B({v('Int')})", f"C({v('String')}, {v('Array<Int>')})")
        if kind == "Array":
            return self.pick("[" + ", ".join(v(r.choice(KINDS)) for _ in range(r.randrange(1, 5))) + "]", f"values({v('Dict')})",
                             f"push({v('Array<Int>')}, {v('String')})", f"{v('Q')}.all", f"[{v('Array<Int>')}, {v('Array')}]", "[]")
        if kind.startswith("Array"):
            inner = kind[6:-1]
            more = [f"grow({v(kind)}, {r.randrange(4)})", f"codes({v('String')})", f"to_bytes({v('String')})"] if inner == "Int" else [f"keys({v('Dict')})", f"split({v('String')}, {v('String')})", f'split({v("String")}, "a")'] if inner == "String" else []
            return self.pick(some(inner), some(inner), f"push({v(kind)}, {v(inner)})", f"set_at({v(kind)}, 0, {v(inner)})", f"slice({some(inner)}, 0, 1)", *more)
        if kind.startswith("Dict"):
            inner = "Int" if kind == "Dict<Int>" else None
            return self.pick("{" + ", ".join(f'"{k}": {v(inner or r.choice(KINDS))}' for k in r.sample("abcdefghij", r.randrange(1, 10))) + "}",
                             f"put({v(kind)}, {v('String')}, {v(inner or r.choice(KINDS))})")
        k = r.choice(KINDS[:-1])
        return self.pick(f"same({v(k)})", f"same({v(k)})", f"{v('Array')}[0]", f"add({v('Int')}, {v(self.pick('Int', 'Float64'))})", f"add({v('String')}, {v('String')})")

    def called(self, kind, v):
        """The same kind, by way of a function as a value."""
        r = self.r
        any = lambda: v(r.choice(KINDS))
        if kind == "any":
            one = self.pick(r.choice(ONE), f"join_on({any()})", f"fn(x) = [x, {any()}]", f"fn(x) = x == {any()}")
            two = self.pick(r.choice(TWO), "fn(a, b) = [b, a]", f"fn(a, b) = {any()}")
            return self.pick(f"once({one}, {any()})", f"once({one}, {any()})", f"twice({one}, {any()})", f"both({two}, {any()}, {any()})", f"once({two}, {any()})",
                             f"reduce({v('Array')}, {any()}, {two})", f"{self.pick('max', 'min')}({v('Array')})", f"{self.pick('max', 'min')}({any()}, {any()})")
        if kind == "Array":
            one = self.pick(r.choice(ONE), f"join_on({any()})", f"fn(x) = [x, {any()}]")
            return self.pick(f"map({v('Array')}, {one})", f"map({v('Array<Int>')}, fn(x) = x + {v('Int')} % 100)", f"map({v('Array<String>')}, upper)",
                             f"map({v('Array<P>')}, fn(p) = p.x)", f"filter({v('Array')}, fn(x) = x == {any()})", f"sort_by({v('Array')}, str)",
                             f"sort_by({v('Array')}, {one})", f"sort({v('Array')})", f"[{one}, {one}]")
        if kind == "Array<Int>":
            return self.pick(f"filter({v(kind)}, fn(x) = x > {v('Int')})", f"sort({v(kind)})", f"sort_by({v(kind)}, fn(x) = 0 - x)", f"map({v('Array<String>')}, len)")
        if kind == "String":
            return self.pick(f"fixed({v('Float64')}, {v('Int')} % 16)", f"fixed({v('Int')}, 2)", f"hex({v('Int')})", f"hex({v('Int')}, {r.randrange(1, 17)})")
        if kind == "Dict":
            return self.pick(f"summary({v('Array<Float64>')})", f"lm({v('Array<Float64>')}, {v('Array<Int>')})", f"summary({v('Array')})")
        if kind == "Array<String>" and r.random() < 0.4:
            return f'sort({v(kind)}, order = "thai")'
        if kind == "Array<Float64>" and r.random() < 0.4:
            return self.pick(f"zscore({v('Array<Int>')})", f"vadd({v(kind)}, {v(kind)})", f"map([{v(kind)}], fn(x) = dot(x, x))")
        if kind in ("Array<String>", "Array<Float64>", "Array<Bool>"):
            return f"sort({v(kind)})"
        if kind == "Int":
            return self.pick(f"max({v('Array<Int>')})", f"parse_hex({v('String')})", f"parse_hex(hex({v('Int')}))", f"reduce({v('Array<Int>')}, {v('Int')}, fn(a, b) = (a + b) % 1000)", f"min({v('Int')}, {v('Int')})")
        if kind == "Float64":
            return self.pick(f"sum({v('Array<Float64>')})", f"sum({v('Array<Int>')})", f"mean({v('Array<Float64>')})", f"sd({v('Array<Int>')})",
                             f"quantile({v('Array<Float64>')}, 0.3)", f"cor({v('Array<Int>')}, {v('Array<Float64>')})", f"dot({v('Array<Float64>')}, {v('Array<Int>')})", f"predict({v('Dict')}, {v('Float64')})")
        return ""

    def block(self, deep, size):
        out = []
        for _ in range(self.r.randrange(size // 2, size)):
            out += self.step(deep)
        return out

    def inner(self, deep, more=None):
        old = dict(self.names)
        self.names.update(more or {})
        out = ["    " + x for x in self.block(deep + 1, 5)]
        self.names = old
        return out

    def step(self, deep):
        r = self.r
        if self.fails and r.random() < 0.4:
            what = self.value(r.choice(KINDS))
            if self.works and r.random() < 0.6:
                what = f"work{r.randrange(self.works)}({self.value('any')}, {self.value('Array<String>')}, {self.value('Dict')})"
            if r.random() < 0.3:
                self.count += 1
                self.names[f"v{self.count}"] = ("Dict", False)
                return [f"v{self.count} = attempt({what})"]
            return [f"print(attempt({what}))"]
        way = r.random()
        moving = [n for n, (_, c) in self.names.items() if c]
        if way < 0.3 or not moving:
            self.count += 1
            n, kind = f"v{self.count}", r.choice(KINDS)
            changes = r.random() < 0.7
            # Without a type a variable takes the kind of its first value, and an Array or Dict then takes everything.
            told = kind != "any" and r.random() < 0.5
            line = ("var " if changes else "") + n + (f": {kind}" if told else "") + " = "
            if changes and not told and r.random() < 0.4 and kind[:4] in ("Arra", "Dict"):
                line += "[]" if kind[0] == "A" else "{}"
                self.names[n] = (kind.split("<")[0] if r.random() < 0.3 else kind + "?", True)
                return [line]
            out = line + self.value(kind)
            self.names[n] = (kind, changes)
            return [out]
        if way < 0.8:
            n = r.choice(moving)
            kind = self.names[n][0].rstrip("?")
            inner = kind.split("<")[1][:-1] if "<" in kind else r.choice(KINDS)
            if kind.startswith("Array") and r.random() < 0.8:
                v = self.value(inner)
                return [self.pick(f"{n} = push({n}, {v})", f"{n} = push({n}, {v})", f"if len({n}) > 0 {{ {n}[len({n}) - 1] = {v} }}",
                                  f"if len({n}) > 1 {{ {n} = set_at({n}, 1, {n}[0]) }}")]
            if kind.startswith("Dict") and r.random() < 0.8:
                return [self.pick(f'{n}["{r.choice("abcdefghijklmnop")}"] = {self.value(inner)}', f"{n} = put({n}, {self.value('String')}, {self.value(inner)})")]
            if self.names[n][0].endswith("?") and r.random() < 0.7:
                return [f"print(len({n}))"]
            return [f"{n} = {self.value(kind)}"]
        if way < 0.87 or deep > 1:
            return [f"print({self.value(r.choice(KINDS))}, {self.value(r.choice(KINDS))})"]
        if way < 0.92:
            other = ["} else {"] + self.inner(deep) if r.random() < 0.5 else []
            return [f"if {self.value('Bool')} {{"] + self.inner(deep) + other + ["}"]
        self.count += 1
        n = f"v{self.count}"
        if way < 0.95:
            return [f"for {n} in 0..{r.randrange(5)} {{"] + self.inner(deep, {n: ("Int", False)}) + ["}"]
        if way < 0.98:
            kind = r.choice([k for k in KINDS if k.startswith("Array")])
            inner = kind[6:-1] if "<" in kind else "any"
            return [f"for {n} in {self.value(kind)} {{"] + self.inner(deep, {n: (inner, False)}) + ["}"]
        return [f"for {n}, {n}x in {self.value(self.pick('Dict', 'Array'))} {{"] + self.inner(deep, {n: ("any", False), n + "x": ("any", False)}) + ["}"]


if __name__ == "__main__":
    check_lower.Program = Program
    check_lower.main()
