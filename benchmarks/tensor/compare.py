"""macOS: python3 benchmarks/tensor/compare.py ./tai"""
import csv, re, statistics, subprocess, sys, tempfile
from pathlib import Path

root=Path(__file__).resolve().parent
with tempfile.TemporaryDirectory() as work, (root/'raw.csv').open('w',newline='') as raw, (root/'summary.csv').open('w',newline='') as summary:
    app=Path(work)/'bench'
    subprocess.run([sys.argv[1],'build',root/'matmul.tai','--native', '--release','-o',app],check=True)
    w,s=csv.writer(raw),csv.writer(summary)
    w.writerow(['size','system','round','repetitions','ms_each','rss_bytes'])
    s.writerow(['size','system','ms_each','peak_MiB'])
    commands={'Tai auto':([app],0),'Tai 1':([app],1),'Tai 8':([app],8),'NumPy':([sys.executable,root/'matmul.py'],0)}
    for size,reps in [(64,200),(128,100),(256,60),(512,25),(1024,5)]:
        samples={k:[] for k in commands}
        order=list(commands)
        for r in range(8):
            for name in order:
                cmd,k=commands[name]
                p=subprocess.run(['/usr/bin/time','-l',*cmd,str(size),str(k),str(reps)],text=True,capture_output=True)
                if p.returncode:
                    raise RuntimeError(p.stderr)
                full,ms,check=map(float,p.stdout.split())
                if full!=3*size**3 or check!=3*size*reps: raise ValueError(p.stdout)
                rss=int(re.search(r'(\d+)\s+maximum resident set size',p.stderr)[1])
                w.writerow([size,name,r,reps,ms,rss])
                samples[name].append((ms,rss))
            order=order[1:]+order[:1]
        for name,v in samples.items():
            t,m=zip(*v)
            row=[size,name,round(statistics.median(t),5),round(statistics.median(m)/1048576,3)]
            print(*row,flush=True)
            s.writerow(row)
