"""The command `tai` without Rust against the core in Rust: every program of the tests and of
examples/ through run, check and fmt, in English and in Thai. Output, errors and exit code must be
the same.
usage: check_tool.py TAI TOOL [part of a name]"""
import concurrent.futures, os, pathlib, re, shutil, subprocess, sys, tempfile

home = pathlib.Path(__file__).resolve().parent.parent
tai, tool = (os.path.abspath(x) for x in sys.argv[1:3])
wanted = sys.argv[3] if len(sys.argv) > 3 else ""
places = ["tests/cases/ok", "tests/cases/bad", "tests/cases/whole", "examples"]
work = pathlib.Path(tempfile.mkdtemp(prefix="tai-tool-"))
os.mkdir(work / "tmp")
# Those that wait for somebody, or say the time, the memory or a random number.
alone = re.compile(r"\b(serve|serve_n|window|input|random|clock|monotonic_ms|cpu_count|workers)\(")


# Programs that change files get a folder of their own, the others share one.
changes = re.compile(r"write|overwrite|make_dir|move_file|copy_file|db_|save|app_data_dir|run")


def filled(folder, place):
    shutil.copytree(home / place, folder / "x")
    for data in ("data.csv", "rows.csv", "broken.csv"):
        shutil.copy(home / "tests/cases" / data, folder)
    return folder


def said(program, args, folder, thai):
    env = {"PATH": "/usr/bin:/bin", "HOME": str(work), "TMPDIR": str(work / "tmp"), "TAI_LANG": "th" if thai else "en"}
    try:
        x = subprocess.run([program, *args], cwd=folder, env=env, input=b"", capture_output=True, timeout=60)
    except subprocess.TimeoutExpired:
        return ("too slow",)
    return x.returncode, x.stdout, x.stderr


def one(job):
    place, name, args, thai = job
    got = []
    own = args[0] == "run" and changes.search((home / place / name).read_text())
    for program in (tai, tool):
        folder = filled(pathlib.Path(tempfile.mkdtemp(dir=work)), place) if own else shared[place]
        x = said(program, args, folder / "x", thai)
        # The folder of this one run may be in what the program says.
        got.append(tuple(y.replace(str(folder).encode(), b"HERE") if isinstance(y, bytes) else y for y in x))
        if own:
            shutil.rmtree(folder)
    return job, got


shared = {x: filled(pathlib.Path(tempfile.mkdtemp(dir=work)), x) for x in places}
jobs = []
for place in places:
    for file in sorted((home / place).glob("**/*.tai")):
        name = str(file.relative_to(home / place))
        if wanted not in f"{place}/{name}":
            continue
        jobs += [(place, name, ["check", name], False), (place, name, ["fmt", name], False)]
        if not alone.search(file.read_text()):
            jobs += [(place, name, ["run", name], thai) for thai in (False, True)]
wrong = 0
try:
    with concurrent.futures.ThreadPoolExecutor(6) as crew:
        for (place, name, args, thai), (a, b) in crew.map(one, jobs):
            if a != b:
                wrong += 1
                print(f"--- {place}: {' '.join(args)}{' in Thai' if thai else ''}")
                for x in (a, b):
                    print("   ", *(y.decode(errors="replace")[-700:] if isinstance(y, bytes) else y for y in x))
finally:
    shutil.rmtree(work)
print(f"{len(jobs)} commands, {wrong} different")
sys.exit(wrong > 0)
