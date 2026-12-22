"""Compare two Tai binaries. Usage: python3 benchmarks/syntax/compare.py OLD NEW [ROUNDS]
Alternates the order each round after one warm-up and reports medians."""
import os, statistics, subprocess, sys, tempfile
from pathlib import Path

root = Path(__file__).resolve().parents[2]
old, new = (str(Path(p).resolve()) for p in sys.argv[1:3])
rounds = int(sys.argv[3]) if len(sys.argv) > 3 else 11
assert rounds >= 11
programs = {
    'integer_loop': 'var s = 0\nfor i in 0..20000000 { s += i % 7 }\nprint(s)\n',
    'general_loop': 'var s = 0\nfor i in 0..600000 { if i % 3 == 0 { s += len("ab") } else { s += 1 } }\nprint(s)\n',
    'while_loop': 'var i = 0\nwhile i < 900000 { i += 1 }\nprint(i)\n',
    'calls': 'fn f(n: Int) -> Int { if n < 2 { return n }; var r = f(n - 1); r += f(n - 2); return r }\nprint(f(25))\n',
}

def measure(binary, path):
    p = subprocess.Popen([binary, 'run', str(path)], cwd=root, stdout=subprocess.DEVNULL)
    _, status, use = os.wait4(p.pid, 0)
    p.returncode = os.waitstatus_to_exitcode(status)
    assert p.returncode == 0
    # ru_maxrss is bytes on macOS and KiB elsewhere.
    return (use.ru_utime + use.ru_stime) * 1000, use.ru_maxrss / (1048576 if sys.platform == 'darwin' else 1024)

with tempfile.TemporaryDirectory() as d:
    files = {n: root / 'examples' / f'{n}.tai' for n in ('fibonacci', 'xor')}
    for name, src in programs.items():
        files[name] = Path(d, name + '.tai')
        files[name].write_text(src)
    print('program        old ms   new ms  change   old MB   new MB  change')
    for name, path in files.items():
        got = {old: [], new: []}
        for i in range(rounds + 1):
            for binary in ((old, new) if i % 2 else (new, old)):
                sample = measure(binary, path)
                if i:
                    got[binary].append(sample)
        cells = []
        for k in (0, 1):
            a, b = (statistics.median(s[k] for s in got[x]) for x in (old, new))
            cells += [f'{a:8.2f} {b:8.2f} {100 * (b / a - 1):+6.1f}%']
        print(f'{name:13}', ' '.join(cells))
