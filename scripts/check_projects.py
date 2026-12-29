"""Compares projects and packages of two commands `tai`: what each step says, how it ends and every file it leaves.

    python3 scripts/check_projects.py KNOWN NEW [part of a name]

Git packages come from folders of this script, never from the network."""
import os, re, shutil, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

from two import remove

known, new = (os.path.abspath(x) for x in sys.argv[1:3])
part = sys.argv[3] if len(sys.argv) > 3 else ""
# What starts the programs that NEW builds, when they are for another system: tests/load.c.
loader = os.environ.get("TAI_LOADER", "").split()
TOP = os.path.realpath(tempfile.mkdtemp(prefix="tai-projects-")).replace(os.sep, "/")
W = lambda path, text: ("write", path, text)
X = lambda path: ("remove", path)
L = lambda path, to: ("link", path, to)
T = lambda folder, *words: ("tai", folder, words)
G = lambda name, tag, text, more="": ("release", name, tag, text, more)
URL = "https://example.test/"
HEAD = '[package]\nname = "app"\nversion = "0.1.0"\n'
LIBS = [T("", "new", "one", "--lib"), T("", "new", "two", "--lib"), T("", "new", "three", "--lib")]
APP = [T("", "new", "app")]
look = [T("app", x) for x in ("list", "tree", "audit")]

def edits(toml):
    """Adds, removes and copies with this text in tai.toml."""
    return LIBS + APP + [W("app/tai.toml", toml), T("app", "lock"), T("app", "add", "../two"), T("app", "add", "../two"),
        T("app", "add", "../three"), T("app", "remove", "one"), T("app", "remove", "one"), T("app", "remove", "two"), *look]
def copies(toml, git=False):
    start = [G("one", "v1.0.0", "fn one_f(x) = x + 1\n")] if git else []
    return start + LIBS + APP + [T("two", "add", "../three"), W("app/tai.toml", toml), T("app", "fetch"), T("app", "lock"), T("app", "vendor", "../copy"),
        T("copy", "tree"), T("copy", "lock", "--check"), T("copy", "test"), T("copy", "run"), T("app", "vendor", "../copy")]

CASES = {
    "new": [T("", "new", x) for x in ("a", "a", "a-b", "9a", "while", "a.b", "../x.y", "..", ".", "/", "", "ไทย", "deep/er", "a/")]
        + [T("", "new"), T("", "new", "b", "--lib"), T("", "new", "c", "--studio"), T("", "new", "--lib"), T("", "new", "d", "--other"), T("", "new", "d", "--lib", "x"),
           T("a", "run"), T("a", "test"), T("b", "check"), T("b", "run"), T("b", "test"), T("c", "test"), T("c", "check"), T("a/src", "check")],
    "nowhere": [T("", x) for x in ("run", "check", "build", "bench", "test", "list", "tree", "audit", "fetch", "vendor", "lock")]
        + [T("", "add", "x"), T("", "remove", "x"), T("", "run", "--", "x")],
    "usage": APP + [T("app", *x.split()) for x in ("lock x", "lock --check x", "tree x", "list x", "fetch x", "audit x", "vendor a b", "vendor --x", "add", "add a b", "add a --tag b",
        "remove", "remove a b", "test x", "bench a b", "check a b", "remove nothing", "add nothing", "add ../nothing", "add " + URL + "x", "add http://x --tag v1", "add x://y --tag v1",
        "add " + URL + "x --tag -v", "run -- a b", "run x.tai", "compare", "compare a.tai", "nothing")],
    "tests": APP + [W("app/tests/" + n, s) for n, s in {
        "a.tai": 'print("a")\nassert_eq(1, 2)\n', "b.tai": "x = 1 +\n", "c.tai": "import none\n", "d.tai": 'x = "a" + 1\nprint(x)\n', "e.tai": "import lib\nprint([1][3])\n",
        "f.tai": 'fail("one\\ntwo — help: no")\n', "g.tai": 'print("last")\nfail("")\n', "h.tai": "print(nothing)\n", "i.tai": 'fail("  9 | x\\n    | ^")\n', "j.tai": "print(args())\n",
        "k.nora": "print(1)\n", "l.txt": "x", "m.tai": "import bad\nprint(1)\n", "n.tai": "import worse\nworse(1)\n", "o.tai": "fn f(x) = f(x + 1) + 1\nprint(f(1))\n",
        "p.tai": 'print(input())\n', "q.tai": "enum A { B, C }\nmatch B { C { print(1) }\n else { fail(\"else\") } }\n"}.items()]
        + [W("app/src/bad.tai", "fn bad(\n"), W("app/src/worse.tai", "fn worse(x) {\n    return [1][x]\n}\n"), ("mkdir", "app/tests/z.tai"), L("app/tests/r.tai", "basic.tai"),
           T("app", "test"), T("app/tests", "test"), X("app/tests"), T("app", "test"), ("mkdir", "app/tests"), T("app", "test")],
    "build": APP + [T("app", "build"), T("app", "build"), ("start", "app/build/debug/app"), W("app/src/main.tai", "print(1)\n"), T("app", "build"), T("app", "build", "--release"),
        T("app", "build", "-o", "x"), T("app", "build", "-o", "x"), T("app", "build", "-o", "no/x"), ("start", "app/x"), W("app/build/debug/app", "other"),
        T("app", "build"), X("app/build/debug/app"), T("app", "build"), W("app/build/debug/app.tai-cache", "other"), T("app", "build"), X("app/build/debug/app.tai-cache"), T("app", "build"), T("app", "build", "-o", "x.v1"), T("app", "build", "-o", "x.v1"), T("app", "build", "-o", ".x"),
        W("app/src/main.tai", "print(\n"), T("app", "build"), T("app", "check"), T("app", "run"), X("app/src/main.tai"), T("app", "check"), T("app", "run"), T("app", "build")],
    "graph": LIBS + APP + [T("two", "add", "../one"), T("three", "add", "../one"), T("app", "add", "../two"), T("app/src", "add", "../../three"), *look, T("one", "add", "../two"),
        W("app/src/main.tai", "import two\nimport three\nprint(two_double(1), three_double(2))\n"), T("app", "run"), W("one/src/lib.tai", "fn one_double(x) = x * 5\n"), T("app", "run"),
        T("app", "list"), T("app", "lock", "--check"), T("app", "fetch"), T("app", "lock"), T("app", "run"), T("app", "remove", "two"), T("app", "run"), X("three"), *look, T("app", "remove", "three")],
    "locks": LIBS + APP + [T("app", "add", "../one"), W("app/tai.lock", "x"), T("app", "lock"), T("app", "add", "../two"), T("app", "vendor"), X("app/tai.lock"), T("app", "run"), T("app", "vendor"),
        L("app/tai.lock", "../one/tai.lock"), T("app", "lock"), L("app/tai.lock", "none/tai.lock"), T("app", "lock"), T("app", "add", "../two"), L("app/tai.lock", "../one/tai.toml"), T("app", "lock"), X("app/tai.lock"), T("app", "lock"), X("one/src/lib.tai"), T("app", "list"), W("one/src/lib.tai", "fn a(\n"), T("app", "lock"), T("app", "audit"),
        L("one/src/more.tai", "../tests/basic.tai"), T("app", "lock")],
    "edit plain": edits(HEAD + '\n[dependencies]\none = "../one"\n'),
    "edit none": edits(HEAD),
    "edit notes": edits("# top\n" + HEAD + '# about\n\n[dependencies] # these\n# the first\none = "../one" # why\n# after\n\n# about more\n[more]\nx = 1\n'),
    "edit quotes": edits(HEAD + "[dependencies]\n'one' = '../one'\n[permissions]\nread = [\n  'a',\n]"),
    "edit tables": edits(HEAD + '[dependencies.one]\npath = "../one"\npermissions = ["read"]\n\n[more]\ny = [1, 2]\n'),
    "edit windows": edits((HEAD + '\n[dependencies]\none = "../one"\n').replace("\n", "\r\n")),
    "edit inline": edits(HEAD + '[dependencies]\none = { path = "../one", permissions = ["read", "write"] }\nthree = "../three"\n'),
    "copy plain": copies(HEAD + '\n[dependencies]\none = "../one"\ntwo = "../two"\n'),
    "copy inline": copies(HEAD + '\n[dependencies]\none = { path = "../one", permissions = ["read"] }\ntwo = { permissions = [], path = "../two" } # two\n[permissions]\nread = ["x"]\n'),
    "copy git": copies(HEAD + f'\n[dependencies]\none = {{ git = "{URL}one", tag = "v1.0.0" }}\ntwo = "../two"\n', True),
    "copy git rights": copies(HEAD + f'\n[dependencies]\none = {{ git = "{URL}one", tag = "v1.0.0", permissions = ["read"] }}\n', True),
    "copy tables": copies(HEAD + f'\n[dependencies.one]\ngit = "{URL}one"\ntag = "v1.0.0"\n\n[dependencies.two]\npath = "../two"\npermissions = []\n', True),
    "copy odd": LIBS + APP + [T("app", "vendor", "src/x"), T("app", "vendor", "tests/x"), T("app", "vendor", "no/x"), T("app", "vendor", "/"), T("app", "vendor", ".."), W("one/NOTICE", "n"), W("app/LICENSE", "l"),
        T("app", "add", "../one"), ("mkdir", "app/src/deep"), W("app/src/deep/a.tai", "x = 1"), W("app/src/a.txt", "x"), T("app", "vendor"), T("app", "vendor", "portable/more/"), T("app", "vendor", "portable/"),
        L("app/src/b.tai", "a.txt"), T("app", "vendor", "../late"), X("app/src"), T("app", "vendor", "../later")],
    "git": APP + [G("shout", "v1.0.0", "fn shout(s) = upper(s)\n"), T("app", "add", URL + "shout", "--tag", "v1.0.0"), T("app", "add", URL + "shout", "--tag", "v1.0.0"), *look,
        W("app/src/main.tai", 'import shout\nprint(shout("hi"))\n'), T("app", "run"), T("app", "check"), T("app", "fetch"), W("app/.tai/packages/shout/src/lib.tai", "x"), T("app", "run"), T("app", "fetch"), T("app", "run"),
        G("shout", "v1.0.0", 'fn shout(s) = read_text(s)\n'), X("app/.tai"), T("app", "run"), T("app", "fetch"), G("shout", "v2.0.0", 'fn shout(s) = read_text(s)\nfn more(s) = run(s, [])\n'),
        T("app", "add", URL + "shout", "--tag", "v2.0.0"), W("app/tai.toml", HEAD + f'[dependencies]\nshout = {{ git = "{URL}shout", tag = "v2.0.0" }}\n'), T("app", "fetch"), T("app", "lock"), T("app", "audit"), T("app", "run"),
        T("app", "add", URL + "shout", "--tag", "main"), T("app", "add", URL + "none", "--tag", "v1"), T("app", "remove", "shout"), T("app", "add", URL + "shout", "--tag", "v9"), T("app", "add", URL + "shout", "--tag", "main")],
    "git below": APP + [G("a", "v1", "fn a(s) = s\n"), G("a", "v2", "fn a(s) = s\n"), G("b", "v1", "import a\nfn b(s) = a(s)\n", f'a = {{ git = "{URL}a", tag = "v1" }}\n'),
        G("c", "v1", "import a\nfn c(s) = a(s)\n", f'a = {{ git = "{URL}a", tag = "v2" }}\n'), G("d", "v1", "fn d(s) = s\n", 'a = "../a"\n'), T("app", "add", URL + "b", "--tag", "v1"), *look,
        T("app", "add", URL + "c", "--tag", "v1"), T("app", "add", URL + "d", "--tag", "v1"), T("app", "vendor", "../copy"), T("copy", "tree"), T("copy", "audit"), T("app", "remove", "b"), *look],
    "rights": LIBS + [T("two", "add", "../one"), W("one/src/lib.tai", 'fn one_f(p) = read_text(p)\nfn one_g(p) {\n    write_text(p, "x")\n    x = run("ls", [])\n    copy_file(p, p)\n}\n')]
        + APP + sum([[W("app/tai.toml", HEAD + x), T("app", "lock"), *look, T("app", "run")] for x in (
            '[dependencies]\none = "../one"\n', '[dependencies]\ntwo = { path = "../two", permissions = ["read"] }\n', '[dependencies]\ntwo = { path = "../two", permissions = ["read", "fly"] }\n',
            '[dependencies]\ntwo = "../two"\n[permissions]\nread = ["a"]\n', '[dependencies]\ntwo = { path = "../two", separate = true, permissions = ["run"] }\n', '[dependencies]\ntwo = { path = "../two", separate = 1 }\n')], []),
    "wrong": LIBS + APP + sum([[W("app/tai.toml", x), T("app", "lock"), T("app", "run"), T("app", "add", "../one"), T("app", "remove", "one")] for x in (
        "", "x", "[package]\n", '[package]\nname = "a b"\nversion = "1.0.0"\n', '[package]\nname = "app"\nversion = "1.0"\n', HEAD + "dependencies = 3\n", HEAD + "[dependencies]\none = 3\n",
        HEAD + '[dependencies]\ntwo = "../one"\n', HEAD + '[dependencies]\none = { path = "../one", x = 1 }\n', HEAD + '[dependencies]\none = { git = "x" }\n',
        HEAD + '[dependencies]\none = { git = "http://x", tag = "v1" }\n', HEAD + '[dependencies]\none = { git = "https://x", tag = "-v1" }\n', HEAD + '[dependencies]\none = "../none"\n')], []),
}
# The parser of TOML has its own words. For a mistake in a package the core shows that line of the
# main program, which is another one.
def plain(text, root):
    # Windows: the core writes the folders with \\ and puts \\\\?\\ before them, for C:/a. On a Mac load.c puts C: before a name.
    if os.name == "nt": text = text.replace("\\\\?\\", "").replace("\\\\", "/").replace("\\", "/")
    root = root.replace("\\", "/")
    text = text.replace("C:" + root, "ROOT").replace(root, "ROOT").replace(".exe\n", "\n")
    text = re.sub(r"\.tai-vendor-\d+|\.tai-build-\d+|new-\d+", "TEMPORARY", text)
    text = re.sub(r"[0-9a-f]{64}", lambda m: "HASH", text) if "tai-build-v1" in text else text
    text = re.sub(r"(package \w+, \S+ \d+: .*?)( \[T100\]\n.*\n.*\^)?\n", r"\1\n", text).replace("] , path", "], path")
    return re.sub(r"(tai\.toml: )(TOML parse error.*|(line|บรรทัด) \d+: .*)", r"\1TOML", text, flags=re.S)
def state(root):
    out = {}
    for base, dirs, files in os.walk(root):
        dirs[:] = [d for d in dirs if not (base == root and d in ("git", "tmp"))]
        for n in files + [d for d in dirs if not os.listdir(os.path.join(base, d))]:
            p = os.path.join(base, n); short = os.path.relpath(p, root).replace(os.sep, "/").replace(".exe", "")
            if os.path.islink(p): out[short] = "-> " + os.readlink(p)
            elif os.path.isdir(p): out[short] = "folder"
            else:
                data = open(p, "rb").read()
                out[short] = ("" if os.name == "nt" or loader else f"{os.stat(p).st_mode & 0o777:o} ") + ("program" if data[:4] in (b"\xcf\xfa\xed\xfe", b"\x7fELF") or data[:2] == b"MZ" else plain(data.decode("utf-8", "replace"), root))
    return out
def play(tai, steps, root, language):
    os.makedirs(root + "/git"); os.makedirs(root + "/tmp")
    env = dict(os.environ, TAI_LANG=language, TMPDIR=root + "/tmp", GIT_CONFIG_GLOBAL=root + "/none", GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_COUNT="1",
        GIT_CONFIG_KEY_0=f"url.file://{'/' * (os.name == 'nt')}{root}/git/.insteadOf", GIT_CONFIG_VALUE_0=URL, GIT_AUTHOR_DATE="2026-01-01T00:00:00Z", GIT_COMMITTER_DATE="2026-01-01T00:00:00Z")
    def call(words, folder): return subprocess.run(words, cwd=os.path.join(root, folder), env=env, capture_output=True, encoding="utf-8", errors="replace", input="typed\n", timeout=60)
    seen = []
    for s in steps:
        if s[0] == "write": os.makedirs(os.path.dirname(f"{root}/{s[1]}"), exist_ok=True); open(f"{root}/{s[1]}", "w", newline="", encoding="utf-8").write(s[2])
        elif s[0] == "mkdir": os.makedirs(f"{root}/{s[1]}", exist_ok=True)
        elif s[0] == "link": os.path.lexists(f"{root}/{s[1]}") and os.remove(f"{root}/{s[1]}"); os.symlink(s[2], f"{root}/{s[1]}")
        elif s[0] == "remove":
            p = f"{root}/{s[1]}"
            if os.path.isdir(p) and not os.path.islink(p): remove(p)
            elif os.path.lexists(p): os.remove(p)
        elif s[0] == "release":
            _, name, tag, text, more = s; d = f"{root}/git/{name}"
            if not os.path.exists(d):
                os.makedirs(d + "/src"); call(["git", "init", "-q", "-b", "main"], d)
                open(d + "/tai.toml", "w", newline="", encoding="utf-8").write(f'[package]\nname = "{name}"\nversion = "0.1.0"\n\n[dependencies]\n{more}')
            open(d + "/src/lib.tai", "w", newline="", encoding="utf-8").write(text)
            for w in (["add", "."], ["-c", "user.name=t", "-c", "user.email=t@example.test", "commit", "-q", "--allow-empty", "-m", tag], ["tag", "-f", tag]): call(["git", *w], d)
        elif os.path.isdir(os.path.join(root, s[1])) or s[0] == "start":
            r = call([tai, *s[2]] if s[0] == "tai" else [*(loader if tai == new else []), f"{root}/{s[1]}" + ".exe" * os.path.exists(f"{root}/{s[1]}.exe")], s[1] if s[0] == "tai" else "")
            seen.append((" ".join(s[2] if s[0] == "tai" else ["start"]), r.returncode, plain(r.stdout, root), plain(r.stderr, root), state(root)))
        else: seen.append(("no folder " + s[1], 0, "", "", {}))
    return seen
def one(job):
    i, (name, language) = job
    a, b = (play(t, CASES[name], f"{TOP}/{i}{x}", language) for t, x in ((known, "a"), (new, "b")))
    return name, language, a, b
jobs = list(enumerate((n, l) for n in CASES for l in ("en", "th") if part in n))
count = wrong = 0
with ThreadPoolExecutor(6) as pool:
    for name, language, a, b in pool.map(one, jobs):
        for x, y in zip(a, b):
            count += 1
            if x == y: continue
            wrong += 1
            print(f"== {name} ({language}): tai {x[0]}")
            for what, p, q in zip(("ends", "says", "errors"), x[1:4], y[1:4]):
                if p != q:
                    at = next((i for i, (c, d) in enumerate(zip(str(p), str(q))) if c != d), 0); at = max(0, at - 200)
                    print(f"  {what}\n    - {str(p)[at:at + 600]!r}\n    + {str(q)[at:at + 600]!r}")
            for f in sorted(set(x[4]) | set(y[4])):
                if x[4].get(f) != y[4].get(f): print(f"  {f}\n    - {x[4].get(f)!r}\n    + {y[4].get(f)!r}"[:1200])
            break
remove(TOP)
print(count, "commands,", wrong, "sequences different")
sys.exit(wrong > 0)
