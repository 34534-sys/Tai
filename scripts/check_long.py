#!/usr/bin/env python3
"""The long tests of a runner written in Tai: every target of fuzz_run.py and check_day.py, side by side.

Usage: python3 scripts/check_long.py TAI MAKER TOOL HOURS FOLDER [PID]

TAI is the Rust core that the answers are compared with, MAKER a maker without Rust, TOOL the
command tai without Rust, which check_day.py uses. It waits for the process PID to end first.
FOLDER gets log.txt, state.json (hours of each target; the same command goes on from there) and
the cases that differ. Only time when the computer is awake and on its charger counts for a new
part, and nothing new starts with less than 5 GB of disk left.
"""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess as sp
import sys
import threading
import time

HERE = Path(__file__).resolve().parent
tai, maker, tool = (str(Path(x).resolve()) for x in sys.argv[1:4])
hours, folder = float(sys.argv[4]), Path(sys.argv[5]).resolve()
TARGETS = ["json", "csv", "numbers", "text", "frame", "database", "source"]
folder.mkdir(parents=True, exist_ok=True)
state_file, lock = folder / "state.json", threading.Lock()
state = json.loads(state_file.read_text()) if state_file.exists() else {}


def note(line):
    with lock, open(folder / "log.txt", "a", encoding="utf-8") as f:
        print(time.strftime("%Y-%m-%d %H:%M"), line, file=f)


def save():
    with lock:
        state_file.write_text(json.dumps(state, indent=1))


def ready():
    if shutil.disk_usage(folder).free < 5e9:
        return False
    said = sp.run(["pmset", "-g", "batt"], capture_output=True, text=True).stdout
    return "AC Power" in said


def fuzz(target, number):
    mine = state.setdefault(target, {"seconds": 0, "parts": 0, "cases": 0, "differ": 0, "broken": 0})
    part = min(900, hours * 3600)
    while mine["seconds"] < hours * 3600 and mine["broken"] < 5:
        if not ready():
            time.sleep(60)
            continue
        seed = 1_000_000 * (number + 1) + mine["parts"]
        # This clock stands still while the computer sleeps.
        start = time.monotonic()
        o = sp.run(["nice", "-n", "10", sys.executable, str(HERE / "fuzz_run.py"), tai, maker, target, str(part), str(seed)],
                   capture_output=True, text=True, errors="replace", cwd=folder, env={**os.environ, "FUZZ_KEEP": str(folder)})
        mine["parts"] += 1
        got = re.search(r"(\d+) cases, (\d+) rounds differ", o.stdout)
        if got:
            mine["seconds"] += min(time.monotonic() - start, part)
            mine["cases"] += int(got[1])
            mine["differ"] += int(got[2])
        else:
            mine["broken"] += 1
        if o.returncode or not got:
            note(f"{target} seed {seed}: ended with {o.returncode}\n{o.stdout[-1500:]}{o.stderr[-1500:]}")
        save()
    note(f"{target}: {mine['seconds'] / 3600:.2f} h, {mine['cases']} cases, {mine['differ']} rounds differ, {mine['broken']} parts broken")


def day():
    if state.get("day") == 0:
        return
    o = sp.run([sys.executable, str(HERE / "check_day.py"), tool, str(hours), str(folder / "day.txt")], capture_output=True, text=True)
    state["day"] = o.returncode
    save()
    note(f"check_day ended with {o.returncode} {o.stdout[-500:]}{o.stderr[-1500:]}")


def alive(pid):
    return sp.run(["ps", "-p", str(pid)], capture_output=True).returncode == 0


def main():
    awake = sp.Popen(["caffeinate", "-i", "-w", str(os.getpid())])
    if len(sys.argv) > 6:
        while alive(sys.argv[6]):
            time.sleep(20)
    note(f"start for {hours} hours")
    jobs = [threading.Thread(target=fuzz, args=(t, i)) for i, t in enumerate(TARGETS)] + [threading.Thread(target=day)]
    for x in jobs:
        x.start()
    for x in jobs:
        x.join()
    awake.kill()
    note("end")
    bad = state.get("day") != 0 or any(state[t]["differ"] or state[t]["broken"] or state[t]["seconds"] < hours * 3600 for t in TARGETS)
    print((folder / "log.txt").read_text(encoding="utf-8")[-3000:])
    sys.exit(bad)


if __name__ == "__main__":
    main()
