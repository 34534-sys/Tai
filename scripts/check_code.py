#!/usr/bin/env python3
"""Compares the CPU instructions that code/*.tai writes with those of clang.

    python3 scripts/check_code.py path/to/tai [seed]
"""
import random
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CONDITIONS = "eq ne hs lo mi pl vs vc hi ls ge lt gt le".split()
TIMES = 40


def number(x):
    """An Int as Tai writes it. The least one has no literal."""
    return "-9223372036854775807 - 1" if x == -(2**63) else str(x)


def section(path):
    """The bytes of the first section named __text of a Mach-O object."""
    data = path.read_bytes()
    count, at = struct.unpack_from("<I", data, 16)[0], 32
    for _ in range(count):
        kind, size = struct.unpack_from("<2I", data, at)
        if kind == 0x19:
            for i in range(struct.unpack_from("<I", data, at + 64)[0]):
                one = at + 72 + 80 * i
                if data[one : one + 16].rstrip(b"\0") == b"__text":
                    length, start = struct.unpack_from("<QI", data, one + 40)
                    return data[start : start + length]
        at += size
    raise SystemExit("no __text in the object")


def arm64(pick):
    """Pairs of a call in Tai and what an assembler calls the same instruction."""
    out = []

    def x(wide, n, zero="zr"):
        if n == 31:
            return ("x" if wide else "w") + zero if zero == "zr" else ("sp" if wide else "wsp")
        return f"{'x' if wide else 'w'}{n}"

    def add(call, text):
        out.append((call, text))

    for _ in range(TIMES):
        w = pick.randrange(2)
        size = 32 + 32 * w
        d, n, m, a = (pick.randrange(32) for _ in range(4))
        e, f = pick.sample(range(31), 2)
        X = [x(w, i) for i in (d, n, m, a)]
        W = [x(1, i) for i in (d, n, m, a)]
        by = pick.randrange(size)
        c = pick.randrange(14)
        for name in ("add", "sub"):
            add(f"a_{name}({w}, {d}, {n}, {m}, {by})", f"{name} {X[0]}, {X[1]}, {X[2]}, lsl #{by}")
            add(f"a_{name}s({w}, {d}, {n}, {m})", f"{name}s {X[0]}, {X[1]}, {X[2]}")
            k = pick.choice([pick.randrange(4096), pick.randrange(4096) * 4096])
            add(f"a_{name}_by({w}, {d}, {n}, {k})", f"{name} {x(w, d, 'sp')}, {x(w, n, 'sp')}, #{k}")
            add(f"a_{name}s_by({w}, {d}, {n}, {k})", f"{name}s {X[0]}, {x(w, n, 'sp')}, #{k}")
        add(f"a_cmp({w}, {n}, {m})", f"cmp {X[1]}, {X[2]}")
        far = pick.randrange(64)
        add(f"a_cmp_sign({n}, {m}, {far})", f"cmp {W[1]}, {W[2]}, asr #{far}")
        add(f"a_add_right({d}, {n}, {m}, {far})", f"add {W[0]}, {W[1]}, {W[2]}, lsr #{far}")
        for name in ("and", "orr", "eor", "mul", "sdiv", "udiv"):
            add(f"a_{name}({w}, {d}, {n}, {m})", f"{name} {X[0]}, {X[1]}, {X[2]}")
        add(f"a_tst({w}, {n}, {m})", f"tst {X[1]}, {X[2]}")
        add(f"a_mov({w}, {d}, {m})", f"mov {X[0]}, {X[2]}")
        for name in ("madd", "msub"):
            add(f"a_{name}({w}, {d}, {n}, {m}, {a})", f"{name} {', '.join(X)}")
        add(f"a_smulh({d}, {n}, {m})", f"smulh {W[0]}, {W[1]}, {W[2]}")
        for name in ("lsl", "lsr", "asr"):
            add(f"a_{name}v({w}, {d}, {n}, {m})", f"{name} {X[0]}, {X[1]}, {X[2]}")
            add(f"a_{name}({w}, {d}, {n}, {by})", f"{name} {X[0]}, {X[1]}, #{by}")
        add(f"a_uxtb({d}, {n})", f"uxtb {x(0, d)}, {x(0, n)}")
        add(f"a_sxtw({d}, {n})", f"sxtw {W[0]}, {x(0, n)}")
        add(f"a_csel({w}, {d}, {n}, {m}, {c})", f"csel {X[0]}, {X[1]}, {X[2]}, {CONDITIONS[c]}")
        add(f"a_cset({e}, {c})", f"cset w{e}, {CONDITIONS[c]}")
        # A run of ones, turned and said again.
        part = pick.choice([2, 4, 8, 16, 32, 64])
        ones, turn = pick.randrange(1, part), pick.randrange(part)
        run = (1 << ones) - 1
        run = (run >> turn | run << (part - turn)) & ((1 << part) - 1)
        mask = sum(run << i for i in range(0, 64, part))
        signed = number(mask - (1 << 64) if mask >> 63 else mask)
        for name in ("and", "orr", "eor"):
            add(f"a_{name}_by({d}, {n}, mask_bits({signed}))", f"{name} {x(1, d, 'sp')}, {W[1]}, #{mask:#x}")
        add(f"a_tst_by({n}, mask_bits({signed}))", f"tst {W[1]}, #{mask:#x}")
        k, part = pick.randrange(65536), pick.randrange(4)
        for name in ("movz", "movn", "movk"):
            add(f"a_{name}({d}, {k}, {part})", f"{name} {W[0]}, #{k}, lsl #{part * 16}")
        for name, limit in (("b", 1 << 25), ("bl", 1 << 25)):
            to = pick.randrange(-limit, limit)
            add(f"a_{name}({to})", f"{name} .{to * 4:+d}")
        to = pick.randrange(-(1 << 18), 1 << 18)
        add(f"a_b_if({c}, {to})", f"b.{CONDITIONS[c]} .{to * 4:+d}")
        for name in ("cbz", "cbnz"):
            add(f"a_{name}({w}, {n}, {to})", f"{name} {X[1]}, .{to * 4:+d}")
        add(f"a_blr({e})", f"blr x{e}")
        base = x(1, n, "sp")
        for kind, end in enumerate(["b", "h", "", "", ""]):
            v = f"d{d}" if kind == 4 else x(kind == 3, d)
            step = 8 if kind == 4 else 1 << kind
            near, any_, times = pick.randrange(4096) * step, pick.randrange(-256, 256), pick.randrange(2)
            shift = {1: 0, 2: 1, 4: 2, 8: 3}[step] * times
            for name in ("ldr", "str"):
                add(f"a_{name}({kind}, {d}, {n}, {near})", f"{name}{end} {v}, [{base}, #{near}]")
                add(f"a_{name[:2]}ur({kind}, {d}, {n}, {any_})",
                    f"{name[:2]}ur{end} {v}, [{base}, #{any_}]")
                # For one byte, a shift by 0 is another instruction, and never needed.
                if kind or not times:
                    more = f", lsl #{shift}" if times else ""
                    add(f"a_{name}_at({kind}, {d}, {n}, {m}, {times})", f"{name}{end} {v}, [{base}, {W[2]}{more}]")
        add(f"a_ldar({d}, {n})", f"ldar {W[0]}, [{base}]")
        add(f"a_ldarb({d}, {n})", f"ldarb {x(0, d)}, [{base}]")
        at = pick.randrange(-64, 64) * 8
        # The CPU does not allow the address to be one of the two when it changes.
        far = pick.choice([i for i in range(31) if i not in (e, f)])
        for real, r in ((0, "x"), (1, "d")):
            for name, end in (("stp", ""), ("ldp", ""), ("stp_down", "!"), ("ldp_up", "up")):
                where = f"[x{far}], #{at}" if end == "up" else f"[x{far}, #{at}]{end}"
                add(f"a_{name}({real}, {e}, {f}, {far}, {at})", f"{name[:3]} {r}{e}, {r}{f}, {where}")
        D = [f"d{i}" for i in (d, n, m)]
        for name in ("fadd", "fsub", "fmul", "fdiv"):
            add(f"a_{name}({d}, {n}, {m})", f"{name} {', '.join(D)}")
        # The whole register is copied, which costs nothing on the CPUs of Apple.
        add(f"a_fmov({d}, {n})", f"mov v{d}.16b, v{n}.16b")
        for name in ("fabs", "fneg", "fsqrt"):
            add(f"a_{name}({d}, {n})", f"{name} {D[0]}, {D[1]}")
        add(f"a_fcmp({n}, {m})", f"fcmp {D[1]}, {D[2]}")
        add(f"a_fcmp_zero({n})", f"fcmp {D[1]}, #0.0")
        add(f"a_fcsel({d}, {n}, {m}, {c})", f"fcsel {', '.join(D)}, {CONDITIONS[c]}")
        add(f"a_fmov_from({d}, {n})", f"fmov {D[0]}, {W[1]}")
        add(f"a_fmov_to({d}, {n})", f"fmov {W[0]}, {D[1]}")
        for name in ("scvtf", "ucvtf"):
            add(f"a_{name}({d}, {n})", f"{name} {D[0]}, {W[1]}")
        add(f"a_fcvtzs({d}, {n})", f"fcvtzs {W[0]}, {D[1]}")
        real = pick.choice([-1, 1]) * (16 + pick.randrange(16)) / 16 * 2.0 ** pick.randrange(-3, 5)
        bits = struct.unpack("<q", struct.pack("<d", real))[0]
        add(f"a_fmov_by({d}, real_bits({number(bits)}))", f"fmov {D[0]}, #{real}")
    add("a_ret()", "ret")
    add("a_brk()", "brk #0")
    return out


LONG = "rax rcx rdx rbx rsp rbp rsi rdi r8 r9 r10 r11 r12 r13 r14 r15".split()
SHORT = "eax ecx edx ebx esp ebp esi edi".split() + [f"r{i}d" for i in range(8, 16)]
BYTE = "al cl dl bl spl bpl sil dil".split() + [f"r{i}b" for i in range(8, 16)]
FLAGS = "e ne ae b s ns o no a be ge l g le p np".split()


def x64(pick):
    """The same for x86-64, in the order from, to."""
    out = []

    def add(call, text):
        out.append((call, text))

    for _ in range(TIMES * 2):
        w = pick.randrange(2)
        end, R = "lq"[w], (SHORT, LONG)[w]
        d, m, base = (pick.randrange(16) for _ in range(3))
        index = pick.choice([-1] + [i for i in range(16) if i != 4])
        times = pick.randrange(4) if index >= 0 else 0
        c = pick.randrange(16)
        k = pick.choice([pick.randrange(-128, 128), pick.randrange(-(2**31), 2**31), 127, 128, -128, -129])
        for name in ("mov", "add", "or", "and", "sub", "xor", "cmp", "test"):
            add(f"x_{name}({w}, {d}, {m})", f"{name}{end} %{R[m]}, %{R[d]}")
        # clang writes the exchange with rax in a shorter way.
        if d and m and d != m:
            add(f"x_xchg({w}, {d}, {m})", f"xchg{end} %{R[m]}, %{R[d]}")
        for kind, name in {0: "add", 1: "or", 4: "and", 5: "sub", 6: "xor", 7: "cmp"}.items():
            add(f"x_by({kind}, {w}, {d}, {k})", f"{name}{end} ${k}, %{R[d]}")
        add(f"x_imul({w}, {d}, {m})", f"imul{end} %{R[m]}, %{R[d]}")
        add(f"x_imul_by({w}, {d}, {m}, {k})", f"imul{end} ${k}, %{R[m]}, %{R[d]}")
        add(f"x_imul_wide({m})", f"imulq %{LONG[m]}")
        add(f"x_idiv({w}, {m})", f"idiv{end} %{R[m]}")
        add(f"x_neg({w}, {d})", f"neg{end} %{R[d]}")
        by = pick.randrange(1, 32 + 32 * w)
        for kind, name in {4: "shl", 5: "shr", 7: "sar"}.items():
            add(f"x_shift({kind}, {w}, {d})", f"{name}{end} %cl, %{R[d]}")
            add(f"x_shift_by({kind}, {w}, {d}, {by})", f"{name}{end} ${by}, %{R[d]}")
        add(f"x_movzx({d}, {m})", f"movzbl %{BYTE[m]}, %{SHORT[d]}")
        add(f"x_set({c}, {d})", f"set{FLAGS[c]} %{BYTE[d]}")
        add(f"x_cmov({c}, {w}, {d}, {m})", f"cmov{FLAGS[c]}{end} %{R[m]}, %{R[d]}")
        x = pick.choice([pick.randrange(2**32), pick.randrange(-(2**31), 0), pick.getrandbits(64) - 2**63, 0, -1])
        how = "movl" if 0 <= x < 2**32 else "movq" if -(2**31) <= x < 0 else "movabsq"
        add(f"x_constant({d}, {number(x)})", f"{how} ${x}, %{(SHORT if how == 'movl' else LONG)[d]}")
        at = pick.choice([0, pick.randrange(-128, 128), pick.randrange(-(2**31), 2**31), 127, 128, -128, -129])
        more = f", %{LONG[index]}, {1 << times}" if index >= 0 else ""
        where = f"{at}(%{LONG[base]}{more})" if at else f"(%{LONG[base]}{more})"
        all_ = f"{d}, {base}, {index}, {times}, {at}"
        for kind, load, store, name in (
            (0, "movzbl", "movb", (SHORT, BYTE)),
            (2, "movl", "movl", (SHORT, SHORT)),
            (3, "movq", "movq", (LONG, LONG)),
            (4, "movsd", "movsd", ([f"xmm{i}" for i in range(16)],) * 2),
        ):
            add(f"x_load({kind}, {all_})", f"{load} {where}, %{name[0][d]}")
            add(f"x_store({kind}, {all_})", f"{store} %{name[1][d]}, {where}")
            if kind < 4:
                small = pick.choice([k, pick.randrange(-128, 128)]) if kind else pick.randrange(-128, 128)
                add(f"x_store_by({kind}, {base}, {index}, {times}, {at}, {small})", f"mov{'b_lq'[kind]} ${small}, {where}")
        big = pick.choice([-1, 1]) * pick.randrange(1000, 2**31)
        plain = f"{at if at else ''}(%{LONG[base]})"
        add(f"x_load_all({d}, {base}, {at})", f"movups {plain}, %xmm{d}")
        add(f"x_store_all({d}, {base}, {at})", f"movups %xmm{d}, {plain}")
        add(f"x_add_to({base}, {at}, {big})", f"addq ${big}, {at if at else ''}(%{LONG[base]})")
        add(f"x_lea({all_})", f"leaq {where}, %{LONG[d]}")
        far = pick.randrange(-(2**30), 2**30)
        add(f"x_lea_near({d}, {far})", f"leaq {far}(%rip), %{LONG[d]}")
        add(f"x_load_near({d}, {far})", f"movq {far}(%rip), %{LONG[d]}")
        add(f"x_push({d})", f"pushq %{LONG[d]}")
        add(f"x_pop({d})", f"popq %{LONG[d]}")
        add(f"x_call_at({m})", f"callq *%{LONG[m]}")
        # From the start of the instruction, which is 5 or 6 bytes long.
        for name, text, size in ((f"x_jmp(", "jmp", 5), (f"x_jump_if({c}, ", f"j{FLAGS[c]}", 6), ("x_call(", "callq", 5)):
            to = pick.choice([-1, 1]) * pick.randrange(1000, 2**30)
            add(f"{name}{to - size})", f"{text} .{to:+d}")
        X = [f"%xmm{i}" for i in (d, m)]
        add(f"x_movd({d}, {m})", f"movaps {X[1]}, {X[0]}")
        for name in ("addsd", "mulsd", "subsd", "divsd", "sqrtsd", "andpd", "xorpd", "ucomisd"):
            add(f"x_{name}({d}, {m})", f"{name} {X[1]}, {X[0]}")
        add(f"x_cvtsi2sd({d}, {m})", f"cvtsi2sdq %{LONG[m]}, {X[0]}")
        add(f"x_cvttsd2si({d}, {m})", f"cvttsd2si {X[1]}, %{LONG[d]}")
        add(f"x_movq_from({d}, {m})", f"movq %{LONG[m]}, {X[0]}")
        add(f"x_movq_to({d}, {m})", f"movq {X[1]}, %{LONG[d]}")
    for name, text in (("cqo", "cqto"), ("ret", "retq"), ("trap", "ud2")):
        add(f"x_{name}()", text)
    return out


def missing(file, pairs, others):
    """The instructions of a file that no pair looks at."""
    kinds = {c.split("(")[0] for c, _ in pairs}
    lines = (ROOT / "code" / file).read_text().splitlines()
    left = {x[3:].split("(")[0] for x in lines if x.startswith(("fn a_", "fn x_"))} - kinds - others
    if left:
        print("not looked at:", ", ".join(sorted(left)))
    return left


def compare_x64(tai, folder, pick):
    """Each instruction has 16 bytes for itself, because they are not equally long."""
    pairs = x64(pick)
    got = [bytes(eval(x)) for x in told(tai, folder, [c for c, _ in pairs], "x64")]
    code = assembled(folder, "".join(f".p2align 4, 0xcc\n{t}\n" for _, t in pairs) + ".p2align 4, 0xcc\n", "x86_64")
    assert len(code) == 16 * len(got), (len(code), len(got))
    want = [code[16 * i : 16 * i + 16] for i in range(len(got))]
    bad = [(c, t, g, w) for (c, t), g, w in zip(pairs, got, want) if g.ljust(16, b"\xcc") != w]
    for call, text, g, w in bad[:20]:
        print(f"{call}: {g.hex()}, but clang makes {w.hex()} of {text}")
    left = missing("x64.tai", pairs, {"x_condition", "x_front", "x_pair", "x_memory"})
    kinds = len({c.split("(")[0] for c, _ in pairs})
    print(f"x86-64: {len(pairs) - len(bad)} of {len(pairs)} instructions of {kinds} kinds are the same")
    return bad or left


def constants(pick):
    """Numbers for `a_constant`, which chooses the instructions itself. They are run."""
    edges = [0, 1, -1, 65535, 65536, -65536, 2**63 - 1, -(2**63), 0x5555555555555555, 0xFFFF0000FFFF]
    some = [pick.getrandbits(64) - 2**63 >> pick.randrange(64) for _ in range(300)]
    parts = [sum(pick.choice([0, 65535, pick.randrange(65536)]) << 16 * i for i in range(4)) for _ in range(300)]
    return edges + some + [p - 2**64 if p >> 63 else p for p in parts]


def told(tai, folder, calls, file="arm64"):
    """What the calls give, one answer to a line."""
    # A loop takes one line of a list at a time, so no function is too long.
    lines = [f"import {file}"] + [f"print({c})" for c in calls]
    (folder / "ask.tai").write_text("\n".join(lines) + "\n")
    done = subprocess.run([tai, "run", str(folder / "ask.tai")], capture_output=True, text=True)
    if done.returncode:
        raise SystemExit(done.stderr[-2000:])
    return done.stdout.splitlines()


def assembled(folder, text, cpu="arm64"):
    (folder / "x.s").write_text(text)
    clang = ["clang", "-arch", cpu, "-c", str(folder / "x.s"), "-o", str(folder / "x.o")]
    subprocess.run(clang, check=True)
    return section(folder / "x.o")


def main():
    tai = str(Path(sys.argv[1]).resolve())
    seed = int(sys.argv[2]) if len(sys.argv) > 2 else 1
    pick = random.Random(seed)
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        for file in ("arm64.tai", "x64.tai"):
            shutil.copy(ROOT / "code" / file, folder)
        pairs = arm64(pick)
        got = [int(x) for x in told(tai, folder, [c for c, _ in pairs])]
        code = assembled(folder, "\n".join(t for _, t in pairs) + "\n")
        want = struct.unpack(f"<{len(code) // 4}I", code)
        assert len(want) == len(got), (len(want), len(got))
        bad = [(c, t, g, w) for (c, t), g, w in zip(pairs, got, want) if g != w]
        for call, text, g, w in bad[:20]:
            print(f"{call}: {g & 0xFFFFFFFF:#010x}, but clang makes {w:#010x} of {text}")
        kinds = {c.split("(")[0] for c, _ in pairs}
        left = missing("arm64.tai", pairs, {"a_constant", "a_ubfm", "a_sbfm"})
        other = compare_x64(tai, folder, pick)

        # Constants run on the CPU: each function gives one, and C compares.
        numbers = constants(pick)
        words = [eval(x) for x in told(tai, folder, [f"a_constant(0, {number(n)})" for n in numbers])]
        text = ".globl _all, _want\n.data\n.p2align 3\n_want:\n"
        text += "".join(f".quad {n & (1 << 64) - 1}\n" for n in numbers) + "_all:\n"
        text += "".join(f".quad f{i}\n" for i in range(len(numbers))) + ".text\n.p2align 2\n"
        for i, all_ in enumerate(words):
            text += f"f{i}:\n" + "".join(f".long {w}\n" for w in all_) + "ret\n"
        (folder / "c.s").write_text(text)
        (folder / "c.c").write_text(
            "#include <stdio.h>\nextern long (*all[])(void), want[];\nint main(void) {\n"
            f"  int bad = 0;\n  for (int i = 0; i < {len(numbers)}; i++)\n"
            '    if (all[i]() != want[i]) bad++, printf("constant %ld\\n", want[i]);\n  return bad > 0;\n}\n'
        )
        subprocess.run(["clang", "-arch", "arm64", "c.s", "c.c", "-o", "c"], cwd=folder, check=True)
        wrong = subprocess.run([str(folder / "c")]).returncode
        most = max(len(w) for w in words)
    print(f"seed {seed}: {len(pairs) - len(bad)} of {len(pairs)} instructions of {len(kinds)} kinds are the same,")
    print(f"{len(numbers)} constants of at most {most} instructions {'are wrong' if wrong else 'are right'}")
    sys.exit(bool(bad or left or other or wrong))


if __name__ == "__main__":
    main()
