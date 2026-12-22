"""python3 startup.py candidate-tai baseline-tai (macOS, warm filesystem)."""
import csv, statistics, subprocess as sp, sys, tempfile, time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tai_build import native_flags

rows = []
with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    src = root / 'hello.tai'
    src.write_text('print(42)\n')
    commands = {}
    assert len(sys.argv)==3
    for name, exe in zip(['candidate','baseline'],sys.argv[1:]):
        app = root / name
        sp.run([exe,'build',src,*native_flags(exe),'-o',app],check=True)
        commands[name+' native']=[app]
        commands[name+' run']=[exe,'run',src]
    for i in range(-2,32):
        for key in list(commands)[::(-1 if i%2 else 1)]:
            t = time.perf_counter_ns()
            output = sp.check_output(commands[key])
            elapsed = (time.perf_counter_ns()-t)/1e6
            assert output==b'42\n'
            if i>=0:
                rows.append([key,i,elapsed])
with Path(__file__).with_name('startup.csv').open('w') as f:
    w = csv.writer(f)
    w.writerow(['command','trial','ms'])
    w.writerows(rows)
for key in commands:
    print(key,round(statistics.median(r[2] for r in rows if r[0]==key),3))
