#!/usr/bin/env python3
"""Readers of data in the runner written in Tai, given text that was changed at random.

Use: scripts/fuzz_run.py TAI MAKER TARGET SECONDS [SEED]
TARGET is json, csv, numbers, text, frame (CSV files as tables), database (SQLite files) or source; all takes them in turn.
MAKER is a maker without Rust inside (KEEP=file scripts/check_self.sh TAI).

Every answer must be the one of `tai run`, and one round in ten also runs in the mode with guards,
which stops at every use of memory that is not the program's own. A case that differs is kept in
the folder FUZZ_KEEP, or here as fuzz-TARGET-SEED.
"""
import os
import random
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time

import limited

HOME = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CUT = "\x01"
PROGRAMS = {
    "json": 'x = attempt(json_decode(one))\n    if x.ok { print(json_encode(x.value), x.value) } else { print(x.error) }',
    "csv": "print(attempt(csv_decode(one)))",
    "numbers": 'print(attempt(parse_int(one)), attempt(parse_float(one)), attempt(parse_hex(one)))',
    "text": 'print(len(one), upper(one), lower(one), trim(one), split(one, "a"), replace(one, "ก", "xy"), codes(one), to_bytes(one), sort(split(one, " ")), attempt(slice(one, 1, 3)))',
    "frame": """t = attempt(read_csv(one))
    if t.ok { print(t.value) } else { print(t.error) }
    var n = "a"
    if t.ok { n = names(t.value)[0] }
    types = ["Int", "Float64", "String", "Int?", "Float64?", "String?"]
    u = attempt(read_csv_as(one, put({}, n, types[len(one) * len(n) % 6])))
    if u.ok { print(u.value == t.value, u.value) } else { print(u.error) }""",
    "database": """d = attempt(db_open(one))
    if d.ok {
        db: Database = d.value
        print(attempt(db_query(db, "SELECT type, name, sql FROM sqlite_master", [])))
        for q in ["SELECT * FROM t", "SELECT name, count(*) AS n FROM t GROUP BY name", "SELECT * FROM u ORDER BY x DESC", "PRAGMA integrity_check"] {
            print(attempt(db_query(db, q, [])))
            print(attempt(db_frame(db, q, [])))
        }
        print(attempt(db_execute(db, "UPDATE t SET amount = 1 WHERE id = ?", [3])), attempt(db_close(db)))
    } else { print(d.error) }""",
}
SEEDS = {
    "json": ['{"a": [1, 2.5, -3e10, true, null], "ข": {"x": "\\u0e01\\ud83d\\ude00\\n"}}', "[[[[]]]]", '"\\\\\\""', "[1e308, 5e-324, -0.0, 9223372036854775807]", '{"a":1,"a":2}', " \t\n[ ]\r ", "-", "0123", "1.", "1e", "tru", "[1,]"],
    "csv": ['a,b\n1,2\n"x ""y""",3\n', "a\r\n1\r\n", '"open\n', "a,a\n1,2\n", "ก,ข\nค,\n", "a,b\n1\n", "\n\n", ",,\n,,\n"],
    "numbers": ["0", "-9223372036854775808", "9223372036854775808", "1.7976931348623157e308", "4.9e-324", "2.4703282292062327e-324", "2.4703282292062328e-324", "0x1f", "7.", ".5", "1e400", "nan", "inf", " 12", "1_000", "123456789012345678901234567890e-20", "9007199254740993", "0.1", "ff", "-7fffffffffffffff"],
    "text": ["กำลังทดสอบ ภาษาไทย", "ÀÉß ǆ İ ı ς", "a b  c", "", "e\u0301 \U0001f600\u200d", "เกาะ แก้ว ไก่ ใจ"],
    "frame": ["a,b\n1,x\n2,y\n" + "3,z\n" * 60, "a,b,c\r\n1.5,,\"q\"\r\n,NA,\"a\"\"b\"\r\n", "a\n" + "1\n" * 30 + "\n2.5\nNA\n", "ชื่อ,b\n" + "ก,-0\nข,0.25\n" * 20,
              "a,b\n\"x\ny\",1e5\n\"\",7\n", "a,b\n" + "".join(f"t{i},{i}\n" for i in range(99)), "a\n-9223372036854775808\n12345678901234567890\n"],
}
BITS = ["\\", '"', ",", "[", "]", "{", "}", ":", "\n", "\r", "\t", " ", "0", "9", "-", "+", ".", "e", "E", "\\u", "d800", "dc00", "ก", "ำ", "\u0301", "\U0001f600", "\u00df", "\u0000", "\u2028", "true", "null", "1e", "999999999999999999", "a", "ff"]


def changed(r, seeds):
    x = r.choice(seeds)
    for _ in range(r.randrange(8)):
        a, b = sorted((r.randrange(len(x) + 1), r.randrange(len(x) + 1)))
        way = r.randrange(6)
        if way == 0:
            x = x[:a] + x[b:]
        elif way == 1:
            x = x[:a] + r.choice(BITS) + x[a:]
        elif way == 2:
            x = x[:b] + x[a:]
        elif way == 3:
            y = r.choice(seeds)
            x = x[:a] + y[r.randrange(len(y) + 1):] + x[b:]
        elif way == 4:
            x = x[:a] + chr(r.choice([r.randrange(1, 128), r.randrange(0x80, 0xD800), r.randrange(0xE000, 0x11000)])) + x[a:]
        else:
            x = x[:a] + "".join(r.choice("0123456789") for _ in range(r.randrange(1, 25))) + x[a:]
        x = x[:3000]
    return x.replace(CUT, "")


def databases():
    """Small files as SQLite writes them."""
    out = []
    for size, code, many in ((512, "UTF-8", 12), (1024, "UTF-16le", 30), (4096, "UTF-8", 200)):
        with tempfile.TemporaryDirectory() as d:
            db = sqlite3.connect(f"{d}/a.db")
            db.execute(f"PRAGMA page_size = {size}")
            db.execute(f"PRAGMA encoding = '{code}'")
            db.execute("CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT, amount REAL, \"ชื่อ\" TEXT)")
            db.execute("CREATE TABLE u (x)")
            db.execute("CREATE INDEX i ON t (name)")
            db.executemany("INSERT INTO t VALUES (?, ?, ?, ?)", [(i, f"n{i % 7}", i / 4, "ไทย" * (i % 90)) for i in range(many)])
            db.executemany("INSERT INTO u VALUES (?)", [(1,), (None,), (2.5,), ("ก",), (1 << 60,), ("long " * 300,)])
            db.commit()
            db.close()
            with open(f"{d}/a.db", "rb") as f:
                out.append(f.read())
    return out


def damaged(r, seeds):
    x = bytearray(r.choice(seeds))
    for _ in range(r.choice([0, 1, 1, 2, 5, 40])):
        at = r.randrange(len(x) if r.random() < 0.6 else 120)
        way = r.randrange(5)
        if way < 3:
            x[at] = r.choice([0, 1, 2, 127, 128, 255, r.randrange(256), x[at] ^ 1 << r.randrange(8)])
        elif way == 3:
            to = r.randrange(len(x))
            size = min(r.randrange(1, 40), len(x) - max(at, to))
            x[to:to + size] = x[at:at + size]
        elif r.random() < 0.2:
            del x[max(at, 100):]
            break
    return bytes(x)


def run(command, where, env=None):
    try:
        o = limited.run(command, 600, cwd=where, env=env)
        return o.returncode, o.stdout, o.stderr
    except subprocess.TimeoutExpired:
        return "too long", b"", b""
    except limited.TooLarge:
        return "too large", b"", b""


def keep(target, seed, text):
    name = os.environ.get("FUZZ_KEEP", ".") + f"/fuzz-{target}-{seed}"
    with open(name, "w", encoding="utf-8", newline="") as f:
        f.write(text)
    print(f"{target}: seed {seed} differs, kept in {name}", flush=True)


def readers(tai, maker, target, until, seed):
    r = random.Random(seed)
    cases = wrong = rounds = 0
    whole = databases() if target == "database" else []
    unsteady = 0

    def place(some=None):
        for i, x in enumerate(files) if some is None else [(some, files[some])]:
            for end in ("", "-wal", "-shm", "-journal"):
                if os.path.exists(f"{d}/{i}.db{end}"):
                    os.remove(f"{d}/{i}.db{end}")
            with open(f"{d}/{i}.db", "wb") as f:
                f.write(x)

    with tempfile.TemporaryDirectory() as d:
        def agree(i, program):
            """The same answers for one file alone when SQLite's memory is the same in both."""
            with open(f"{d}/cases.txt", "w") as f:
                f.write(f"{i}.db")
            for moved in (0, 16, 64, 208, 4096):
                still = {**os.environ, "DYLD_INSERT_LIBRARIES": f"{d}/still.dylib", "STILL": str(moved)}
                seen = []
                for command in ([tai, "run", "main.tai"], [program]):
                    place(i)
                    seen.append((run(command, d, still), open(f"{d}/{i}.db", "rb").read()))
                if seen[0] != seen[1]:
                    return False
            return True

        if target == "database":
            subprocess.run(["clang", "-O1", "-dynamiclib", f"{HOME}/scripts/still_sqlite.c", "-lsqlite3", "-o", f"{d}/still.dylib"], check=True)
        with open(f"{d}/main.tai", "w") as f:
            f.write(f'for one in split(read_text("cases.txt"), "{CUT}") {{\n    {PROGRAMS[target]}\n}}\n')
        for cpu, out in (("arm64", "own"), ("arm64-guard", "guarded")):
            subprocess.run([maker, f"{HOME}/run", cpu, "main.tai", out], cwd=d, check=True, capture_output=True)
            os.chmod(f"{d}/{out}", 0o755)
        while time.time() < until:
            number = r.randrange(1 << 40)
            guarded = rounds % 10 == 9
            one = random.Random(number)
            count = 20 if guarded else 300 if target in ("frame", "database") else 2000
            all_of = [damaged(one, whole) if target == "database" else changed(one, SEEDS[target]) for _ in range(count)]
            if target == "frame":
                for i, x in enumerate(all_of):
                    data = x.encode()
                    if one.random() < 0.05:
                        at = one.randrange(len(data) + 1)
                        data = data[:at] + bytes([one.randrange(128, 256)]) + data[at:]
                    with open(f"{d}/{i}.csv", "wb") as f:
                        f.write(data)
                all_of = [f"{i}.csv" for i in range(len(all_of))]
            files = all_of if target == "database" else []
            if files:
                all_of = [f"{i}.db" for i in range(len(files))]
                place()
            with open(f"{d}/cases.txt", "w", encoding="utf-8", newline="") as f:
                f.write(CUT.join(all_of))
            known = run([tai, "run", "main.tai"], d)
            left = [open(f"{d}/{x}", "rb").read() for x in all_of] if files else 0
            if files:
                place()
            program = "./guarded" if guarded else "./own"
            own = run([program], d)
            if files and own != known:
                # With some damaged files SQLite reads past a page in memory and gives the same
                # program another answer the next time. scripts/still_sqlite.c takes that away.
                apart = [i for i in range(len(files)) if not agree(i, program)]
                if not apart:
                    unsteady += 1
                    own = known
                    left = [open(f"{d}/{x}", "rb").read() for x in all_of]
            same = not files or left == [open(f"{d}/{x}", "rb").read() for x in all_of]
            if own != known or not same:
                wrong += 1
                a, b = known[1].split(b"\n"), own[1].split(b"\n")
                print(next(((x, y) for x, y in zip(a, b) if x != y), (known[::2], own[::2])), flush=True)
                keep(target, number, CUT.join(open(f"{d}/{x}", "rb").read().decode(errors="replace") for x in all_of) if target in ("frame", "database") else CUT.join(all_of))
                if wrong > 5:
                    break
            cases += len(all_of)
            rounds += 1
    if unsteady:
        print(f"{target}: {unsteady} rounds where SQLite is not steady", flush=True)
    return cases, wrong


def source(tai, maker, until, seed):
    """Programs cut and joined at random: refused in the same words, or made. They are not run.

    The maker does not say "did you mean", so that part of a message is left out.
    """
    r = random.Random(seed)
    from_files = [os.path.join(HOME, "tests/cases/ok", x) for x in sorted(os.listdir(f"{HOME}/tests/cases/ok")) if x.endswith(".tai")]
    lines = [open(x, encoding="utf-8").read().split("\n") for x in from_files]
    cases = wrong = 0
    with tempfile.TemporaryDirectory() as d:
        while time.time() < until and wrong < 6:
            number = r.randrange(1 << 40)
            one = random.Random(number)
            names = []
            for k in range(20):
                x = list(one.choice(lines))
                for _ in range(one.randrange(1, 4)):
                    at = one.randrange(len(x))
                    way = one.randrange(4)
                    if way == 0:
                        del x[at]
                        x = x or [""]
                    elif way == 1:
                        x[at] = changed(one, [x[at] or " "])
                    elif way == 2:
                        x.insert(at, one.choice(one.choice(lines)))
                    else:
                        x[at], x[-1] = x[-1], x[at]
                with open(f"{d}/{k}.tai", "w", encoding="utf-8", newline="") as f:
                    f.write("\n".join(x))
                names.append(f"{k}.tai")
            for name in names:
                known = run([tai, "check", name], d)
                made = run([maker, f"{HOME}/run", "arm64", name, "made"], d)
                a = known[2].decode().split("\n")[0].replace("error: ", "", 1).split(" — help:")[0].split(" — did you mean")[0].rsplit(" [", 1)[0]
                said = (made[1] + made[2]).decode()
                if made[0] == 0:
                    fine = known[0] == 0
                else:
                    fine = known[0] != 0 and said.startswith(a) or known[0] == 0 and "does not work in the runner" in said.split("\n")[0]
                if not fine:
                    wrong += 1
                    print((a[:300], said[:300]), flush=True)
                    keep("source", number, open(f"{d}/{name}", encoding="utf-8", newline="").read())
                cases += 1
    return cases, wrong


def main():
    tai, maker, target, seconds = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), sys.argv[3], float(sys.argv[4])
    seed = int(sys.argv[5]) if len(sys.argv) > 5 else random.randrange(1 << 30)
    targets = [*PROGRAMS, "source"] if target == "all" else [target]
    bad = 0
    for t in targets:
        until = time.time() + seconds / len(targets)
        cases, wrong = source(tai, maker, until, seed) if t == "source" else readers(tai, maker, t, until, seed)
        print(f"{t}: {cases} cases, {wrong} rounds differ, seed {seed}", flush=True)
        bad += wrong
    sys.exit(bad > 0)


if __name__ == "__main__":
    main()
