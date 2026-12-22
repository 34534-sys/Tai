"""macOS: python3 benchmarks/network/batch.py ./tai [eager-prototype]"""
from pathlib import Path
import csv, re, statistics, subprocess, sys, tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tai_build import native_flags

root=Path(__file__).resolve().parent
rows=[]
reference=None
with tempfile.TemporaryDirectory() as tmp:
    commands={}
    for name,cli in zip(['batch','eager'],sys.argv[1:]):
        app=Path(tmp)/name
        subprocess.run([cli,'build',root/'batch.tai',*native_flags(cli),'-o',app],check=True)
        commands[name]=app
    order=list(commands)
    for r in range(11):
        for name in order:
            p=subprocess.run(['/usr/bin/time','-l',commands[name]],capture_output=True,text=True,check=True)
            ms,result=p.stdout.splitlines()
            if reference is None:
                reference=result
            assert result==reference and abs(float(result.split()[1])-21)<1,result
            rss=int(re.search(r'(\d+)\s+maximum resident set size',p.stderr)[1])/2**20
            if r:
                rows.append([name,r,float(ms),rss,*map(float,result.split())])
        order.reverse()
for key in commands:
    print(key,*[statistics.median(row[i] for row in rows if row[0]==key) for i in range(2,6)])
with (root/'batch.csv').open('w',newline='') as f:
    csv.writer(f).writerows([['system','run','train_ms','peak_MiB','train_loss','prediction_sum'],*rows])
