"""macOS. python3 benchmarks/parallel/compare.py target/release/tai"""
import csv, re, statistics, subprocess, sys, tempfile
from pathlib import Path
root=Path(__file__).resolve().parent
cli=sys.argv[1]
with tempfile.TemporaryDirectory() as work,(root/'raw.csv').open('w') as raw,(root/'summary.csv').open('w') as summary:
    app=Path(work)/'bench'
    subprocess.run([cli,'build',root/'matmul.tai','--native', '--release','-o',app],check=True)
    w,s=csv.writer(raw),csv.writer(summary)
    w.writerow(['size','workers','round','repetitions','ms_each','rss_bytes'])
    s.writerow(['size','workers','ms_each','peak_MiB'])
    for size,reps in [(64,200),(128,100),(256,40),(512,10),(1024,3)]:
        samples={k:[] for k in (1,4,8,0)}
        for r in range(8):
            for j in range(4):
                k=list(samples)[(r+j)%4]
                p=subprocess.run(['/usr/bin/time','-l',app,str(size),str(k),str(reps)],check=True,text=True,capture_output=True)
                full,ms,check=map(float,p.stdout.split())
                if full!=3*size**3 or check!=3*size*reps: raise ValueError(p.stdout)
                rss=int(re.search(r'(\d+)\s+maximum resident set size',p.stderr)[1])
                w.writerow([size,k,r,reps,ms,rss])
                samples[k].append((ms,rss))
        for k,v in samples.items():
            t,m=zip(*v)
            row=[size,k,round(statistics.median(t),5),round(statistics.median(m)/1048576,3)]
            print(*row,flush=True)
            s.writerow(row)
