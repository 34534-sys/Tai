"""macOS: python3 benchmarks/group/reduce.py OLD_TAI NEW_TAI"""
import csv
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tai_build import native_flags

root = Path(__file__).resolve().parent
source = (root/'reduce.tai').read_text()
commands = {}
raw = []
expected = {}
for i in range(2000000):
    key = (i*17)%127
    a = expected.setdefault(key,[0,0,250,-250])
    x = (i%501)-250
    a[0]+=1
    a[1]+=x
    a[2]=min(a[2],x)
    a[3]=max(a[3],x)
with tempfile.TemporaryDirectory() as tmp:
    for name,cli,workers in [('v18',sys.argv[1],0),('v19-single',sys.argv[2],1),('v19-auto',sys.argv[2],0)]:
        app=Path(tmp)/name
        src=app.with_suffix('.tai')
        src.write_text(source.replace('set_workers(0)',f'set_workers({workers})'))
        subprocess.run([cli,'build',src,*native_flags(cli),'-o',app],check=True)
        commands[name]=app
    order=list(commands)
    for run in range(11):
        for name in order:
            ms,*groups=subprocess.check_output([commands[name]],text=True).splitlines()
            assert len(groups)==len(expected)
            for line,(k,(n,total,lo,hi)) in zip(groups,expected.items()):
                assert list(map(float,line.split()))==[k,n,total,total/n,lo,hi]
            if run:
                raw.append([name,run,float(ms)])
        order=order[1:]+order[:1]
with (root/'reduce.csv').open('w',newline='') as f:
    csv.writer(f).writerows([['system','round','group_ms'],*raw])
for name in commands:
    print(name,median(x[2] for x in raw if x[0]==name))
