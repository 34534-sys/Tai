"""macOS: python3 compare.py OLD_TAI NEW_TAI [Rscript]"""
import csv
from pathlib import Path
import re
from statistics import median
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tai_build import native_flags

root = Path(__file__).resolve().parent
commands = {}
rows = []
with tempfile.TemporaryDirectory() as tmp:
    for name, cli, workers in [('v17',sys.argv[1],0),('v18-one',sys.argv[2],1),('v18-auto',sys.argv[2],0)]:
        app = Path(tmp)/name
        src = app.with_suffix('.tai')
        src.write_text((root/'compute.tai').read_text().replace('start =',f'set_workers({workers})\nstart ='))
        subprocess.run([cli,'build',src,*native_flags(cli),'-o',app],check=True)
        commands[name]=[app]
    commands['pandas']=[sys.executable,root/'compute.py']
    if len(sys.argv)>3:
        commands['R']=[sys.argv[3],root/'compute.R']
    order=list(commands)
    for n in range(11):
        for name in order:
            start=time.perf_counter_ns()
            p=subprocess.run(['/usr/bin/time','-l',*commands[name]],text=True,capture_output=True)
            wall=(time.perf_counter_ns()-start)/1e6
            if p.returncode:
                raise RuntimeError(p.stderr)
            ms,*out = map(float,p.stdout.split())
            assert out == [1000000,582590500000,291295250000],(name,out)
            peak=int(re.search(r'(\d+)\s+maximum resident set size',p.stderr)[1])/2**20
            if n:
                rows.append([name,n,ms,wall,peak])
        order=order[1:]+order[:1]
with (root/'raw.csv').open('w',newline='') as f:
    csv.writer(f).writerows([['system','run','compute_ms','wall_ms','peak_MiB'],*rows])
for key in commands:
    print(key,*(round(median(r[j] for r in rows if r[0]==key),3) for j in (2,3,4)))
