"""`tai repl` and `tai repl --json` of the command without Rust against the core in Rust: every
program of the tests and of examples/ in pieces, as somebody types them, and then once more.
usage: check_pieces.py TAI TOOL [part of a name]

push_chain.tai is left out: the core copies the whole array at each of its rounds, which takes minutes.

What a piece prints may come in other parts. A mistake inside a function of an earlier piece has
the piece and line of that function in TOOL, where the core shows a line of the new piece.
TOOL checks a piece before it runs, so in a program with a mistake (tests/cases/bad and
whole/function_copy) it may tell the mistake earlier or in other words: these are counted apart."""
import concurrent.futures, json, os, pathlib, re, shutil, subprocess, sys, tempfile, threading

from two import WINDOWS, little, plain_places, remove

home = pathlib.Path(__file__).resolve().parent.parent
tai, tool = (os.path.abspath(x) for x in sys.argv[1:3])
wanted = sys.argv[3] if len(sys.argv) > 3 else ""
places = ["tests/cases/ok", "tests/cases/bad", "tests/cases/whole", "examples"]
work = pathlib.Path(tempfile.mkdtemp(prefix="tai-pieces-"))
alone = re.compile(r"\b(serve|serve_n|window|window_test|input|random|clock|clock_ms|monotonic_ms|cpu_count|workers|args|run|run_live|secret_env)\(")


def pieces(text):
    """At every line that starts something new when all brackets are closed."""
    out, now, deep = [], [], 0
    for line in text.lstrip("\ufeff").replace("\r\n", "\n").split("\n"):
        if now and deep <= 0 and line[:1] not in ("", " ", "\t", "}", ")", "]", "|", "/"):
            out.append("\n".join(now))
            now, deep = [], 0
        now.append(line)
        bare = re.sub(r'"(\\.|[^"\\])*"|//.*', "", line)
        deep += sum(bare.count(c) for c in "([{") - sum(bare.count(c) for c in ")]}")
    return out + ["\n".join(now)]


def notebook(program, all_pieces, folder, thai):
    env = little(PATH=os.environ["PATH"] if WINDOWS else "/usr/bin:/bin", HOME=str(work), TMPDIR=str(folder), TAI_LANG="th" if thai else "en")
    p = subprocess.Popen([program, "repl", "--json"], cwd=folder / "x", env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    late = threading.Timer(120, p.kill)
    late.start()
    out = []
    for src in all_pieces:
        p.stdin.write(json.dumps({"run": src}).encode() + b"\n")
        p.stdin.flush()
        said = {"print": ""}
        while True:
            line = p.stdout.readline()
            if not line:
                late.cancel()
                p.stdin.close()
                return out + [f"ended with {p.wait()}"]
            for name, x in json.loads(line).items():
                said[name] = said.get(name, "") + plain_places(x, folder) if name != "done" else True
            if "done" in said:
                break
        out.append(said)
    p.stdin.close()
    p.wait()
    late.cancel()
    return out


def plain(said):
    """A mistake without the places that differ."""
    if not isinstance(said, dict) or "error" not in said:
        return said
    e = said["error"]
    inside = re.search(r"(piece \d+: )", e)
    return {**said, "error": e, "inside": bool(inside)}


def same(a, b):
    if a == b:
        return True
    a, b = plain(a), plain(b)
    if not isinstance(a, dict) or not isinstance(b, dict) or not b.get("inside"):
        return False
    x, y = (re.sub(r"(piece \d+: )?(line|บรรทัด) \d+: ", "", s["error"].split("\n")[0]) for s in (a, b))
    return x == y and all(a.get(k) == b.get(k) for k in ("print", "value", "svg", "note"))


def one(job):
    place, name, thai = job
    text = (home / place / name).read_bytes().decode()
    todo = pieces(text)
    got = []
    for program in (tai, tool):
        folder = pathlib.Path(tempfile.mkdtemp(dir=work)).resolve()
        shutil.copytree(home / place, folder / "x")
        for data in ("data.csv", "rows.csv", "broken.csv"):
            shutil.copy(home / "tests/cases" / data, folder)
        got.append(notebook(program, todo + todo[-12:], folder, thai))
        remove(folder)
    return job, todo + todo[-12:], got


jobs = []
for place in places:
    for i, file in enumerate(sorted((home / place).glob("**/*.tai"))):
        name = file.relative_to(home / place).as_posix()
        if wanted in f"{place}/{name}" and name != "push_chain.tai" and not alone.search(file.read_text(encoding="utf-8")):
            jobs.append((place, name, i % 3 == 0))
wrong = count = early = 0
try:
    with concurrent.futures.ThreadPoolExecutor(6) as crew:
        for (place, name, thai), todo, (a, b) in crew.map(one, jobs):
            count += len(a)
            bad = [i for i in range(max(len(a), len(b))) if i >= len(a) or i >= len(b) or not same(a[i], b[i])]
            if place.endswith("bad") or name == "function_copy.tai":
                told = [i for i in bad if i < len(b) and isinstance(b[i], dict) and "error" in b[i]]
                early += len(told)
                # What comes after such a mistake is without the names of that piece.
                bad = [i for i in bad if not told or i < told[0]]
            if bad:
                wrong += len(bad)
                i = bad[0]
                print(f"--- {place}/{name}: piece {i + 1}, {len(bad)} different\n{todo[i][:300]}")
                for x in (a, b):
                    print("   ", str(x[i] if i < len(x) else "nothing")[:600])
finally:
    shutil.rmtree(work, ignore_errors=True)
print(f"{len(jobs)} programs, {count} pieces, {early} with the mistake told earlier or in other words, {wrong} different")
sys.exit(wrong > 0)
