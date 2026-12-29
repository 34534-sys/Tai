"""Programs and data of Tai 1.0 in a newer Tai: tests/compat/1.0.

Usage: python3 scripts/check_compat.py TAI                every file there, none of them changed
       python3 scripts/check_compat.py TAI --make         write data/ again, with the published 1.0

ok/, data.csv, examples/ and golden/ are the files of version 1.0.0-rc.6 with the answers it gave. data/ has
what that version wrote: a database, a model, tables and a project with a package and tai.lock.
Do not change these files so that a check passes. What 2.0 changes on purpose is in CHANGED, with
the place in MIGRATION.md that tells how to go on.
"""
from concurrent.futures import ThreadPoolExecutor
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess as sp
import sys
import tempfile

HOME = Path(__file__).resolve().parent.parent
FROM = HOME / "tests/compat/1.0"
END = ".exe" if os.name == "nt" else ""
# Name of a program: words of MIGRATION.md about it.
CHANGED = {}
ARGS = {"dataframe": "examples/sales.csv", "stats": "examples/samples.csv", "stream": "examples/sales.csv", "table_lesson": "examples/orders.csv"}
# As in tests/examples.rs: relative and absolute difference allowed where Float32 is used.
SINGLE = {n: (1e-4, 1e-9) for n in ("autograd", "classify", "network", "tensor", "train_device")}
SINGLE["xor"] = (1e-4, 1e-5)
NUMBER = re.compile(r"-?\d+(?:\.\d+)?(?:[eE][-+]?\d+)?")
MAKE = """db = db_open("shop.sqlite")
db_execute(db, "CREATE TABLE items(name TEXT, count INTEGER, price REAL)", [])
db_execute(db, "INSERT INTO items VALUES(?,?,?)", ["ชา", 9007199254740993, 1.25])
db_execute(db, "INSERT INTO items VALUES('x', NULL, NULL)", [])
d = dataframe({"ชื่อ": ["ก", "ข,\\"ค\\"", ""], "n": [1, na(), -3], "x": [0.1, 1e300, na()]})
db_write(db, "sheet", d)
db_execute(db, "VACUUM INTO 'backup.sqlite'", [])
db_close(db)
write_csv(d, "table.csv")
"""
SHOW = """for name in ["shop.sqlite", "backup.sqlite"] {
    db = db_open(name)
    for r in db_query(db, "SELECT name, count, price, typeof(count) AS kind FROM items ORDER BY rowid", []) { print(json_encode(r)) }
    print(db_frame(db, "SELECT * FROM sheet", []))
    db_close(db)
}
print(read_csv("table.csv"))
print(read_csv_as("table.csv", {"n": "Int?", "x": "Float64?"}).x)
"""
ADD = """db = db_open("shop.sqlite")
db_begin(db)
db_execute(db, "INSERT INTO items VALUES(?,?,?)", ["กาแฟ", 3, 0.1])
db_commit(db)
print(db_query(db, "SELECT count(*) AS n FROM items", [])[0].n)
db_close(db)
"""


def call(command, where, ok=True):
    o = sp.run([str(x) for x in command], cwd=where, capture_output=True, timeout=180, env={**os.environ, "TAI_LANG": "en"})
    out, err = (x.decode("utf-8", "replace").replace("\r\n", "\n") for x in (o.stdout, o.stderr))
    assert not ok or o.returncode == 0, f"{command[1:]} ended with {o.returncode}: {(out + err)[-600:]}"
    return out


def close(want, got, name):
    """The same text, with numbers as near as tests/examples.rs asks."""
    skip = lambda x: [l for l in x.split("\n") if not (name == "math" and l.startswith("elapsed ms"))]
    a, b = skip(want), skip(got)
    part, least = SINGLE.get(name, (1e-9, 0.0))
    for x, y in zip(a, b):
        if x != y and (NUMBER.sub("#", x) != NUMBER.sub("#", y) or any(
                abs(float(p) - float(q)) > max(part * max(abs(float(p)), abs(float(q))), least) for p, q in zip(NUMBER.findall(x), NUMBER.findall(y)))):
            return False
    return len(a) == len(b)


def same(want, got, name=""):
    assert want == got or name and close(want, got, name), f"wanted\n{want[:800]}\ngot\n{got[:800]}"


def everywhere(tai, program, words, where, app):
    """What it prints with run and when it is built, after tai check. {} is an empty folder."""
    call([tai, "check", program], where)
    call([tai, "build", program, "-o", app], where)
    out = []
    for command in ([tai, "run", program, *(["--"] if words else [])], [app]):
        with tempfile.TemporaryDirectory() as empty:
            out.append(call([*command, *(empty if x == "{}" else x for x in words)], where))
    return out


def one_case(tai, work, name):
    for got in everywhere(tai, f"ok/{name}.tai", ["{}"], work, work / f"made-{name}{END}"):
        same((FROM / f"ok/{name}.txt").read_text("utf-8"), got)


def one_example(tai, work, name):
    # Its own folder, because some leave files behind.
    d = work / f"example-{name}"
    d.mkdir()
    shutil.copytree(FROM / "examples", d / "examples")
    for got in everywhere(tai, f"examples/{name}.tai", [ARGS[name]] if name in ARGS else [], d, d / f"made{END}"):
        same((FROM / f"golden/{name}.txt").read_text("utf-8"), got, name)


def data(tai, work, _):
    d = work / "data"
    shutil.copytree(FROM / "data", d)
    said = lambda n: (FROM / f"data/{n}.txt").read_text("utf-8")
    (d / "add.tai").write_text(ADD, encoding="utf-8")
    model = (d / "model.tnn").read_bytes()
    same(said("show"), call([tai, "run", "show.tai"], d))
    same(said("answers"), call([tai, "run", "infer.tai", "--", "model.tnn"], d), "network")
    assert (d / "model.tnn").read_bytes() == model, "reading changed the model"
    same("3\n", call([tai, "run", "add.tai"], d))


def project(tai, work, _):
    d = work / "project"
    shutil.copytree(FROM / "data", d)
    app = d / "app"
    lock = (app / "tai.lock").read_bytes()
    call([tai, "lock", "--check"], app)
    same((FROM / "data/app.txt").read_text("utf-8"), call([tai, "run"], app))
    call([tai, "test"], app)
    call([tai, "lock"], app)
    assert (app / "tai.lock").read_bytes() == lock, "tai lock writes another tai.lock"


def make(tai):
    said = call([tai, "--version"], HOME).strip()
    assert said.startswith("Tai Core 1.0."), said
    d = FROM / "data"
    if d.exists():
        shutil.rmtree(d)
    d.mkdir()
    with tempfile.TemporaryDirectory() as t:
        (Path(t) / "make.tai").write_text(MAKE, encoding="utf-8")
        call([tai, "run", "make.tai"], t)
        for n in ("shop.sqlite", "backup.sqlite", "table.csv"):
            shutil.copy(Path(t) / n, d)
    (d / "show.tai").write_text(SHOW, encoding="utf-8")
    shutil.copy(FROM / "examples/infer_model.tai", d / "infer.tai")
    (d / "examples").mkdir()
    shutil.copy(FROM / "examples/points.csv", d / "examples")
    call([tai, "run", "examples/classify.tai", "--", d / "model.tnn"], FROM)
    call([tai, "new", "tools", "--lib"], d)
    call([tai, "new", "app"], d)
    call([tai, "add", "../tools"], d / "app")
    for n, command, where in (("show", ["show.tai"], d), ("answers", ["infer.tai", "--", "model.tnn"], d), ("app", [], d / "app")):
        (d / f"{n}.txt").write_bytes(call([tai, "run", *command], where).encode())
    (d / "made-by.txt").write_text(f"{said}, SHA-256 {hashlib.sha256(tai.read_bytes()).hexdigest()}\n", encoding="utf-8")
    print("made by", said)


def main():
    tai = Path(sys.argv[1]).resolve()
    if sys.argv[2:] == ["--make"]:
        return make(tai)
    advice = (HOME / "MIGRATION.md").read_text("utf-8")
    for name, words in CHANGED.items():
        assert words in advice, f"MIGRATION.md does not tell about {name}"
    work = Path(tempfile.mkdtemp(prefix="tai-compat-")).resolve()
    shutil.copytree(FROM / "ok", work / "ok")
    shutil.copy(FROM / "data.csv", work)
    jobs = [(one_case, f.stem) for f in sorted((FROM / "ok").glob("*.tai"))]
    jobs += [(one_example, f.stem) for f in sorted((FROM / "golden").glob("*.txt"))]
    jobs += [(data, "data"), (project, "project")]

    def tried(job):
        try:
            job[0](tai, work, job[1])
            return True
        except (AssertionError, OSError, sp.TimeoutExpired) as e:
            print(f"--- {job[0].__name__} {job[1]}{' (meant to change)' if job[1] in CHANGED else ''}\n{e}", flush=True)
            return job[1] in CHANGED

    try:
        with ThreadPoolExecutor(4) as pool:
            right = sum(pool.map(tried, jobs))
    finally:
        shutil.rmtree(work, ignore_errors=True)
    print(f"{right} of {len(jobs)} programs and data of 1.0 work, {len(CHANGED)} changed on purpose")
    sys.exit(right != len(jobs))


if __name__ == "__main__":
    main()
