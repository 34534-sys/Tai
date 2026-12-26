# Measures programs with machine code from Cranelift and from the maker in Tai:
#   python3 scripts/compare_code.py TAI [ROUNDS]
# Both must print the same. The order alternates, the first round is not counted, and the
# median of the CPU time counts. It stops when the computer is not ready for measuring.
import pathlib, resource, statistics, subprocess, sys, os

tai, rounds = sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else 11
LIMIT = 1.25


def text(*command):
    return subprocess.run(command, capture_output=True, text=True).stdout


def not_ready():
    if sys.platform != "darwin":
        return
    if "AC Power" not in text("pmset", "-g", "batt"):
        yield "the computer runs on battery"
    if any(l.split() == ["lowpowermode", "1"] for l in text("pmset", "-g").splitlines()):
        yield "low power mode is on"
    if text("pgrep", "-f", "check_day.py").strip():
        yield "the test of 24 hours is running"
    if os.getloadavg()[0] > 3:
        yield f"other programs are busy, load {os.getloadavg()[0]:.1f}"


why = list(not_ready())
if why and "TAI_TRY" not in os.environ:
    sys.exit("not measured: " + "; ".join(why))


def run(program, own):
    env = dict(os.environ)
    env.pop("TAI_JIT", None)
    env["TAI_CODE"] = "tai" if own else ""
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    out = subprocess.run([tai, "run", program], env=env, capture_output=True, check=True).stdout
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    return out, after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime


slow = 0
print(f"{'program':10}{'Cranelift':>10}{'Tai':>8}{'ratio':>8}   lowest to highest, seconds")
for path in sorted(pathlib.Path(__file__).parent.parent.glob("benchmarks/code/*.tai")):
    times = {False: [], True: []}
    outs = set()
    for turn in range(rounds + 1):
        for own in (False, True) if turn % 2 else (True, False):
            out, used = run(str(path), own)
            outs.add(out)
            if turn:
                times[own].append(used)
    assert len(outs) == 1, f"{path.name}: not the same output"
    a, b = (statistics.median(times[own]) for own in (False, True))
    slow += b / a > LIMIT
    ends = "  ".join(f"{min(t):.2f}-{max(t):.2f}" for t in times.values())
    print(f"{path.stem:10}{a:10.3f}{b:8.3f}{b / a:8.2f}   {ends}", flush=True)
print(f"{slow} more than 25 % slower")
if why:
    print("only a try: " + "; ".join(why))
