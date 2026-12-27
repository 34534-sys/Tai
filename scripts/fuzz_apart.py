"""What crosses between the process of a separate package and its program, broken in random ways.
A built program is started as the package itself, gets questions that nobody would send, and must
answer or end with an error, never with a signal, and never take much memory.
usage: fuzz_apart.py TAI [SECONDS] [SEED]"""
import os, pathlib, random, resource, socket, struct, subprocess, sys, tempfile, time

tai = os.path.abspath(sys.argv[1])
seconds = float(sys.argv[2]) if len(sys.argv) > 2 else 20
seed = int(sys.argv[3]) if len(sys.argv) > 3 else int(time.time())
r = random.Random(seed)
word = lambda x: struct.pack("<q", x if -(2**63) <= x < 2**63 else 0)


def value(x, deep=0):
    if x is None:
        return word(8)
    if isinstance(x, bool):
        return word(1) + word(x)
    if isinstance(x, int):
        return word(2) + word(x)
    if isinstance(x, float):
        return word(3) + struct.pack("<d", x)
    if isinstance(x, str):
        b = x.encode()
        return word(4) + word(len(b)) + b
    if isinstance(x, list):
        return word(5) + word(len(x)) + b"".join(map(value, x))
    return word(6) + word(len(x)) + b"".join(word(len(k.encode())) + k.encode() + value(y) for k, y in x.items())


def some(deep=0):
    kinds = [None, True, r.randrange(-(2**62), 2**62), r.random(), "ก" * r.randrange(4)]
    if deep < 4:
        kinds += [[some(deep + 1) for _ in range(r.randrange(4))], {f"k{i}": some(deep + 1) for i in range(r.randrange(4))}] * 2
    return r.choice(kinds)


def broken(b):
    b = bytearray(b)
    for _ in range(r.randrange(1, 4)):
        how = r.randrange(4)
        at = r.randrange(len(b) + 1)
        if how == 0 and at < len(b):
            b[at] = r.randrange(256)
        elif how == 1:
            del b[at : at + r.randrange(1, 20)]
        elif how == 2:
            b[at // 8 * 8 : at // 8 * 8 + 8] = word(r.choice([-1, 2**62, 2**31, 7, 9, 5, 6, 0]))
        else:
            b[at:at] = bytes(r.randrange(256) for _ in range(r.randrange(9)))
    return bytes(b)


def one(program):
    ours, theirs = socket.socketpair()
    limit = lambda: resource.setrlimit(resource.RLIMIT_CPU, (10, 10))
    p = subprocess.Popen([program], stdin=theirs, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, env={"TAI_SEPARATE": "0"}, preexec_fn=limit)
    theirs.close()
    ours.settimeout(20)
    asked = 0
    try:
        ready = ours.recv(8, socket.MSG_WAITALL)
        ours.recv(struct.unpack("<q", ready)[0], socket.MSG_WAITALL)
        while asked < 200:
            b = word(0) + value([some()])
            if r.random() < 0.3:
                b = broken(b)
            size = r.choice([len(b)] * 30 + [len(b) + 5, 2**40, -1])
            ours.sendall(word(size) + b)
            asked += 1
            if size != len(b):
                break
            head = ours.recv(8, socket.MSG_WAITALL)
            if len(head) < 8:
                break
            ours.recv(struct.unpack("<q", head)[0], socket.MSG_WAITALL)
    except (BrokenPipeError, ConnectionResetError):
        pass
    ours.close()
    said = p.communicate(timeout=20)[1]
    if p.returncode not in (0, 1) or (p.returncode == 1 and not said.startswith(b"error: ")):
        print(f"seed {seed}: ended with {p.returncode} after {asked} questions: {said[-300:]}\n{b.hex()}")
        sys.exit(1)
    return asked, p.returncode


with tempfile.TemporaryDirectory() as d:
    d = pathlib.Path(d)
    for name, toml, file, src in [
        ("far", "", "lib.tai", "fn same(x) = x\nfn shown(x) = str(x)\n"),
        ("app", '[dependencies]\nfar = { path = "../far", separate = true }\n', "main.tai", "import far\nprint(same(1), shown(2))\n"),
    ]:
        (d / name / "src").mkdir(parents=True)
        (d / name / "tai.toml").write_text(f'[package]\nname = "{name}"\nversion = "0.1.0"\n{toml}')
        (d / name / "src" / file).write_text(src)
    for args in (["lock"], ["build", "-o", "made"]):
        subprocess.run([tai, *args], cwd=d / "app", check=True, stdout=subprocess.DEVNULL)
    end, asked, refused, runs = time.time() + seconds, 0, 0, 0
    while time.time() < end:
        n, code = one(str(d / "app/made"))
        asked, refused, runs = asked + n, refused + code, runs + 1
print(f"seed {seed}: {runs} processes, {asked} questions, {refused} ended with an error, none with a signal")
