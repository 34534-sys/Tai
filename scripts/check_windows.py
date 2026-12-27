#!/usr/bin/env python3
"""Random windows driven by window_test, right and wrong, checked as check_lower.py does. macOS with a screen.

usage: check_windows.py TAI [FIRST_SEED [SEEDS]]    with the same TAI_CPU, TAI_GUARD and TAI_ONLY,
       and TAI_WINDOW=headless for the way without AppKit
"""
import os
import random

import check_lower

WORDS = ["", "a", "ไทย ☕", "two\\nlines", 'say \\"x\\"', " ", "open", "OK", "a much longer text " * 3, "\\t"]
VALUES = ["1", "-7", "2.5", "true", "na()", '"x"', '"ไทย"', "f32(1.5)", "1e300", "[1]", '{"a": 1}', "()"][:-1]


class Program:
    any_mistake = True

    def __init__(self, seed):
        r = self.r = random.Random(seed)
        self.lines = []
        cases = r.randrange(1, 4)
        for i in range(cases):
            self.one(i)
        self.text = "\n".join(self.lines) + "\n"

    def word(self):
        return f'"{self.r.choice(WORDS)}"'

    def rows(self, columns):
        r = self.r
        out = []
        for _ in range(r.choice([0, 1, 2, 3, 40])):
            row = {c: r.choice(VALUES[:9]) for c in columns}
            row["id"] = str(r.randrange(100))
            if r.random() < 0.02:
                row[r.choice(list(row))] = r.choice(VALUES)
            if r.random() < 0.02:
                row.pop(r.choice(list(row)))
            out.append("{" + ", ".join(f'"{k}": {v}' for k, v in row.items()) + "}")
        if r.random() < 0.02:
            out.append(r.choice(VALUES))
        return "[" + ", ".join(out) + "]"

    def result(self, columns, chart):
        r = self.r
        parts = []
        if r.random() < 0.7:
            parts.append(f'"message": {self.word()} + event.text')
        if r.random() < 0.4:
            parts.append(f'"text": {self.word()}')
        if r.random() < 0.5 and (columns or r.random() < 0.1):
            parts.append(f'"rows": {self.rows(columns)}')
        if r.random() < 0.5:
            parts.append(f'"state": {r.choice(["[event.state, event.action]", "len(str(event))", self.word(), "event"])}')
        if chart and r.random() < 0.5 or r.random() < 0.02:
            parts.append(f'"chart": chart("{r.choice(["bar", "line"])}", ["ก", "ข"], [{r.randrange(9)}, -2.5], title = {self.word()})')
        if r.random() < 0.04:
            parts.append(r.choice(['"message": 5', '"text": na()', '"rows": 1', '"chart": 3', '"message": 1 / 0', '"text": parse_int(event.text)']))
        # The last of two with one name wins in neither: the language refuses them.
        seen, kept = set(), []
        for p in parts:
            if p.split(":")[0] not in seen:
                seen.add(p.split(":")[0])
                kept.append(p)
        return "{" + ", ".join(kept) + "}"

    def one(self, i):
        r = self.r
        buttons = r.sample(["add", "pick", "ลบ", "OK", "Go on"], r.randrange(1, 5))
        columns = r.sample(["title", "n", "ชื่อ", "x"], r.randrange(0, 4))
        chart = r.random() < 0.4
        typed = r.random() < 0.7
        out = [f"fn h{i}(event: Dict) -> Dict {{" if typed else f"fn h{i}(event) {{", "    print(event)"]
        for b in ["open"] + buttons:
            if r.random() < 0.7:
                out.append(f'    if event.action == "{b}" {{ return {self.result(columns, chart)} }}')
        if r.random() < 0.05:
            out.append(r.choice(["    print(event.nothing)", '    fail("in the handler")', "    print([1][len(event.text)])", f"    print(window_test({{}}, [], h{i}))"]))
        out.append(f"    return {self.result(columns, chart)}" if typed or r.random() < 0.95 else "    return 5")
        out.append("}")
        given = []
        listed = lambda all: "[" + ", ".join(f'"{x}"' for x in all) + "]"
        if r.random() < 0.95 or buttons != ["OK"]:
            given.append(f'"buttons": {listed(buttons)}')
        if columns or r.random() < 0.2:
            given.append(f'"columns": {listed(columns)}')
        if columns and r.random() < 0.3:
            given.append(f'"headers": {listed(["H%d" % k for k in range(len(columns) - (r.random() < 0.1))])}')
        for k in ("title", "label", "placeholder"):
            if r.random() < 0.4:
                given.append(f'"{k}": {self.word() if r.random() < 0.96 else "5"}')
        if chart:
            given.append('"chart": true')
        if r.random() < 0.08:
            given = given[1:] + [r.choice(['"buttons": []', '"buttons": ["a", "a"]', '"buttons": ["a", " "]', '"buttons": ["open"]', '"buttons": 5',
                                           '"buttons": ["a", "b", "c", "d", "e"]', '"buttons": [1]',
                                           # AppKit alone says that these are too wide.
                                           '"buttons": ["' + "wide " * 30 + '", "' + "side " * 30 + '"]' if not os.environ.get("TAI_WINDOW") else '"buttons": [[]]'])]
        events = []
        for _ in range(r.randrange(0, 6)):
            e = [f'"action": "{r.choice(buttons)}"']
            if r.random() < 0.5:
                e.append(f'"text": {self.word()}')
            if columns and r.random() < 0.5:
                e.append(f'"row": {r.choice([0, 0, 0, 1, 1, 2, 39, -1])}')
            if r.random() < 0.04:
                e = [r.choice(['"action": "none"', '"action": 5', '"text": "x"', '"action": "open"', f'{e[0]}, "row": -2', f'{e[0]}, "row": "a"', f'{e[0]}, "text": 1'])]
            events.append("{" + ", ".join(e) + "}")
        if r.random() < 0.02:
            events.append("5")
        call = f'window_test({{{", ".join(given)}}}, [{", ".join(events)}], h{i})'
        self.lines += out
        self.lines.append(r.choice([f"print({call})", f"print(attempt({call}))", f"print(attempt({call}))", f"print(attempt({call}).error)"]))


if __name__ == "__main__":
    check_lower.Program = Program
    check_lower.main()
