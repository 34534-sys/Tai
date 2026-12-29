"""Every subcommand of the command `tai` without Rust, once or more, beside the core in Rust.

usage: check_commands.py TAI TOOL [part of a name]

TOOL gets a PATH with nothing in it but what a step names, so it has no Rust, C, linker or realpath.
Where the two must say the same, output, errors and exit code are compared. Where they cannot (times,
what only one of them has), the answer must look as written here, and is never empty.

What a system does not have must be said: `--sandbox`, `separate = true` and `--app` end with a reason
and exit code 1 on Linux and Windows."""
import json, os, re, subprocess, sys, tempfile, threading, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from two import WINDOWS, little, plain_places, remove

if not WINDOWS:
    import fcntl

tai, tool = (os.path.abspath(x) for x in sys.argv[1:3])
wanted = sys.argv[3] if len(sys.argv) > 3 else ""
# On a Mac: what starts a program of another system, tests/load.c. TAI_CPU says which system.
LOADER = os.environ.get("TAI_LOADER", "").split()
MAC = sys.platform == "darwin" and not LOADER
FOR_WINDOWS = WINDOWS or os.environ.get("TAI_CPU", "").startswith("windows")
NO_WALL = (1, "", "error: --sandbox does not work on this system yet, only on a Mac\n")
NO_PARTS = (1, "", "error: separate packages do not work on this system yet, only on a Mac\n")
TOP = Path(os.path.realpath(tempfile.mkdtemp(prefix="tai-commands-")))
END = ".exe" if WINDOWS else ""
PYTHON = sys.executable.replace("\\", "/")
found = {}


def case(name):
    def keep(f):
        found[name] = f
        return f

    return keep


class Place:
    def __init__(self, name, side):
        self.at = TOP / f"{name} {side}"
        self.side = side
        for d in ("tmp", "home", "bare", "งาน ก"):
            (self.at / d).mkdir(parents=True)
        self.work = self.at / "งาน ก"

    def write(self, name, text):
        (self.work / name).parent.mkdir(parents=True, exist_ok=True)
        (self.work / name).write_bytes(text.encode())

    def run(self, *words, typed="", thai=False, program=None, folder=".", path=None, time=60):
        env = little(PATH=path or str(self.at / "bare"), HOME=str(self.at / "home"), TMPDIR=str(self.at / "tmp"), TAI_LANG="th" if thai else "en")
        if WINDOWS:
            env["LOCALAPPDATA"] = str(self.at / "home")
        start = [program or (tai if self.side == "core" else tool)] if not isinstance(program, list) else program
        try:
            o = subprocess.run([*start, *words], cwd=self.work / folder, env=env, input=typed.encode(), capture_output=True, timeout=time)
        except subprocess.TimeoutExpired:
            return None, "", f"nothing after {time} seconds"
        said = [plain_places(x.decode(errors="replace"), self.at) for x in (o.stdout, o.stderr)]
        if FOR_WINDOWS and not WINDOWS:
            said = [x.replace("C:HERE", "HERE") for x in said]
        return (o.returncode, *said)


def same(name, files, steps, off_mac=None):
    """The same answer to each step, in English and Thai, and twice: the second time from the cache.

    off_mac: what both have to say on Linux and Windows, one for each step."""

    @case(name)
    def one():
        got = []
        for side in ("core", "own"):
            p = Place(name, side)
            for n, text in files.items():
                p.write(n, text)
            got.append([p.run(*s) if isinstance(s, list) else p.run(*s["words"], **{k: v for k, v in s.items() if k != "words"}) for s in steps])
        if off_mac and not MAC:
            # On a Mac load.c only imitates the system, so the core beside it has these.
            got[0] = got[0] if not LOADER else off_mac
            for s, a, want in zip(steps, got[0], off_mac):
                if a != want:
                    return f"{s}\n    core {str(a)[:900]}\n    want {str(want)[:900]}"
        for s, a, b in zip(steps, *got):
            if a != b or a[0] is None or a[0] > 255:
                return f"{s}\n    core {str(a)[:900]}\n    own  {str(b)[:900]}"


def twice(*words, **more):
    return [dict(words=words, thai=t, **more) for t in (False, False, True, True)]


HI = 'print("สวัสดี", args(), 3 + 4)\n'
BAD = 'print(1)\nx = [1, 2]\nprint(x[5])\n'
same("version, help", {}, [["--version"], ["-V"], ["--help"], ["-h"], ["none"], ["check"], ["bench", "a", "b"]])
same("run", {"ก ข.tai": HI, "bad.tai": BAD, "ask.tai": 'print(input("? "), input("? "))\n'},
     [*twice("run", "ก ข.tai", "a b", 'q"r', "ค\\", ""), *twice("ก ข.tai", "x"), *twice("run", "bad.tai"), *twice("run", "none.tai"), *twice("run", "ask.tai", typed="หนึ่ง\ntwo\n")])
# What another program writes on the same screen is no error of this one.
same("run another", {"o.tai": f'print(run_live("{PYTHON}", ["-c", "import sys; print(5, flush=True); print(6, file=sys.stderr); sys.exit(3)"]))\nprint(run("{PYTHON}", ["-c", "print(7)"])["code"])\nprint(attempt(run("not-there-at-all", [])).ok)\n'}, twice("run", "o.tai"))
same("run limits", {"w.tai": "while true { }\n", "m.tai": "var a = [1]\nwhile true { a = push(a, len(a)) }\n", "a.tai": HI},
     [*twice("run", "--max-time", "1", "w.tai"), *twice("run", "--max-memory", "300", "m.tai"), *twice("run", "--max-time", "50", "--max-memory", "900", "a.tai"), ["run", "--max-time", "x", "a.tai"], ["run", "--max-memory", "0", "a.tai"]])
same("check", {"a.tai": HI, "bad.tai": "print(nothing)\n", "s.tai": "x = (\n"}, [*twice("check", "a.tai"), *twice("check", "bad.tai"), *twice("check", "s.tai"), ["check", "none.tai"], ["check", "."]])
same("fmt", {"a.tai": "if true{print( 1 )}\n", "b.tai": "print(1)\n"}, [["fmt", "a.tai"], ["fmt", "a.tai", "--check"], ["fmt", "--write", "a.tai"], ["fmt", "a.tai", "--check"], ["fmt", "b.tai", "--check"], ["run", "a.tai"], ["fmt", "none.tai"]])
same("project", {}, [["new", "app"], ["new", "one", "--lib"], ["new", "art", "--studio"], ["new", "app"], dict(words=["add", "../one"], folder="app"), dict(words=["list"], folder="app"), dict(words=["tree"], folder="app"),
     dict(words=["lock"], folder="app"), dict(words=["lock", "--check"], folder="app"), dict(words=["audit"], folder="app"), dict(words=["fetch"], folder="app"), dict(words=["run"], folder="app"), dict(words=["run", "--", "x y"], folder="app"),
     dict(words=["check"], folder="app"), dict(words=["test"], folder="app"), dict(words=["vendor", "out"], folder="app"), dict(words=["remove", "one"], folder="app"), dict(words=["list"], folder="app"), dict(words=["run"], folder="art/src"), dict(words=["list"], folder=".")])
same("test", {"tai.toml": '[package]\nname = "app"\nversion = "0.1.0"\n', "tests/a.tai": "assert_eq(1, 1)\n", "tests/b.tai": "print(5)\nassert_eq(1, 2)\n", "tests/c.tai": "x = (\n", "tests/ง.tai": 'print("ก")\n'}, twice("test"))
same("--sandbox", {"a.tai": "print(1)\n"}, [["run", "--sandbox", "a.tai"], ["build", "a.tai", "--sandbox", "-o", "x"]], [NO_WALL, NO_WALL])
same("--app", {"a.tai": "print(1)\n"}, [["build", "a.tai", "--app"]], [(1, "", "error: --app requires macOS\n")])
same("separate", {"far/tai.toml": '[package]\nname = "far"\nversion = "0.1.0"\n', "far/src/lib.tai": "fn half(x) = x / 2.0\n", "app/src/main.tai": "import far\nprint(half(3.0))\n",
     "app/tai.toml": '[package]\nname = "app"\nversion = "0.1.0"\n[dependencies]\nfar = { path = "../far", separate = true }\n'}, [dict(words=[x], folder="app") for x in ("lock", "run", "run", "check")], [(0, "locked 1 local packages\n", ""), NO_PARTS, NO_PARTS, (0, "checked HERE/งาน ก/app/src/main.tai\n", "")])
same("Metal", {"a.tai": 'print(metal_available())\nset_device("auto")\nset_device("metal")\n'}, [["run", "a.tai"]], [(1, "false\n", 'error: a.tai: line 3: Metal requires macOS [T100]\n  3 | set_device("metal")\n    | ^\n')])
same("window", {"a.tai": """struct State { n: Int }
fn page(s) = column([text("n = " + str(s.n)), button("เพิ่ม", "more")])
fn change(s, e) = State(s.n + 1)
print(window_test(State(1), page, change, ["more"]))
"""}, twice("run", "a.tai"))


@case("build")
def build():
    p = Place("build", "own")
    p.write("a.tai", HI)
    p.write("bad.tai", BAD)
    p.write("app/tai.toml", '[package]\nname = "app"\nversion = "0.1.0"\n')
    p.write("app/src/main.tai", HI)
    end = ".exe" if FOR_WINDOWS else ""
    for words, said, made, answer in [
        (["build", "a.tai"], f"built a{end}\n", "a", 0), (["build", "a.tai", "-o", "ผล 1"], f"built ผล 1{end}\n", "ผล 1", 0), (["build", "bad.tai", "--release"], f"built bad{end}\n", "bad", 1),
        (["build", "a.tai", "--native", "-o", "n"], f"built n{end}\n", "n", 0), (["build"], f"built HERE/งาน ก/app/build/debug/app{end}\n", "app/build/debug/app", 0), (["build"], f"fresh HERE/งาน ก/app/build/debug/app{end}\n", "app/build/debug/app", 0)]:
        got = p.run(*words, folder="app" if len(words) == 1 else ".")
        if got != (0, said, ""):
            return f"{words}: {got}"
        got = p.run("a b", "ค", program=[*LOADER, str(p.work / (made + end))])
        if got[0] != answer or got[1] != ("1\n" if answer else "สวัสดี [a b, ค] 7\n") or bool(answer) != ("out of bounds" in got[2]):
            return f"{made}: {got}"
    got = p.run("build", "a.tai")
    if got != (1, "", f"error: a{end} already exists, delete it first or choose a new -o path\n"):
        return str(got)


@case("bench")
def bench():
    p = Place("bench", "own")
    p.write("a.tai", "var t = 0\nfor i in 0..1000 { t += i }\nprint(t)\n")
    got = p.run("bench", "a.tai")
    if got[0] != 0 or got[1] != "499500\n" * 10 or not re.fullmatch(r"median \d+\.\d{3} ms \(9 samples, 1 warmup, execution only\)\n", got[2]):
        return str(got)
    p.write("b.tai", BAD)
    got = p.run("bench", "b.tai")
    if got[0] != 1 or "index out of bounds" not in got[2]:
        return str(got)


@case("compare")
def compare():
    p = Place("compare", "own")
    work = "var t = 0\nfor i in 0..3000000 { t = (t * 7 + i) % 1000003 }\n"
    p.write("a.tai", work + 'print("score:", 0.5)\n')
    p.write("b.tai", work + 'print("score:", 0.75)\n')
    p.write("c.tai", 'print("score:", 1)\nfail("no")\n')
    got = p.run("compare", "a.tai", "b.tai", "c.tai", "--runs", "3")
    rows = {x.split()[0]: x for x in got[1].split("\n") if ".tai" in x[:6]}
    if len(rows) != 3 or "failed with exit code 1" not in rows["c.tai"]:
        return str(got)
    for n, score in (("a.tai", "0.5"), ("b.tai", "0.75")):
        took = re.search(r"([\d.]+) (ms|s) +([\d.]+) MB +([\d.]+) (ms|s) +([\d.]+)", rows[n])
        if not took or float(took[1]) <= 0 or float(took[4]) <= 0 or not 1 < float(took[3]) < 200 or took[6] != score:
            return rows[n] + "\n" + str(got)


@case("repl")
def repl():
    p = Place("repl", "own")
    typed = 'x = 3\nx * 2\nfn f(a) {\n    return a + 1\n}\n\nf(1)\nprint("ก", x)\nnothing\nname = input("? ")\nann\nname + "!"\nlog(1.0)\n:quit\n'
    got = p.run("repl", typed=typed)
    want = 'Tai Core VERSION  (:quit to exit)\ntai> tai> 6\ntai> ...> ...> tai> tai> 2\ntai> ก 3\ntai> tai> ? tai> ann!\ntai> 0\ntai> '
    if got[0] != 0 or re.sub(r"Core \S+", "Core VERSION", got[1]) != want or "unknown variable 'nothing'" not in got[2]:
        return str(got)


@case("repl --json")
def notebook():
    folder = Place("notebook", "own").at
    env = little(PATH=str(folder / "bare"), TAI_LANG="en", TMPDIR=str(folder / "tmp"))
    p = subprocess.Popen([tool, "repl", "--json"], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    late = threading.Timer(60, p.kill)
    late.start()

    def next_line():
        line = p.stdout.readline()
        return json.loads(line) if line else {"nothing": p.wait()}

    def say(**x):
        p.stdin.write(json.dumps(x).encode() + b"\n")
        p.stdin.flush()

    done = {"done": True}
    try:
        for asked, answers in [
            ({"run": "var n = 0"}, [done]), ({"run": 'print("go")\nwhile true { n += 1 }'}, [{"print": "go\n"}]), ({"stop": True}, ["stopped", done]), ({"run": "n > 0"}, [{"value": "true"}, done]),
            ({"run": 'input("ใคร? ")'}, [{"ask": "ใคร? "}]), ({"answer": "ฉัน"}, [{"value": "ฉัน"}, done]), ({"run": 'input("ใคร? ")'}, [{"ask": "ใคร? "}]), ({"stop": True}, ["stopped", done]),
            ({"run": "[1, 2][5]"}, ["out of bounds", done]), ({"run": "n = 5\nn"}, [{"value": "5"}, done])]:
            # The loop has to come around once before it is stopped.
            time.sleep(0.3 * ("stop" in asked))
            say(**asked)
            for want in answers:
                got = next_line()
                if got != want and not (isinstance(want, str) and want in got.get("error", "")):
                    return f"{asked}: {got} in place of {want}"
        p.stdin.close()
        if p.wait(20):
            return f"ends with {p.returncode}"
    finally:
        late.cancel()
        p.kill()


@case("lsp")
def lsp():
    o = subprocess.run([sys.executable, Path(__file__).with_name("check_lsp.py"), tool], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=120)
    if o.returncode:
        return (o.stdout + o.stderr)[-1500:]


def cache_of(p):
    """The folder with programs that were made, on whatever system."""
    return next(x for d in ("tmp", "home") for x in (p.at / d).glob("tai-programs*"))


@case("many at the same time")
def together():
    """The same program for the first time from many processes: each must run, whoever keeps it."""
    files = {"good.tai": 'print("a", args())\n', "bad.tai": BAD, "note.tai": "m = matrix([[1.0]])\nprint(1)\n"}
    for turn in range(3):
        p = Place(f"together {turn}", "own")
        core = Place(f"together {turn}", "core")
        for n, text in files.items():
            p.write(n, text), core.write(n, text)
        want = {n: core.run("run", n) for n in files}
        with ThreadPoolExecutor(18) as crew:
            for n, got in [(n, crew.submit(p.run, "run", n)) for _ in range(6) for n in files]:
                if got.result() != want[n]:
                    return f"{n}\n    core {want[n]}\n    own  {str(got.result())[:900]}"
        kept = {x.name: x for x in cache_of(p).iterdir()}
        for n in kept:
            if not re.fullmatch(r"[0-9a-f]{64}(\.notes)?", n) or n[:64] + ".notes" not in kept:
                return f"left in the cache: {sorted(kept)}"
        if len(kept) != 2 * len(files):
            return f"kept {sorted(kept)}"
        for n in files:
            if p.run("run", n) != want[n]:
                return f"{n} from the cache"


@case("a cache that cannot be used")
def no_cache():
    """What is kept only saves time. A program runs without it, and never from half a file."""
    p = Place("no cache", "own")
    core = Place("no cache", "core")
    files = {"good.tai": 'print("a", args())\n', "bad.tai": BAD}
    for n, text in files.items():
        p.write(n, text), core.write(n, text)
    want = {n: core.run("run", n) for n in files}

    def wrong(when):
        for n in files:
            for _ in range(2):
                got = p.run("run", n)
                if got != want[n]:
                    return f"{when}, {n}\n    core {want[n]}\n    own  {str(got)[:900]}"

    bad = wrong("at first")
    if bad:
        return bad
    kept = sorted(cache_of(p).iterdir())
    whole = {x: x.read_bytes() for x in kept}
    for part in (0, 40, 100, -1):
        for x in kept:
            if x.suffix != ".notes":
                x.write_bytes(whole[x][:part])
        bad = bad or wrong(f"cut at {part}")
        if bad:
            return bad
        if any(x.read_bytes() != whole[x] for x in kept):
            return f"cut at {part} and not made again"
    # Windows puts no file in the place of one that somebody has open. load.c knows that by the lock.
    for ends in ([".notes"], [""], [".notes", ""]):
        held = [open(x, "rb") for x in kept if x.suffix in ends]
        if not WINDOWS:
            for f in held:
                fcntl.flock(f, fcntl.LOCK_SH)
        for x in kept:
            if x.suffix != ".notes":
                x.write_bytes(b"half") if "" in ends else x.unlink()
        bad = bad or wrong(f"open: {ends}")
        for f in held:
            f.close()
        bad = bad or wrong(f"closed again: {ends}")
        if bad:
            return bad
    for ends in ([".notes"], [""], [".notes", ""]):
        for x in kept:
            remove(x) if x.is_dir() else x.exists() and x.unlink()
        for x in kept:
            if x.suffix in ends:
                x.mkdir()
        bad = bad or wrong(f"no place for {ends}")
        if bad:
            return bad
    remove(cache_of(p))
    for d in ("tmp", "home"):
        remove(p.at / d)
        (p.at / d).write_text("not a folder")
    return wrong("no folder")


@case("a stopped tai")
def stopped():
    """Whoever ends `tai run` ends the program too, also when it was made just now."""
    p = Place("stopped", "own")
    p.write("w.tai", 'print("begun")\nvar n = 0\nwhile true {\n    n += 1\n    var k = 0\n    while k < 20000000 { k += 1 }\n    overwrite_text("n.txt", str(n))\n}\n')
    env = little(PATH=str(p.at / "bare"), TMPDIR=str(p.at / "tmp"))
    if WINDOWS:
        env["LOCALAPPDATA"] = str(p.at / "home")
    if FOR_WINDOWS and not WINDOWS:
        return None  # load.c has no groups of processes
    run = subprocess.Popen([tool, "run", "w.tai"], cwd=p.work, env=env, stdout=subprocess.DEVNULL)
    for _ in range(300):
        time.sleep(0.1)
        if (p.work / "n.txt").exists():
            break
    else:
        run.kill()
        return "it never began"
    run.kill()
    run.wait()
    time.sleep(1)
    before = (p.work / "n.txt").read_text()
    time.sleep(1.5)
    if (p.work / "n.txt").read_text() != before:
        return "the program goes on"


names = [n for n in found if wanted in n]
bad = 0
try:
    with ThreadPoolExecutor(4) as pool:
        for n, wrong in zip(names, pool.map(lambda n: found[n](), names)):
            print(f"{n}: {'WRONG' if wrong else 'as it should be'}", flush=True)
            if wrong:
                bad += 1
                print("   ", wrong, flush=True)
finally:
    remove(TOP)
print(f"{len(names)} parts of the command, {bad} wrong")
sys.exit(bad > 0)
