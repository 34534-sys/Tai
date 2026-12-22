"""macOS: python3 benchmarks/network/compare.py ./tai"""
import csv,json,re,statistics,subprocess,sys,tempfile
from pathlib import Path
root=Path(__file__).resolve().parent
cli=Path(sys.argv[1]).resolve()
rows=[]
with tempfile.TemporaryDirectory() as tmp:
    app=Path(tmp)/'train'
    init=Path(tmp)/'initial.taim'
    subprocess.run([cli,'build',root/'train.tai','--native', '--release','-o',app],check=True)
    ref=json.loads(subprocess.check_output([app,init],text=True).splitlines()[1])
    commands={'Native':[app],'Run':[cli,'run',root/'train.tai'],'NumPy':[sys.executable,root/'train.py',init]}
    order=list(commands)
    for run in range(10):
        for name in order:
            p=subprocess.run(['/usr/bin/time','-l',*commands[name]],capture_output=True,text=True,check=True)
            ms,result=p.stdout.splitlines()
            out=json.loads(result)
            assert len(out)==4 and all(abs(x-y)<.00002 for x,y in zip(out,ref)),out
            loss=sum((x-y)**2 for x,y in zip(out,[0,1,1,0]))/4
            assert loss<.0001
            rss=int(re.search(r'(\d+)\s+maximum resident set size',p.stderr)[1])/2**20
            if run:
                rows.append([name,run,float(ms),rss,loss])
        order=order[1:]+order[:1]
for name in commands:
    print(name,*[statistics.median(row[i] for row in rows if row[0]==name) for i in range(2,5)])
with (root/'raw.csv').open('w',newline='') as f:
    csv.writer(f).writerows([['system','round','train_ms','peak_MiB','mse'],*rows])
