"""Compare fixed-seed XOR training for native and interpreter."""
import csv, json, re, statistics, subprocess as sp, sys, tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tai_build import native_flags
here=Path(__file__).resolve().parent
source=here.parent/'network'/'train.tai'
rows=[]
reference=None
with tempfile.TemporaryDirectory() as d:
    commands={}
    for name,exe in zip(('candidate','baseline'),sys.argv[1:]):
        app=Path(d)/name
        sp.run([exe,'build',source,*native_flags(exe),'-o',app],check=True)
        commands[name+' native']=[app]
        commands[name+' run']=[exe,'run',source]
    for trial in range(-1,15):
        for key in list(commands)[::(-1 if trial%2 else 1)]:
            p=sp.run(['/usr/bin/time','-l',*commands[key]],text=True,capture_output=True,check=True)
            ms,answer=p.stdout.splitlines()
            if reference is None:
                reference=answer
            assert answer==reference and [round(x) for x in json.loads(answer)]==[0,1,1,0]
            rss=int(re.search(r'(\d+)\s+maximum resident set size',p.stderr)[1])/2**20
            if trial>=0:
                rows.append([key,trial,float(ms),rss,answer])
with (here/'small.csv').open('w') as f:
    w=csv.writer(f)
    w.writerow(['version','trial','train_ms','peak_MiB','predictions'])
    w.writerows(rows)
for name in commands:
    print(name,*[round(statistics.median(r[i] for r in rows if r[0]==name),4) for i in (2,3)])
