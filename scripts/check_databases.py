#!/usr/bin/env python3
"""Random SQL, right and wrong, on databases in memory and in files, some of them damaged, checked as check_lower.py does.

usage: check_databases.py TAI [FIRST_SEED [SEEDS]]    with the same TAI_CPU, TAI_GUARD and TAI_ONLY
"""
import random

import check_lower

HEAD = """fn hidden(x) {
    box = [x, 1.5, "a"]
    return box[0]
}
fn see(d: Database, table: String) {
    got = attempt(db_frame(d, f"SELECT * FROM {table}", []))
    if !got.ok { print(got.error) } else {
        t: DataFrame = got.value
        print(nrow(t), names(t), t |> head(3))
        for n in names(t) { print(n, attempt(sum(t[n])), attempt(max(t[n])), is_na(t[n] == 1), slice(t[n], 0, min(5, nrow(t)))) }
    }
}
"""
WORDS = ["", "a", "ไทย", "it's", "two\\nlines", 'say \\"x\\"', "NULL", "1", "1.5", "a longer text than eight bytes"]
NAMES = ["a", "b", "ชื่อ", "c d", "select", "A", 'q"q']


class Program:
    any_mistake = True

    def __init__(self, seed):
        r = self.r = random.Random(seed)
        self.tables = ["t"]
        self.columns = r.sample(NAMES[:5], r.randrange(1, 5))
        self.count = 0
        self.file = f"d{seed}.db"
        place = ":memory:" if r.random() < 0.6 else self.file
        kinds = ["", " INTEGER", " REAL", " TEXT", " TEXT NOT NULL", " INTEGER UNIQUE", " BLOB", " REAL CHECK (1 < 2)"]
        # Both runs have the same folder, and an empty file is an empty database.
        lines = [f'overwrite_text("{self.file}", "")', f'db = db_open("{place}")', 'other = db', 'zero = from_codes([120, 0, 121])']
        made = ", ".join(self.named(n) + r.choice(kinds) for n in self.columns)
        lines.append(self.tried(f'db_execute(db, {self.words(f"CREATE TABLE t ({made})")}, [])'))
        for _ in range(r.randrange(3, 16)):
            lines += self.step()
        lines += [f'see(db, "{t}")' for t in self.tables]
        if r.random() < 0.7:
            lines += [r.choice(["db_close(db)", "db_close(other)"]), 'print(db, db == other, attempt(db_query(db, "SELECT 1", [])), attempt(db_begin(other)), attempt(db_close(db)))']
            if place != ":memory:":
                if r.random() < 0.4:
                    lines += self.damage()
                lines += [f'again = attempt(db_open("{place}"))', "print(again)"]
                lines += [f'if again.ok {{ see(again.value, "{t}") }}' for t in self.tables]
        elif r.random() < 0.3:
            lines += ['fail("stop")']
        self.text = HEAD + "\n".join(lines) + "\n"

    def damage(self):
        r = self.r
        out = [f'var bytes = read_bytes("{self.file}")']
        for _ in range(r.choice([1, 1, 3, 30])):
            at = r.choice(["len(bytes)", "len(bytes)", "min(len(bytes), 110)"])
            out.append(f"if len(bytes) > 0 {{ bytes[{r.randrange(1 << 30)} % {at}] = {r.choice([0, 1, 127, 128, 255, r.randrange(256)])} }}")
        if r.random() < 0.2:
            out.append(f"bytes = slice(bytes, 0, {r.randrange(1 << 30)} % (len(bytes) + 1))")
        return out + [f'overwrite_bytes("{self.file}", bytes)']

    def words(self, s):
        return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'

    def named(self, n):
        return '"' + n.replace('"', '""') + '"'

    def tried(self, call):
        self.count += 1
        return f"r{self.count} = attempt({call})\nprint(r{self.count})"

    def value(self):
        r = self.r
        return r.choice([
            str(r.randrange(-9, 99)), str(r.randrange(-9, 99)), str(r.choice([(1 << 63) - 1, -(1 << 62), 1 << 40])), f"{r.uniform(-99, 99):.3f}", r.choice(["0.1", "1e300", "-0.0", "2.0"]),
            '"' + r.choice(WORDS) + '"', '"' + r.choice(WORDS) + '"', "na()", "true", "false", "hidden(3)", 'hidden("h")', "zero", "f32(0.1)",
        ] + (["[1]", "{}", "db", "1e999", "sqrt(0.0) / 0.0", "print()"] if r.random() < 0.1 else []))

    def values(self, count):
        r = self.r
        if r.random() < 0.05:
            count += r.choice([-1, 1])
        if count == 0 and r.random() < 0.97:
            return "[]"
        if r.random() < 0.2:
            return "[" + ", ".join(str(r.randrange(99)) for _ in range(count)) + "]"
        return "[" + ", ".join(self.value() for _ in range(count)) + "]"

    def column(self):
        r = self.r
        return self.named(r.choice(self.columns if r.random() < 0.95 else NAMES))

    def table(self):
        r = self.r
        return r.choice(self.tables) if r.random() < 0.96 else "missing"

    def expression(self, deep):
        """SQL and how many values it wants."""
        r = self.r
        way = r.randrange(12)
        if deep == 0 or way < 4:
            return r.choice([(self.column(), 0), (self.column(), 0), ("?", 1), (str(r.randrange(-5, 50)), 0), ("'ก'", 0), ("NULL", 0), ("2.5", 0)] + ([("x'00ff'", 0), ("9e999", 0), ("CAST(x'ff41' AS TEXT)", 0)] if r.random() < 0.15 else []))
        a, i = self.expression(deep - 1)
        if way < 7:
            b, j = self.expression(deep - 1)
            return f"({a} {r.choice(['+', '-', '*', '/', '%', '||', '<', '=', 'IS', 'AND', 'OR'])} {b})", i + j
        if way == 7:
            return f"typeof({a})", i
        if way == 8:
            return f"hex({a})", i
        if way == 9:
            return f"{r.choice(['abs', 'length', 'upper', 'quote', 'round', 'char', 'zeroblob', 'nothing'])}({a})", i
        if way == 10:
            return f"(CASE WHEN {a} THEN 1 ELSE 'no' END)", i
        return f"CAST({a} AS {r.choice(['INTEGER', 'REAL', 'TEXT'])})", i

    def query(self):
        r = self.r
        wanted, count = [], 0
        for i in range(r.randrange(1, 4)):
            e, n = self.expression(r.randrange(3))
            name = r.choice(NAMES) if r.random() < 0.2 else f"n{i}"
            wanted.append(f"{e} AS {self.named(name)}" if r.random() < 0.9 else e)
            count += n
        sql = f"SELECT {', '.join(wanted)}"
        if r.random() < 0.85:
            sql += f" FROM {self.table()}"
            if r.random() < 0.5:
                e, n = self.expression(2)
                sql += f" WHERE {e}"
                count += n
            sql += r.choice(["", "", " ORDER BY 1", " ORDER BY rowid DESC", " LIMIT 2"])
        if r.random() < 0.1:
            sql = r.choice([
                "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < 300) SELECT x, x * 0.5 AS half, CASE WHEN x % 7 = 0 THEN NULL ELSE x END AS gaps, CASE WHEN x > 40 THEN 'late' ELSE NULL END AS late FROM n",
                "SELECT 1 AS a, 2 AS b, 3 AS c, 4 AS d, 5 AS e, 6 AS f, 7 AS g, 8 AS h, 9 AS i, 10 AS j UNION ALL SELECT 1, 'x', 2.5, NULL, 5, 6, 7, 8, 9, 10", "PRAGMA user_version", "PRAGMA table_info(t)", "PRAGMA user_version = 7",
                "SELECT * FROM sqlite_master", "", ";", "-- nothing", "SELECT 1; SELECT 2", "SELECT 1; ", "SELECT 1; -- end", "  \\n select 5 AS five", "SELEC", "VALUES (1, 2)", "EXPLAIN SELECT 1", "SELECT 1 AS \"\"", "SELECT char(97, 0, 98) AS z", "DELETE FROM t",
                "INSERT INTO t DEFAULT VALUES RETURNING rowid"])
            count = 0
            return '"' + sql.replace('AS ""', 'AS \\"\\"') + '"', self.values(0)
        return self.words(sql), self.values(count)

    def change(self):
        r = self.r
        table, way = self.table(), r.randrange(10)
        if way < 6:
            some = self.columns if r.random() < 0.8 else r.sample(self.columns, r.randrange(1, len(self.columns) + 1))
            verb = r.choice(["INSERT", "INSERT", "insert", "REPLACE", "INSERT OR IGNORE", "INSERT OR ROLLBACK", " \\n\\tInsert"])
            marks = ", ".join("?" for _ in some)
            return f"{verb} INTO {table}({', '.join(map(self.named, some))}) VALUES ({marks})", len(some)
        if way < 8:
            e, n = self.expression(2)
            f, m = self.expression(1)
            return f"UPDATE {table} SET {self.column()} = {e} WHERE {f}", n + m
        e, n = self.expression(2)
        return f"DELETE FROM {table} WHERE {e}", n

    def frame(self):
        r = self.r
        rows = r.choice([0, 1, 3, 8])
        kinds = [
            lambda: str(r.randrange(99)), lambda: r.choice([str(r.randrange(99)), "na()"]), lambda: f"{r.random():.3f}", lambda: r.choice(["0.5", "na()"]), lambda: '"' + r.choice(WORDS) + '"',
            lambda: r.choice(['"x"', "na()"]), lambda: r.choice(["true", "false"]), lambda: r.choice(["1", "2.5", '"m"', "na()"]), lambda: "na()"] + ([lambda: r.choice(["1", "[1]"]), lambda: r.choice(["1e999", "1.0"])] if r.random() < 0.15 else [])
        names = r.sample(NAMES, r.randrange(1, 5))
        body = ", ".join(self.words(n) + ": [" + ", ".join(k() for _ in range(rows)) + "]" for n in names for k in [r.choice(kinds)])
        out = f"dataframe({{{body}}})"
        if rows and r.random() < 0.4:
            q = self.words(names[0])
            out = r.choice([f"head({out}, {r.randrange(4)})", f"drop_na({out}, {q})", f"arrange({out}, {q})", f'filter({out}, {q}, "!=", 1)'])
        return out

    def step(self):
        r = self.r
        way = r.randrange(20)
        if way < 5:
            sql, count = self.change()
            q = self.words(sql).replace("\\\\n", "\\n").replace("\\\\t", "\\t")
            # The same text again takes the statement that was put aside.
            return [self.tried(f"db_execute(db, {q}, {self.values(count)})") for _ in range(r.randrange(1, 4))]
        if way < 9:
            sql, count = self.change()
            q = self.words(sql).replace("\\\\n", "\\n").replace("\\\\t", "\\t")
            rows = "[" + ", ".join(self.values(count) if r.random() < 0.99 else "5" for _ in range(r.choice([0, 1, 2, 5, 20]))) + "]"
            return [self.tried(f"db_many({r.choice(['db', 'other', 'hidden(db)'])}, {q}, {rows})")]
        if way < 14:
            sql, values = self.query()
            out = [self.tried(f"{r.choice(['db_query', 'db_query', 'db_frame', 'db_frame', 'db_execute'])}(db, {sql}, {values})") for _ in range(r.randrange(1, 3))]
            if r.random() < 0.1:
                # More than the number of statements that are put aside.
                out.append(f'for i in 0..{r.randrange(14, 40)} {{ print(attempt(db_query(db, "SELECT ? + " + str(i % {r.randrange(1, 30)}) + " AS n", [i]))) }}')
            return out
        if way < 16:
            return [self.tried(f"db_{r.choice(['begin', 'begin', 'commit', 'commit', 'rollback'])}(db)")]
        if way < 18:
            name = r.choice(["w", "w w", "t", 'w"w', "ตาราง"])
            if r.random() < 0.5 or name != "t":
                self.tables.append(self.named(name).replace('"', '\\"') if name != "w" else name)
                self.tables = [t for t in self.tables if "\\" not in t]
            return [self.tried(f"db_write(db, {self.words(name)}, {self.frame()})"), self.tried(f"db_frame(db, {self.words('SELECT * FROM ' + self.named(name))}, [])")]
        if way == 18:
            return [self.tried(f"db_execute(db, {self.words(r.choice(['DROP TABLE t', 'ALTER TABLE t ADD COLUMN extra', 'CREATE INDEX i ON t(' + self.column() + ')', 'PRAGMA foreign_keys = OFF', 'VACUUM', 'ALTER TABLE t RENAME TO s', 'CREATE TEMP TABLE k AS SELECT 1 AS one', 'SAVEPOINT tai_batch']))}, [])")]
        wrong = r.choice(["db_query(hidden(1), \"SELECT 1\", [])", "db_query(db, hidden(2), [])", 'db_execute(db, "SELECT 1", hidden(3))', "db_close(hidden(na()))", "db_open(hidden(4))", 'db_write(db, "z", hidden([1]))', "db_many(db, hidden(5), [])",
                          'db_open("no/such/place.db")', 'db_open(zero)', "db_begin(hidden([]))", "json_encode(hidden(db))", "hidden(db) + 1", 'db_execute(db, "SELECT 1" + zero, [])'])
        return [self.tried(wrong)]


if __name__ == "__main__":
    check_lower.Program = Program
    check_lower.main()
