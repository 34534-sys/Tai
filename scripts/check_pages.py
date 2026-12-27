#!/usr/bin/env python3
"""Random charts, web pages and forms, checked as check_lower.py does.

usage: check_pages.py TAI [FIRST_SEED [SEEDS]]    with the same TAI_CPU, TAI_GUARD and TAI_ONLY
"""
import random

import check_lower

WORDS = ["", "a", "red", "สีแดง", "ก่อนที่", "a long name of something that is wider than most", "ชื่อที่ยาวมากกว่าปกติซึ่งไม่น่าจะพอดีกับที่ที่มีให้ในกราฟนี้เลย",
         "<b>", 'a"b', "it's", "&amp;", "x\ny", "\u0001", "\u007f", "Wim", "1,000", "日本", "😀", "\ufffe"]
TAGS = ["div", "p", "h1", "span", "section", "input", "br", "img", "table", "script", "Div", "my-card", "a b", "", "chart", "ul", "a"]
NAMES = ["id", "class", "href", "src", "action", "title", "onclick", "aria-label", "data-x1", "data-X", "hidden", "checked", "width", "value", ""]


class Program:
    any_mistake = True

    def __init__(self, seed):
        r = self.r = random.Random(seed)
        text = ["struct Node { tag: String, attrs: Dict, children: String }", "struct Point { id: Int, title: String }"]
        for i in range(r.randrange(3, 9)):
            kind = r.randrange(6)
            if kind < 3:
                text.append(f"c{i} = attempt({self.chart()})")
                text.append(f"print(c{i}.error)")
                text.append(f"if c{i}.ok {{ print(svg(c{i}.value)) }}")
            elif kind < 5:
                css = r.choice(["", f"{self.quote(r.choice(['', '/a.css', '#x', '//x', 'a.css', '/a b']))}, "])
                text.append(f"print(attempt(html_page({self.quote(r.choice(WORDS))}, {css}{self.node(r.randrange(1, 5))})))")
            else:
                parts = [r.choice(["a", "b", "%41", "%E0%B8%81", "%ff", "%", "%4", "+", "=", "&", "a=1", "ก", "%0a", "x+y", "%zz"]) for _ in range(r.randrange(0, 9))]
                text.append(f"print(attempt(form_decode({self.quote(''.join(parts))})), attempt({r.choice(['html', 'css'])}_response({r.choice([200, 404, 199, 600, 599])}, \"x\")))")
        self.text = "\n".join(text) + "\n"

    def quote(self, s):
        for a, b in [("\\", "\\\\"), ('"', '\\"'), ("\n", "\\n"), ("\r", "\\r"), ("\t", "\\t")]:
            s = s.replace(a, b)
        return f'"{s}"'

    def number(self, way):
        r = self.r
        if r.random() < self.gaps:
            return "na()"
        x = [lambda: r.randrange(0, 12), lambda: r.randrange(-3000, 90000), lambda: round(r.uniform(-9, 9), r.randrange(1, 4)), lambda: r.uniform(0, 1),
             lambda: r.uniform(-1, 1) * 10 ** r.randrange(-20, 40), lambda: r.uniform(-1, 1) * 10 ** r.randrange(-300, 301), lambda: 10 ** r.randrange(0, 18),
             lambda: 0, lambda: r.uniform(1e6, 1e6 + 1e-3), lambda: r.choice([0.1, 0.2, 0.3, 0.5, 1.5, 2.5]), lambda: r.randrange(2, 50) * 5.0 ** -r.randrange(1, 12)][way]()
        if isinstance(x, float):
            s = repr(x)
            if "e" not in s and "." not in s:
                s += ".0"
            return s.replace("e+", "e")
        return str(x)

    def numbers(self, count):
        way = self.r.randrange(11)
        odd = self.r.random() < 0.02
        all_ = [self.number(way) for _ in range(count)]
        if odd and count:
            all_[self.r.randrange(count)] = self.r.choice(['"x"', "true", "1e301", "[1]"])
        return f"[{', '.join(all_)}]"

    def chart(self):
        r = self.r
        self.gaps = r.choice([0, 0, 0, 0.1, 0.5, 1])
        kind = r.choice(["line", "bar", "scatter", "histogram"] * 8 + ["pie"])
        count = r.choice([0, 1, 2, 3, 5, 8, 12, 19, 21, 30, 31, 60, 150])
        named = r.random() < (0.8 if kind == "bar" else 0.5 if kind == "line" else 0.02)
        few = r.sample(WORDS, r.randrange(1, len(WORDS)))
        x = "[" + ", ".join(self.quote(r.choice(few)) if r.random() < 0.95 else r.choice(["1", "2.50", "true", "na()"]) for _ in range(count)) + "]" if named else self.numbers(count)
        many = lambda: count + (r.random() < 0.02)
        if kind == "histogram" and r.random() < 0.97:
            y = '""'
        elif r.random() < 0.5:
            y = self.numbers(many())
        else:
            y = "{" + ", ".join(f"{self.quote(n)}: {self.numbers(many())}" for n in r.sample(WORDS, r.choice([0, 1, 2, 3, 3, 4, 8, 9]))) + "}"
        titles = [r.choice(["", r.choice(WORDS), "Sales"]) for _ in range(3)]
        extra = "".join(f", {k}={self.quote(t)}" for k, t in zip(["title", "x_title", "y_title"], titles) if t or r.random() < 0.3)
        return f'chart("{kind}", {x}, {y}{extra})' if y != '""' or r.random() < 0.5 else f'chart("{kind}", {x}{extra})'

    def node(self, deep):
        r = self.r
        way = r.randrange(12)
        if deep == 0 or way == 0:
            return r.choice([self.quote(r.choice(WORDS)), str(r.randrange(99)), "2.50", "true", "na()", "[]", '""', "{\"tag\": \"p\"}", "Point(1, \"x\")", "Node(\"p\", {}, \"y\")"])
        if way < 4:
            return "[" + ", ".join(self.node(deep - 1) for _ in range(r.randrange(0, 4))) + "]"
        if way == 4:
            return self.chart()
        tag = r.choice(TAGS[:9] if r.random() < 0.9 else TAGS)
        inside = '""' if tag in ("input", "br", "img") and r.random() < 0.9 else self.node(deep - 1)
        if way == 5:
            css = r.choice(["", '"/x.css", ', '"", ', '"x", '])
            return f'component("{r.choice(["my-card", "tai-1", "card", "My-card", "-x"])}", {css}{inside})'
        if way == 6:
            return f"element({self.quote(tag)}, {inside})"
        some = r.sample(NAMES[:5] + NAMES[7:9] + NAMES[10:14] if r.random() < 0.9 else NAMES, r.randrange(0, 4))
        links = ['"/a"', '"#b"', '"/a&b"', '"//c"']
        plain = lambda: [self.quote("/" + str(r.randrange(9))), self.quote(r.choice(WORDS)), "true", "false", "7", "1.50", "na()"]
        attrs = ", ".join(f"{self.quote(n)}: {r.choice(links if n in ('href', 'src', 'action') else plain())}" for n in some)
        return f"element({self.quote(tag)}, {'Point(3, ' + self.quote(r.choice(WORDS)) + ')' if r.random() < 0.1 else '{' + attrs + '}'}, {inside})"


if __name__ == "__main__":
    check_lower.Program = Program
    check_lower.main()
