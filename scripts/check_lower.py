#!/usr/bin/env python3
"""Random programs: what `tai run` does, and what the program does that the runner in Tai makes.

usage: check_lower.py TAI [FIRST_SEED [SEEDS]]    TAI_ONLY=dir keeps the programs there
       TAI_CPU=x86_64 makes them for that CPU, which needs Rosetta, and linux-arm64, linux-x86_64 or
       windows-x86_64 makes files for that system, for which tests/load.c does what it does.
       On a real Linux or Windows with its own TAI_CPU the files start by themselves
       TAI_GUARD=1 stops at every use of memory that is not theirs, and at memory not given back
"""
import concurrent.futures
import os
import pathlib
import random
import shutil
import subprocess
import sys
import tempfile

import limited

HERE = pathlib.Path(__file__).resolve().parent.parent
INTS = [0, 1, 2, 3, 7, 10, 63, 64, 255, 4096, 65535, 2147483647, 4294967296, 4611686018427387904, 9223372036854775807]
REALS = ["0.0", "0.5", "1.0", "1.5", "2.0", "0.1", "3.14159", "1000000.0", "123456789.125", "1.0e19", "9.3e18", "1e-300", "1e300"]

# With TAI_METAL=1 the GPU does every product of tensors. Both use the same library for it.
BEFORE, AFTER = ("set_device(\"metal\"); ", "print(last_backend())\n") if os.environ.get("TAI_METAL") else ("", "")
WORDS = ['""', '"a"', '"ab"', '"สวัสดี"', '"12345678"', '"a longer text than eight"']
CPU = os.environ.get("TAI_CPU", "arm64")
# The maker as a program of its own (scripts/check_self.sh with KEEP) is ten times as fast.
MAKER = os.environ.get("TAI_MAKER")


# The files are for the system that this runs on, which is not a Mac.
REAL = {"linux": "linux-", "win32": "windows-"}.get(sys.platform, "none") in CPU


def loader(where):
    """tests/load.c, which starts a file of any system."""
    load = str(where / "load")
    subprocess.run(["clang", "-w", "-O1", "-arch", CPU.split("-")[-1], "-o", load, str(HERE / "tests" / "load.c")], check=True)
    return load


def starts(where):
    """What comes before the name of a file made for this CPU, to start it on this Mac."""
    return [loader(where)] if "-" in CPU and not REAL else []


def MAKE(tai):
    return [os.path.abspath(MAKER)] if MAKER else [tai, "run", "maker/build_with_tai.tai"]



class Program:
    any_mistake = False

    def __init__(self, seed):
        self.r = random.Random(seed)
        # Most programs hold small numbers, or they would all stop at their first lines.
        self.calm = seed % 4 != 0
        self.functions = []
        self.count = 0
        lines = []
        for i in range(self.r.randrange(1, 6)):
            lines += self.function(i)
        self.now = None
        names = {}
        body = self.block(names, 0, 8, False)
        lines += body
        for n, (t, _) in names.items():
            lines.append(f"print({n})")
        self.text = "\n".join(lines) + "\n"

    def new(self):
        self.count += 1
        return f"v{self.count}"

    def function(self, i):
        r = self.r
        types = [r.choice(["Int", "Int", "Float64", "Bool", "String"]) for _ in range(r.randrange(0, 5))]
        result = r.choice(["Int", "Int", "Float64", "Bool", "String", "Unit"])
        names = {self.new(): (t, False) for t in types}
        head = ", ".join(f"{n}: {t}" for n, (t, _) in names.items())
        self.now = result
        # calls only those before it, or itself while a number gets smaller
        body = self.block(names, 1, 5, False)
        lines = [f"fn f{i}({head}) -> {result} {{"]
        if types and types[0] == "Int" and result != "Unit" and r.random() < 0.4:
            first = next(iter(names))
            self.functions.append((f"f{i}", types, result))
            lines.append(f"    if {first} > 0 && {first} < 50 {{ return {self.again(i, first, names, types)} }}")
        else:
            self.functions.append((f"f{i}", types, result))
            lines.append(f"    print({i})")
        lines += ["    " + x for x in body]
        lines += [f"    return {self.value(names, result, 2)}"] if result != "Unit" else []
        return lines + ["}"]

    def again(self, i, first, names, types):
        own = {n: x for n, x in list(names.items())[: len(types)]}
        rest = [self.value(own, t, 0) for t in types[1:]]
        return f"f{i}({', '.join([first + ' - 1'] + rest)})"

    def block(self, names, depth, most, loops):
        r = self.r
        out = []
        for _ in range(r.randrange(1, most)):
            out += self.step(names, depth, loops)
        return out

    def inner(self, names, depth, loops):
        return ["    " + x for x in self.block(dict(names), depth + 1, 4, loops)]

    def step(self, names, depth, loops):
        r = self.r
        kind = r.random()
        free = [n for n, (_, c) in names.items() if c]
        if kind < 0.3 or not names:
            t = r.choice(["Int", "Int", "Float64", "Bool", "String"])
            changes = r.random() < 0.6
            given = f" = {self.value(names, t, 3)}"
            shadow = r.random() < 0.1 and changes and depth > 1 and names
            n = r.choice(list(names)) if shadow and not getattr(self, "shadowed", {}).get(depth) else self.new()
            if n in names:
                n = self.new()
            names[n] = (t, changes)
            return [('var ' if changes else '') + n + given]
        if kind < 0.55 and free:
            n = r.choice(free)
            t = names[n][0]
            if t == "String" and r.random() < 0.6:
                return [f"{n} {r.choice(['=', '+='])} {n + ' + ' if r.random() < 0.3 else ''}{self.value(names, t, 1)}"]
            if t in ("Int", "Float64") and r.random() < 0.4:
                return [f"{n} {r.choice(['+=', '-=', '*='])} {self.value(names, t, 1)}"]
            return [f"{n} = {self.value(names, t, 3)}"]
        if kind < 0.65:
            return [f"print({', '.join(self.value(names, r.choice(['Int', 'Float64', 'Bool', 'String']), 2) for _ in range(r.randrange(0, 4)))})"]
        if kind < 0.76 and loops:
            return [f"if {self.value(names, 'Bool', 3)} {{ {r.choice(['break', 'continue'])} }}"]
        if kind < 0.78 and self.now:
            back = "()" if self.now == "Unit" else self.value(names, self.now, 1)
            if back != "()":
                return [f"if {self.value(names, 'Bool', 2)} {{ return {back} }}"]
        if depth > 3:
            return [f"print({self.value(names, 'Int', 1)})"]
        if kind < 0.86:
            out = [f"if {self.value(names, 'Bool', 3)} {{"] + self.inner(names, depth, loops)
            if r.random() < 0.6:
                out += ["} else {"] + self.inner(names, depth, loops)
            return out + ["}"]
        if kind < 0.95:
            n = self.new()
            first = r.randrange(-3, 5)
            own = dict(names)
            own[n] = ("Int", False)
            end = r.randrange(0, 12) if r.random() < 0.7 else f"{first} + {self.value(names, 'Int', 0)} % 7"
            return [f"for {n} in {first}..{end} {{"] + self.inner(own, depth, True) + ["}"]
        n = self.new()
        return [f"var {n} = {r.randrange(1, 9)}", f"while {n} > 0 && {self.value(names, 'Bool', 1)} {{", f"    {n} -= 1"] + self.inner(names, depth, True) + ["}"]

    def value(self, names, t, deep):
        r = self.r
        have = [n for n, (k, _) in names.items() if k == t]
        if have and r.random() < (0.45 if deep else 0.8):
            return r.choice(have)
        if deep == 0 or r.random() < 0.2:
            if t == "Int":
                n = r.choice(INTS) if r.random() < (0.01 if self.calm else 0.3) else r.randrange(0, 20)
                return f"(-{n})" if r.random() < 0.3 else str(n)
            if t == "Float64":
                return r.choice(REALS[:8] if self.calm else REALS)
            if t == "String":
                return r.choice(WORDS)
            return r.choice(["true", "false"])
        d = deep - 1
        calls = [f for f in self.functions if f[2] == t]
        if calls and r.random() < 0.15:
            n, types, _ = r.choice(calls)
            return f"{n}({', '.join(self.value(names, u, d) for u in types)})"
        v = lambda u: self.value(names, u, d)
        if t == "String":
            k = r.random()
            if k < 0.45:
                return f"({v(t)} + {v(t)})"
            if k < 0.7:
                return f"str({v(r.choice(['Int', 'Float64', 'Bool', 'String']))})"
            parts = "".join(r.choice(["ก", "-", "", " x"]) + "{" + r.choice([n for n in names] or ["1"]) + "}" for _ in range(r.randrange(1, 4)))
            return f'f"{parts}"'
        if t == "Int" and r.random() < 0.08:
            return f"len({v('String')})"
        if t == "Bool" and r.random() < 0.15:
            if r.random() < 0.5:
                return f"({v('String')} {r.choice(['==', '!='])} {v('String')})"
            return f"{r.choice(['contains', 'starts_with', 'ends_with'])}({v('String')}, {v('String')})"
        if t == "Int":
            k = r.random()
            if k < 0.75:
                op = r.choice(["+", "-", "+", "-", "*", "/", "%"])
                if self.calm and op in "/%*":
                    if op == "*":
                        return f"({v(t)} % 1000 * {r.randrange(-5, 9)})"
                    return f"({v(t)} {op} {r.choice([2, 3, 7, 10, 16, 1000, '(-1)', '(-3)', f'(bit_and({v(t)}, 7) + 1)'])})"
                return f"({v(t)} {op} {v(t)})"
            if k < 0.8:
                return f"{r.choice(['int', 'round'])}({v('Float64')})"
            if k < 0.9:
                return f"{r.choice(['bit_and', 'bit_or', 'bit_xor', 'min', 'max'])}({v(t)}, {v(t)})"
            if k < 0.95:
                return f"{r.choice(['shift_left', 'shift_right'])}({v(t)}, {r.choice([0, 1, 5, 63, v(t)])})"
            return f"bit_not({v(t)})"
        if t == "Float64":
            k = r.random()
            if k < 0.7:
                a, b = r.choice([(t, t), (t, "Int"), ("Int", t)])
                if self.calm and r.random() < 0.8:
                    return f"({v(a)} {r.choice('+-*')} {v(b)})" if r.random() < 0.7 else f"({v(a)} {r.choice('/%')} {r.choice(['2.0', '0.3', '(abs(' + v(t) + ') + 1.0)'])})"
                return f"({v(a)} {r.choice('+-*/%')} {v(b)})"
            if k < 0.75 and CPU == "arm64":
                return f"pow({v(t)}, {v(t)})"
            # The other CPU has another libm, whose last digit may differ.
            near = ["sin", "cos", "exp", "log"] if CPU == "arm64" else []
            return f"{r.choice(['sqrt', 'abs', 'f64'] + near)}({v(r.choice([t, 'Int']))})"
        k = r.random()
        if k < 0.08:
            return f"({v('Int' if r.random() < 0.8 else 'Float64')} % {r.choice([1, 2, 4, 64, 6])} {r.choice(['==', '!='])} 0)"
        if k < 0.6:
            a, b = r.choice([("Int", "Int"), ("Int", "Int"), ("Float64", "Float64"), ("Int", "Float64")])
            return f"({v(a)} {r.choice(['<', '<=', '>', '>=', '==', '!='])} {v(b)})"
        if k < 0.9:
            return f"({v(t)} {r.choice(['&&', '||', '&&', '||', '==', '!='])} {v(t)})"
        return f"!{v(t)}"


def some(tai, where, load, seeds):
    """Makes them all at once: the maker itself takes a second to start."""
    out = []
    todo = []
    for seed in seeds:
        name = f"p{seed}.tai"
        (where / name).write_bytes((BEFORE + Program(seed).text + AFTER).encode())
        try:
            known = limited.run([tai, "run", name], 3, cwd=where)
        except subprocess.TimeoutExpired:
            out.append((seed, "too long", ""))
            continue
        except limited.TooLarge:
            out.append((seed, "too large", ""))
            continue
        text = known.stderr.decode()
        if Program.any_mistake:
            if subprocess.run([tai, "check", name], cwd=where, capture_output=True).returncode:
                out.append((seed, "refused", ""))
                continue
        elif "[T1" in text and not any(x in text for x in ("finite", "shift", "depth")):
            out.append((seed, "bad", text))
            continue
        todo.append((seed, known))
    names = [x for seed, _ in todo for x in (f"p{seed}.tai", f"p{seed}")]
    quiet = dict(os.environ, TAI_JIT="off")
    made = subprocess.run(MAKE(tai) + [str(HERE / "run"), CPU + ("-guard" if os.environ.get("TAI_GUARD") else "")] + names, cwd=where, capture_output=True, env=quiet)
    for seed, known in todo:
        if not (where / f"p{seed}").exists():
            out.append((seed, "open", made.stderr.decode() + made.stdout.decode()))
            break
        try:
            os.chmod(where / f"p{seed}", 0o755)
            own = limited.run([*load, str(where / f"p{seed}")], 30, cwd=where)
        except subprocess.TimeoutExpired:
            # Asking the system for every block takes a hundred times as long.
            out.append((seed, "too long" if os.environ.get("TAI_GUARD") else "wrong", "runs too long"))
            continue
        except limited.TooLarge:
            # A block of its own pages takes 32 KB or more.
            out.append((seed, "too large" if os.environ.get("TAI_GUARD") else "wrong", "takes too much memory"))
            continue
        (where / f"p{seed}").unlink()
        same = [(x.returncode, x.stdout, x.stderr) for x in (known, own)]
        if same[0] == same[1]:
            out.append((seed, "error" if known.returncode else "right", ""))
        else:
            # From a little before the first byte that differs.
            both = [o + b"\n" + e for _, o, e in same]
            at = max(0, next((i for i, (x, y) in enumerate(zip(*both)) if x != y), min(map(len, both))) - 80)
            out.append((seed, "wrong", "\n".join(f"{c} {b[at : at + 400].decode(errors='replace')}" for (c, _, _), b in zip(same, both))))
    return out


def main():
    tai = os.path.abspath(sys.argv[1])
    first = int(sys.argv[2]) if len(sys.argv) > 2 else 1
    count = int(sys.argv[3]) if len(sys.argv) > 3 else 200
    keep = os.environ.get("TAI_ONLY")
    with tempfile.TemporaryDirectory() as t:
        where = pathlib.Path(keep or t).resolve()
        where.mkdir(exist_ok=True)
        maker = where / "maker"
        maker.mkdir(exist_ok=True)
        files = [*(HERE / "front").glob("*.tai"), *(HERE / "code").glob("*.tai"), HERE / "scripts" / "build_with_tai.tai"]
        for f in files:
            shutil.copy(f, maker)
        # On a Mac also those for the Mac itself, which then needs to look at one new file only.
        load = [] if REAL else [loader(where)]
        seen = {}
        with concurrent.futures.ThreadPoolExecutor(6) as pool:
            seeds = range(first, first + count)
            jobs = [pool.submit(some, tai, where, load, seeds[i : i + 25]) for i in range(0, count, 25)]
            for job in concurrent.futures.as_completed(jobs):
                for seed, how, text in job.result():
                    seen[how] = seen.get(how, 0) + 1
                    if how not in ("right", "error", "refused", "too long", "too large") and seen[how] <= 4:
                        print(f"seed {seed}: {how}\n{text}")
    print(", ".join(f"{n} {how}" for how, n in sorted(seen.items())))
    sys.exit(any(how in seen for how in ("wrong", "open", "bad")))


if __name__ == "__main__":
    main()
