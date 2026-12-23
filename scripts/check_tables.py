"""Compare DataFrame results with pandas, and SQLite tables with Python's sqlite3.
Also stop a program by force in the middle of a transaction and look at what is left.

Usage: python3 scripts/check_tables.py TAI [ROWS ...]
"""
import csv
import random
import sqlite3
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import pandas as pd

TAI = Path(sys.argv[1]).resolve()
SIZES = [int(n) for n in sys.argv[2:]] or [1000, 100_000]
CITIES = ["กรุงเทพ", "ขอนแก่น, เมือง", 'ร้าน "ดี"', "สอง\nบรรทัด", "Chiang Mai", ""]
PROGRAM = '''
schema = {"id":"Int", "shop":"Int?", "qty":"Int?", "price":"Float64?", "city":"String"}
t0 = clock_ms()
d = read_csv_as("data.csv", schema)
t1 = clock_ms()
above = d |> filter(price > 50) |> select(id, price)
unlike = d |> filter(qty != 3) |> select(id, qty)
sorted = d |> arrange(city, desc(price), qty) |> select(id)
down = d |> arrange(desc(qty)) |> select(id)
tax = d |> mutate(tax = price * 0.07) |> mutate(total = price * qty) |> select(id, tax, total)
groups = d |> drop_na(price) |> drop_na(shop) |> group_by(city, shop) |> summarize(n = count(), total = sum(price), avg = mean(price), low = min(price), high = max(price))
best = groups |> arrange(desc(total), shop)
shops = read_csv("shops.csv")
both = d |> left_join(shops, shop) |> select(id, area)
only = d |> inner_join(shops, shop) |> select(id, area)
none = d |> anti_join(shops, shop) |> select(id)
t2 = clock_ms()
scan = scan_csv_as("data.csv", schema) |> filter(price > 50) |> drop_na(shop) |> mutate(tax = price * 0.07) |> group_by(city, shop) |> summarize(n = count(), total = sum(tax))
whole = d |> filter(price > 50) |> drop_na(shop) |> mutate(tax = price * 0.07) |> group_by(city, shop) |> summarize(n = count(), total = sum(tax))
assert_eq(scan, whole)
t3 = clock_ms()
db = db_open("out.sqlite")
assert_eq(db_write(db, "data", d), nrow(d))
assert_eq(db_write(db, "best", best), nrow(best))
back = db_frame(db, "SELECT * FROM data", [])
db_close(db)
t4 = clock_ms()
assert_eq(back |> mutate(x = price * 1) |> drop_na(x) |> summarize(s = sum(x)), d |> mutate(x = price * 1) |> drop_na(x) |> summarize(s = sum(x)))
above |> write_csv("above.csv")
unlike |> write_csv("unlike.csv")
sorted |> write_csv("sorted.csv")
down |> write_csv("down.csv")
tax |> write_csv("tax.csv")
groups |> write_csv("groups.csv")
best |> write_csv("best.csv")
both |> write_csv("both.csv")
only |> write_csv("only.csv")
none |> write_csv("none.csv")
print(t1 - t0, t2 - t1, t3 - t2, t4 - t3)
'''


def read(path):
    kinds = {"id": "Int64", "shop": "Int64", "qty": "Int64", "area": "string", "city": "string"}
    # Only an empty cell is missing, and an empty name stays text.
    d = pd.read_csv(path, dtype={"city": "string"}, keep_default_na=False, na_values={
        k: ["", "NA"] for k in ["shop", "qty", "price", "area", "tax", "total"]})
    return d.astype({k: v for k, v in kinds.items() if k in d})


def same(name, got, want):
    want = want.reset_index(drop=True)
    want = want.astype({k: got[k].dtype for k in want if k in got})
    # Sums may differ in the last digits, because Tai adds with a correction.
    pd.testing.assert_frame_equal(got, want, check_exact=False, rtol=1e-12, atol=0, obj=name)


def expected(d, shops):
    out = {
        "above": d[d.price > 50][["id", "price"]],
        "unlike": d[(d.qty != 3).fillna(False).astype(bool)][["id", "qty"]],
        "down": d.sort_values("qty", ascending=False, kind="stable", na_position="last")[["id"]],
        "sorted": d.assign(c=[s.encode() for s in d.city]).sort_values(
            ["c", "price", "qty"], ascending=[True, False, True], kind="stable", na_position="last")[["id"]],
        "tax": pd.DataFrame({"id": d.id, "tax": d.price * 0.07, "total": d.price * d.qty.astype(float)}),
    }
    g = d.dropna(subset=["price", "shop"]).groupby(["city", "shop"], sort=False).price
    groups = g.agg(n="count", total="sum", avg="mean", low="min", high="max").reset_index()
    out["groups"] = groups
    out["best"] = groups.sort_values(["total", "shop"], ascending=[False, True], kind="stable")
    # pandas matches missing keys with each other, Tai and SQL do not.
    known = shops.dropna(subset=["shop"])
    out["both"] = d.merge(known, on="shop", how="left")[["id", "area"]]
    out["only"] = d.dropna(subset=["shop"]).merge(known, on="shop")[["id", "area"]]
    out["none"] = d[~d.shop.isin(known.shop)][["id"]]
    return out


for rows in SIZES:
    rng = random.Random(rows)
    with tempfile.TemporaryDirectory() as tmp:
        dir = Path(tmp)
        with (dir / "data.csv").open("w", newline="", encoding="utf-8") as f:
            out = csv.writer(f)  # Writes CRLF.
            out.writerow(["id", "shop", "qty", "price", "city"])
            for i in range(rows):
                gap = lambda x: rng.choice(["", "NA"]) if rng.random() < 0.05 else x
                out.writerow([i, gap(rng.randrange(60)), gap(rng.randrange(-5, 9)),
                              gap(round(rng.uniform(0, 100), 2)), rng.choice(CITIES)])
        with (dir / "shops.csv").open("w", newline="", encoding="utf-8") as f:
            out = csv.writer(f, lineterminator="\n")
            out.writerow(["shop", "area"])
            # Every fifth shop is there twice, and some are not there.
            for i in range(50):
                out.writerows([[i, f"เขต{i}"]] * (2 if i % 5 == 0 else 1))
        (dir / "main.tai").write_text(PROGRAM, encoding="utf-8")
        p = subprocess.run([TAI, "run", "main.tai"], cwd=dir, capture_output=True, text=True)
        assert p.returncode == 0, p.stdout + p.stderr
        start = time.perf_counter()
        d = read(dir / "data.csv")
        load = time.perf_counter()
        want = expected(d, read(dir / "shops.csv"))
        done = time.perf_counter()
        for name, table in want.items():
            same(name, read(dir / f"{name}.csv"), table)
        with sqlite3.connect(dir / "out.sqlite") as db:
            kept = db.execute("SELECT * FROM data").fetchall()
            kinds = [r[2] for r in db.execute("PRAGMA table_info(data)")]
        assert kinds == ["INTEGER", "INTEGER", "INTEGER", "REAL", "TEXT"], kinds
        plain = [tuple(None if pd.isna(x) else x for x in r) for r in d.itertuples(index=False)]
        assert kept == plain
        ms = [float(x) for x in p.stdout.split()]
        print(f"{rows} rows: {len(want)} tables match pandas, SQLite rows match. Tai ms: read {ms[0]:.1f}, "
              f"compute {ms[1]:.1f}, stream and whole {ms[2]:.1f}, SQLite {ms[3]:.1f}. "
              f"pandas ms: read {(load - start) * 1e3:.1f}, compute {(done - load) * 1e3:.1f}")

# Nothing of an unfinished transaction may be left, even when the program had no chance
# to undo it. Wait until SQLite no longer keeps all of it in memory and the file has grown.
with tempfile.TemporaryDirectory() as tmp:
    dir = Path(tmp)
    (dir / "write.tai").write_text('''
db = db_open("shop.sqlite")
db_execute(db, "CREATE TABLE t (n INTEGER, s TEXT)", [])
db_many(db, "INSERT INTO t VALUES (?, ?)", [[1, "a"], [2, "b"], [3, "c"]])
db_begin(db)
db_execute(db, "DELETE FROM t WHERE n < 3", [])
var long = "ข้อความ"
for k in 0..3 { long = long + long }
var i = 0
while true {
    db_execute(db, "INSERT INTO t VALUES (?, ?)", [i, long])
    i += 1
}
''', encoding="utf-8")
    (dir / "read.tai").write_text('''
db = db_open("shop.sqlite")
print(db_query(db, "PRAGMA integrity_check", [])[0].integrity_check)
for row in db_query(db, "SELECT * FROM t ORDER BY n", []) { print(row.n, row.s) }
''', encoding="utf-8")
    p = subprocess.Popen([TAI, "run", "write.tai"], cwd=dir)
    file, until = dir / "shop.sqlite", time.time() + 60
    while not file.exists() or file.stat().st_size < 5_000_000:
        assert p.poll() is None and time.time() < until, "the file did not grow"
        time.sleep(0.02)
    p.kill()
    p.wait()
    size = file.stat().st_size
    assert (dir / "shop.sqlite-journal").exists()
    left = subprocess.check_output([TAI, "run", "read.tai"], cwd=dir, text=True).split()
    assert left == ["ok", "1", "a", "2", "b", "3", "c"], left
    print(f"Stopped by force with {size / 1e6:.1f} MB written: the 3 rows from before are intact")
