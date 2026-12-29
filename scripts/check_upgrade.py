"""Data and projects of an older Tai in a newer one, and back again.

Usage: python3 scripts/check_upgrade.py OLD_TAI NEW_TAI
"""
import hashlib
from pathlib import Path
import re
import subprocess as sp
import sys
import tempfile

old, new = (str(Path(p).resolve()) for p in sys.argv[1:3])
work = Path(tempfile.mkdtemp(prefix="tai-upgrade-"))
passed = 0


def tai(program, *args, cwd=work, ok=True):
    done = sp.run([program, *map(str, args)], cwd=cwd, capture_output=True, text=True, encoding="utf-8", timeout=120)
    assert (done.returncode == 0) == ok, f"{args} ended with {done.returncode}:\n{done.stdout}{done.stderr}"
    return done.stdout


def file(name, text):
    (work / name).write_text(text, encoding="utf-8")
    return name


def good(what, condition, more=""):
    global passed
    assert condition, f"{what}\n{more}"
    passed += 1
    print("ok  ", what)


def digest(path):
    return hashlib.sha256((work / path).read_bytes()).hexdigest()


print("old:", tai(old, "--version").strip(), "  new:", tai(new, "--version").strip())

# A database with all kinds of values.
file("make.tai", """db = db_open("shop.sqlite")
db_execute(db, "CREATE TABLE items(name TEXT, count INTEGER, price REAL)", [])
db_execute(db, "INSERT INTO items VALUES(?,?,?)", ["ชา", 9007199254740993, 1.25])
db_execute(db, "INSERT INTO items VALUES('x', NULL, NULL)", [])
db_execute(db, "VACUUM INTO 'backup.sqlite'", [])
db_close(db)
""")
show = """db = db_open("NAME.sqlite")
for r in db_query(db, "SELECT name, count, price, typeof(count) AS kind FROM items ORDER BY rowid", []) { print(json_encode(r)) }
db_close(db)
"""
file("show.tai", show.replace("NAME", "shop"))
file("backup.tai", show.replace("NAME", "restored"))
file("add.tai", """db = db_open("shop.sqlite")
db_begin(db)
db_execute(db, "INSERT INTO items VALUES(?,?,?)", ["กาแฟ", 3, 0.1])
db_commit(db)
db_close(db)
""")
tai(old, "run", "make.tai")
before = tai(old, "run", "show.tai")
good("the new Tai reads the database", tai(new, "run", "show.tai") == before)
tai(new, "run", "add.tai")
after = tai(new, "run", "show.tai")
good("the new Tai adds a row", after.startswith(before) and "กาแฟ" in after, after)
good("the old Tai reads what the new one added", tai(old, "run", "show.tai") == after)
(work / "restored.sqlite").write_bytes((work / "backup.sqlite").read_bytes())
for name, program in (("old", old), ("new", new)):
    good(f"the backup has the rows from before, in the {name} Tai", tai(program, "run", "backup.tai") == before)

# A model that learned in the old one.
here = Path(__file__).resolve().parent.parent / "examples"
file("classify.tai", (here / "classify.tai").read_text(encoding="utf-8"))
file("infer.tai", (here / "infer_model.tai").read_text(encoding="utf-8"))
(work / "examples").mkdir()
(work / "examples/points.csv").write_bytes((here / "points.csv").read_bytes())
tai(old, "classify.tai", "model.tnn")
was = digest("model.tnn")
answers = tai(old, "infer.tai", "model.tnn")
numbers = lambda text: [float(x) for x in re.findall(r"\d+(?:\.\d+)?(?:e-?\d+)?", text)]
was_seen, seen = numbers(answers), numbers(tai(new, "infer.tai", "model.tnn"))
# Float32 has about seven digits, and the last one depends on how the sums are made.
good("the new Tai reads the model and gives the same answers within 0.000001",
     len(was_seen) == len(seen) and all(abs(a - b) <= 1e-6 for a, b in zip(was_seen, seen)), f"{was_seen}\n{seen}")
good("reading leaves the model as it was", digest("model.tnn") == was)

# A project with a package and pins.
tai(old, "new", "tools", "--lib")
tai(old, "new", "app")
app = work / "app"
tai(old, "add", "../tools", cwd=app)
lock = (app / "tai.lock").read_bytes()
said = tai(old, "run", cwd=app)
tai(new, "lock", "--check", cwd=app)
good("the new Tai accepts the pins", (app / "tai.lock").read_bytes() == lock)
good("the project says the same", tai(new, "run", cwd=app) == said)
tai(new, "test", cwd=app)
tai(new, "lock", cwd=app)
tai(old, "lock", "--check", cwd=app)
good("the old Tai accepts pins of the new one", True)

tai(old, "new", "room", "--studio")
tai(new, "check", cwd=work / "room")
tai(new, "test", cwd=work / "room")
good("a studio project of the old Tai passes its tests", True)
# Both keep programs they have turned into machine code. Going back and forth must not mix them.
file("again.tai", "fn f(n: Int) -> Int { if n < 2 { return n } return f(n - 1) + f(n - 2) }\nprint(f(20), 0.1 + 0.2)\n")
said = [tai(program, "run", "again.tai") for program in (old, new, old, new, old)]
good("the same program in turns in both", set(said) == {"6765 0.30000000000000004\n"}, str(said))
print(f"{passed} passed, files in {work}")
