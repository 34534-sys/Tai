#!/usr/bin/env python3
"""Programs without Rust inside on a real Linux or Windows, against the Rust core on the same computer.

usage: check_system.py TAI MAKER TOOL [GROUP...]

TAI is the core. MAKER is where the maker goes: the core makes the first one, that makes the second and
the second the third, with nothing else to start but realpath. The last two must be the same bytes, and
the third makes every program after that. Then the programs of tests/lower*.txt, tests/cases/ok and the
examples run in both: output, errors, exit code and the files left behind must be the same.

Then the command `tai` itself, TOOL: the maker makes the first one, that makes the second and the second
the third, the last two the same bytes. check_commands.py tries every subcommand with nothing in PATH, as on a computer
with no Rust, C, linker or realpath, and five more scripts compare it with the
core over all programs of the tests, projects, the REPL and the editor.

After that come random programs, a server that gets random requests, and decimals: groups with the names
of the scripts, each with its own count.

The core has SQLite inside, other programs take that of the system. Another version writes its own number
in each file and may write a decimal as text with other digits. So on Linux SQLite is made here from the
source that the core was made from, and with that every byte must be the same. `databases_here` then
takes the one of the system. There, and on Windows, only the number of the version may differ.
"""
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import platform
import re
import shutil
import stat
import subprocess as sp
import sys
import tempfile

HOME = Path(__file__).resolve().parent.parent
WINDOWS = os.name == "nt"
ARM = platform.machine().lower() in ("arm64", "aarch64")
CPU = ("windows-" if WINDOWS else "linux-" if sys.platform == "linux" else "") + ("arm64" if ARM else "x86_64")
END = ".exe" if WINDOWS else ""
# Whether the core and other programs have the same SQLite now.
SAME_SQLITE = False
TEXTS = ["", "advice", "databases", "files", "models", "pages", "pictures", "tables", "tensors", "training", "windows"]
# First seed and count for each script that makes its own programs, or what it takes in place of them.
RANDOM = {"lower": [1, 200], "values": [1, 100], "lists": [1, 400], "rows": [1, 100], "loops": [1, 100], "calls": [1, 100],
          "frames": [1, 100], "databases": [1, 100], "pages": [1, 100], "tensors": [1, 100], "training": [1, 100],
          "serve": [1, 10], "names": [], "reals": [1, 20000]}
# The place of a file as the maker asks for it. Windows has no such program.
REALPATH = r"""fn main() {
    for x in std::env::args_os().skip(1).filter(|x| x != "--") {
        match std::fs::canonicalize(&x) {
            Ok(p) => println!("{}", p.to_str().unwrap().trim_start_matches(r"\\?\").replace('\\', "/")),
            Err(_) => std::process::exit(1),
        }
    }
}
"""


def tell(*all):
    print(*all, flush=True)


def shown(raw):
    return raw.decode(errors="replace")


def remove(folder):
    def again(what, path, _):
        os.chmod(path, stat.S_IWRITE | stat.S_IREAD)
        what(path)

    shutil.rmtree(folder, onerror=again)


class Making:
    """The maker with a PATH of realpath alone, so that it cannot start a compiler or a linker."""

    def __init__(self, work):
        self.bare = work / "bare"
        self.bare.mkdir()
        if WINDOWS:
            (work / "realpath.rs").write_text(REALPATH)
            sp.run(["rustc", "-O", "-o", self.bare / "realpath.exe", work / "realpath.rs"], check=True)
        else:
            (self.bare / "realpath").symlink_to(shutil.which("realpath"))
        (work / "home").mkdir()
        self.env = {"PATH": str(self.bare), "TAI_JIT": "always", "HOME": str(work / "home"), "LOCALAPPDATA": str(work / "home")}
        for n in ("SYSTEMROOT", "TEMP", "TMP", "TMPDIR"):
            if n in os.environ:
                self.env[n] = os.environ[n]

    def run(self, start, folder, pairs, cpu=CPU):
        words = [str(x) for pair in pairs for x in pair]
        o = sp.run([*map(str, start), str(HOME / "run"), cpu, *words], cwd=folder, env=self.env, capture_output=True, timeout=1200)
        for _, made in pairs:
            if (folder / made).exists():
                os.chmod(folder / made, 0o755)
        return o


def itself(tai, keep, making, work):
    folder = work / "maker"
    folder.mkdir()
    for f in [*(HOME / "front").glob("*.tai"), *(HOME / "code").glob("*.tai"), HOME / "scripts/build_with_tai.tai"]:
        shutil.copy(f, folder)
    before = [tai, "run", "build_with_tai.tai", "--"]
    for name in ("first", "second", "third"):
        o = making.run(before, folder, [("build_with_tai.tai", name + END)])
        if o.returncode or not (folder / (name + END)).exists():
            sys.exit(f"the {name} maker was not made ({o.returncode})\n{shown(o.stdout + o.stderr)[-3000:]}")
        before = [folder / (name + END)]
    second, third = ((folder / (n + END)).read_bytes() for n in ("second", "third"))
    if second != third:
        sys.exit("the maker does not make itself again: the second and the third differ")
    shutil.copy(folder / ("third" + END), keep)
    os.chmod(keep, 0o755)
    tell(f"the maker makes itself on {CPU}: {len(third)} bytes, the same twice")


def command(tool, making, maker, work):
    """The same files as scripts/check_from_tai.sh puts together."""
    folder = work / "command"
    shutil.copytree(HOME / "tool", folder)
    (folder / "sources.tai").unlink(missing_ok=True)
    for f in [*(HOME / "front").glob("*.tai"), *(HOME / "code").glob("*.tai")]:
        if not (folder / f.name).exists():
            shutil.copy(f, folder)
    shutil.copy(HOME / "src/speak.txt", folder)
    shutil.copytree(HOME / "templates/studio", folder / "studio")
    shutil.copy(HOME / "examples/points.csv", folder / "studio")
    before = [maker]
    for name in ("one", "two", "three"):
        (folder / "sources.tai").unlink(missing_ok=True)
        o = making.run(before, folder, [(folder / "tai.tai", folder / (name + END))], CPU + "-tool")
        if o.returncode or not (folder / (name + END)).exists():
            sys.exit(f"the {name} command was not made ({o.returncode})\n{shown(o.stdout + o.stderr)[-3000:]}")
        before = [folder / (name + END), "run", work / "maker/build_with_tai.tai", "--"]
    two, three = ((folder / (n + END)).read_bytes() for n in ("two", "three"))
    if two != three:
        sys.exit("the command does not make itself again: the second and the third differ")
    shutil.copy(folder / ("three" + END), tool)
    os.chmod(tool, 0o755)
    tell(f"the command tai makes itself on {CPU}: {len(three)} bytes, the same twice")


def beside(tai, tool, name, *more):
    """A script that compares the two commands. Its last line has the counts."""
    env = dict(os.environ, PYTHONUTF8="1", TAI_CPU=CPU)
    words = [tool] if name == "lsp" else [tai, tool, *more]
    o = sp.run([sys.executable, HOME / f"scripts/check_{name}.py", *map(str, words)], env=env, stdout=sp.PIPE, stderr=sp.STDOUT, timeout=2400)
    tell(f"--- check_{name}.py\n{shown(o.stdout).rstrip()[-12000:]}")
    return int(o.returncode == 0), 1


def files(d):
    """The folder in which each program of tests/lower_files.txt starts, as in tests/lower.rs."""
    (d / "d/sub/deep").mkdir(parents=True)
    for name, body in [("f.txt", "x"), ("d/one.txt", "ก\n"), ("d/sub/two.csv", "1"), ("d/sub/deep/.z", "3"), ("ro.txt", "r"), ("p.txt", "p")]:
        (d / name).write_bytes(body.encode())
    (d / "bad.txt").write_bytes(b"\xff")
    for to, name in [("nowhere", "l"), ("d/one.txt", "good"), ("d", "dl")]:
        try:
            os.symlink(to, d / name, target_is_directory=to == "d")
        except OSError:
            # Windows asks for a right that not everyone has.
            pass
    os.chmod(d / "ro.txt", 0o444)
    os.chmod(d / "p.txt", 0o600)


def core_sqlite(work):
    """The SQLite of the core as the library that a program on Linux asks for."""
    said = sp.run(["cargo", "metadata", "--format-version", "1", "--locked"], cwd=HOME, capture_output=True, check=True).stdout
    source = next(Path(x["manifest_path"]).parent / "sqlite3" for x in json.loads(said)["packages"] if x["name"] == "libsqlite3-sys")
    place = work / "sqlite"
    place.mkdir()
    sp.run(["cc", "-w", "-O1", "-fPIC", "-shared", "-Wl,-soname,libsqlite3.so.0", "-o", place / "libsqlite3.so.0", source / "sqlite3.c", "-lm", "-lpthread", "-ldl"], check=True)
    return str(place)


def of_any_version(raw):
    try:
        return without_leftovers(raw)
    except (IndexError, ValueError):
        return raw  # a damaged one, which must then be the same to the last byte


def without_leftovers(raw):
    """A database without the number of the SQLite that wrote it last, and with zeros where its
    own pages say that nothing is. What was deleted stays there, unless that SQLite was made
    with SQLITE_SECURE_DELETE, as the one of Debian and Ubuntu is."""
    if not raw.startswith(b"SQLite format 3\0"):
        return raw
    out = bytearray(raw)
    out[96:100] = bytes(4)
    two, four = (lambda at, n=n: int.from_bytes(raw[at : at + n], "big") for n in (2, 4))
    size = two(16) if two(16) > 1 else 65536
    free, trunk = set(), four(32)
    while trunk and trunk not in free:
        start = (trunk - 1) * size
        end = start + 8 + 4 * four(start + 4)
        out[end : start + size] = bytes(start + size - end)
        # The pages it names hold nothing at all.
        for n in (four(at) for at in range(start + 8, end, 4)):
            free.add(n)
            out[(n - 1) * size : n * size] = bytes(size)
        free.add(trunk)
        trunk = four(start)
    for n in range(1, len(raw) // size + 1):
        start = (n - 1) * size
        head = start + (100 if n == 1 else 0)
        if n in free or raw[head] not in (2, 5, 10, 13):
            continue
        cells = head + (12 if raw[head] < 8 else 8) + 2 * two(head + 3)
        content = start + (two(head + 5) or 65536)
        out[cells:content] = bytes(content - cells)
        at, before = two(head + 1), 0
        while at:
            if at <= before:
                raise ValueError("the places without anything go in a circle")
            before = at
            out[start + at + 4 : start + at + two(start + at + 2)] = bytes(two(start + at + 2) - 4)
            at = two(start + at)
    return bytes(out)


def what_is_in(d):
    out = []
    for at, folders, names in os.walk(d):
        for n in folders + names:
            p = Path(at, n)
            about = p.lstat()
            out.append((p.relative_to(d).as_posix(), oct(about.st_mode), (p.read_bytes() if SAME_SQLITE else of_any_version(p.read_bytes())) if stat.S_ISREG(about.st_mode) else b""))
    return sorted(out)


def rules_of(src):
    """tai.toml from the first line of a program, if that gives one."""
    head = re.match(r"//rules (.*)\n", src)
    if not head:
        return None
    toml = '[package]\nname = "a"\nversion = "0.1.0"\n[permissions]\n'
    for key in ("read", "write", "run", "app_data", "secrets"):
        found = re.search(rf'"{key}": (.*?\])', head[1])
        toml += f"{key} = {found[1] if found else '[]'}\n"
    return toml + ("serve = true\n" if '"serve": true' in head[1] else "")


def in_place(place, file, src, command):
    files(place)
    for given in ("models", "models/strange", "pictures"):
        if f'"{given}' in src:
            (place / given).mkdir(parents=True, exist_ok=True)
            for f in (HOME / "tests" / given).iterdir():
                if f.is_file():
                    shutil.copyfile(f, place / given / f.name)
    (place / file).write_bytes(src.encode())
    if rules_of(src):
        (place / "tai.toml").write_bytes(rules_of(src).encode())
    env = dict(os.environ, HOME=str(place / "home"), APPDATA=str(place / "home/apps"), TAI_SEEN="ปิดไว้", TAI_WINDOW="headless", TAI_LANG="en")
    env.pop("XDG_DATA_HOME", None)
    try:
        o = sp.run([*map(str, command), "A", "ข"], cwd=place, env=env, input="ann\nก\n".encode(), capture_output=True, timeout=120)
        return shown(o.stdout), shown(o.stderr), o.returncode, what_is_in(place)
    except sp.TimeoutExpired:
        return "", "stopped after 120 seconds", None, []
    finally:
        remove(place)


def first_other(name, a, b):
    """Where two files stop to be the same, and what is around that place."""
    if len(a) != len(b):
        tell(f"  {name}: {len(a)} and {len(b)} bytes")
    places = [i for i in range(min(len(a), len(b))) if a[i] != b[i]]
    at = places[0] if places else min(len(a), len(b))
    part = slice(max(0, at - 32), at + 48)
    return f"{name}: {len(places)} bytes differ, the first at {at} (page of 4096: {at // 4096}, byte {at % 4096})\n    core {a[part].hex(' ')}\n    own  {b[part].hex(' ')}"


def compare(name, src, known, own):
    # Two that were stopped, or that the system ended, are no answer.
    if known == own and known[2] in range(256):
        return True
    tell(f"--- {name} differs\n{src[:1500]}")
    for what, a, b in zip(("output", "errors", "exit code", "files"), known, own):
        if a != b:
            if what == "files":
                a, b = [x for x in a if x not in b], [x for x in b if x not in a]
                other = {x[0]: x[2] for x in b}
                for x in a:
                    if x[2] != other.get(x[0], x[2]):
                        tell("  " + first_other(x[0], x[2], other[x[0]]))
            tell(f"  {what}\n    core {str(a)[:1200]!r}\n    own  {str(b)[:1200]!r}")
    return False


def texts(tai, maker, making, work, name):
    file = HOME / f"tests/lower{'_' + name if name else ''}.txt"
    all = [x.rstrip() + "\n" for x in file.read_text(encoding="utf-8").split("\n----\n")]
    if name == "tensors":
        all.append((HOME / "tests/lower_products.tai").read_text(encoding="utf-8"))

    def part(k):
        d = work / f"{name or 'values'}-{k}"
        d.mkdir()
        mine = list(range(k, len(all), 4))
        for i in mine:
            (d / f"app{i}").mkdir()
            (d / f"app{i}/{i}.tai").write_bytes(all[i].encode())
            if rules_of(all[i]):
                (d / f"app{i}/tai.toml").write_bytes(rules_of(all[i]).encode())
        o = making.run([maker], d, [(f"app{i}/{i}.tai", f"{i}{END}") for i in mine])
        if o.returncode:
            tell(f"--- {name or 'values'}: not all made\n{shown(o.stdout + o.stderr)[-2000:]}")
        right = 0
        for i in mine:
            if (d / f"{i}{END}").exists():
                known, own = (in_place(d / "place", f"{i}.tai", all[i], c) for c in ([tai, "run", f"{i}.tai"], [d / f"{i}{END}"]))
                right += compare(f"{name or 'values'} {i}", all[i], known, own)
        return right

    with ThreadPoolExecutor(4) as pool:
        return sum(pool.map(part, range(4))), len(all)


def cases(tai, maker, making, work):
    """tests/cases/ok, where the answer is also written down."""
    d = work / "cases"
    shutil.copytree(HOME / "tests/cases", d)
    all = sorted((d / "ok").glob("*.tai"))
    (d / "made").mkdir()

    def one(f):
        o = making.run([maker], d, [(f"ok/{f.name}", f"made/{f.stem}{END}")])
        if o.returncode:
            tell(f"--- case {f.stem} not made\n{shown(o.stdout + o.stderr)[-1000:]}")
            return False
        got = []
        for way, c in enumerate(([tai, "run", f"ok/{f.name}"], [d / f"made/{f.stem}{END}"])):
            with tempfile.TemporaryDirectory() as empty:
                o = sp.run([*map(str, c), empty], cwd=d, capture_output=True, timeout=120)
                got.append(tuple(shown(x).replace(empty, "EMPTY").replace(empty.replace("\\", "/"), "EMPTY") for x in (o.stdout, o.stderr)) + (o.returncode, []))
        want = f.with_suffix(".txt").read_bytes().decode()
        if got[1][0] != want:
            tell(f"--- case {f.stem} is not what {f.stem}.txt says")
        return compare(f"case {f.stem}", f.read_text(encoding="utf-8"), *got) and got[1][0] == want

    with ThreadPoolExecutor(4) as pool:
        return sum(pool.map(one, all)), len(all)


def examples(tai, maker, making, work):
    """Those with an answer in tests/golden: tables, a database, networks and files among them."""
    listed = re.findall(r'^    \w+: "(\w+)", \[(.*?)\], \w+(?:, ignore \["(.*?)"\])?;', (HOME / "tests/examples.rs").read_text(encoding="utf-8"), re.M)
    assert len(listed) > 20

    def one(job):
        name, args, skip = job
        got = []
        d = work / f"example-{name}"
        for way in ("core", "own"):
            d.mkdir()
            shutil.copytree(HOME / "examples", d / "examples")
            o = making.run([maker], d, [(f"examples/{name}.tai", name + END)])
            if o.returncode:
                tell(f"--- example {name} not made\n{shown(o.stdout + o.stderr)[-1000:]}")
                return False
            c = [tai, "run", f"examples/{name}.tai", "--"] if way == "core" else [d / (name + END)]
            c = c if args or way == "own" else c[:-1]
            o = sp.run([*map(str, c), *re.findall(r'"(.*?)"', args)], cwd=d, capture_output=True, timeout=300)
            out = "\n".join(x for x in shown(o.stdout).split("\n") if not skip or not x.startswith(skip))
            got.append((out, shown(o.stderr), o.returncode, []))
            remove(d)
        return compare(f"example {name}", "", *got)

    with ThreadPoolExecutor(3) as pool:
        return sum(pool.map(one, listed)), len(listed)


def by_script(tai, maker, making, name, guard):
    """Its own output says what differs. It starts the maker, which asks for realpath."""
    env = dict(os.environ, TAI_CPU=CPU, TAI_MAKER=str(maker), PATH=str(making.bare) + os.pathsep + os.environ["PATH"], PYTHONUTF8="1")
    if guard:
        env["TAI_GUARD"] = "1"
    first = maker if name == "reals" else tai
    o = sp.run([sys.executable, HOME / f"scripts/check_{name}.py", first, *map(str, RANDOM[name])], env=env, stdout=sp.PIPE, stderr=sp.STDOUT, timeout=2400)
    said = shown(o.stdout).rstrip()
    tell(f"--- check_{name}.py{' with guard' if guard else ''}\n{said[-6000:]}")
    return int(o.returncode == 0), 1


def databases_here(tai, keep, making, work):
    global SAME_SQLITE
    before = os.environ.pop("LD_LIBRARY_PATH")
    SAME_SQLITE = False
    (work / "here").mkdir()
    try:
        return texts(tai, keep, making, work / "here", "databases")
    finally:
        os.environ["LD_LIBRARY_PATH"] = before
        SAME_SQLITE = True


def main():
    global SAME_SQLITE
    (tai, keep, tool), wanted = (Path(x).resolve() for x in sys.argv[1:4]), sys.argv[4:]
    if not CPU.startswith(("linux-", "windows-")):
        sys.exit("This is for a real Linux or Windows. On a Mac tests/lower.rs does it.")
    tell(platform.platform(), platform.machine(), sp.run([tai, "--version"], capture_output=True, text=True).stdout.strip())
    work = Path(tempfile.mkdtemp(prefix="tai-system-")).resolve()
    bad = []
    try:
        making = Making(work)
        if not WINDOWS:
            os.environ["LD_LIBRARY_PATH"] = core_sqlite(work)
            SAME_SQLITE = True
        itself(tai, keep, making, work)
        # What needs the command is left out when there is none, the rest still says what it finds.
        ready = True
        try:
            command(tool, making, keep, work)
        except (Exception, SystemExit) as e:
            ready = False
            tell(f"--- the command tai was not made, so what needs it is not tried\n{e if isinstance(e, SystemExit) else repr(e)}")
            bad.append("the command tai")
        jobs = [] if not ready else [(f"check_{n}", lambda n=n: beside(tai, tool, n)) for n in ("commands", "lsp", "tool", "projects", "pieces", "editor")]
        jobs += [(n or "values", lambda n=n: texts(tai, keep, making, work, n)) for n in TEXTS]
        jobs += [] if WINDOWS else [("databases_here", lambda: databases_here(tai, keep, making, work))]
        jobs += [("cases", lambda: cases(tai, keep, making, work)), ("examples", lambda: examples(tai, keep, making, work))]
        jobs += [(f"check_{n}", lambda n=n: by_script(tai, keep, making, n, False)) for n in RANDOM]
        jobs += [("check_lower guard", lambda: by_script(tai, keep, making, "lower", True))]
        for name, job in jobs:
            if wanted and name not in wanted:
                continue
            try:
                right, count = job()
            except Exception as e:
                right, count = 0, repr(e)
            tell(f"{name}: {right} of {count} " + ("passed" if name.startswith("check_") else "the same as tai run"))
            if right != count:
                bad.append(name)
    finally:
        remove(work)
    if bad:
        sys.exit("different: " + ", ".join(bad))


if __name__ == "__main__":
    main()
