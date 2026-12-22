"""python3 compare.py current-tai previous-tai Rscript"""
import csv, re, statistics, subprocess as sp, sys, tempfile, time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tai_build import native_flags

here = Path(__file__).resolve().parent
current, old, r = sys.argv[1:]
rows = []
with tempfile.TemporaryDirectory() as d:
    cmds = {}
    for name, exe in [('Tai 28',old), ('Tai dev',current)]:
        app = Path(d) / name
        sp.run([exe,'build',here/'window.tai',*native_flags(exe),'-o',app],check=True)
        cmds[name+' native']=[app]
        cmds[name+' run']=[exe,'run',here/'window.tai']
    for src in ['window','sorted']:
        app = Path(d) / src
        sp.run(['rustc','-O',here/(src+'.rs'),'-o',app],check=True)
        cmds['Rust '+src]=[app]
    cmds['Python NumPy']=[sys.executable,here/'window.py']
    cmds['R base']=[r,here/'window.R']
    for i in range(-1,7):
        for name in list(cmds)[i:]+list(cmds)[:i]:
            start=time.perf_counter_ns()
            p=sp.run(['/usr/bin/time','-l',*cmds[name]],capture_output=True,text=True,check=True)
            ms=(time.perf_counter_ns()-start)/1e6
            assert p.stdout.split()==['1900000','1800000','1500000','1274999250000'],p
            ram=int(re.search(r'(\d+)\s+maximum resident set size',p.stderr)[1])/2**20
            if i>=0:
                rows.append([name,i,ms,ram])
with (here/'raw.csv').open('w') as f:
    w=csv.writer(f)
    w.writerow(['implementation','trial','wall_ms','peak_MiB'])
    w.writerows(rows)
for name in cmds:
    print(name,*[round(statistics.median(row[k] for row in rows if row[0]==name),3) for k in (2,3)])
