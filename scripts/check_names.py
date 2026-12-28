#!/usr/bin/env python3
"""A program's own function or struct may have the name of a built-in one. The code of lib/ must not call it:
for every such name, a program made by Tai answers what `tai run` answers.

usage: check_names.py TAI [NAME...]    TAI_MAKER is the maker without Rust, TAI_CPU as in check_lower.py
"""
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import tempfile

HOME = Path(__file__).resolve().parent.parent
tai, maker = str(Path(sys.argv[1]).resolve()), str(Path(os.environ["TAI_MAKER"]).resolve())
cpu = os.environ.get("TAI_CPU", "arm64")

PARTS = {
    "table": """t = dataframe({"x": [1, 2, 3, 2], "g": ["a", "b", "a", "b"], "y": [0.5, 1.5, 2.5, 3.5]})
print((t |> filter(x > 1)).x)
print(t |> mutate(z = x * 2 + 1) |> arrange("y"))
print(t |> group_by("g") |> summarize(total = sum(x), m = mean(y)))
print(inner_join(t, select(t, ["g", "x"]), "g"))
print(csv_encode([["a", "b,c"], ["1", "2"]]), csv_decode("a,b\\n1,2\\n"))""",
    "chart": """c = chart("bar", ["a", "b", "ค"], [2.0, 5.0, 3.5])
print(svg(c))""",
    "text": """s = "Hello, ภาษาไทย 123"
print(upper(s), lower(s), split(s, " "), trim("  a "), replace(s, "l", "L"), contains(s, "ไทย"))
for w in split(s, "") { print(w) }
print(json_encode({"a": [1, 2.5, "x"], "b": true}), json_decode("{\\"k\\": [1, null]}"))
print(sort([3, 1, 2]), max([1, 5]), min([1, 5]), mean([1.0, 2.0]), str(1.25), parse_int("42"), join(["a", "b"], "-"))
print([1, 2, 3] |> map(fn(x) = x * 2) |> filter(fn(x) = x > 2), 5 / 2, 7 % 3, attempt(1 / 0))""",
    "tensor": """a = tensor([[1.0, 2.0], [3.0, 4.0]])
print(a + a, matmul(a, a), transpose(a), softmax(a), relu(a), shape(a), tensor_sum(a))
print(sigmoid(tanh(a)), tensor_mean(a), flatten(a), reshape(a, [4, 1]))""",
    "page": """fn row(x: String) { return element("li", {"class": "a"}, [x]) }
print(html_page("T", [element("h1", {}, ["ชื่อ <b>"]), row("one")]))
print(json_response(200, {"a": 1}), text_response(200, "x"), form_decode("a=1&b=%E0%B8%81"))
d = db_open(":memory:")
db_execute(d, "create table t (a int, b text)", [])
db_many(d, "insert into t values (?, ?)", [[1, "x"], [2, "ข"]])
print(db_query(d, "select * from t", []), db_frame(d, "select * from t", []))
db_close(d)""",
}
OWN = {
    "one": "fn NAME(a: Int) -> Int { return a * 1000 }\nprint(NAME(3))\n",
    "two": "fn NAME(a: Int, b: Int) -> Int { return a - b }\nprint(NAME(3, 5))\n",
    "three": "fn NAME(a, b, c) { return \"own\" }\nprint(NAME(1, 2, 3))\n",
    "struct": "struct NAME { a: Int, b: Int }\nprint(NAME(1, 2))\n",
}


def names():
    found = set()
    for f in ("reserved", "harmless"):
        found |= set((HOME / f"tests/contract/{f}.txt").read_text().split())
    found |= set(re.findall(r" (\w+):", (HOME / "code/library.tai").read_text().split("library_table() -> String = ")[1].split("\n")[0]))
    # Everything that lib/ calls and does not define itself.
    inside = set()
    for f in (HOME / "lib").glob("*.tai"):
        found |= set(re.findall(r"\b([a-z_][a-z0-9_]*)\(", f.read_text()))
        inside |= set(re.findall(r"^fn (\w+)\(", f.read_text(), re.M))
    return sorted(found - inside - {"fn", "if", "in", "match", "return", "for", "while"})


def answer(command, where):
    o = sp.run(command, cwd=where, capture_output=True, text=True, errors="replace", timeout=60)
    return o.returncode, o.stdout, o.stderr


def one(name, way, parts):
    with tempfile.TemporaryDirectory() as d:
        Path(d, "main.tai").write_bytes((OWN[way].replace("NAME", name) + "\n".join(PARTS[p] for p in parts) + "\n").encode())
        known = answer([tai, "run", "main.tai"], d)
        if "[T" in known[2] and not known[1]:
            return "refused", known[2].split("\n")[0]
        o = sp.run([maker, f"{HOME}/run", cpu, "main.tai", "own"], cwd=d, capture_output=True, text=True)
        if o.returncode:
            return "not made", o.stdout[:300]
        os.chmod(f"{d}/own", 0o755)
        own = answer([f"{d}/own"], d)
        return ("right", "") if own == known else ("wrong", str((known, own))[:600])


def all_of(job):
    """Every part that does not use the name itself, in one program. Each part alone when that is not right."""
    name, way = job
    if one(name, way, [])[0] == "refused":
        return [(name, way, "", "refused", "")]
    parts = [p for p, text in PARTS.items() if not re.search(rf"\b{name}\(", text)]
    how, more = one(name, way, parts)
    if how == "right":
        return [(name, way, " ".join(parts), how, more)]
    apart = [(name, way, p, *one(name, way, [p])) for p in parts]
    return apart if any(x[3] != "right" for x in apart) else [(name, way, "together", how, more)]


def main():
    jobs = [(n, w) for n in sys.argv[2:] or names() for w in OWN]
    seen = {}
    with ThreadPoolExecutor(6) as pool:
        for found in pool.map(all_of, jobs):
            for name, way, part, how, more in found:
                seen[how] = seen.get(how, 0) + 1
                if how in ("wrong", "not made") or how == "refused" and part:
                    print(how, name, way, part, more, flush=True)
    print(", ".join(f"{n} {k}" for k, n in sorted(seen.items())))
    sys.exit(1 if seen.get("wrong", 0) + seen.get("not made", 0) else 0)


if __name__ == "__main__":
    main()
