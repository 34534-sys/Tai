#!/usr/bin/env python3
"""Random CSV files, some of them large, and what programs do with the tables, checked as check_lower.py does.

usage: check_frames.py TAI [FIRST_SEED [SEEDS]]    with the same TAI_CPU, TAI_GUARD and TAI_ONLY
"""
import random

import check_lower

HEAD = """fn at_most(xs: Array, n: Int) -> Array {
    if len(xs) <= n { return xs }
    return slice(xs, len(xs) - n, len(xs))
}
fn repeated(text: String, times: Int) -> String {
    var out = text
    for i in 0..times { out = out + out }
    return out
}
fn see(t: DataFrame, file: String) {
    print(nrow(t), names(t), t |> head(4))
    for n in names(t) {
        c = t[n]
        print(n, at_most(c, 6), attempt(sum(c)), attempt(max(c)), is_na(c == c), attempt(json_encode(at_most(c, 3))))
        print(nrow(t |> drop_na(NAME)), 1)
    }
}
"""
CELLS = {
    "int": lambda r: str(r.randrange(-50, 5000)),
    "big": lambda r: str(r.choice([r.randrange(-(1 << 63), 1 << 63), r.randrange(10**17, 10**18), (1 << 63) - 1, -(1 << 63) + 1])),
    "real": lambda r: f"{r.uniform(-9, 9999):.{r.randrange(1, 5)}f}",
    "long": lambda r: repr(r.uniform(-1, 1) * 10 ** r.randrange(-12, 25)),
    "deep": lambda r: repr(r.uniform(-1, 1) * r.choice([1, 1, 100, 1e6])),
    "word": lambda r: r.choice(["red", "green", "น้ำเงิน", "x", "", "NA", "a long word of a category that has more than eight bytes"]),
    "own": lambda r: "id" + str(r.randrange(10**9)),
    "quoted": lambda r: r.choice(['"a,b"', '"he said ""no"""', '"two\nlines"', '""', '"7"', '"x"', "plain"]),
    "gaps": lambda r: r.choice(["", "NA", str(r.randrange(99)), str(r.randrange(99))]),
    "realgaps": lambda r: r.choice(["", "NA", f"{r.random():.3f}", "2"]),
    "none": lambda r: r.choice(["", "NA", ""]),
    "code": lambda r: f"{r.randrange(1000):03d}",
    "bool": lambda r: r.choice(["true", "false"]),
}
ODD = ["", "NA", "-0", "-0.0", "+5", " 7 ", "1e3", "1E-7", ".5", "5.", "1_0", "inf", "nan", "0x10", "-", "99999999999999999999", "-9223372036854775808",
       "0.1234567890123456789", "007", "x", "ก", '"q"', '"1"', '"a""b"', 'a"b', '"a"b', "1\r2", "1,2", "\u00a03", "\ufeff4", '"\n"', "1e999", "x" * 140, '"']


class Program:
    any_mistake = True

    def __init__(self, seed):
        r = self.r = random.Random(seed)
        self.names = r.sample(["a", "b c", "ชื่อ", "d,e", "f", 'g"h'], r.randrange(1, 6))
        self.kinds = [r.choice(list(CELLS)) for _ in self.names]
        file = f"p{seed}.csv"
        end = r.choice(["\n", "\n", "\r\n"])
        field = lambda n: '"' + n.replace('"', '""') + '"' if any(c in n for c in ',"') else n
        wild = r.choice([0, 0, 0.002, 0.02, 0.2])
        # Now and then all of the file is large enough for several cores.
        large = r.random() < 0.25
        text = [f'var text = {self.quote(",".join(map(field, self.names)) + end)}']
        for _ in range(r.randrange(1, 5)):
            rows = "".join(self.row(end, wild) for _ in range(r.choice([1, 3, 40])))
            text.append(f"text += repeated({self.quote(rows)}, {r.randrange(8, 13) if large else r.randrange(0, 4)})")
        if r.random() < 0.2:
            text.append(f"text += {self.quote(self.row('', wild))}")
        text.append(f'overwrite_text("{file}", text)')
        if r.random() < 0.05:
            text = [f'overwrite_bytes("{file}", {list(self.row(end, 0).encode() + bytes([r.choice([0xff, 0xc3, 0xe0]), 10]) + b"1" * r.randrange(4))})']
        how = f'read_csv("{file}")'
        if r.random() < 0.4:
            some = r.sample(self.names, r.randrange(1, len(self.names) + 1)) + (["zz"] if r.random() < 0.05 else [])
            types = ", ".join(f"{self.quote(n)}: \"{self.type_for(n)}\"" for n in some)
            how = f'read_csv_as("{file}", {{{types}}})'
        steps = [f'read = attempt({how})', "print(read.error)", "if read.ok {", "    t: DataFrame = read.value", f"    other: DataFrame = t |> head({r.choice([3, 40, 9000])})", f'    see(t, "{file}")']
        for i in range(r.randrange(1, 6)):
            steps.append(f"    tried{i} = attempt({self.steps()})")
            steps.append(f"    print(tried{i}.error)")
            steps.append(f'    if tried{i}.ok {{ see(tried{i}.value, "{file}") }}')
        for i in range(r.randrange(0, 3)):
            steps.append(f"    summed{i} = attempt({self.summary(self.steps())})")
            steps.append(f"    print(summed{i})")
            steps.append(f'    if summed{i}.ok {{ see(summed{i}.value, "{file}") }}')
        # A scan reads the file again, part by part.
        for i in range(r.randrange(0, 3)):
            scan = how.replace("read_csv", "scan_csv")
            steps.append(f"    print(attempt({self.summary(self.steps(scan, True))}))")
        steps += [f'    overwrite_csv(t, "o{file}")', f'    back = attempt(read_csv("o{file}"))', f'    text2 = read_text("o{file}")', "    print(back.error, len(text2), slice(text2, 0, min(len(text2), 300)))",
                  "    if back.ok { print(back.value == t, nrow(back.value)) }", "}", f'overwrite_text("{file}", "")', f'overwrite_text("o{file}", "")']
        head = HEAD.replace("        print(nrow(t |> drop_na(NAME)), 1)\n", "")
        self.text = head + "\n".join(text + steps) + "\n"

    def quote(self, s):
        for a, b in [("\\", "\\\\"), ('"', '\\"'), ("\n", "\\n"), ("\r", "\\r"), ("\t", "\\t")]:
            s = s.replace(a, b)
        return f'"{s}"'

    def type_for(self, n):
        r = self.r
        kind = dict(zip(self.names, self.kinds)).get(n, "int")
        if r.random() < 0.15:
            return r.choice(["Int", "Float64", "String", "Int?", "Float64?", "String?", "Text"])
        return {"int": "Int", "big": "Int", "real": "Float64", "long": "Float64", "deep": "Float64", "gaps": "Int?", "realgaps": "Float64?"}.get(kind, r.choice(["String", "String?"]))

    def row(self, end, wild):
        r = self.r
        cells = [r.choice(ODD) if r.random() < wild else CELLS[k](r) for k in self.kinds]
        if r.random() < wild / 20:
            cells = cells[1:] if r.random() < 0.5 else cells + ["1"]
        return ",".join(cells) + end

    def value(self):
        r = self.r
        return r.choice([str(r.randrange(-60, 3000)), f"{r.uniform(-9, 5000):.2f}", "0", "0.5", '"red"', '"x"', '""', '"id5"', "true", '"น้ำเงิน"', "na()"])

    def number(self, deep):
        r = self.r
        if deep == 0 or r.random() < 0.3:
            n = self.quote(r.choice(self.names + ["new"]))
            return r.choice([f'["column", {n}]', f'["column", {n}]', f'["value", {self.value()}]', f'["value", {r.randrange(-3, 9)}]', f'["either", {n}, 2]'])
        return f'["{r.choice("+-*/%")}", {self.number(deep - 1)}, {self.number(deep - 1)}]'

    def condition(self, deep):
        r = self.r
        way = r.randrange(7) if deep else 0
        if way < 3:
            return f'["{r.choice(["<", "<=", "==", ">=", ">", "!="])}", {self.number(max(deep - 1, 0))}, {self.number(max(deep - 1, 0))}]'
        if way == 3:
            return f'["!", {self.condition(deep - 1)}]'
        if way == 4:
            return f'["is_na", {self.number(deep - 1)}]'
        return f'["{r.choice(["&&", "||"])}", {self.condition(deep - 1)}, {self.condition(deep - 1)}]'

    def summary(self, table):
        r = self.r
        if r.random() < 0.8:
            some = [self.quote(n) for n in r.sample(self.names, r.randrange(1, min(3, len(self.names)) + 1))]
            table = f"group_by({table}, {some[0] if len(some) == 1 else '[' + ', '.join(some) + ']'})"
            if r.random() < 0.3:
                table = f"filter({table}, {self.condition(1)})"
        wanted = [f'["r{i}", "{r.choice(["count", "sum", "mean", "min", "max", "sum"])}", {self.quote(r.choice(self.names))}]' for i in range(r.randrange(1, 5))]
        return f"summarize({table}, [{', '.join(wanted)}])"

    def steps(self, start="t", scan=False):
        r = self.r
        out = start
        for _ in range(r.randrange(0 if scan else 1, 4)):
            n = r.choice(self.names)
            q = self.quote(n)
            more = r.choice(self.names)
            keys = q if r.random() < 0.7 else f"[{q}, {self.quote(more)}]"
            later = [
                f"filter({out}, {self.condition(r.randrange(1, 4))})", f"filter({out}, {self.condition(2)})",
                f'mutate({out}, "{r.choice(["new", "new", self.names[0]]) if self.names[0].isalpha() else "new"}", {r.choice([self.number, self.condition])(r.randrange(1, 4))})',
                f'mutate({out}, "new", {q}, "{r.choice("+-*/%")}", {r.choice([self.quote(more), self.value(), "2"])})',
                f"{r.choice(['inner', 'left', 'semi', 'anti'])}_join({out}, {'head(t, 50)' if r.random() < 0.6 else 'other'}, {keys})"]
            if scan:
                later += [f"drop_na({out}, {q})", f"fill_na({out}, {q}, {self.value()})", f"select({out}, [{q}, {self.quote(more)}])", f"drop_na({out}, {q})"]
                out = r.choice(later)
                continue
            if r.random() < 0.5:
                out = r.choice(later)
                continue
            out = r.choice([
                f"filter({out}, {q}, \"{r.choice(['<', '<=', '==', '>=', '>', '!='])}\", {self.value()})",
                f"filter({out}, {q}, \"{r.choice(['<', '<=', '==', '>=', '>', '!='])}\", {self.value()})",
                f"arrange({out}, {q})", f"arrange({out}, [[{q}], {self.quote(more)}])", f'arrange({out}, [{q}, ["", "thai"]])',
                f"drop_na({out}, {q})", f"fill_na({out}, {q}, {self.value()})", f"head({out}, {r.randrange(9000)})", f"select({out}, [{q}])", f"select({out}, [{q}, {self.quote(more)}])"])
        return out


if __name__ == "__main__":
    check_lower.Program = Program
    check_lower.main()
