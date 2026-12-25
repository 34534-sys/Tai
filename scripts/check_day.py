"""Use Tai for a long time and look for wrong answers, errors and growing memory.

Usage: python3 scripts/check_day.py TAI HOURS LOG

A Studio server and one long program stay alive all the time. Every minute the examples run
again and must say the same as in the first round. One line for each hour goes to LOG.
A gap means that the computer slept: that time does not count.
"""
import http.client
import os
from pathlib import Path
import re
import shutil
import subprocess as sp
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
tai, hours, log = Path(sys.argv[1]).resolve(), float(sys.argv[2]), Path(sys.argv[3]).resolve()
EXAMPLES = ["greeting", "collections", "shop", "short", "parallel", "background", "tensor", "autograd", "xor",
            "network", "regression", "join", "students", "pricing", "fibonacci", "infer"]
LONG = """
struct Point { name: String, x: Int }
fn work(n: Int) -> Float64 {
    var points = []
    var seen = {}
    for i in 0..n { points = push(points, Point(f"จุด {i}", i)); k = i % 50; seen = put(seen, f"k{k}", i) }
    var total = 0.0
    for p in points { total += p.x * 0.5 + len(p.name) }
    return total + len(seen)
}
schema = {"id": "Int", "value": "Float64?"}
var round = 0
while true {
    a = work(20000)
    d = read_csv_as("data.csv", schema) |> drop_na(value) |> filter(value > 10)
    db = db_open("long.sqlite")
    db_execute(db, "CREATE TABLE IF NOT EXISTS log (round INTEGER, total REAL)", [])
    db_execute(db, "DELETE FROM log WHERE round < ?", [round - 100])
    db_execute(db, "INSERT INTO log VALUES (?, ?)", [round, a])
    rows = db_query(db, "SELECT count(*) AS n, min(total) AS low, max(total) AS high FROM log", [])
    db_close(db)
    print(a, nrow(d), mean(d.value), rows[0].low == rows[0].high, attempt(parse_int("x")).ok)
    round += 1
    run("sleep", ["1"])
}
"""


def memory(process):
    said = sp.run(["ps", "-o", "rss=", "-p", str(process.pid)], capture_output=True, text=True).stdout
    return int(said or 0) / 1024


def main():
    work = Path(tempfile.mkdtemp(prefix="tai day "))
    shutil.copytree(ROOT / "examples", work / "examples")
    (work / "long.tai").write_text(LONG, encoding="utf-8")
    (work / "data.csv").write_text("id,value\n" + "".join(
        f"{i},{'' if i % 7 == 0 else i % 100 / 2}\n" for i in range(50_000)))
    sp.run([tai, "new", "demo", "--studio"], cwd=work, check=True, capture_output=True)
    sp.run([tai, "run"], cwd=work / "demo", check=True, capture_output=True)
    server = sp.Popen([tai, "run", "--", "web", "0"], cwd=work / "demo", stdout=sp.DEVNULL, stderr=sp.PIPE, text=True)
    port = int(re.search(r"127\.0\.0\.1:(\d+)", server.stderr.readline())[1])
    said = open(work / "long.txt", "w+", encoding="utf-8")
    long = sp.Popen([tai, "run", "long.tai"], cwd=work, stdout=said, stderr=sp.STDOUT)
    (work / "native").mkdir()
    for name in EXAMPLES[:4]:
        sp.run([tai, "build", f"examples/{name}.tai", "--native", "-o", f"native/{name}"], cwd=work, check=True,
               capture_output=True)

    def get(path):
        c = http.client.HTTPConnection("127.0.0.1", port, timeout=20)
        c.request("GET", path)
        reply = c.getresponse()
        body = reply.read()
        c.close()
        return reply.status, body

    first, pages, times, bad = {}, {p: get(p) for p in ("/", "/results")}, [], []
    counts = dict(programs=0, requests=0)
    awake, slept, before, shown, rounds = 0.0, 0.0, time.time(), 0, 0

    def note(line):
        with open(log, "a", encoding="utf-8") as f:
            print(time.strftime("%Y-%m-%d %H:%M"), line, file=f)

    note(f"start {sp.run([tai, '--version'], capture_output=True, text=True).stdout.strip()} for {hours} hours in {work.name}")
    while awake < hours * 3600:
        for name in EXAMPLES:
            ways = [([tai, "run", f"examples/{name}.tai"], "off" if rounds % 3 == 1 else "")]
            if (work / "native" / name).exists():
                ways.append(([work / "native" / name], ""))
            for command, mode in ways:
                env = {**os.environ, **({"TAI_JIT": mode} if mode else {})}
                done = sp.run(command, cwd=work, env=env, capture_output=True, timeout=300)
                counts["programs"] += 1
                if first.setdefault(name, done.stdout) != done.stdout or done.returncode:
                    bad.append(f"{name} {mode}: {done.returncode} {done.stdout[-200:]!r} {done.stderr[-200:]!r}")
        for i in range(100):
            path = "/results" if i % 3 == 0 else "/"
            start = time.perf_counter()
            try:
                same = get(path) == pages[path]
            except OSError as e:
                same = False
                bad.append(f"{path}: {e!r}")
            times.append(time.perf_counter() - start)
            counts["requests"] += 1
            if not same:
                bad.append(f"{path} is another page")
        for who, process in (("server", server), ("long program", long)):
            if process.poll() is not None:
                note(f"FAILED: the {who} ended with {process.returncode}, see {work}")
                server.kill()
                long.kill()
                return 1
        rounds += 1
        time.sleep(max(0, 60 - (time.time() - before)))
        now = time.time()
        if now - before > 400:
            slept += now - before
            note(f"gap of {(now - before) / 60:.0f} minutes")
        else:
            awake += now - before
        before = now
        if int(awake // 3600) > shown or rounds == 2:
            shown = int(awake // 3600)
            lines = (work / "long.txt").read_text(encoding="utf-8").splitlines()
            if len(set(lines)) != 1:
                bad.append(f"the long program said {sorted(set(lines))[:3]}")
            times.sort()
            note(f"{awake / 3600:.1f} h: {counts['programs']} programs, {counts['requests']} requests, p95 "
                 f"{times[int(len(times) * .95)] * 1e3:.2f} ms, long program {len(lines)} rounds, errors {len(bad)}, "
                 f"MB server {memory(server):.1f} long {memory(long):.1f}")
            times = []
            for line in bad[:5]:
                note("  " + line)
    server.kill()
    long.kill()
    note(f"{'FAILED' if bad else 'passed'}: {awake / 3600:.1f} hours awake, {slept / 3600:.1f} asleep, "
         f"{counts['programs']} programs, {counts['requests']} requests, {len(bad)} errors")
    shutil.rmtree(work, ignore_errors=True)
    return bool(bad)


if __name__ == "__main__":
    sys.exit(main())
