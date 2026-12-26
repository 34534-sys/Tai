"""Runs random functions that the makers in code/ turned into machine code, for ARM64 and x86-64.

Usage: python3 scripts/check_make.py TAI [SEED [COUNT]]

The functions have the form that code/body.tai describes. What they must give is worked out here,
in Python. macOS on ARM64 only: the x86-64 ones run through Rosetta.
"""
import math
from pathlib import Path
import random
import shutil
import struct
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
MASK = 2**64 - 1
BYTE, HALF, INT, REAL = 0, 2, 3, 4
CONST, REALC, ADD, SUB, MUL, HIGH, DIV, REM, AND, OR, XOR, SHL, SHR, SAR, CMP, FCMP, SELECT = range(1, 18)
LOAD, STORE, ATOMIC, STACK, CAST, FADD, FSUB, FMUL, FDIV, SQRT, ABS, TO_REAL, TO_INT = range(18, 31)
ADDO, SUBO, MULO, CUT, WIDEN, CALL, CALL_AT, JUMP, BRANCH, END = range(31, 41)
# The CPU, and how a C function is called there.
WAYS = [("arm64", ""), ("x86_64", ""), ("x86_64", "__attribute__((ms_abi))")]
ROOM = 64
MEMORY = 512
INTS = [0, 1, -1, 2, 7, 10, 255, 4095, 4096, 65535, 2**31 - 1, 2**31, -(2**31), 2**32 - 1, 2**62, 2**63 - 1, -(2**63)]
REALS = [0.0, -0.0, 1.0, -1.5, 0.1, 1e300, -1e300, 9.3e18, -9.3e18, math.inf, -math.inf, math.nan, 1e-310]


def signed(x):
    x &= MASK
    return x - 2**64 if x >> 63 else x


def bits(x):
    return signed(int.from_bytes(struct.pack("<d", x), "little"))


def real(x):
    return struct.unpack("<d", (x & MASK).to_bytes(8, "little"))[0]


class Function:
    """Blocks are {params, insts, cold}. A value is an index in `types` until `flat` numbers them."""

    def __init__(self, pick, others):
        self.pick, self.types, self.blocks, self.others = pick, [], [], others
        # Large ones need more values at once than the CPU has registers.
        self.size = pick.choice([5, 14, 14, 60])
        self.room = pick.choice([0, ROOM, ROOM * 100])
        # The last three are the memory, the address of a function in C, and how many rounds are left.
        self.params = [pick.choice([INT, INT, REAL]) for _ in range(pick.randrange(0, 14))] + [INT, INT, INT]
        self.results = [pick.choice([INT, REAL]) for _ in range(pick.choice([1, 1, 2, 4]))]
        self.make()

    def value(self, t):
        self.types.append(t)
        return len(self.types) - 1

    def make(self):
        """A chain of blocks with loops and side ways. Every block sees the values of the blocks
        that are always before it."""
        pick = self.pick
        first = self.block([], [], self.params)
        self.memory, self.other, self.left = first["params"][-3:]
        # Addresses are other numbers in every run, so nothing calculates with them.
        self.hidden = {self.memory, self.other}
        first["cold"] = 0
        self.grow(first, first["seen"], pick.randrange(1, 5))

    def block(self, seen, fresh, params):
        b = {"params": [self.value(t) for t in params], "insts": [], "cold": int(self.pick.random() < 0.2)}
        b["seen"] = seen + fresh + b["params"]
        self.blocks.append(b)
        return b

    def grow(self, b, seen, depth):
        pick = self.pick
        self.fill(b)
        while depth > 0:
            depth -= 1
            how = pick.choice(["side", "loop", "both", "plain"])
            shape = [pick.choice([INT, INT, REAL, BYTE]) for _ in range(pick.randrange(0, 8))]
            if how == "plain":
                after = self.block(b["seen"], [], shape)
                self.jump(b, after)
            elif how == "loop":
                # The number of rounds goes around with the loop.
                loop = self.block(b["seen"], [], shape + [INT])
                n = self.inst(b, AND, INT, [self.left], more=self.constant(b, 15))
                self.go(b, JUMP, [], [(loop, self.some(b, shape) + [n])])
                self.fill(loop)
                left = self.inst(loop, SUB, INT, [loop["params"][-1]], more=self.constant(loop, 1))
                zero = self.constant(loop, 0)
                test = self.inst(loop, CMP, BYTE, [left, zero], number=12)
                after = self.block(loop["seen"], [], shape)
                self.go(loop, BRANCH, [test], [(loop, self.turned(loop, shape) + [left]), (after, self.some(loop, shape))])
            else:
                test = self.test(b)
                one = self.block(b["seen"], [], shape if pick.random() < 0.5 else [])
                self.fill(one)
                two = one
                if how == "both":
                    two = self.block(b["seen"], [], [])
                    self.fill(two)
                after = self.block(b["seen"], [], shape)
                given = self.some(b, [self.types[p] for p in one["params"]])
                other = (two, []) if how == "both" else (after, self.some(b, shape))
                ways = [(one, given), other]
                self.go(b, BRANCH, [test], ways if pick.random() < 0.5 else ways[::-1])
                self.jump(one, after)
                if how == "both":
                    self.jump(two, after)
            self.fill(after)
            b = after
        self.go(b, END, self.some(b, self.results), [])

    def turned(self, b, shape):
        """Often what the block got, in another order and some of it twice."""
        out = self.some(b, shape)
        if self.pick.random() < 0.7:
            for k, t in enumerate(shape):
                same = [p for p in b["params"][: len(shape)] if self.types[p] == t]
                out[k] = self.pick.choice(same) if self.pick.random() < 0.8 else out[k]
        return out

    def jump(self, b, to):
        self.go(b, JUMP, [], [(to, self.some(b, [self.types[p] for p in to["params"]]))])

    def go(self, b, op, values, ways):
        b["insts"].append(dict(op=op, type=INT, out=[], args=values, number=0, ways=ways, call=[]))

    def some(self, b, wanted):
        return [self.any(b, t) for t in wanted]

    def any(self, b, t):
        all_ = [v for v in b["seen"] if self.types[v] == t and v not in self.hidden]
        if all_ and self.pick.random() < 0.8:
            # Those of late are used more often, and the others live long.
            return self.pick.choice(all_[-6:] if self.pick.random() < 0.5 else all_)
        if t == INT:
            return self.constant(b, self.integer())
        if t == REAL:
            x = self.pick.choice(REALS + [self.pick.uniform(-1e6, 1e6)])
            return self.inst(b, REALC, REAL, [], number=bits(x))
        if t == BYTE:
            return self.test(b)
        return self.inst(b, CUT, HALF, [self.any(b, INT)])

    def integer(self):
        pick = self.pick
        return pick.choice([pick.choice(INTS), pick.randrange(-200, 200), signed(pick.getrandbits(64))])

    def constant(self, b, x):
        return self.inst(b, CONST, INT, [], number=signed(x))

    def inst(self, b, op, t, args, number=0, more=None, call=(), results=None):
        args = args + ([more] if more is not None else [])
        out = [self.value(x) for x in (results if results is not None else [t])]
        b["insts"].append(dict(op=op, type=t, out=out, args=args, number=number, ways=[], call=list(call)))
        b["seen"] = b["seen"] + out
        return out[0] if out else None

    def test(self, b):
        pick = self.pick
        if pick.random() < 0.4:
            return self.inst(b, FCMP, BYTE, self.some(b, [REAL, REAL]), number=pick.choice([0, 1, 4, 9, 10, 12]))
        return self.inst(b, CMP, BYTE, self.some(b, [INT, INT]), number=pick.choice([0, 1, 2, 3, 8, 9, 10, 11, 12, 13]))

    def place(self, b, size):
        """An address inside the memory, written in the ways that the makers join."""
        pick = self.pick
        base = self.memory if self.room == 0 or pick.random() < 0.7 else self.address(b, STACK, [])
        most = (ROOM if base != self.memory else MEMORY) // 2
        how = pick.randrange(3)
        if how == 0:
            return base, pick.randrange(0, most // size) * size
        if how == 1:
            c = self.constant(b, pick.randrange(0, most // size) * size)
            return self.address(b, ADD, [base, c]), pick.randrange(0, most // size) * size
        by = pick.randrange(4)
        i = self.inst(b, AND, INT, [self.any(b, INT), self.constant(b, (most >> by) - 1 & ~(max(size >> by, 1) - 1))])
        i = self.inst(b, SHL, INT, [i, self.constant(b, by)])
        return self.address(b, ADD, [base, i]), pick.randrange(0, most // size) * size

    def address(self, b, op, args):
        v = self.inst(b, op, INT, args)
        self.hidden.add(v)
        return v

    def whole(self, b, v):
        """The same number, but 0 for NaN: a CPU may choose the bits of that."""
        same = self.inst(b, FCMP, BYTE, [v, v], number=0)
        return self.inst(b, SELECT, REAL, [same, v, self.inst(b, REALC, REAL, [], number=0)])

    def fill(self, b):
        pick = self.pick
        if b is self.blocks[0] and self.room:
            for i in range(ROOM // 8):
                at = self.address(b, STACK, [])
                self.inst(b, STORE, INT, [self.any(b, INT), at], number=8 * i, results=[])
        for _ in range(pick.randrange(1, self.size)):
            op = pick.choice(list(range(ADD, WIDEN + 1)) + [CALL] * pick.choice([1, 6]) + [CALL_AT])
            if op in (ADD, SUB, MUL, HIGH, AND, OR, XOR, SHL, SHR, SAR):
                self.inst(b, op, INT, self.some(b, [INT, INT]))
            elif op in (DIV, REM):
                a = self.any(b, INT)
                if pick.random() < 0.6:
                    c = pick.choice([2, 3, 5, 7, 8, 10, 1000, 2**32, 2**61 + 1, 2**62, 2**63 - 1, -2, -7, pick.randrange(1, 2**62)])
                    n = self.constant(b, c)
                elif op == REM and pick.random() < 0.5:
                    # The least number by -1, which stops an x86-64 CPU.
                    a = self.constant(b, -(2**63))
                    n = self.inst(b, SELECT, INT, [self.any(b, BYTE), self.constant(b, -1), self.constant(b, 3)])
                elif op == REM:
                    n = self.inst(b, OR, INT, [self.any(b, INT), self.constant(b, 1)])
                else:
                    n = self.inst(b, AND, INT, [self.any(b, INT), self.constant(b, 0xFFF)])
                    n = self.inst(b, ADD, INT, [n, self.constant(b, 1)])
                self.inst(b, op, INT, [a, n])
            elif op in (CMP, FCMP):
                self.test(b)
            elif op == SELECT:
                t = pick.choice([INT, REAL, BYTE])
                self.inst(b, SELECT, t, [self.any(b, BYTE)] + self.some(b, [t, t]))
            elif op in (LOAD, STORE):
                t = pick.choice([BYTE, HALF, INT, INT, REAL])
                size = {BYTE: 1, HALF: 4, INT: 8, REAL: 8}[t]
                if op == LOAD:
                    p, at = self.place(b, size)
                    v = self.inst(b, LOAD, t, [p], number=at)
                else:
                    v = self.any(b, t)
                    if t == REAL:
                        v = self.whole(b, v)
                    p, at = self.place(b, size)
                    self.inst(b, STORE, t, [v, p], number=at, results=[])
            elif op == ATOMIC:
                self.inst(b, ATOMIC, pick.choice([BYTE, INT]), [self.memory])
            elif op == CAST:
                if pick.random() < 0.5:
                    self.inst(b, CAST, REAL, [self.any(b, INT)])
                else:
                    self.inst(b, CAST, INT, [self.whole(b, self.any(b, REAL))])
            elif op in (FADD, FSUB, FMUL, FDIV):
                self.inst(b, op, REAL, self.some(b, [REAL, REAL]))
            elif op in (SQRT, ABS):
                self.inst(b, op, REAL, [self.any(b, REAL)])
            elif op == TO_REAL:
                self.inst(b, op, REAL, [self.any(b, INT)])
            elif op == TO_INT:
                self.inst(b, op, INT, [self.any(b, REAL)])
            elif op in (ADDO, SUBO, MULO):
                self.inst(b, op, INT, self.some(b, [INT, INT]), results=[INT, BYTE])
            elif op == CUT:
                self.inst(b, CUT, pick.choice([BYTE, HALF]), [self.any(b, INT)])
            elif op == WIDEN:
                self.inst(b, WIDEN, INT, [self.any(b, pick.choice([BYTE, HALF]))])
            elif op == CALL_AT and pick.random() < 0.5:
                args = self.some(b, [INT] * 7 + [REAL, INT, REAL])
                args = [self.whole(b, v) if self.types[v] == REAL else v for v in args]
                self.inst(b, CALL_AT, INT, [self.other], call=args)
            elif op == CALL and self.others and pick.random() < 0.5:
                n = pick.randrange(len(self.others))
                f = self.others[n]
                args = self.some(b, f.params[:-3])
                args += [self.memory, self.other, self.inst(b, AND, INT, [self.left, self.constant(b, 1)])]
                self.inst(b, CALL, INT, [], number=n, call=args, results=f.results)

    def flat(self):
        """types, blocks, insts and pool of code/body.tai."""
        number, types = {}, []
        for b in self.blocks:
            for v in b["params"] + [v for i in b["insts"] for v in i["out"]]:
                number[v] = len(types)
                types.append(self.types[v])
        blocks, insts, pool = [], [], []
        where = {id(b): i for i, b in enumerate(self.blocks)}
        for b in self.blocks:
            start = len(insts) // 8
            for i in b["insts"]:
                op, args, more = i["op"], [number[v] for v in i["args"]], -1
                if op in (CALL, CALL_AT, END):
                    more = len(pool)
                    given = args if op == END else [number[v] for v in i["call"]]
                    pool += [len(given)] + given + [len(i["out"])]
                    args = args if op == CALL_AT else []
                if op in (JUMP, BRANCH):
                    more = len(pool)
                    for to, given in i["ways"]:
                        pool += [where[id(to)], len(given)] + [number[v] for v in given]
                out = number[i["out"][0]] if i["out"] else -1
                insts += [op, i["type"], out] + (args + [-1] * 3)[:3] + [i["number"], more]
            blocks += [start, len(insts) // 8, number[b["params"][0]] if b["params"] else 0, len(b["params"]), b["cold"]]
        return types, blocks, insts, pool


class TooLong(Exception):
    pass


def run(f, args, memory, steps):
    """What the function gives. Integers are signed, and short ones are not."""
    types, value = f.types, {}
    stack = bytearray(f.room)
    b, given = f.blocks[0], args

    def cell(p):
        # Addresses in the stack are far from those in the memory.
        return (stack, p - 2**40) if p >= 2**40 else (memory, p)

    while True:
        for p, x in zip(b["params"], given):
            value[p] = x
        for i in b["insts"]:
            steps[0] -= 1
            if steps[0] < 0:
                raise TooLong
            op, a = i["op"], [value[v] for v in i["args"]]
            if op == END:
                return a
            if op in (JUMP, BRANCH):
                to, given = i["ways"][0 if op == JUMP or a[0] else 1]
                given = [value[v] for v in given]
                b = to
                break
            t, n = i["type"], i["number"]
            if op == STORE:
                where, p = cell(a[1] + n)
                if t == REAL:
                    where[p : p + 8] = struct.pack("<d", a[0])
                else:
                    size = {BYTE: 1, HALF: 4, INT: 8}[t]
                    where[p : p + size] = (a[0] & 2 ** (8 * size) - 1).to_bytes(size, "little")
                continue
            if op == CALL:
                got = run(f.others[n], [value[v] for v in i["call"]], memory, steps)
            elif op == CALL_AT:
                got = [helper([value[v] for v in i["call"]])]
            else:
                got = one(op, t, n, a, cell)
            assert len(got) == len(i["out"])
            for v, x in zip(i["out"], got):
                value[v] = x


def helper(a):
    """The same as in C below."""
    x = 0
    for k, v in enumerate(a):
        x = signed(x * 31 + (bits(v) if isinstance(v, float) else v) + k)
    return x


def one(op, t, n, a, cell):
    if op == CONST:
        return [n]
    if op == REALC:
        return [real(n)]
    if op in (LOAD, ATOMIC):
        where, p = cell(a[0] + n)
        if t == REAL:
            return [struct.unpack("<d", where[p : p + 8])[0]]
        x = int.from_bytes(where[p : p + {BYTE: 1, HALF: 4, INT: 8}[t]], "little")
        return [signed(x) if t == INT else x]
    if op == STACK:
        return [2**40 + n]
    if op == SELECT:
        return [a[1] if a[0] else a[2]]
    if op == CAST:
        return [real(a[0]) if t == REAL else bits(a[0])]
    if op == TO_REAL:
        return [float(a[0])]
    if op == TO_INT:
        x = a[0]
        return [0 if x != x else 2**63 - 1 if x >= 2**63 else -(2**63) if x <= -(2**63) else int(x)]
    if op == SQRT:
        return [math.sqrt(a[0]) if a[0] >= 0 else math.nan]
    if op == ABS:
        return [abs(a[0])]
    if op == CUT:
        return [a[0] & (0xFF if t == BYTE else 0xFFFFFFFF)]
    if op == WIDEN:
        return a
    x, y = a
    if op in (CMP, FCMP):
        u, v = (x, y) if op == FCMP else (x & MASK, y & MASK)
        tests = {0: x == y, 1: x != y, 2: u >= v, 3: u < v, 8: u > v, 9: u <= v, 10: x >= y, 11: x < y, 12: x > y, 13: x <= y}
        if op == FCMP:
            tests[4] = x < y
        return [int(tests[n])]
    if op == FDIV:
        if y == 0:
            return [math.nan if x == 0 or x != x else math.copysign(math.inf, x) * math.copysign(1, y)]
        return [x / y]
    if op in (FADD, FSUB, FMUL):
        return [x + y if op == FADD else x - y if op == FSUB else x * y]
    if op in (DIV, REM):
        q = abs(x) // abs(y) * (1 if (x < 0) == (y < 0) else -1)
        return [signed(q if op == DIV else x - q * y)]
    if op in (ADDO, SUBO, MULO):
        exact = x + y if op == ADDO else x - y if op == SUBO else x * y
        return [signed(exact), int(exact != signed(exact))]
    by = y & 63
    return [
        signed(
            {
                ADD: lambda: x + y,
                SUB: lambda: x - y,
                MUL: lambda: x * y,
                HIGH: lambda: x * y >> 64,
                AND: lambda: x & y,
                OR: lambda: x | y,
                XOR: lambda: x ^ y,
                SHL: lambda: x << by,
                SHR: lambda: (x & MASK) >> by,
                SAR: lambda: x >> by,
            }[op]()
        )
    ]


def literal(x):
    # The least number has no literal.
    return str(x) if x > -(2**63) else "0 - 9223372036854775807 - 1"


def told(tai, folder, functions):
    """The code of each function for each way in WAYS, as (words or bytes, calls)."""
    lines = ["import make", "import make64", "fn show(all: Array<Int>) {", "    print(all)", "}"]
    for f in functions:
        given = ", ".join("[" + ", ".join(map(literal, x)) + "]" for x in f.flat()) + f", {f.room}"
        for call, name in (("make_code(", "words"), ("make_code64(1, ", "bytes"), ("make_code64(2, ", "bytes")):
            lines += [f"c = {call}{given})", 'if c.error != "" { fail(c.error) }', f"show(c.{name})", "show(c.calls)"]
    # Every name gets its value once, so each has another one.
    text, n = [], 0
    for line in lines:
        n += line.startswith("c = ")
        text.append(line.replace("c = ", f"c{n} = ", 1).replace("c.", f"c{n}."))
    (folder / "main.tai").write_text("\n".join(text) + "\n")
    o = subprocess.run([tai, "run", "main.tai"], cwd=folder, capture_output=True, text=True)
    if o.returncode:
        sys.exit((o.stdout[-300:] + o.stderr)[-1500:])
    rows = [eval(x) for x in o.stdout.splitlines()]
    return [[(rows[k], rows[k + 1]) for k in (i, i + 2, i + 4)] for i in range(0, len(rows), 6)]


def assembly(codes, cpu):
    out = [".text"]
    for n, both in enumerate(codes):
        code, calls = both[cpu]
        calls = dict(zip(calls[::2], calls[1::2]))
        out += [f".globl _f{n}", ".p2align 4", f"_f{n}:"]
        i = 0
        while i < len(code):
            if i in calls and cpu == 0:
                out.append(f"bl _f{calls[i]}")
                i += 1
            elif i in calls:
                out.append(f".long _f{calls[i]} - . - 4")
                i += 4
            else:
                out.append((".long " if cpu == 0 else ".byte ") + str(code[i]))
                i += 1
    return "\n".join(out) + "\n"


def kinds(all_):
    return ["double" if t == REAL else "long" for t in all_]


def driver(functions, rounds, way):
    """Calls each function, and says what it gave and left in the memory. Registers that a function
    must give back are watched by the compiler: it keeps its own values in them."""
    out = [
        "#include <stdio.h>\n#include <string.h>\n#include <stdint.h>\n#include <math.h>",
        "static uint8_t memory[512] __attribute__((aligned(16)));",
        "static long of(double x) { long y; if (x != x) return 1; memcpy(&y, &x, 8); return y; }",
        "static double to(long y) { double x; memcpy(&x, &y, 8); return x; }",
        f"#define OURS {way}",
        "OURS long helper(long a, long b, long c, long d, long e, long f, long g, double h, long i, double j) {"
        " unsigned long x = 0; long all[10] = {a, b, c, d, e, f, g, 0, i, 0}; memcpy(all + 7, &h, 8); memcpy(all + 9, &j, 8);"
        " for (int k = 0; k < 10; k++) x = x * 31 + all[k] + k; volatile char low[4096]; low[0] = 1;"
        " __asm__ volatile(\"\" ::: \"memory\"); if ((long)__builtin_frame_address(0) % 16) return -1; return x; }",
    ]
    body = []
    for n, f in enumerate(functions):
        if len(f.results) > 1:
            continue
        out.append(f"OURS {kinds(f.results)[0]} f{n}({', '.join(kinds(f.params[:-3]) + ['void*', 'void*', 'long'])});")
        for args, left in rounds[n]:
            given = [f"to({hex(bits(x) & MASK)}L)" if t == REAL else f"(long){hex(x & MASK)}UL" for t, x in zip(f.params, args)]
            show = f"of(f{n}({', '.join(given + ['memory', 'helper', str(left)])}))"
            show = show if f.results[0] == REAL else show[2:]
            body.append(f"for (int i = 0; i < 512; i++) memory[i] = i * 37 + {n};")
            body.append(f'x = {show}; h = 0; for (int i = 0; i < 512; i++) h = h * 131 + memory[i]; printf("{n} %ld %lu\\n", x, h); fflush(stdout);')
    # Small functions, or the C compiler takes long.
    parts = [body[i : i + 40] for i in range(0, len(body), 40)]
    for k, part in enumerate(parts):
        out.append(f"static void part{k}(void) {{ long x; unsigned long h; {' '.join(part)} }}")
    out.append("int main(void) { " + " ".join(f"part{k}();" for k in range(len(parts))) + " return 0; }")
    return "\n".join(out) + "\n"


def expected(f, n, args, left):
    memory = bytearray((i * 37 + n) & 255 for i in range(MEMORY))
    x = run(f, args + [0, 0, left], memory, [20000])[0]
    if isinstance(x, float):
        x = 1 if x != x else bits(x)
    h = 0
    for byte in memory:
        h = h * 131 + byte & MASK
    return f"{n} {x} {h}"


def main():
    tai = Path(sys.argv[1]).resolve()
    seed = int(sys.argv[2]) if len(sys.argv) > 2 else 1
    count = int(sys.argv[3]) if len(sys.argv) > 3 else 60
    pick = random.Random(seed)
    functions, rounds, want = [], [], []
    while len(functions) < count:
        f = Function(pick, functions[-6:])
        # A number in a call is that of the function in the whole list.
        base = len(functions) - len(f.others)
        some = []
        try:
            for _ in range(4):
                args = [pick.choice(REALS + [pick.uniform(-1e3, 1e3)]) if t == REAL else f.integer() for t in f.params[:-3]]
                left = pick.randrange(0, 16)
                line = expected(f, len(functions), args, left)
                some.append((args, left))
                if len(f.results) == 1:
                    want.append(line)
        except TooLong:
            want = want[: len(want) - (len(some) if len(f.results) == 1 else 0)]
            continue
        f.base = base
        functions.append(f)
        rounds.append(some)
    for f in functions:
        for b in f.blocks:
            for i in b["insts"]:
                if i["op"] == CALL:
                    i["number"] += f.base
    bad = 0
    with tempfile.TemporaryDirectory() as name:
        folder = Path(name)
        for file in (ROOT / "code").glob("*.tai"):
            shutil.copy(file, folder)
        codes = told(tai, folder, functions)
        for cpu, (arch, way) in enumerate(WAYS):
            (folder / "main.c").write_text(driver(functions, rounds, way))
            (folder / f"{arch}.s").write_text(assembly(codes, cpu))
            command = ["clang", "-w", "-O1", "-arch", arch, "-o", arch, "main.c", f"{arch}.s"]
            subprocess.run(command, cwd=folder, check=True)
            o = subprocess.run([str(folder / arch)], capture_output=True, text=True, timeout=60)
            got = o.stdout.splitlines()
            wrong = [(g, w) for g, w in zip(got, want) if g != w]
            size = sum(len(both[cpu][0]) for both in codes) * (4 if cpu == 0 else 1)
            print(f"seed {seed} {arch}{' as Windows calls' if way else ''}: {len(got) - len(wrong)} of {len(want)} calls are right, {len(codes)} functions, {size} bytes")
            if o.returncode or wrong or len(got) != len(want):
                bad = 1
                print(f"  ended with {o.returncode}; the first wrong ones (got, wanted): {wrong[:3]}")
    sys.exit(bad)


if __name__ == "__main__":
    main()
