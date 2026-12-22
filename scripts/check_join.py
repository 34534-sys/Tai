"""Compare Tai's stable join order to SQLite, with typed and missing keys."""
from pathlib import Path
import csv
import json
import random
import sqlite3
import subprocess
import sys
import tempfile

tai = Path(sys.argv[1]).resolve()
rng = random.Random(1600)
with tempfile.TemporaryDirectory() as tmp, sqlite3.connect(":memory:") as db:
    root = Path(tmp)
    source = root / "verify.tai"
    exe = root / "verify"
    source.write_text('''
paths = args()
schema = {"k":"Int?", "zone":"String?"}
a = read_csv_as(paths[0],schema)
b = read_csv_as(paths[1],schema)
inner = a |> inner_join(b,k,zone)
outer = a |> left_join(b,k,zone)
print(json_encode(inner.id))
print(json_encode(inner.id_right))
print(json_encode(outer.id))
print(json_encode(outer.id_right))
print(json_encode((a |> semi_join(b,k,zone)).id))
print(json_encode((a |> anti_join(b,k,zone)).id))
''')
    subprocess.run([tai, "build", source, "--native", "--release", "-o", exe], check=True)
    for name in ["a","b"]:
        db.execute(f"create table {name}(id integer, k integer, zone text)")
    for i in range(32):
        paths = []
        for name in ["a","b"]:
            paths.append(root / (name + ".csv"))
            count = 0 if (i,name) in [(0,"a"),(1,"b")] else rng.randrange(20,130)
            rows = [(j,rng.choice([None,-1,0,1,2,3]),
                     rng.choice(["ไทย","US","A,B","X\nY",None])) for j in range(count)]
            with paths[-1].open("w",encoding="utf8",newline="") as out:
                w=csv.writer(out)
                w.writerow(["id","k","zone"])
                w.writerows(rows)
            db.execute(f"delete from {name}")
            db.executemany(f"insert into {name} values(?,?,?)", rows)
        expected = []
        for kind in ["inner","left"]:
            pairs = db.execute(f"select a.id,b.id from a {kind} join b using(k,zone) order by a.id,b.id").fetchall()
            expected.extend([[x[j] for x in pairs] for j in [0,1]])
        for op in ["exists","not exists"]:
            stmt=f"select id from a where {op} (select 1 from b where a.k=b.k and a.zone=b.zone) order by id"
            expected.append([x[0] for x in db.execute(stmt)])
        for cmd in [[tai,"run",source], [exe]]:
            got = subprocess.check_output([*cmd,*paths],text=True)
            if [json.loads(line) for line in got.splitlines()] != expected:
                raise ValueError((i,cmd))
    print("32 SQLite datasets x four joins verified in both modes")
